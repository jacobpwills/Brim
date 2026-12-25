<p align="center">
  <img src="assets/icon.png" alt="Brim logo" width="96" />
</p>

<h1 align="center">Brim</h1>

<p align="center">
  A lightweight, native Rust macOS menu bar app for live <strong>CPU temperature</strong> and <strong>RAM usage</strong>.
</p>

---

**Brim** sits quietly in your macOS menu bar showing live CPU die temperature and memory usage side by side (`58°C · 18.9GB`), then opens into a calm, minimal frosted-glass popover with a live sparkline and clean memory breakdown — built in pure Rust with zero Electron or WebView overhead.

## Features

- **Minimal in the bar, calm on click**: Shows a crisp status dot alongside live CPU temperature and RAM usage using tabular monospaced digits that never jitter.
- **Native Apple Silicon thermals (no sudo)**: Reads deduplicated SoC/CPU die sensors directly via IOKit HID thermal services.
- **Activity-Monitor-accurate memory**: Calculates `App + Wired + Compressed` directly from Mach `host_statistics64`, plus swap usage and macOS kernel memory pressure.
- **Compact frosted-glass popover**: Single unified telemetry card with live RAM + CPU temperature, segmented memory bar, smooth gradient sparkline, and a clean 2×3 color-keyed breakdown (`App`, `Wired`, `Comp.`, `Cached`, `Swap`, `Free`).
- **Built-in Display menu**: Switch status bar formats (`18.5GB`, `18.5 / 24 GB`, `77%`, `18.5GB · 77%`, `5.5GB free`), toggle CPU temperature, °C / °F, status dot, refresh rate (`1s`, `2s`, `5s`), or open Activity Monitor.
- **Launch at login**: One-click macOS `LaunchAgent` toggle right in the popover footer (with a single-instance lock so duplicates never spawn).

## How It Works

Brim queries macOS kernel and hardware interfaces directly in Rust without spawning helper subprocesses or polling external tools:

- **CPU Temperature**: Discovers and caches unique `PMU tdie*` / `MTR Temp Sensor*` `IOHIDServiceClient` handles once at startup via `IOKit`, so periodic polling performs zero HID enumeration and zero heap allocations.
- **RAM & Pressure**: Calls `host_statistics64(HOST_VM_INFO64)` and `sysctlbyname` (`vm.swapusage`, `kern.memorystatus_vm_pressure_level`), with static hardware values (`hw.memsize`, `host_page_size`) cached once.
- **Top Apps**: Uses `libproc` (`proc_listallpids`, `proc_pid_rusage` `ri_phys_footprint`, `proc_pidpath`) to group helper processes under their parent `.app` bundle — and runs **only while the popover is open**.
- **Low Energy Impact**: Uses a coalesced `NSTimer`, skips AppKit/WindowServer status bar redraws whenever the readout hasn't changed, and lazily initializes the popover on first click (`0.0%` idle CPU, ~15 MB footprint, ~430 KB stripped binary).

## Build & Install

```bash
chmod +x scripts/bundle-app.sh
./scripts/bundle-app.sh --install
open /Applications/Brim.app
```

You can also print a one-shot live snapshot directly in the terminal:

```bash
cargo run --release -- --once
```

## Architecture

- **100% Native Rust** using AppKit (`NSStatusItem`, `NSPopover`, `NSVisualEffectView`, custom CoreGraphics/`NSBezierPath` charts, SF Symbols) via `objc2`.
- Runs as an `LSUIElement` menu bar app (no Dock icon), automatically adapts to macOS Light and Dark Mode, and stores settings in `~/.config/brim/config.json`.
