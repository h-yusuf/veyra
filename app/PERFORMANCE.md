# Measured performance

Machine: MacBook Air (M2, 2022), 8 GB, macOS 27.2.1, release build (arm64,
LTO). The machine was under real load during the tests (load average 2.5–9,
browser, containers), which makes values fluctuate more than on an idle Mac
and therefore causes more menu bar repaints.

Method: Veyra running normally with popovers closed. CPU = process CPU time
(`ps -o cputime`) over 60 s after a 4 s warm-up; memory = physical footprint
(`top -stats mem`, same figure as Activity Monitor). Settings were placed in a
scratch preferences file per run.

## Results (popovers closed)

Final build (`dist/Veyra.app`), 120 s windows after a 10 s warm-up,
measured with `scripts/measure.sh` (load average 5–9 during the runs).

| Configuration | Menu bar refresh | Avg CPU | Memory (footprint) | Repaints / 2 min |
|---|---|---|---|---|
| Engine only, no menu bar repaints | — | **0.25 %** | 24 MB | 0 |
| Defaults (CPU, Memory, Network, Battery), 1 s / 2 s / 30 s intervals | **Eco (default)** | **0.61 %** | **25 MB** | 33 |
| All 7 menu bar modules | Eco | 0.98 % | 25 MB | 48 |
| Defaults | Balanced | 1.44 % | 25 MB | 90 |
| Defaults, widget system, single run in a heavy-load window (outlier, see A/B below) | Eco | 1.60 % | 25 MB | 97 |
| Defaults | Live | 3.7 % | 25 MB | ~250 |
| CPU item only | Eco | 0.28 % | 22 MB | 15 / 90 s |

### Widget system A/B (pre-branch 63c7f29 vs feat/widget-system)

`scripts/measure.sh <bin> default 120`, alternating base and branch on the same Mac:

| Pair | Build | CPU avg | Footprint | Repaints |
|---|---|---|---|---|
| 1 | base | 1.23 % | 24 MB | 68 |
| 1 | branch | 1.01 % | 24 MB | 58 |
| 2 | base | 0.08 % (quiet window) | 24 MB | 9 |
| 2 | branch | 0.98 % | 23 MB | 48 |
| 3 | base | 0.88 % | 24 MB | 45 |
| 3 | branch | 0.80 % | 24 MB | 43 |
| 4 | base | 0.88 % | 24 MB | 45 |
| 4 | branch | 0.85 % | 23 MB | 45 |

Repaint count tracks system load (the CPU value drives the repaint threshold), so absolute numbers swing between windows; pairs run at comparable load (1, 3, 4) are within noise of each other, and pair 2's base ran in an unusually quiet window. No regression from the widget system.

Each menu bar repaint costs about **17 ms** of CPU (cost = slope of CPU time
against repaint count across runs; it did not change between template and
plain images). Earlier measurements in this file (below) used the previous
"adaptive on/off" switch and are kept for history.

Previous results (before the Eco policy):

| Configuration | Avg CPU | Memory |
|---|---|---|
| No modules visible (engine + self diagnostics only) | 0.02 % | 21 MB |
| Defaults, 5 s intervals, adaptive | 0.65 % | 25 MB |
| Defaults, 1 s/2 s intervals, adaptive | 2.3–2.7 % | 25 MB |
| Defaults, 1 s/2 s intervals, adaptive off | 3.6 % | 24 MB |
| All 7 modules, adaptive | 3.1 % | 25 MB |

Binary 0.7 MB, DMG 0.9 MB, ~1 scheduler wake-up per second, 6 threads.

## Accuracy check (`scripts/validate.sh`)

Veyra's readings next to macOS's own tools, taken within the same second:

| Metric | Veyra | macOS tool |
|---|---|---|
| Memory total | 8.00 GB | 8.00 GB (`sysctl hw.memsize`) |
| App memory | 1.80 GB | 1.70 GB (`vm_stat` anonymous − purgeable; Activity Monitor's formula differs slightly) |
| Wired | 1.56 GB | 1.63 GB (`vm_stat`) |
| Compressed | 2.78 GB | 2.81 GB (`vm_stat`) |
| Cached files | 1.28 GB | 1.24 GB (`vm_stat` file-backed) |
| Swap used | 1.50 GB | 1537.69 MB (`sysctl vm.swapusage`) |
| en0 received / sent | 6.61 GB / 0.36 GB | 6.61 GB / 0.36 GB (`netstat -ib`) |
| Root volume total / available | 228.27 GB / 91.77 GB | 228.27 GB / 91.77 GB (`df`) |
| Battery percent / cycles | 100 % / 735 | 100 % (`pmset`) / 735 (`ioreg`) |
| Load average (1 min) | 11.49 | 11.49 (`sysctl vm.loadavg`) |

Small memory differences come from values moving between the two reads.

## Where the time goes

Per-collector cost (from the built-in diagnostics, average per sample):

| Collector | Cost | Default interval |
|---|---|---|
| CPU | ~0.1 ms | 1 s |
| Memory | ~0.07 ms | 2 s |
| Network | ~0.3 ms (2–3 ms every 10th sample, Wi-Fi/IP refresh) | 1 s |
| GPU | ~0.25 ms | 2 s |
| Disk I/O | ~0.2 ms | 1 s |
| Volumes | ~1–4 ms | 5 s |
| Sensors | ~13 ms (≈45 classified SMC keys) | 5 s |
| Battery | ~0.9 ms | 30 s |
| Processes (popover open only) | ~3 ms | 1 s (CPU/RAM top-process interval) |

So sampling everything costs well under 0.5 % CPU. **The remaining cost is
macOS redrawing menu bar items**: on macOS 26+ every status item change makes
AppKit snapshot the item for the system menu bar (`_updateReplicants` →
`cacheDisplayInRect`), about 10–15 ms of main-thread time per repaint, plus
work in the system's MenuBarAgent. That is why the cost scales with how often
values visibly change, not with how much is sampled.

Optimisations applied (each measured):

1. Pre-rendered bitmap widgets instead of lazily drawn images (2.6 % → 1.8 % for one item).
2. Width hysteresis so items rarely relayout the menu bar.
3. Adaptive repaint thresholds (3.6 % → ~2.5 % with defaults on a busy Mac).
4. Single-property IOKit reads for GPU and disk (4.7 ms → 0.25 ms GPU).
5. Volume metadata cached until mounts change; capacity via `statfs` (94 ms → ~1–4 ms).
6. Unclassified sensors read only while the Sensors popover is open (45 ms → 13 ms).
7. Processes sampled only while the CPU/Memory popover is open.
8. Eco menu bar refresh policy as the default (Balanced 1.44 % → Eco 0.61 % with defaults), and a 64 KB/s noise floor for network repaints (≈30 → ≈12 network repaints per minute).

## Against the targets

| Target | Result |
|---|---|
| Background RAM < 50 MB (pref. < 30 MB) | **Met**: 22–25 MB |
| No rendering with popovers closed | Met, except menu bar items whose value changed past the refresh threshold |
| No busy polling / subprocesses | Met: condition-variable scheduler, zero subprocesses |
| Idle CPU < 0.5 % | **Engine 0.25 %; defaults with Eco 0.61 % on this busy Mac** (load avg 5–9, so CPU/network values swing more than on an idle Mac). Met with one or two items (CPU only: 0.28 %). Every additional live item adds roughly 0.1–0.3 % because of the macOS menu bar repaint cost. |

To go lower: show fewer items, or raise their update intervals in Settings.
Popovers always draw live regardless of the policy.

## Not measured here

* Sleep/wake: the pause/resume path is implemented (workspace sleep and
  display-sleep notifications) but the test Mac was not put to sleep.
* Launch at login: implemented with `SMAppService` (bundled app only); not
  toggled during testing because it changes the user's login items.
* External drives: no physical drive was attached; a mounted disk image was
  correctly listed as "External · removable" alongside the internal volume, and
  a network share (NFS) was correctly excluded.
* Energy Impact in Activity Monitor was not recorded.
