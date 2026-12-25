# Brim

A minimal, native macOS menu bar monitor for live **CPU temperature** and **RAM usage**, written in pure Rust (`objc2` + AppKit + direct Mach/`libproc`/IOKit FFI — zero WebView/Electron bloat).

## Highlights

- **Ultra-Clean Menu Bar**: Live CPU die temperature and RAM usage side by side (e.g. `● 58°C · 18.9GB`) with tabular monospaced digits that never jitter.
- **Native Apple Silicon Thermals (No Sudo)**: Reads deduplicated `PMU tdie*` / `MTR Temp Sensor*` SoC die sensors directly via IOKit HID thermal services.
- **Activity-Monitor-Accurate Memory**: Queries Mach `host_statistics64` (`App + Wired + Compressed`), `vm.swapusage`, and `kern.memorystatus_vm_pressure_level` directly.
- **Frosted-Glass Popover**:
  - Custom geometric **Brim** logo + glowing pressure status badge
  - Hero telemetry card with live RAM + CPU temperature, segmented memory bar, and smooth cubic-Bezier gradient sparkline
  - 2×3 color-keyed breakdown (`App`, `Wired`, `Compressed`, `Cached`, `Swap`, `Available`)
  - Top 5 apps grouped by `.app` bundle via `proc_pid_rusage` physical footprint (scanned only when the popover is open so idle CPU stays at 0%)
  - Borderless hover-pill footer (`Display` menu, `Activity Monitor`, `Quit`)
- **Tiny Footprint**: ~430 KB stripped LTO binary, 0.0% idle CPU, zero-allocation cached IOKit thermal reads, coalesced `NSTimer`, dirty-checked status bar redraws, lazy popover initialization, and no Dock icon (`LSUIElement = true`).

## Build & Run

```bash
# Quick CLI snapshot
cargo run --release -- --once

# Build standalone macOS Brim.app (with generated vector AppIcon.icns)
./scripts/bundle-app.sh
open dist/Brim.app

# Build and install directly into /Applications
./scripts/bundle-app.sh --install
open /Applications/Brim.app
```

## Configuration

Preferences persist automatically to `~/.config/brim/config.json`. Enabling **Launch at Login** (right in the popover footer or right-click menu) registers a macOS LaunchAgent at `~/Library/LaunchAgents/com.jacobpwills.brim.plist` via `launchctl`, guarded by a single-instance lock file.
