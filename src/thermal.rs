use std::collections::BTreeSet;
use std::ffi::{c_char, c_double, c_void, CStr};

type CFAllocatorRef = *const c_void;
type CFTypeRef = *const c_void;
type CFStringRef = *const c_void;
type CFNumberRef = *const c_void;
type CFDictionaryRef = *const c_void;
type CFArrayRef = *const c_void;
type IOHIDEventSystemClientRef = *mut c_void;
type IOHIDServiceClientRef = *const c_void;
type IOHIDEventRef = *const c_void;

const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const K_CF_NUMBER_SINT32_TYPE: isize = 3;
const K_IOHID_EVENT_TYPE_TEMPERATURE: i64 = 15;
const K_IOHID_EVENT_FIELD_TEMPERATURE_LEVEL: u32 = 15 << 16;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;

    fn CFStringCreateWithCString(
        alloc: CFAllocatorRef,
        c_str: *const c_char,
        encoding: u32,
    ) -> CFStringRef;
    fn CFStringGetCString(
        the_string: CFStringRef,
        buffer: *mut c_char,
        buffer_size: isize,
        encoding: u32,
    ) -> bool;
    fn CFNumberCreate(
        allocator: CFAllocatorRef,
        the_type: isize,
        value_ptr: *const c_void,
    ) -> CFNumberRef;
    fn CFDictionaryCreate(
        allocator: CFAllocatorRef,
        keys: *const *const c_void,
        values: *const *const c_void,
        num_values: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> CFDictionaryRef;
    fn CFArrayGetCount(the_array: CFArrayRef) -> isize;
    fn CFArrayGetValueAtIndex(the_array: CFArrayRef, idx: isize) -> *const c_void;
    fn CFRetain(cf: CFTypeRef) -> CFTypeRef;
    fn CFRelease(cf: CFTypeRef);
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOHIDEventSystemClientCreate(allocator: CFAllocatorRef) -> IOHIDEventSystemClientRef;
    fn IOHIDEventSystemClientSetMatching(
        client: IOHIDEventSystemClientRef,
        matching: CFDictionaryRef,
    );
    fn IOHIDEventSystemClientCopyServices(client: IOHIDEventSystemClientRef) -> CFArrayRef;
    fn IOHIDServiceClientCopyProperty(
        service: IOHIDServiceClientRef,
        key: CFStringRef,
    ) -> CFTypeRef;
    fn IOHIDServiceClientCopyEvent(
        service: IOHIDServiceClientRef,
        event_type: i64,
        matching: i32,
        options: i64,
    ) -> IOHIDEventRef;
    fn IOHIDEventGetFloatValue(event: IOHIDEventRef, field: u32) -> c_double;
}

/// Reads live Apple Silicon SoC / CPU die temperature via IOKit HID thermal services
/// without elevated privileges.
///
/// Deduplicated CPU die sensor handles are discovered and retained once at startup so
/// periodic polling performs zero HID enumeration, zero string copies, and zero heap allocations.
pub struct ThermalReader {
    client: IOHIDEventSystemClientRef,
    cpu_services: Vec<IOHIDServiceClientRef>,
}

impl Default for ThermalReader {
    fn default() -> Self {
        Self::new()
    }
}

impl ThermalReader {
    pub fn new() -> Self {
        // SAFETY: Passing NULL allocator uses `kCFAllocatorDefault`; all temporary CF objects
        // are released before returning, and retained service refs are released in `Drop`.
        unsafe {
            let client = IOHIDEventSystemClientCreate(std::ptr::null());
            if client.is_null() {
                return Self {
                    client: std::ptr::null_mut(),
                    cpu_services: Vec::new(),
                };
            }

            let k_page = CFStringCreateWithCString(
                std::ptr::null(),
                c"PrimaryUsagePage".as_ptr(),
                K_CF_STRING_ENCODING_UTF8,
            );
            let k_usage = CFStringCreateWithCString(
                std::ptr::null(),
                c"PrimaryUsage".as_ptr(),
                K_CF_STRING_ENCODING_UTF8,
            );
            let page_val: i32 = 0xFF00;
            let usage_val: i32 = 5;
            let v_page = CFNumberCreate(
                std::ptr::null(),
                K_CF_NUMBER_SINT32_TYPE,
                (&raw const page_val).cast(),
            );
            let v_usage = CFNumberCreate(
                std::ptr::null(),
                K_CF_NUMBER_SINT32_TYPE,
                (&raw const usage_val).cast(),
            );

            if !k_page.is_null() && !k_usage.is_null() && !v_page.is_null() && !v_usage.is_null() {
                let keys = [k_page, k_usage];
                let vals = [v_page, v_usage];
                let matching = CFDictionaryCreate(
                    std::ptr::null(),
                    keys.as_ptr(),
                    vals.as_ptr(),
                    2,
                    &raw const kCFTypeDictionaryKeyCallBacks,
                    &raw const kCFTypeDictionaryValueCallBacks,
                );
                if !matching.is_null() {
                    IOHIDEventSystemClientSetMatching(client, matching);
                    CFRelease(matching);
                }
            }

            if !k_page.is_null() {
                CFRelease(k_page);
            }
            if !k_usage.is_null() {
                CFRelease(k_usage);
            }
            if !v_page.is_null() {
                CFRelease(v_page);
            }
            if !v_usage.is_null() {
                CFRelease(v_usage);
            }

            let product_key = CFStringCreateWithCString(
                std::ptr::null(),
                c"Product".as_ptr(),
                K_CF_STRING_ENCODING_UTF8,
            );
            let cpu_services = if product_key.is_null() {
                Vec::new()
            } else {
                let svcs = discover_cpu_services(client, product_key);
                CFRelease(product_key);
                svcs
            };

            Self {
                client,
                cpu_services,
            }
        }
    }

    /// Reads the mean CPU die temperature in Celsius across all cached die sensors.
    /// Zero heap allocations and zero HID enumeration per call.
    pub fn read_cpu_temp_c(&self) -> Option<f64> {
        if self.cpu_services.is_empty() {
            return None;
        }

        let mut sum = 0.0_f64;
        let mut count = 0_u32;

        // SAFETY: Every service handle in `self.cpu_services` was retained via `CFRetain`
        // during initialization and remains valid until `Drop`. Each copied event is released.
        unsafe {
            for &svc in &self.cpu_services {
                let event = IOHIDServiceClientCopyEvent(
                    svc,
                    K_IOHID_EVENT_TYPE_TEMPERATURE,
                    0,
                    0,
                );
                if event.is_null() {
                    continue;
                }
                let temp = IOHIDEventGetFloatValue(event, K_IOHID_EVENT_FIELD_TEMPERATURE_LEVEL);
                CFRelease(event);

                if temp.is_finite() && (10.0..130.0).contains(&temp) {
                    sum += temp;
                    count += 1;
                }
            }
        }

        if count == 0 {
            return None;
        }
        let avg = sum / f64::from(count);
        avg.is_finite().then_some(avg)
    }
}

/// Discovers and retains one unique `IOHIDServiceClientRef` per physical CPU die sensor name.
///
/// # Safety
/// Caller must pass a valid non-null `client` and `product_key`.
unsafe fn discover_cpu_services(
    client: IOHIDEventSystemClientRef,
    product_key: CFStringRef,
) -> Vec<IOHIDServiceClientRef> {
    let mut out = Vec::with_capacity(24);
    let mut seen_names: BTreeSet<String> = BTreeSet::new();
    let mut name_buf = [0 as c_char; 128];

    // SAFETY: Caller guarantees valid `client` and `product_key`; `services` and each `prop`
    // are released before returning; retained entries are owned by the caller's Vec.
    unsafe {
        let services = IOHIDEventSystemClientCopyServices(client);
        if services.is_null() {
            return out;
        }

        let total = CFArrayGetCount(services);
        for idx in 0..total {
            let svc = CFArrayGetValueAtIndex(services, idx);
            if svc.is_null() {
                continue;
            }
            let prop = IOHIDServiceClientCopyProperty(svc, product_key);
            if prop.is_null() {
                continue;
            }
            let ok = CFStringGetCString(
                prop,
                name_buf.as_mut_ptr(),
                name_buf.len() as isize,
                K_CF_STRING_ENCODING_UTF8,
            );
            CFRelease(prop);
            if !ok {
                continue;
            }

            let name = CStr::from_ptr(name_buf.as_ptr()).to_string_lossy();
            if is_cpu_die_sensor(&name) && seen_names.insert(name.into_owned()) {
                CFRetain(svc);
                out.push(svc);
            }
        }

        CFRelease(services);
    }

    out
}

impl Drop for ThermalReader {
    fn drop(&mut self) {
        // SAFETY: Every service ref in `cpu_services` was retained with `CFRetain`, and `client`
        // was created with `IOHIDEventSystemClientCreate`.
        unsafe {
            for &svc in &self.cpu_services {
                if !svc.is_null() {
                    CFRelease(svc);
                }
            }
            if !self.client.is_null() {
                CFRelease(self.client);
            }
        }
    }
}

/// Identifies Apple Silicon CPU/SoC die sensors while excluding battery, NAND, and ambient sensors.
pub fn is_cpu_die_sensor(name: &str) -> bool {
    name.starts_with("PMU tdie")
        || name.starts_with("pACC MTR Temp Sensor")
        || name.starts_with("eACC MTR Temp Sensor")
        || name.starts_with("SOC MTR Temp Sensor")
}

pub fn format_temp(temp_c: f64, fahrenheit: bool) -> String {
    if !temp_c.is_finite() {
        return "--°".to_string();
    }
    if fahrenheit {
        let f = (temp_c * 9.0 / 5.0 + 32.0).round() as i32;
        format!("{f}°F")
    } else {
        let c = temp_c.round() as i32;
        format!("{c}°C")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensor_filter_accepts_cpu_die_and_rejects_battery_nand() {
        assert!(is_cpu_die_sensor("PMU tdie1"));
        assert!(is_cpu_die_sensor("pACC MTR Temp Sensor0"));
        assert!(is_cpu_die_sensor("eACC MTR Temp Sensor3"));
        assert!(!is_cpu_die_sensor("gas gauge battery"));
        assert!(!is_cpu_die_sensor("NAND CH0 temp"));
        assert!(!is_cpu_die_sensor("PMU tcal"));
    }

    #[test]
    fn reads_live_apple_silicon_cpu_temp() {
        let reader = ThermalReader::new();
        if let Some(temp) = reader.read_cpu_temp_c() {
            assert!((15.0..120.0).contains(&temp));
        }
    }

    #[test]
    fn formats_celsius_and_fahrenheit() {
        assert_eq!(format_temp(58.6, false), "59°C");
        assert_eq!(format_temp(60.0, true), "140°F");
    }
}
