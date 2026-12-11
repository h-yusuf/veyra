# Veyra roadmap

Order agreed with the owner on 2026-12-09: reach 100% Stats parity first, then
build the Veyra-only features below.

## 1. Stats parity

1. Menu bar widget system: `docs/superpowers/specs/2026-12-09-widget-system-design.md` (approved).
2. Settings window restructure: Module / Widgets / Popup / Notifications tabs,
   header enable toggle, grouped cards, sidebar footer buttons, merge-widgets toggle.
3. Per-widget settings (including the Text widget), Popup settings.
4. Notifications, Dashboard, Clock. (Remote skipped.)

## 2. Beyond Stats (approved ideas, after parity)

All modules
- [x] Metric history saved to disk and restored after restart, with a Settings control for 24-hour, 3-day, or 7-day retention.
- [ ] Review long-range chart presentation.
- "Why" explanations linking modules (e.g. fan up because a process is hot).

CPU
- Spike recorder: keep top processes whenever CPU crosses a threshold.
- Group helper processes per app.
- Thermal throttling state.
- Quit / kill a process from the popover.

RAM
- Leak detector: processes whose memory grows steadily for hours.
- Swap trend; group processes per app.

Disk
- What is using space: large folders, caches, local Time Machine snapshots.
- Daily write volume and SSD wear from SMART; disk writes per app.

Network
- Data usage per app per day / month.
- Latency to router vs internet ("Wi-Fi or ISP?").
- Wi-Fi quality history (signal, noise, link rate); VPN / Tailscale status.

Not planned: extra GPU, Battery, Sensors and Bluetooth features (owner decision).
