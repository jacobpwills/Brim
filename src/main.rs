mod config;
mod metrics;
mod processes;
mod thermal;
mod ui;

use objc2::runtime::ProtocolObject;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
use std::fs::{self, File, OpenOptions};
use std::os::fd::AsRawFd;
use ui::AppDelegate;

/// Acquires a non-blocking advisory lock so launching via LaunchAgent or double-click
/// never creates duplicate menu bar instances. The lock is released automatically on exit.
fn acquire_instance_lock() -> Option<File> {
    let home = std::env::var_os("HOME")?;
    let dir = std::path::PathBuf::from(home).join(".config").join("brim");
    let _ = fs::create_dir_all(&dir);
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(dir.join("brim.lock"))
        .ok()?;
    // SAFETY: `file.as_raw_fd()` is a valid open file descriptor; `LOCK_EX | LOCK_NB` is non-blocking.
    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc == 0 {
        Some(file)
    } else {
        None
    }
}

fn main() {
    // Support `--once` CLI flag for fast terminal verification and scripting.
    if std::env::args().any(|arg| arg == "--once") {
        let thermal = thermal::ThermalReader::new();
        let temp_c = thermal.read_cpu_temp_c();
        let snap = metrics::sample_memory(temp_c);
        let cfg = config::AppConfig::load();
        let mut scanner = processes::ProcessScanner::new();
        let top = scanner.top_apps(5);
        let temp_str = temp_c.map_or_else(
            || "--°C".to_string(),
            |t| thermal::format_temp(t, cfg.temp_fahrenheit),
        );
        println!(
            "{} · {}  [{} | Kernel: {}]",
            temp_str,
            metrics::format_status_text(&snap, cfg.format),
            snap.health.label(),
            snap.kernel_pressure.label()
        );
        println!(
            "App: {}  Wired: {}  Compressed: {}  Cached: {}  Swap: {} / {}  Available: {}",
            metrics::format_bytes(snap.app_bytes),
            metrics::format_bytes(snap.wired_bytes),
            metrics::format_bytes(snap.compressed_bytes),
            metrics::format_bytes(snap.cached_bytes),
            metrics::format_bytes(snap.swap_used_bytes),
            metrics::format_bytes(snap.swap_total_bytes),
            metrics::format_bytes(snap.free_bytes),
        );
        for app in top {
            println!(
                "  {:<28} {:>8}  ({} proc{})",
                app.name,
                metrics::format_bytes(app.bytes),
                app.process_count,
                if app.process_count == 1 { "" } else { "s" }
            );
        }
        return;
    }

    let Some(_instance_lock) = acquire_instance_lock() else {
        // Another Brim instance is already running in the menu bar.
        return;
    };

    let Some(mtm) = MainThreadMarker::new() else {
        eprintln!("brim must be launched on the main thread");
        std::process::exit(1);
    };

    let app = NSApplication::sharedApplication(mtm);
    // Accessory policy hides Dock icon and Cmd+Tab entry so Ramroom lives purely in the menu bar.
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    let delegate = AppDelegate::new(mtm);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));

    app.run();
}
