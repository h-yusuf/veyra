# Veyra

**Know your Mac.**

A lightweight, Rust-powered system monitor for macOS. Monochrome, minimalist,
native macOS — it lives in the menu bar.

CPU, GPU, memory, network, storage, battery, sensors, Bluetooth and clocks — each as
its own menu bar item with a popover, plus a native Settings window. Veyra has
no telemetry or accounts. Settings → Network controls the internet check and
public IP lookup. Speed Test uses Apple's servers when you run it. Sparkle
checks the Veyra website for signed app updates.

Veyra is a Rust clone of [Stats](https://github.com/exelban/stats) by Serhiy Mytrovtsiy (MIT). Widget designs follow Stats.

## Install

1. Build the DMG (see below), open `app/dist/Veyra-<version>-arm64.dmg` and drag **Veyra** to Applications.
2. The build is ad-hoc signed, not notarized. The first time, right-click
   Veyra → **Open** (or System Settings → Privacy & Security → Open Anyway).
3. Veyra has no Dock icon. Click any of its menu bar items, then the gear
   icon, to open Settings. Opening the app again from Finder also opens Settings.

Open **Settings → About → Software Updates** to check manually or change your
update preferences. Automatic checks run every four hours while Veyra is open.
Automatic installation is optional. If enabled, Sparkle can install a downloaded
update the next time Veyra quits. If you're on a version before 1.0.2, replace
Veyra with the current DMG once to get the updater.

## Use

* Click an item to open its popover; click outside to close it.
* ⌘-drag items to reorder them (macOS remembers the order).
* Settings opens on a Dashboard (this Mac's hardware). Each module pane shows
  live charts and details; the gear switches it to that module's settings,
  and the switch next to it shows or hides the module in the menu bar
  (also listed under Settings → General). Hidden modules stop sampling.
* A module's settings start with a widget strip: click a widget to
  toggle it, drag to reorder, and enable several widgets per module (the
  Network State widget is a status dot). A module with no widgets on is hidden.
* Each module has its own update interval; temperature units,
  network units (bytes/bits), history length, colours, labels, Dock icon,
  Low Power Mode behaviour and launch at login live in Settings.
* Preferences are saved to `~/Library/Application Support/Veyra/settings.conf`.

## Build from source

Requirements: macOS 13+ on Apple Silicon, Xcode Command Line Tools, Rust 1.85+.

```sh
cd app
cargo build --release              # target/release/veyra
cargo test --release               # unit tests (ring buffer, prefs, units, SMC layout, net counters)
./target/release/veyra          # run from the terminal (menu bar app)
./scripts/package.sh               # dist/Veyra.app + dist/Veyra-<version>-arm64.dmg
```

Developer options:

| Option | What it does |
|---|---|
| `--screenshot out.png` | Runs ~3 s, renders the menu bar widgets and four popovers to a PNG, exits. Never shows a window. |
| `--self-test out.json` | Runs ~3 s, clicks the CPU item, toggles a module, checks widgets/popovers/sensors/footprint, writes JSON, exits. |
| `--settings-shots dir` | Renders every Settings pane to PNGs (window stays transparent). |
| `--write-iconset dir` | Exports the app icon as an `.iconset`. |
| `VEYRA_DIAG=1` | Prints own CPU/memory, per-collector timings and each menu bar repaint to stderr. |
| `scripts/measure.sh <bin> default\|all <secs>` | Runs the app with a scratch HOME and reports its average CPU and memory with popovers closed. |
| `scripts/validate.sh` | Runs a self-test and prints Veyra's readings next to `vm_stat`, `netstat`, `df`, `pmset`, `ioreg` and `sysctl`. |

Checks use in-memory preferences and never touch your saved settings.

## Download site

Open [site/index.html](site/index.html) for a local preview or
[site/demo.html](site/demo.html) for menu bar and popover screenshots. The site
includes the DMG, fonts, and artwork. The aquarium adapts the supplied
*Lost at sea* reference. Third-party licenses live in [site/assets](site/assets).

In [Cloudflare Pages](https://developers.cloudflare.com/pages/get-started/git-integration/),
import `h-yusuf/veyra` with production branch `main`. Choose no framework,
leave the build command and root directory blank, and set the build output
directory to `site`.

For a new release, update the version in `app/Cargo.toml`, `app/Cargo.lock`, and
`app/Info.plist`, then increment `CFBundleVersion`. Run
`sh app/scripts/release.sh [release-notes.md]` on the Mac with the Veyra Sparkle
key (`app.veyra.monitor`) in its Keychain. The script builds the DMG, signs the
installer and `site/appcast.xml`, and stages the new download links and labels
on both pages. Review and commit those files together so Cloudflare publishes
the feed and its installer in the same deploy. Keep the private signing key in
the Keychain and out of Git.

## Architecture

```
app/src/
  main.rs            entry point, modes
  engine.rs          central scheduler thread, shared snapshot, needs/intervals, sleep & Low Power handling
  history.rs         bounded ring buffer
  prefs.rs           key=value preferences with defaults, atomic save
  format.rs          unit formatting
  ffi.rs             read-only IOKit / Mach / sysctl / SystemConfiguration bindings
  collect/           monitoring logic (no UI)
    cpu.rs memory.rs network.rs storage.rs gpu.rs battery.rs
    sensors.rs smc.rs (read-only SMC client) bluetooth.rs process.rs
  ui/                presentation (AppKit via objc2; reads snapshots only)
    menubar.rs       status items, popover, refresh timer, sleep/wake observers
    glyph.rs         menu bar widgets (text, charts, bars, arrows, battery)
    panel.rs         popover content per module
    settings.rs      Settings window (sidebar, Dashboard, module overview/settings, diagnostics)
    draw.rs icon.rs checks.rs
```

Data flow: one collector thread samples each needed collector at its own
interval and writes into a mutex-protected `State` (latest snapshots + ring
buffers). The main thread reads it from one coalesced timer, repaints changed
menu bar items, and draws the open popover. Nothing renders while popovers are
closed except menu bar items whose value changed.

Why no Tauri/WebView: every surface here (status items, popovers, settings) is
native AppKit, which keeps memory around 25 MB. Why not the `sysinfo` crate:
its process memory is resident size, while Activity Monitor shows the physical
footprint; reading `proc_pid_rusage` directly matches Activity Monitor and
avoids a dependency. Dependencies: `objc2`, `objc2-foundation`,
`objc2-app-kit`, `block2`, `libc`.

See [`app/COMPATIBILITY.md`](app/COMPATIBILITY.md) for hardware support and data sources,
[`app/PERFORMANCE.md`](app/PERFORMANCE.md) for measurements, [`app/MECHANICS.md`](app/MECHANICS.md) for every default value.

## License

[MIT](LICENSE)
