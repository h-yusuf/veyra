# Veyra — behaviour sheet

Every number that shapes how Veyra behaves, with where it came from. Clean
room: nothing from the original app was read; values are from the person's
request or are our own choices (marked *estimated*). `mechanics.json` holds the
same values in machine-readable form.

## Sampling (engine)

| Collector | Default | Source |
|---|---|---|
| CPU | 1 s | request §7 |
| Network | 1 s | request §7 |
| GPU | 2 s | request §7 |
| Memory | 2 s | request §7 |
| Storage capacity | 5 s | request §7 |
| Disk throughput | max(1 s, storage interval / 5) | estimated |
| Temperature & power | 5 s | request §7 |
| Battery | 30 s | request §7 |
| Bluetooth | 60 s, module off by default | request §7, §3 |
| Top processes | CPU/RAM "Update interval for top processes" (1 s, Stats default), else 2 s; only while the CPU, Memory or Disk popover is open | Stats |
| Self diagnostics | 2 s | estimated |

* One background thread; it sleeps on a condition variable until the next
  collector is due (no polling loop). Changing a setting wakes it at once.
* A collector runs only while something needs it: its menu bar item is
  visible, its popover is open, or another open popover shows its data (CPU,
  GPU, Storage and Battery popovers pull temperatures from Sensors).
* Low Power Mode doubles every interval (re-checked every 10 s; can be turned off).
* System sleep and display sleep pause the engine; wake resumes it.
* Minimum interval 0.25 s. Checks (`--screenshot`, `--self-test`) sample at 4 Hz.

## Menu bar

* One `NSStatusItem` per module, created right-to-left so the default order is
  CPU, GPU, RAM, Network, Storage, Temperature, Battery, Bluetooth, Clock; each has an
  autosave name so ⌘-drag reordering is remembered by macOS.
* Widgets are 22 pt tall bitmaps; template (monochrome) by default.
* **Menu bar refresh policy (Settings → Performance), default Eco.** Every
  repaint costs ~17 ms of CPU (measured: macOS snapshots the status item for
  the system menu bar), so a widget repaints only when its value moves by a
  threshold, or when it has been stale for the policy's maximum age:
  base thresholds CPU/GPU 5 points, memory 1 point, network/disk 0.5 on a
  log2(KB/s + 64) scale, temperature 2 °C.
  * Eco (default): thresholds × 2, maximum age 15 s.
  * Balanced: thresholds × 1, maximum age 5 s.
  * Live: every change of the displayed text.
  Sampling always runs at the module intervals; popovers always draw live.
* Item width grows immediately, shrinks only when ≥ 6 pt narrower (avoids
  menu bar relayouts).
* **Clock** (off by default, Stack widget; after Bluetooth). No collector and no
  shared-timer interval: a one-shot timer fires 5 ms after the next boundary
  (tolerance 50 ms), only while a clock is on screen — every second when an
  enabled menu bar format shows seconds or the Clock popup / overview is open,
  else every minute. The item repaints only when its text changes. Formats are
  Unicode date patterns (default `yyyy-MM-dd HH:mm:ss`); up to 64 cached
  formatters. Popup: 30 pt calendar rows (6 weeks), 50 pt clock cards.

Styles: CPU — percentage, line chart, chart + percentage, vertical bar,
horizontal bar, per-core bars. GPU/Memory — the first five. Memory value —
used %, used GB, pressure %. Network — ↑/↓ speeds, dual chart, download only,
chart + speeds. Storage — % used, vertical bar, read/write speeds, free space.
Temperature source — CPU average, CPU hottest, GPU, battery, SSD. Battery —
icon + %, icon, %, time + icon.

## Levels (colour only carries meaning)

| | Elevated | Critical |
|---|---|---|
| CPU / GPU / disk usage | ≥ 60 % | ≥ 85 % |
| Temperature | ≥ 70 °C | ≥ 90 °C |
| Battery (not plugged in) | ≤ 20 % | ≤ 10 % |
| Memory | macOS pressure level 2 | level 4 |
| Battery health | < 80 % of design capacity = "Reduced capacity" | |

All estimated. Network uses blue for download and red for upload (the usual
macOS convention).

## Popovers

* 300 pt wide, transient (close on outside click), one shared popover.
* Popup charts show the module's *Chart history* points (Stats: 1/2/3/5/10 minutes, default 3); the history buffer keeps the larger of *history length* (default 120) and the chart histories.
* Top processes: Stats' defaults (CPU, RAM, Network 8; Disk 5; choices 0/3/5/8/10/15). Memory is the physical footprint,
  as in Activity Monitor; only the current user's processes are readable.

## Formatting

Rates and disk sizes use decimal units (1 KB = 1000 B), like Finder; memory
uses GiB like Activity Monitor. Network units can be switched to bits.

## Sensors

Temperatures are SMC keys discovered at runtime (types `flt `/`sp78`) whose
first reading falls inside 5–125 °C. Grouping by key prefix: `Tp`/`Te`/`TC`
CPU, `Tg`/`TG` GPU, `TB` battery, `TH` SSD, everything else "Other" (read only
while the Sensors popover is open). Power: `PSTR`, `PDTR`, `PPBR`; voltage
`VD0R`; current `ID0R`; fans `FNum`, `F{n}Ac/Mn/Mx`. Anything not found is
hidden or shown as "Not available".

## Network popover

* Layout follows the person's reference picture: upload/download tiles,
  internet status with latency and jitter, mirrored usage history (upload up,
  download down, each scaled to its own peak), 3 × 30 connectivity grid,
  totals, interface (network, interface, status, physical address), addresses,
  top processes (download, upload).
* Internet check (default on): TCP connect to 1.1.1.1:443, timeout 0.9 s,
  at its update interval (default 5 s; Stats offers 1–60 s) while the Network item is shown, at most every network interval (1 s)
  while its popover is open; one connectivity cell per probe, so the grid fills
  like Stats' (90 s with the popover open, 7.5 min in the background). Latency = connect time; jitter = mean absolute difference of the last
  10 round trips. History keeps the last 90 results.
* Public IP (default off): ipinfo.io over HTTP when the local IP changes and at the "Auto-refresh public IP address" interval (Stats: never by default, 1/12/24 h).
* Top processes (default 8): one-shot `nettop -L 1` snapshot (~10 ms) every
  2 s only while the popover is open; rates are deltas between snapshots. A
  streaming `nettop` was measured at ~145 % CPU, so it is never used.
* Physical address comes from IOKit (IOMACAddress) because getifaddrs returns
  a masked 02:00:00:00:00:00 to normal apps.
