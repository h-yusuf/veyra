# Stats-style Widget System Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace each module's single "Menu bar style" with Stats' multi-widget model: ordered active widgets per module, drawn into one status item, chosen from a click/drag preview strip in Settings.

**Architecture:** A UI-free `widgets` module owns the catalog (which widgets each module offers, Stats defaults, prefs keys) and the toggle/reorder logic, so it is unit-testable. `ui/glyph.rs` turns the active list into one `Glyph::Row`. A new `ui/picker.rs` NSView draws the Settings strip and calls the `widgets` functions.

**Tech Stack:** Rust 2021, objc2 0.6 / objc2-app-kit 0.3 / block2 0.6, libc. No new dependencies.

**Spec:** `docs/superpowers/specs/2026-12-09-widget-system-design.md`

All paths below are relative to `app/` unless they start with `docs/` or `README`.

## Global Constraints

- Widget catalog and defaults = Stats 3.1.3 `Modules/*/config.plist` (table in spec), minus Text widget and minus RAM State.
- One status item per module; all active widgets combined; 2 pt spacing between widgets; widget height 22 pt; vertical margin 2 pt.
- Network State dot: 8 pt circle, `systemGreenColor` online, `systemRedColor` offline; when `network.check` = 0 it follows `NetSnap.link_up`.
- Old `<module>.style` keys removed from DEFAULTS; no conversion; every module starts at Stats defaults.
- Turning off the last widget hides the module's item, module stays enabled; turning a widget on in a disabled module sets `<module>.show` = 1.
- Icon widget SF Symbols: cpu `cpu.fill`, gpu `tv`, memory `memorychip`, storage `opticaldiscdrive`, network `network`, battery `battery.100`, sensors `fanblades.fill`, bluetooth `point.3.filled.connected.trianglepath.dotted`.
- Idle CPU/memory must stay within noise of `PERFORMANCE.md` baseline with default widgets.
- No invented values: unavailable metric → "—" or widget skipped (existing behaviour).
- Stats Swift source for visual reference: `Kit/Widgets/*.swift` at tag v3.1.3 (`git clone --depth 1 --branch v3.1.3 https://github.com/exelban/stats.git`).

## Review Focus

1. All widgets of a module turned off → item disappears, no zero-width ghost item, no panic in `bitmap` (width `max(4.0)` today). Test in Task 3.
2. Widget turned on in a module whose `<module>.show` = 0 → module appears. Test in Task 1.
3. Sensors/Bluetooth list contains an id that no longer exists (sensor gone, device unpaired) → silently skipped, never "—" rows piling up. Test in Task 4.
4. Settings "Reset" → widget positions and sensor/device lists both return to defaults. Test in Task 2.
5. Bluetooth device name containing a comma or `=` → round-trips through settings.conf intact. Test in Task 2.

---

### Task 1: Widget catalog and toggle/reorder logic

**Files:**
- Create: `src/widgets.rs` (declare `mod widgets;` in `src/main.rs`)
- Modify: `src/prefs.rs` DEFAULTS: remove the six `*.style` keys; add every `<module>.w.<widget>` key; add `("cpu.percore", 0)`

**Interfaces:**
- Produces:
  - `#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Widget { Label, Mini, LineChart, BarChart, PieChart, NetworkChart, Speed, Battery, BatteryDetails, Sensors, Memory, Tachometer, State, Icon }`
  - `impl Widget { pub fn key(self) -> &'static str /* "label","mini","line_chart","bar_chart","pie_chart","network_chart","speed","battery","battery_details","sensors","memory","tachometer","state","icon" */; pub fn name(self) -> &'static str /* "Mini widget", "Line chart widget", ... as Stats widget.swift name() */ }`
  - `pub fn catalog(m: Module) -> &'static [Widget]` — Stats order from spec table
  - `pub fn pref_key(m: Module, w: Widget) -> String` → `format!("{}.w.{}", m.key(), w.key())`
  - `pub fn active(m: Module, p: &Prefs) -> Vec<Widget>` — catalog widgets with pref > 0, sorted by pref value
  - `pub fn set_active(m: Module, w: Widget, on: bool, p: &mut Prefs)` — on: append at end of active list (position = len+1) and set `<module>.show`=1; off: set 0; then renumber 1..n
  - `pub fn reorder(m: Module, order: &[Widget], p: &mut Prefs)` — `order` = full new active list; writes positions 1..n, every catalog widget not in `order` → 0

Defaults in DEFAULTS (position 1 unless noted, everything else 0): `cpu.w.mini`, `gpu.w.mini`, `memory.w.mini`, `storage.w.mini`, `network.w.speed`, `battery.w.battery`, `sensors.w.mini`=1 + `sensors.w.sensors`=2, `bluetooth.w.sensors`.

- [ ] **Step 1: Write failing tests in `src/widgets.rs` `#[cfg(test)] mod tests`** using `Prefs` with no path (see `prefs.rs` tests for how to build one)
  - `defaults_match_stats`: `active(Cpu)==[Mini]`, `active(Network)==[Speed]`, `active(Battery)==[Battery]`, `active(Sensors)==[Mini, Sensors]`, `active(Bluetooth)==[Sensors]`
  - `catalog_keys_in_defaults`: for every module and every `catalog(m)` widget, `prefs::DEFAULTS` contains `pref_key(m,w)`
  - `no_text_no_ram_state`: `!catalog(Memory).contains(&State)`, `catalog(Network).contains(&State)`
  - `toggle_appends_and_compacts`: Network: on State → `[Speed, State]`; off Speed → `[State]` and `p.get("network.w.state")==1`
  - `toggle_on_enables_module`: `p.set("gpu.show",0)`; `set_active(Gpu, LineChart, true)` → `p.get("gpu.show")==1`
  - `reorder_sets_positions`: CPU reorder `[LineChart, Mini]` → `active==[LineChart, Mini]`, `p.get("cpu.w.bar_chart")==0`
  - `old_style_key_ignored`: `Prefs::parse("cpu.style=3\ncpu.w.mini=1\n")` has no `cpu.style` key
- [ ] **Step 2: Run `cargo test --release widgets` — expect compile failure / FAIL**
- [ ] **Step 3: Implement `src/widgets.rs` and the DEFAULTS changes.** Remove every other use of `*.style` (`glyph.rs` `build`, `settings.rs` rows) only enough to compile: in `glyph::build` temporarily treat style as 0; settings rows with `*.style` deleted (Task 5 adds the strip).
- [ ] **Step 4: Run `cargo test --release` — all tests pass**
- [ ] **Step 5: Commit** `feat: widget catalog and per-module widget prefs`

### Task 2: String lists in prefs (sensor / device selection)

**Files:**
- Modify: `src/prefs.rs`

**Interfaces:**
- Produces:
  - `pub const LISTS: &[&str] = &["sensors.list", "bluetooth.list"];`
  - `impl Prefs { pub fn list(&self, key: &str) -> Vec<String>; pub fn set_list(&mut self, key: &str, v: Vec<String>); }`
  - Stored as one line `key=<items joined by '\u{1f}'>` after the integer lines; `parse`/`serialize`/`reset`/`reload` handle them (add a `lists: BTreeMap<String, Vec<String>>` field). Empty list → line omitted.

- [ ] **Step 1: Failing tests in `prefs.rs` tests**
  - `list_roundtrip`: set `bluetooth.list` = `["Magic Mouse, Yusuf", "a=b"]`, serialize, parse into new Prefs → equal
  - `reset_clears_lists_and_widgets`: set `sensors.list=["Tp01"]`, `cpu.w.line_chart=2`; `reset()` → list empty, `widgets::active(Cpu)==[Mini]`
  - `unknown_list_dropped`: parse `"foo.list=x\n"` → `list("foo.list")` empty
- [ ] **Step 2: Run `cargo test --release prefs` — FAIL**
- [ ] **Step 3: Implement**
- [ ] **Step 4: Run `cargo test --release` — PASS**
- [ ] **Step 5: Commit** `feat: string list prefs for sensor and device selection`

### Task 3: Render active widgets (reuse + simple widgets)

**Files:**
- Modify: `src/ui/glyph.rs`

**Interfaces:**
- Consumes: `widgets::{Widget, active, catalog}` (Task 1)
- Produces:
  - `pub fn widget(m: Module, w: Widget, st: &State, p: &Prefs) -> Option<Glyph>` — one widget's glyph; `None` when it has nothing to show
  - `pub fn build(m, st, p) -> Option<Glyph>` now = `Row` of `widget(...)` for `active(m,p)` in order with 2 pt spacing; `None` if the row is empty (Review Focus 1)
  - New variants: `Glyph::Dot { online: bool }`, `Glyph::Label(&'static str)` (vertical letters, existing `draw_vlabel`), `Glyph::Icon(&'static str)` (SF Symbol via `draw::symbol`), `Glyph::Mini { label: &'static str, value: String, level: Level }` (Stats Mini: small label top, value below — port `Kit/Widgets/Mini.swift`)
  - `Glyph::Row` spacing changes 3.0 → 2.0
  - `significance(Network)` adds `+ 1000.0` when the dot is red so a colour change forces repaint (same trick as battery charging)

Mapping in this task: Mini → `Glyph::Mini` (CPU/GPU %, RAM per `memory.value`, Disk used %, Battery %, Sensors `sensors.source` temp); LineChart → existing `Chart`; BarChart → existing `BarV`, or `Cores` when `cpu.percore`=1 on CPU; Speed → existing `Net` (Network rates; Storage R/W like old style 2); Battery → existing `Battery`; Label; Icon; State (Network only). PieChart, Tachometer, Memory, NetworkChart, BatteryDetails, Sensors return `None` until Task 4.

The Dot draws in real colour even in monochrome mode (it is the point of the widget); since the image is a template in monochrome mode, `bitmap` must render non-template when the row contains a Dot.

- [ ] **Step 1: Failing tests (`#[cfg(test)]` in glyph.rs, `State::default()`, path-less Prefs)**
  - `row_follows_active_order`: CPU active `[LineChart, Mini]` → `build` is `Row` with first `Chart`, second `Mini`
  - `empty_active_is_none`: all CPU widgets off → `build(Cpu)` is `None`
  - `state_dot_follows_check`: `network.check`=1, `st.conn.online=false` → `Dot{online:false}`; `network.check`=0, `st.net.link_up=true` → `Dot{online:true}`
  - `significance_jumps_on_offline`: online vs offline differ by ≥ 1000
- [ ] **Step 2: Run `cargo test --release glyph` — FAIL**
- [ ] **Step 3: Implement**
- [ ] **Step 4: `cargo test --release` PASS; `cargo build --release && ./target/release/veyra --screenshot /tmp/w.png` and eyeball default menu bar against Stats**
- [ ] **Step 5: Commit** `feat: render menu bar widgets from active widget list`

### Task 4: Remaining widgets

**Files:**
- Modify: `src/ui/glyph.rs`, `src/ui/draw.rs` (only if a shared helper is missing, e.g. arc)

**Interfaces:**
- Consumes: `Prefs::list` (Task 2)
- Produces variants, each porting its Stats file at default options:
  - `Pie { frac: f32, level: Level }` ← `PieChart.swift` (CPU, RAM, Disk)
  - `Tachometer { frac: f32, level: Level }` ← `Tachometer.swift` (CPU, GPU, RAM)
  - `Memory { top: String, bottom: String }` ← `Memory.swift` (RAM used/free; Disk used/free)
  - `NetChart { rx: Vec<f32>, tx: Vec<f32> }` ← `NetworkChart.swift` (Network rx/tx; Disk read/write)
  - `BatteryDetails { pct: f64, time: Option<String> }` ← `Battery.swift` details mode
  - `Stack(Vec<(String, String)>)` ← `Stack.swift` (two rows per column; Sensors from `sensors.list` matched on `Sensor.key`, value = temp; Bluetooth from `bluetooth.list` matched on `BtDevice.name`, value = battery %); missing ids skipped; empty list → `None`

- [ ] **Step 1: Failing tests**
  - `stack_skips_missing_ids`: `sensors.list=["Tp01","GONE"]`, state has only `Tp01` → `Stack` with 1 entry (Review Focus 3)
  - `stack_empty_is_none`: empty `bluetooth.list` → `widget(Bluetooth, Sensors)` is `None`
  - `every_catalog_widget_renders`: for each module/widget in `catalog` with a populated test State, `widget(...)` is `Some` and `width() > 0` (except Stack with empty list)
- [ ] **Step 2: Run — FAIL**
- [ ] **Step 3: Implement, matching Stats visuals side by side**
- [ ] **Step 4: `cargo test --release` PASS**
- [ ] **Step 5: Commit** `feat: pie, tachometer, memory, network chart, battery details, stack widgets`

### Task 5: Settings widget strip and selection lists

**Files:**
- Create: `src/ui/picker.rs` (declare in `src/ui/mod.rs`)
- Modify: `src/ui/settings.rs`

**Interfaces:**
- Consumes: `widgets::{catalog, active, set_active, reorder}`, `glyph::{widget, bitmap}`, `Prefs::{list, set_list}`, `menubar::apply_prefs`
- Produces: `pub fn strip(m: Module, mtm: MainThreadMarker) -> Retained<NSView>`; new `Ctl::Widgets(Module)` and `Ctl::Pick(&'static str /* list key */)` row kinds in `settings.rs`

Strip behaviour (port of Stats `Kit/module/window.swift` `WidgetSelectorView` / `WidgetPreview`): rounded 5 pt background; each tile white, 2 pt radius, 1 px `rgb(221,221,221)` border, glyph rendered from the live snapshot; active tiles, then 1 px separator, then inactive tiles (grayscale, alpha 0.8; hover → colour, alpha 0.9); pointing-hand cursor; tooltip `Widget::name()`; click toggles (tile moves to the separator); drag via `trackEvents` reorders, dropping across the separator toggles. Every change → `set_active`/`reorder`, save, `menubar::apply_prefs`, rebuild strip.

Pane rows: each module pane's first row = `Ctl::Widgets(m)` (replaces deleted "Menu bar style"). CPU pane adds `Row { label: "Per-core bars", ctl: Ctl::Toggle("cpu.percore") }`. Sensors pane adds `Ctl::Pick("sensors.list")`: a checkbox per `st.sensors.temps` entry labelled `"{group title} {key}"`. Bluetooth pane adds `Ctl::Pick("bluetooth.list")`: a checkbox per `st.bt.devices` name. Checkbox change → `set_list`, save, `apply_prefs`.

- [ ] **Step 1: Implement picker.rs and settings rows** (AppKit view code; logic already covered by Task 1/2 tests)
- [ ] **Step 2: `cargo build --release && ./target/release/veyra --settings-shots /tmp/s` — every module pane PNG shows the strip; CPU pane shows Per-core toggle; Sensors/Bluetooth show the lists**
- [ ] **Step 3: Manual check in the running app: click a tile → menu bar item changes immediately; drag to reorder → order changes; turn off all → item disappears; turn one on → item returns**
- [ ] **Step 4: Commit** `feat: Stats-style widget picker in Settings`

### Task 6: Checks, attribution, measurement

**Files:**
- Modify: `src/ui/checks.rs`, `README.md` (repo root), `src/ui/settings.rs` `about_text()`

- [ ] **Step 1: Extend `self_test`**: record CPU item width; `set_active(Cpu, LineChart, true)` → width grows; `reorder(Cpu, [LineChart, Mini])` → prefs round-trip shows order; turn all CPU widgets off → CPU item hidden; restore. Add these as steps in the JSON.
- [ ] **Step 2: Extend `screenshot`**: extra row per module rendering its whole catalog via `glyph::widget`.
- [ ] **Step 3: Run `./target/release/veyra --self-test /tmp/st.json` → "Self-test passed"; open the screenshot and compare each widget with Stats**
- [ ] **Step 4: Attribution**: README — replace "Original clean-room implementation: original name, icon, code and visuals." with "Veyra is a Rust clone of [Stats](https://github.com/exelban/stats) by Serhiy Mytrovtsiy (MIT). Widget designs follow Stats."; same credit line in `about_text()`; update README "Use" bullets to describe the widget strip instead of per-module style.
- [ ] **Step 5: `./scripts/measure.sh target/release/veyra default 120` → CPU and memory within noise of `PERFORMANCE.md` baseline; record numbers in `PERFORMANCE.md`**
- [ ] **Step 6: `./scripts/package.sh`; commit** `chore: self-test, screenshots and attribution for widget system`
