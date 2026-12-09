# Hardware compatibility

Tested on: **MacBook Air (M2, 2022), Mac14,2, 8 GB, macOS 27.2.1**, native arm64.
Minimum macOS: 13 (Ventura) — needed for launch at login (`SMAppService`).
Builds for Apple Silicon only (no Rosetta). Intel Macs are not a build target;
the code paths are generic (IOKit/SMC) but untested there.

All hardware access is read-only, needs no administrator rights, installs no
kernel extension, and changes no system or power settings.

## Data sources

| Metric | Source | Documented? | Notes |
|---|---|---|---|
| CPU total / per core | `host_processor_info` | yes (Mach) | |
| P/E core split | IODeviceTree `cpus/*/cluster-type` | registry | Falls back to a plain core list if absent |
| Load average | `getloadavg` | yes | |
| CPU frequency | — | — | **Not available**: Apple Silicon exposes it only via private IOReport |
| Top processes | `proc_listallpids` + `proc_pid_rusage` | yes (libproc) | Physical footprint like Activity Monitor; only current-user processes are readable without privileges, so system daemons (WindowServer, kernel_task) are not listed |
| Memory breakdown | `host_statistics64` | yes | App = internal − purgeable; Wired; Compressed; Cached = external + purgeable; Used = App + Wired + Compressed |
| Memory pressure | `kern.memorystatus_vm_pressure_level`, `kern.memorystatus_level` | sysctl | |
| Swap | `vm.swapusage` | sysctl | |
| GPU utilisation | IOAccelerator `PerformanceStatistics` | registry | Device / Renderer / Tiler %, memory in use |
| GPU frequency / power | — | — | **Not available** (private IOReport) |
| Network speed & totals | `net.link.generic.ifdata` (64-bit) | sysctl | The routing-socket list truncates RX bytes to 32 bits on current macOS, so it is only used for interface discovery |
| Primary interface | SystemConfiguration `State:/Network/Global/IPv4` | yes | |
| Local IP | `getifaddrs` | yes | |
| Wi-Fi details | CoreWLAN | yes | macOS hides the network name (SSID) unless the app has Location permission; shown as "Hidden by macOS" |
| Volumes | `NSFileManager` mounted volumes + `statfs` | yes | Local, visible volumes only (network shares skipped). Internal / external / removable from URL resource keys. Free space equals `df`; Finder may show more because it counts purgeable space |
| Disk throughput | IOBlockStorageDriver `Statistics` | registry | Sum of all drives |
| SSD health / SMART | — | — | **Not available** without an NVMe SMART plug-in; shown as such |
| SSD temperature | SMC `TH*` keys | undocumented | Only if present (absent on the tested M2) |
| Battery | AppleSmartBattery registry | registry | Reads both top level and `BatteryData` (moved there on newer macOS) |
| Battery temperature | registry `Temperature`, else SMC `TB*` | mixed | |
| Temperatures | SMC keys discovered at runtime | undocumented | Capability-checked: key must exist and read 5–125 °C |
| Power / voltage | SMC `PSTR`, `PDTR`, `PPBR`, `VD0R`, `ID0R` | undocumented | Only shown when present |
| Fans | SMC `FNum`, `F{n}Ac/Mn/Mx` | undocumented | Fanless Macs (MacBook Air) show no fan UI at all |
| Bluetooth | IOBluetooth paired devices; battery from HID device-management registry | yes / registry | Off by default; macOS asks for Bluetooth permission on first use |
| Mac model | `hw.model`, IODeviceTree `product-name` | sysctl/registry | |

The SMC client (`collect/smc.rs`) only issues the read-key-info, read-bytes and
read-index commands. There is no write path in the code.

## Observed on the test Mac

* 8 cores (4 performance, 4 efficiency) detected from the device tree.
* 44 classified temperature sensors (CPU, GPU, battery) + ~70 unclassified ones, all plausible.
* 3 power readings (system total, adapter in, battery); 0 fans → fan options hidden.
* Battery: cycle count 735, design 4563 mAh, maximum capacity 81 %, adapter "30W USB-C Power Adapter".
* No SSD temperature key on this model → "Not available".

## Unsupported / partial by design

* CPU/GPU frequency and GPU power (private interfaces).
* SSD SMART health.
* Wi-Fi network name without Location permission.
* Other users' and system processes in the top-process lists.
