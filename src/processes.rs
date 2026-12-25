use std::collections::BTreeMap;
use std::ffi::{c_char, c_int, c_void, CStr};
use std::mem::{size_of, MaybeUninit};

const RUSAGE_INFO_V4: c_int = 4;
const PROC_PIDPATHINFO_MAXSIZE: u32 = 4 * 1024;
const PROC_NAME_BUFSIZE: u32 = 256;

/// Exact macOS ABI layout from `<sys/resource.h>`.
#[repr(C)]
#[derive(Clone, Copy)]
struct RusageInfoV4 {
    ri_uuid: [u8; 16],
    ri_user_time: u64,
    ri_system_time: u64,
    ri_pkg_idle_wkups: u64,
    ri_interrupt_wkups: u64,
    ri_pageins: u64,
    ri_wired_size: u64,
    ri_resident_size: u64,
    ri_phys_footprint: u64,
    ri_proc_start_abstime: u64,
    ri_proc_exit_abstime: u64,
    ri_child_user_time: u64,
    ri_child_system_time: u64,
    ri_child_pkg_idle_wkups: u64,
    ri_child_interrupt_wkups: u64,
    ri_child_pageins: u64,
    ri_child_elapsed_abstime: u64,
    ri_diskio_bytesread: u64,
    ri_diskio_byteswritten: u64,
    ri_cpu_time_qos_default: u64,
    ri_cpu_time_qos_maintenance: u64,
    ri_cpu_time_qos_background: u64,
    ri_cpu_time_qos_utility: u64,
    ri_cpu_time_qos_legacy: u64,
    ri_cpu_time_qos_user_initiated: u64,
    ri_cpu_time_qos_user_interactive: u64,
    ri_billed_system_time: u64,
    ri_serviced_system_time: u64,
    ri_logical_writes: u64,
    ri_lifetime_max_phys_footprint: u64,
    ri_instructions: u64,
    ri_cycles: u64,
    ri_billed_energy: u64,
    ri_serviced_energy: u64,
    ri_interval_max_phys_footprint: u64,
    ri_runnable_time: u64,
}

unsafe extern "C" {
    fn proc_listallpids(buffer: *mut c_void, buffersize: c_int) -> c_int;
    fn proc_pid_rusage(pid: c_int, flavor: c_int, buffer: *mut c_void) -> c_int;
    fn proc_pidpath(pid: c_int, buffer: *mut c_void, buffersize: u32) -> c_int;
    fn proc_name(pid: c_int, buffer: *mut c_void, buffersize: u32) -> c_int;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppMemoryEntry {
    pub name: String,
    pub bytes: u64,
    pub process_count: usize,
}

/// Reusable scanner that avoids per-poll heap churn for PID buffers.
pub struct ProcessScanner {
    pids: Vec<c_int>,
    path_buf: Vec<u8>,
}

impl Default for ProcessScanner {
    fn default() -> Self {
        Self::new()
    }
}

impl ProcessScanner {
    pub fn new() -> Self {
        Self {
            pids: Vec::with_capacity(1024),
            path_buf: vec![0u8; PROC_PIDPATHINFO_MAXSIZE as usize],
        }
    }

    /// Scans accessible processes, groups `.app` bundle helpers under their parent app name,
    /// and returns the top `limit` memory consumers ordered by physical memory footprint.
    pub fn top_apps(&mut self, limit: usize) -> Vec<AppMemoryEntry> {
        if limit == 0 {
            return Vec::new();
        }

        // SAFETY: Passing NULL/0 to `proc_listallpids` returns the current process count.
        let estimated = unsafe { proc_listallpids(std::ptr::null_mut(), 0) };
        if estimated <= 0 {
            return Vec::new();
        }

        // Allocate headroom in case new processes spawn between the two calls.
        let cap = (estimated as usize).saturating_add(128);
        self.pids.clear();
        self.pids.resize(cap, 0);

        let bytes_len = i32::try_from(self.pids.len().saturating_mul(size_of::<c_int>()))
            .unwrap_or(i32::MAX);
        // SAFETY: `self.pids` is allocated with `bytes_len` writable bytes aligned for `c_int`.
        let actual_count = unsafe { proc_listallpids(self.pids.as_mut_ptr().cast(), bytes_len) };
        if actual_count <= 0 {
            return Vec::new();
        }

        let count = (actual_count as usize).min(self.pids.len());
        let mut grouped: BTreeMap<String, (u64, usize)> = BTreeMap::new();
        let mut name_buf = [0u8; PROC_NAME_BUFSIZE as usize];

        for idx in 0..count {
            let pid = self.pids[idx];
            if pid <= 0 {
                continue;
            }

            let mut usage = MaybeUninit::<RusageInfoV4>::zeroed();
            // SAFETY: `usage` is a valid aligned `RusageInfoV4` buffer matching `RUSAGE_INFO_V4`.
            let rc = unsafe { proc_pid_rusage(pid, RUSAGE_INFO_V4, usage.as_mut_ptr().cast()) };
            if rc != 0 {
                continue;
            }
            // SAFETY: `proc_pid_rusage` returned 0 and populated `usage`.
            let usage = unsafe { usage.assume_init() };
            let footprint = if usage.ri_phys_footprint > 0 {
                usage.ri_phys_footprint
            } else {
                usage.ri_resident_size
            };
            if footprint == 0 {
                continue;
            }

            let display_name = self.resolve_app_name(pid, &mut name_buf);
            if display_name.is_empty() {
                continue;
            }

            let entry = grouped.entry(display_name).or_insert((0, 0));
            entry.0 = entry.0.saturating_add(footprint);
            entry.1 = entry.1.saturating_add(1);
        }

        let mut list: Vec<AppMemoryEntry> = grouped
            .into_iter()
            .map(|(name, (bytes, process_count))| AppMemoryEntry {
                name,
                bytes,
                process_count,
            })
            .collect();

        list.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
        list.truncate(limit);
        list
    }

    fn resolve_app_name(&mut self, pid: c_int, name_buf: &mut [u8; PROC_NAME_BUFSIZE as usize]) -> String {
        // SAFETY: `self.path_buf` has `PROC_PIDPATHINFO_MAXSIZE` writable bytes.
        let path_len = unsafe {
            proc_pidpath(
                pid,
                self.path_buf.as_mut_ptr().cast(),
                PROC_PIDPATHINFO_MAXSIZE,
            )
        };
        if path_len > 0 {
            let len = (path_len as usize).min(self.path_buf.len());
            let raw = &self.path_buf[..len];
            let path_str = String::from_utf8_lossy(raw);
            if let Some(app_name) = extract_app_group_name(&path_str) {
                return app_name.to_string();
            }
            if let Some(base) = path_str.rsplit('/').next().filter(|s| !s.is_empty()) {
                return base.to_string();
            }
        }

        name_buf.fill(0);
        // SAFETY: `name_buf` has `PROC_NAME_BUFSIZE` writable bytes; last byte kept NUL-safe.
        let name_len = unsafe {
            proc_name(
                pid,
                name_buf.as_mut_ptr().cast(),
                PROC_NAME_BUFSIZE.saturating_sub(1),
            )
        };
        if name_len > 0 {
            // SAFETY: `name_buf` was zero-initialized and at most `len - 1` bytes written,
            // guaranteeing a NUL terminator inside `name_buf`.
            let cstr = unsafe { CStr::from_ptr(name_buf.as_ptr().cast::<c_char>()) };
            return cstr.to_string_lossy().into_owned();
        }

        String::new()
    }
}

/// Extracts the outermost `.app` bundle name from a macOS executable path so helper processes
/// (like Electron/Chrome/Safari renderers inside `*.app/Contents/...`) group cleanly under the app.
pub fn extract_app_group_name(path: &str) -> Option<&str> {
    for segment in path.split('/') {
        if let Some(stem) = segment.strip_suffix(".app")
            && !stem.is_empty()
        {
            return Some(stem);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_nested_helper_bundles_under_parent_app() {
        let chrome_helper = "/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/130/Helpers/Google Chrome Helper (Renderer).app/Contents/MacOS/Google Chrome Helper (Renderer)";
        assert_eq!(extract_app_group_name(chrome_helper), Some("Google Chrome"));

        let simple_app = "/System/Applications/Notes.app/Contents/MacOS/Notes";
        assert_eq!(extract_app_group_name(simple_app), Some("Notes"));

        let cli_bin = "/usr/local/bin/cargo";
        assert_eq!(extract_app_group_name(cli_bin), None);
    }

    #[test]
    fn scanner_finds_current_process_and_sorts_descending() {
        let mut scanner = ProcessScanner::new();
        let top = scanner.top_apps(8);
        assert!(!top.is_empty(), "should discover at least current user processes");
        for pair in top.windows(2) {
            assert!(pair[0].bytes >= pair[1].bytes);
        }
    }
}
