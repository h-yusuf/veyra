# Veyra stage 1: Stats-style menu bar widget system

Date: 2026-12-09
Status: draft, owner answers folded in, awaiting approval

## Intent

Veyra is a Rust clone of Stats.app (exelban/stats, MIT, installed reference
version 3.1.3). The owner wants Veyra to match Stats 100% first and add
Veyra-only features afterwards.

Today each module has a single "Menu bar style" dropdown in Settings. The owner
finds that unappealing. Stats instead lets a module show several widgets at once
(for example a green connectivity dot next to upload/download speeds), picked
from a strip of live previews at the top of the module's settings. The owner
especially likes Stats' State widget (one green dot) for Network: simple and
minimal.

Stage 1 replaces the single style with Stats' widget model. Later stages
(not in this doc): settings window restructure (Module / Widgets / Popup /
Notifications tabs, header enable toggle, grouped cards, sidebar footer
buttons), per-widget settings, popup settings, notifications, Dashboard and
Clock.

## Goals

1. Each module can show any number of widgets at the same time, in a
   user-chosen order, combined into the module's single menu bar item.
2. The widget catalog per module matches Stats 3.1.3 (see table), with the
   exceptions listed under Non-goals.
3. Default active widgets match Stats.
4. In Settings, each module pane replaces the "Menu bar style" dropdown with a
   Stats-style widget selector strip:
   - previews of every available widget, rendered with Veyra's own glyph code;
   - active widgets left of a thin vertical separator, inactive ones right of
     it, shown in grayscale at reduced opacity;
   - click a preview to toggle it (it jumps to the separator: last active, or
     first inactive);
   - drag a preview to reorder; dropping it across the separator also toggles it;
   - hover on an inactive preview shows it in colour; pointing-hand cursor;
   - tooltip = widget name.
5. Network gets the State widget: a solid 8 pt dot, green when online, red when
   offline.
6. On upgrade every module resets to Stats' default widgets (owner decision:
   100% Stats beats keeping the old look). The `*.style` keys are removed.
7. Sensors and Bluetooth panes get Stats' per-item selection lists: a checkbox
   per sensor this Mac reports (Stats key `sensor_<key>`, default off) and per
   Bluetooth device (`ble_<id>`, default off). The Sensors widget on each module
   shows only the ticked items, stacked as in Stats `Kit/Widgets/Stack.swift`;
   with nothing ticked it is empty, as in Stats.
8. Attribution: README and the About pane credit Stats (exelban/stats, MIT,
   Serhiy Mytrovtsiy) as the app Veyra is cloned from. The "original clean-room
   implementation" claim is removed.

## Non-goals (stage 1)

- Per-widget options (label on/off, colour mode, frame, value format, chart
  history length). Widgets use Stats' default options. Veyra's existing global
  `appearance.labels` and `appearance.color` keep applying.
- The Text widget (its only purpose is a user-typed format string, which is a
  per-widget option). Comes with per-widget settings.
- State widget on RAM (Stats has it; the owner wants the dot on Network only).
- Remote module, Clock module, Dashboard, Notifications, Popup settings.
- Settings window restructure (tabs, cards, footer). The strip goes into the
  current pane layout as its first row.

## Anti-goals (failure even if it works)

- Idle CPU or memory worse than the baseline in `app/PERFORMANCE.md`. All
  widgets of a module are still painted into one image for one status item;
  repaint policy (`glyph::significance`, Eco/Balanced/Live) is unchanged.
- A widget that shows a made-up value. If a metric is unavailable, the widget
  shows "—" or is hidden, as Veyra does today.

## Widget catalog

Order and defaults from each module's `config.plist` in Stats 3.1.3.
`*` = active by default.

| Module    | Widgets (Stats order)                                                   |
|-----------|-------------------------------------------------------------------------|
| CPU       | Label, Mini*, Line chart, Bar chart, Pie chart, Tachometer, Icon        |
| GPU       | Label, Mini*, Line chart, Bar chart, Tachometer, Icon                   |
| RAM       | Label, Mini*, Line chart, Bar chart, Pie chart, Memory, Tachometer, Icon|
| Disk      | Label, Mini*, Bar chart, Pie chart, Memory, Speed, Network chart, Icon  |
| Network   | Label, Speed*, Network chart, State, Icon                               |
| Battery   | Label, Mini, Bar chart, Battery*, Battery details, Icon                 |
| Sensors   | Label, Mini*, Sensors*, Bar chart, Icon                                 |
| Bluetooth | Label, Sensors*, Icon                                                   |

Visual reference for each widget: `Kit/Widgets/<Name>.swift` in the Stats
source at tag v3.1.3. Widget height = menu bar height (22 pt), vertical margin
2 pt, spacing between widgets in one item 2 pt. Builder ports drawing
behaviour from those files onto Veyra's `draw.rs` helpers; existing glyphs are
reused where they already match (BarV ≈ Bar chart, Chart ≈ Line chart,
Net ≈ Speed, Battery ≈ Battery).

Per-core bars (current CPU style 5) become Stats' Bar chart with the CPU per-core setting on.

## Approaches considered

- **A. Stats model: ordered list of active widgets per module, combined into
  one status item; preview strip in Settings.** Chosen by the owner. Matches
  Stats' widget model with its "merge widgets" option on; one repaint per module
  keeps energy cost flat.
- B. One status item per widget. This is Stats' default (`oneView = false`,
  `Kit/module/widget.swift:386`); merging into one item is opt-in there. Easier
  ⌘-drag, but each repaint costs ~17 ms of system CPU (measured in
  `PERFORMANCE.md`), so more items cost more energy.
- C. Keep one style per module, replace the dropdown with a visual picker.
  Cheapest, but cannot show several widgets at once, so not 100% Stats.

## Design

**Storage.** Prefs stay an integer map. One key per widget:
`<module>.w.<widget> = 0` when inactive, `n ≥ 1` = position among active
widgets (1 = leftmost). Mirrors Stats, which stores `<module>_<widget>` state
plus `_position`. Add all keys to `prefs::DEFAULTS` with Stats' defaults.
The old `<module>.style` keys are removed from DEFAULTS.

**Upgrade.** No conversion. On first load after upgrade the old `<module>.style`
keys are simply dropped by `Prefs::parse` (they are no longer in DEFAULTS) and
every module shows Stats' defaults. `sensors.source` keeps driving the Mini
widget on Sensors (it matches what Stats' Mini shows there).

**Sensor / device selection.** Sensor keys and Bluetooth device ids are
dynamic, so they do not fit `prefs::DEFAULTS`. Builder picks the storage
(for example a `sensors.show=<comma list>` line handled outside the integer
map, or a small separate file); it must survive restarts and Settings reset
must clear it.

**Merge.** Widgets of one module are always combined into one status item in
stage 1 (owner decision, saves energy). A Stats-style "merge widgets" toggle
that splits them into separate items comes with the Settings restructure.

**Rendering.** `glyph::build` returns, per module, a `Glyph::Row` of the
active widgets in position order (2 pt spacing). New `Glyph` variants for
widgets Veyra does not draw yet (Mini, Pie, Tachometer, Memory, Network chart,
State, Label, Icon, Sensors stack, Battery details). The Label widget draws the
module's short name vertically, as Stats does. The Icon widget draws the
module's SF Symbol.

**State widget (Network).** Green = internet check reports online. Red =
offline. If the internet check is disabled in Settings, the dot follows the
primary interface link state instead. Changing colour forces a repaint
(significance check must include it).

**Selector strip.** An `NSView` subclass in `settings.rs` (or a new
`ui/widgets_picker.rs` if `settings.rs` gets too long). Each preview is the
widget's glyph rendered via `glyph::bitmap` from the current State snapshot,
on a white rounded tile with a 1 px light-gray border (Stats look). The
grayscale copy is made by drawing the image through a monochrome filter or by
rendering in Veyra's monochrome ink at 0.75 alpha. Drag uses
`trackEvents` style manual tracking like Stats' `WidgetSelectorView`.
Writes prefs and calls `menubar::apply_prefs` on every change, so the menu bar
updates live.

**Zero active widgets.** As in Stats (`Kit/module/module.swift:416-423`):
turning off the last active widget hides the module's menu bar item but keeps
the module enabled; turning a widget on re-enables a disabled module.

**Per-core.** In Stats, per-core is a CPU module setting
(`CPU_usagePerCore`, default off), not a Bar chart option. Add a
`cpu.percore` pref shown as a toggle in the CPU pane; the Bar chart draws one
bar per core when it is on.

**Icon widget.** Symbol per module = the `Symbol` key in that module's
Stats `config.plist`.

**State dot.** Stats only checks whether the connection is up (its own code
falls back to gray due to a bug); Veyra uses the green/red rule above.

## Testing

- Unit tests: old `.style` keys ignored on load, position compaction after toggle and reorder,
  DEFAULTS contain every catalog key.
- `--self-test` extended: toggle a widget, reorder two, check the status item
  width changes and prefs round-trip.
- `--screenshot` extended: render each module's full widget catalog in a row
  so every widget can be eyeballed next to Stats.
- `scripts/measure.sh` before and after: idle CPU within noise of baseline
  with default widgets.

## Left to the builder

- Exact pixel drawing of each widget, following Stats' Swift source.
- Whether the strip lives in `settings.rs` or its own file.
- How grayscale previews are produced.
