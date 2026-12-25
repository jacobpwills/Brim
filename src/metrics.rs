use crate::config::StatusFormat;
use std::ffi::c_void;
use std::mem::{size_of, MaybeUninit};
use std::sync::OnceLock;

const BYTES_PER_MIB: f64 = 1024.0 * 1024.0;
const BYTES_PER_GIB: f64 = 1024.0 * 1024.0 * 1024.0;
const FOUR_GIB: u64 = 4 * 1024 * 1024 * 1024;

const HOST_VM_INFO64: i32 = 4;
const KERN_SUCCESS: i32 = 0;

/// Exact macOS ABI layout from `<mach/vm_statistics.h>`.
#[repr(C, align(8))]
#[derive(Debug, Clone, Copy)]
struct VmStatistics64 {
    free_count: u32,
    active_count: u32,
    inactive_count: u32,
    wire_count: u32,
    zero_fill_count: u64,
    reactivations: u64,
    pageins: u64,
    pageouts: u64,
    faults: u64,
    cow_faults: u64,
    lookups: u64,
    hits: u64,
    purges: u64,
    purgeable_count: u32,
    speculative_count: u32,
    decompressions: u64,
    compressions: u64,
    swapins: u64,
    swapouts: u64,
    compressor_page_count: u32,
    throttled_count: u32,
    external_page_count: u32,
    internal_page_count: u32,
    total_uncompressed_pages_in_compressor: u64,
    swapped_count: u64,
}

/// Exact macOS ABI layout from `<sys/sysctl.h>`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct XswUsage {
    xsu_total: u64,
    xsu_avail: u64,
    xsu_used: u64,
    xsu_pagesize: u32,
    xsu_encrypted: i32,
}

unsafe extern "C" {
    fn mach_host_self() -> u32;
    fn host_page_size(host: u32, out_page_size: *mut usize) -> i32;
    fn host_statistics64(
        host_priv: u32,
        flavor: i32,
        host_info64_out: *mut i32,
        host_info64_out_cnt: *mut u32,
    ) -> i32;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KernelPressure {
    Normal,
    Warning,
    Critical,
}

impl KernelPressure {
    pub const fn from_raw(level: i32) -> Self {
        match level {
            4.. => Self::Critical,
            2..=3 => Self::Warning,
            _ => Self::Normal,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Warning => "Warning",
            Self::Critical => "Critical",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthLevel {
    Normal,
    Elevated,
    Critical,
}

impl HealthLevel {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Normal => "Healthy",
            Self::Elevated => "Elevated",
            Self::Critical => "High Pressure",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct MemorySnapshot {
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub app_bytes: u64,
    pub wired_bytes: u64,
    pub compressed_bytes: u64,
    pub cached_bytes: u64,
    pub free_bytes: u64,
    pub swap_used_bytes: u64,
    pub swap_total_bytes: u64,
    pub used_percent: f64,
    pub cpu_temp_c: Option<f64>,
    pub kernel_pressure: KernelPressure,
    pub health: HealthLevel,
}

impl Default for MemorySnapshot {
    fn default() -> Self {
        Self {
            total_bytes: 0,
            used_bytes: 0,
            app_bytes: 0,
            wired_bytes: 0,
            compressed_bytes: 0,
            cached_bytes: 0,
            free_bytes: 0,
            swap_used_bytes: 0,
            swap_total_bytes: 0,
            used_percent: 0.0,
            cpu_temp_c: None,
            kernel_pressure: KernelPressure::Normal,
            health: HealthLevel::Normal,
        }
    }
}

/// Fixed-capacity ring buffer of recent RAM usage percentages (zero heap allocations on push).
pub const HISTORY_LEN: usize = 60;

#[derive(Debug, Clone)]
pub struct MemoryHistory {
    samples: [f64; HISTORY_LEN],
    head: usize,
    len: usize,
}

impl Default for MemoryHistory {
    fn default() -> Self {
        Self::new()
    }
}

impl MemoryHistory {
    pub const fn new() -> Self {
        Self {
            samples: [0.0; HISTORY_LEN],
            head: 0,
            len: 0,
        }
    }

    pub fn push(&mut self, used_percent: f64) {
        let clamped = if used_percent.is_finite() {
            used_percent.clamp(0.0, 100.0)
        } else {
            0.0
        };
        self.samples[self.head] = clamped;
        self.head = (self.head + 1) % HISTORY_LEN;
        if self.len < HISTORY_LEN {
            self.len += 1;
        }
    }

    pub fn copy_ordered(&self, out: &mut [f64; HISTORY_LEN]) -> usize {
        if self.len == 0 {
            return 0;
        }
        let start = if self.len < HISTORY_LEN { 0 } else { self.head };
        for (i, slot) in out.iter_mut().take(self.len).enumerate() {
            *slot = self.samples[(start + i) % HISTORY_LEN];
        }
        self.len
    }
}

fn sysctl_read<T: Copy>(name: &std::ffi::CStr) -> Option<T> {
    let mut value = MaybeUninit::<T>::uninit();
    let mut size = size_of::<T>();
    // SAFETY: `name` is a valid NUL-terminated CStr; `value` has `size` writable bytes
    // properly aligned for `T`; `sysctlbyname` initializes all `size` bytes on return 0.
    let rc = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            value.as_mut_ptr().cast::<c_void>(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc == 0 && size == size_of::<T>() {
        // SAFETY: `sysctlbyname` returned 0 and wrote exactly `size_of::<T>()` bytes.
        Some(unsafe { value.assume_init() })
    } else {
        None
    }
}

fn read_page_size(host: u32) -> u64 {
    let mut page_size: usize = 0;
    // SAFETY: `host` is a valid Mach host port and `page_size` is a valid aligned out pointer.
    let rc = unsafe { host_page_size(host, &mut page_size) };
    if rc == KERN_SUCCESS && page_size > 0 {
        page_size as u64
    } else {
        sysctl_read::<u32>(c"hw.pagesize")
            .map(u64::from)
            .filter(|&p| p > 0)
            .unwrap_or(16_384)
    }
}

fn read_vm_stats(host: u32) -> Option<VmStatistics64> {
    let mut stats = MaybeUninit::<VmStatistics64>::zeroed();
    let mut count = (size_of::<VmStatistics64>() / size_of::<i32>()) as u32;
    // SAFETY: `stats` is valid writable memory of size `count * size_of::<i32>()`,
    // matching `HOST_VM_INFO64_COUNT` for `VmStatistics64`.
    let rc = unsafe {
        host_statistics64(
            host,
            HOST_VM_INFO64,
            stats.as_mut_ptr().cast::<i32>(),
            &mut count,
        )
    };
    if rc == KERN_SUCCESS {
        // SAFETY: `stats` was zeroed and populated by `host_statistics64` on `KERN_SUCCESS`.
        Some(unsafe { stats.assume_init() })
    } else {
        None
    }
}

pub fn compute_health(
    used_percent: f64,
    swap_used_bytes: u64,
    kernel_pressure: KernelPressure,
    cpu_temp_c: Option<f64>,
) -> HealthLevel {
    let temp = cpu_temp_c.unwrap_or(0.0);
    if kernel_pressure == KernelPressure::Critical || used_percent >= 92.0 || temp >= 90.0 {
        HealthLevel::Critical
    } else if kernel_pressure == KernelPressure::Warning
        || used_percent >= 80.0
        || swap_used_bytes >= FOUR_GIB
        || temp >= 78.0
    {
        HealthLevel::Elevated
    } else {
        HealthLevel::Normal
    }
}

static TOTAL_BYTES_CACHE: OnceLock<u64> = OnceLock::new();
static PAGE_SIZE_CACHE: OnceLock<u64> = OnceLock::new();

/// Samples current macOS memory statistics using Activity Monitor's exact accounting:
/// - App Memory  = (internal - purgeable) * page_size
/// - Wired       = wire * page_size
/// - Compressed  = compressor * page_size
/// - Memory Used = App + Wired + Compressed
/// - Cached      = (external + purgeable) * page_size
pub fn sample_memory(cpu_temp_c: Option<f64>) -> MemorySnapshot {
    // SAFETY: `mach_host_self()` takes no pointers and always returns the current host name port.
    let host = unsafe { mach_host_self() };
    let total_bytes = *TOTAL_BYTES_CACHE.get_or_init(|| sysctl_read::<u64>(c"hw.memsize").unwrap_or(0));
    let page_size = *PAGE_SIZE_CACHE.get_or_init(|| read_page_size(host));

    let Some(vm) = read_vm_stats(host) else {
        return MemorySnapshot {
            total_bytes,
            cpu_temp_c,
            ..MemorySnapshot::default()
        };
    };

    let app_pages = u64::from(vm.internal_page_count).saturating_sub(u64::from(vm.purgeable_count));
    let wired_pages = u64::from(vm.wire_count);
    let compressed_pages = u64::from(vm.compressor_page_count);
    let cached_pages =
        u64::from(vm.external_page_count).saturating_add(u64::from(vm.purgeable_count));

    let app_bytes = app_pages.saturating_mul(page_size);
    let wired_bytes = wired_pages.saturating_mul(page_size);
    let compressed_bytes = compressed_pages.saturating_mul(page_size);
    let cached_bytes = cached_pages.saturating_mul(page_size);

    let used_bytes = app_bytes
        .saturating_add(wired_bytes)
        .saturating_add(compressed_bytes)
        .min(total_bytes);
    let free_bytes = total_bytes.saturating_sub(used_bytes);

    let swap = sysctl_read::<XswUsage>(c"vm.swapusage");
    let swap_used_bytes = swap.map_or(0, |s| s.xsu_used);
    let swap_total_bytes = swap.map_or(0, |s| s.xsu_total);

    let pressure_raw = sysctl_read::<i32>(c"kern.memorystatus_vm_pressure_level").unwrap_or(1);
    let kernel_pressure = KernelPressure::from_raw(pressure_raw);

    let used_percent = if total_bytes > 0 {
        ((used_bytes as f64 / total_bytes as f64) * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };

    let health = compute_health(used_percent, swap_used_bytes, kernel_pressure, cpu_temp_c);

    MemorySnapshot {
        total_bytes,
        used_bytes,
        app_bytes,
        wired_bytes,
        compressed_bytes,
        cached_bytes,
        free_bytes,
        swap_used_bytes,
        swap_total_bytes,
        used_percent,
        cpu_temp_c,
        kernel_pressure,
        health,
    }
}

/// Formats bytes using macOS Activity Monitor's binary GiB convention labeled as "GB".
pub fn format_bytes(bytes: u64) -> String {
    let gib = bytes as f64 / BYTES_PER_GIB;
    if gib >= 100.0 {
        format!("{gib:.0} GB")
    } else if gib >= 1.0 {
        format!("{gib:.1} GB")
    } else {
        let mib = bytes as f64 / BYTES_PER_MIB;
        if mib >= 10.0 {
            format!("{mib:.0} MB")
        } else if mib >= 0.1 {
            format!("{mib:.1} MB")
        } else {
            "0 MB".to_string()
        }
    }
}

/// Formats total physical RAM cleanly (e.g., `24 GB`, `16 GB`, `36 GB`).
pub fn format_total_gb(total_bytes: u64) -> String {
    let gib = total_bytes as f64 / BYTES_PER_GIB;
    if (gib - gib.round()).abs() < 0.05 {
        format!("{:.0} GB", gib.round())
    } else {
        format!("{gib:.1} GB")
    }
}

/// Formats bytes compactly without a space for menu bar readouts (e.g., `18.5GB`, `512MB`).
pub fn format_bytes_compact(bytes: u64) -> String {
    let gib = bytes as f64 / BYTES_PER_GIB;
    if gib >= 100.0 {
        format!("{gib:.0}GB")
    } else if gib >= 1.0 {
        format!("{gib:.1}GB")
    } else {
        let mib = bytes as f64 / BYTES_PER_MIB;
        if mib >= 10.0 {
            format!("{mib:.0}MB")
        } else if mib >= 0.1 {
            format!("{mib:.1}MB")
        } else {
            "0MB".to_string()
        }
    }
}

/// Formats the compact live menu bar readout according to the user's selected style.
pub fn format_status_text(snapshot: &MemorySnapshot, format: StatusFormat) -> String {
    let used_gib = snapshot.used_bytes as f64 / BYTES_PER_GIB;
    let total_gib = snapshot.total_bytes as f64 / BYTES_PER_GIB;
    let pct = snapshot.used_percent.round() as u32;

    match format {
        StatusFormat::UsedOnly => format_bytes_compact(snapshot.used_bytes),
        StatusFormat::UsedOfTotal => {
            if (total_gib - total_gib.round()).abs() < 0.05 {
                format!("{used_gib:.1} / {:.0} GB", total_gib.round())
            } else {
                format!("{used_gib:.1} / {total_gib:.1} GB")
            }
        }
        StatusFormat::Percent => format!("{pct}%"),
        StatusFormat::UsedAndPercent => format!("{used_gib:.1}GB · {pct}%"),
        StatusFormat::Free => format!("{} free", format_bytes_compact(snapshot.free_bytes)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_memory_returns_sane_macos_values() {
        let snap = sample_memory(Some(55.0));
        assert!(snap.total_bytes > 0, "total RAM must be non-zero");
        assert!(snap.used_bytes > 0, "used RAM must be non-zero");
        assert!(snap.used_bytes <= snap.total_bytes);
        assert_eq!(snap.used_bytes + snap.free_bytes, snap.total_bytes);
        assert!(snap.used_percent.is_finite());
        assert!((0.0..=100.0).contains(&snap.used_percent));
    }

    #[test]
    fn format_status_variants() {
        let gib = 1024_u64 * 1024 * 1024;
        let snap = MemorySnapshot {
            total_bytes: 24 * gib,
            used_bytes: (19.4 * gib as f64) as u64,
            free_bytes: (4.6 * gib as f64) as u64,
            used_percent: 80.83,
            ..MemorySnapshot::default()
        };
        assert_eq!(format_status_text(&snap, StatusFormat::UsedOnly), "19.4GB");
        assert_eq!(
            format_status_text(&snap, StatusFormat::UsedOfTotal),
            "19.4 / 24 GB"
        );
        assert_eq!(format_status_text(&snap, StatusFormat::Percent), "81%");
        assert_eq!(
            format_status_text(&snap, StatusFormat::UsedAndPercent),
            "19.4GB · 81%"
        );
        assert_eq!(
            format_status_text(&snap, StatusFormat::Free),
            "4.6GB free"
        );
    }

    #[test]
    fn history_ring_buffer_preserves_order() {
        let mut h = MemoryHistory::new();
        for i in 0..(HISTORY_LEN + 10) {
            h.push(i as f64);
        }
        let mut out = [0.0; HISTORY_LEN];
        let n = h.copy_ordered(&mut out);
        assert_eq!(n, HISTORY_LEN);
        assert_eq!(out[0], 10.0);
        assert_eq!(out[HISTORY_LEN - 1], (HISTORY_LEN + 9) as f64);
    }

    #[test]
    fn health_classification_thresholds() {
        assert_eq!(
            compute_health(50.0, 0, KernelPressure::Normal, Some(52.0)),
            HealthLevel::Normal
        );
        assert_eq!(
            compute_health(82.0, 0, KernelPressure::Normal, Some(52.0)),
            HealthLevel::Elevated
        );
        assert_eq!(
            compute_health(50.0, 0, KernelPressure::Warning, Some(52.0)),
            HealthLevel::Elevated
        );
        assert_eq!(
            compute_health(50.0, 0, KernelPressure::Normal, Some(81.0)),
            HealthLevel::Elevated
        );
        assert_eq!(
            compute_health(95.0, 0, KernelPressure::Normal, Some(52.0)),
            HealthLevel::Critical
        );
        assert_eq!(
            compute_health(60.0, 0, KernelPressure::Critical, Some(52.0)),
            HealthLevel::Critical
        );
        assert_eq!(
            compute_health(50.0, 0, KernelPressure::Normal, Some(93.0)),
            HealthLevel::Critical
        );
    }
}
