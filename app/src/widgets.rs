//! Per-module menu bar widgets (Stats model): catalog, active list, toggle and reorder.
//! Each widget has a pref `<module>.w.<widget>`: 0 = off, n > 0 = position in the menu bar.

use crate::engine::Module;
use crate::prefs::Prefs;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Widget {
    Label,
    Mini,
    LineChart,
    BarChart,
    PieChart,
    NetworkChart,
    Speed,
    Battery,
    BatteryDetails,
    Sensors,
    Memory,
    Tachometer,
    State,
    Icon,
    Text,
}

impl Widget {
    pub fn key(self) -> &'static str {
        match self {
            Widget::Label => "label",
            Widget::Mini => "mini",
            Widget::LineChart => "line_chart",
            Widget::BarChart => "bar_chart",
            Widget::PieChart => "pie_chart",
            Widget::NetworkChart => "network_chart",
            Widget::Speed => "speed",
            Widget::Battery => "battery",
            Widget::BatteryDetails => "battery_details",
            Widget::Sensors => "sensors",
            Widget::Memory => "memory",
            Widget::Tachometer => "tachometer",
            Widget::State => "state",
            Widget::Icon => "icon",
            Widget::Text => "text",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Widget::Label => "Label widget",
            Widget::Mini => "Mini widget",
            Widget::LineChart => "Line chart widget",
            Widget::BarChart => "Bar chart widget",
            Widget::PieChart => "Pie chart widget",
            Widget::NetworkChart => "Network chart widget",
            Widget::Speed => "Speed widget",
            Widget::Battery => "Battery widget",
            Widget::BatteryDetails => "Battery details widget",
            Widget::Sensors => "Stack widget",
            Widget::Memory => "Memory widget",
            Widget::Tachometer => "Tachometer widget",
            Widget::State => "State widget",
            Widget::Icon => "Icon widget",
            Widget::Text => "Text widget",
        }
    }
}

use Widget::*;

pub fn catalog(m: Module) -> &'static [Widget] {
    match m {
        Module::Cpu => &[Label, Mini, LineChart, BarChart, PieChart, Tachometer, Icon],
        Module::Gpu => &[Label, Mini, LineChart, BarChart, Tachometer, Text, Icon],
        Module::Memory => &[Label, Mini, LineChart, BarChart, PieChart, Memory, Tachometer, Text, Icon],
        Module::Storage => &[Label, Mini, BarChart, PieChart, Memory, Speed, NetworkChart, Text, Icon],
        Module::Network => &[Label, Speed, NetworkChart, State, Text, Icon],
        Module::Battery => &[Label, Mini, BarChart, Battery, BatteryDetails, Icon, Text],
        Module::Sensors => &[Label, Mini, Sensors, BarChart, Icon],
        Module::Bluetooth => &[Label, Sensors, Icon],
        Module::Clock => &[Label, Sensors, Icon],
    }
}

pub fn pref_key(m: Module, w: Widget) -> String {
    format!("{}.w.{}", m.key(), w.key())
}

/// Enabled widgets in menu bar order.
pub fn active(m: Module, p: &Prefs) -> Vec<Widget> {
    let mut v: Vec<(i32, Widget)> =
        catalog(m).iter().map(|&w| (p.get(&pref_key(m, w)), w)).filter(|(n, _)| *n > 0).collect();
    v.sort_by_key(|(n, _)| *n); // stable: ties keep catalog order
    v.into_iter().map(|(_, w)| w).collect()
}

pub fn set_active(m: Module, w: Widget, on: bool, p: &mut Prefs) {
    let mut list = active(m, p);
    list.retain(|&x| x != w);
    if on {
        list.push(w);
        p.set(&format!("{}.show", m.key()), 1);
    }
    reorder(m, &list, p);
}

/// `order` is the full new active list; widgets not in it are switched off.
pub fn reorder(m: Module, order: &[Widget], p: &mut Prefs) {
    for &w in catalog(m) {
        let pos = order.iter().position(|&x| x == w).map_or(0, |i| i as i32 + 1);
        p.set(&pref_key(m, w), pos);
    }
}

/// Stats "Merge widgets" (`<module>_oneView`): all active widgets in one status item.
pub fn merged(m: Module, p: &Prefs) -> bool {
    p.on(&format!("{}.oneview", m.key()))
}

// ---- Per-widget options (Stats `settings()` of each Kit/Widgets/*.swift) ----

/// Stats `SColor.allCases`, in menu order. Option values are indices into this table.
pub const COLORS: [(&str, &str); 31] = [
    ("utilization", "Based on utilization"),
    ("pressure", "Based on pressure"),
    ("cluster", "Based on cluster"),
    ("system", "System accent"),
    ("monochrome", "Monochrome accent"),
    ("clear", "Clear"),
    ("white", "White"),
    ("black", "Black"),
    ("gray", "Gray"),
    ("secondGray", "Second gray"),
    ("darkGray", "Dark gray"),
    ("lightGray", "Light gray"),
    ("red", "Red"),
    ("secondRed", "Second red"),
    ("green", "Green"),
    ("secondGreen", "Second green"),
    ("blue", "Blue"),
    ("secondBlue", "Second blue"),
    ("yellow", "Yellow"),
    ("secondYellow", "Second yellow"),
    ("orange", "Orange"),
    ("secondOrange", "Second orange"),
    ("purple", "Purple"),
    ("secondPurple", "Second purple"),
    ("brown", "Brown"),
    ("secondBrown", "Second brown"),
    ("cyan", "Cyan"),
    ("magenta", "Magenta"),
    ("pink", "Pink"),
    ("teal", "Teal"),
    ("indigo", "Indigo"),
];
pub const C_UTIL: i32 = 0;
pub const C_PRESSURE: i32 = 1;
pub const C_CLUSTER: i32 = 2;
pub const C_ACCENT: i32 = 3;
pub const C_MONO: i32 = 4;
pub const C_SECOND_RED: i32 = 13;
pub const C_SECOND_BLUE: i32 = 17;

#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Switch,
    /// Popup of (title, value); an empty title is a separator.
    Choice(&'static [(&'static str, i32)]),
    /// Colour popup: COLORS from index `from` on, minus `skip` (Stats "Unsupported colors").
    Color { from: i32, skip: &'static [i32] },
    /// Free text (string pref), the Text widget's format.
    Text,
    /// Starts a new settings card (Stats `PreferencesSection`).
    Section,
}

#[derive(Clone, Copy, Debug)]
pub struct Opt {
    pub key: &'static str,
    pub label: &'static str,
    pub kind: Kind,
    pub default: i32,
}

const fn o(key: &'static str, label: &'static str, kind: Kind, default: i32) -> Opt {
    Opt { key, label, kind, default }
}
const SECTION: Opt = o("", "", Kind::Section, 0);

pub const A_LEFT: i32 = 0;
pub const A_CENTER: i32 = 1;
pub const A_RIGHT: i32 = 2;
const ALIGN: &[(&str, i32)] = &[("Left alignment", A_LEFT), ("Center alignment", A_CENTER), ("Right alignment", A_RIGHT)];
const ALIGN_LR: &[(&str, i32)] = &[("Left alignment", A_LEFT), ("Right alignment", A_RIGHT)];
const HISTORY: &[(&str, i32)] = &[("30", 30), ("60", 60), ("90", 90), ("120", 120)];
/// Stats `Scale` minus Fixed.
const SCALE: &[(&str, i32)] = &[("None", 0), ("", -1), ("Linear", 1), ("Square", 2), ("Cube", 3), ("Logarithmic", 4)];
const STACK_MODE: &[(&str, i32)] = &[("Automatic", 0), ("", -1), ("One row", 1), ("Two rows", 2)];
const SPEED_MODE: &[(&str, i32)] = &[("One row", 1), ("Two rows", 2)];
/// Stats `SensorsWidgetValue` with the module's words: oi, io, i, o.
const NET_VALUE: &[(&str, i32)] = &[("Upload speed/Download speed", 0), ("Download speed/Upload speed", 1), ("", -1), ("Download speed", 2), ("Upload speed", 3)];
const DISK_VALUE: &[(&str, i32)] = &[("Write speed/Read speed", 0), ("Read speed/Write speed", 1), ("", -1), ("Read speed", 2), ("Write speed", 3)];
const PICTOGRAM: &[(&str, i32)] = &[("None", 0), ("", -1), ("Dots", 1), ("Arrows", 2), ("Characters", 3)];
/// Stats `SpeedPictogramColor`: none, default, transparent when idle, constant.
const PICTO_COLOR: &[(&str, i32)] = &[("None", 0), ("", -1), ("Default color", 1), ("Transparent when no activity", 2), ("Constant color", 3)];
const BAT_ADDITIONAL: &[(&str, i32)] = &[
    ("None", 0),
    ("", -1),
    ("Percentage inside the icon", 1),
    ("", -1),
    ("Percentage", 2),
    ("Time", 3),
    ("Percentage and time", 4),
    ("Time and percentage", 5),
];
const BAT_INFO: &[(&str, i32)] = &[("Percentage", 0), ("Time", 1), ("Percentage and time", 2), ("Time and percentage", 3)];

/// Stats' rows for one widget of one module, defaults from the widget and the module's config.plist.
pub fn options(m: Module, w: Widget) -> Vec<Opt> {
    use Kind::*;
    // config.plist "Unsupported colors" per module and widget.
    let no_pressure: &'static [i32] = if m == Module::Memory { &[] } else { &[C_PRESSURE] };
    let bar_skip: &'static [i32] = match m {
        Module::Cpu => &[C_PRESSURE],
        Module::Memory => &[C_CLUSTER],
        _ => &[C_PRESSURE, C_CLUSTER],
    };
    let line_skip: &'static [i32] = if m == Module::Memory { &[C_CLUSTER] } else { &[C_CLUSTER, C_PRESSURE] };
    match w {
        Widget::Mini => vec![
            o("label", "Label", Switch, (m != Module::Battery) as i32),
            o("color", "Color", Color { from: 0, skip: no_pressure }, C_MONO),
            o("alignment", "Alignment", Choice(ALIGN), A_LEFT),
        ],
        Widget::LineChart => vec![
            o("label", "Label", Switch, 0),
            o("value", "Value", Switch, 0),
            o("box", "Box", Switch, 1),
            o("frame", "Frame", Switch, 0),
            o("gradientFill", "Gradient fill", Switch, 1),
            o("color", "Color", Color { from: 0, skip: line_skip }, C_ACCENT),
            o("valueColor", "Colorize value", Switch, 0),
            o("historyCount", "Number of reads in the chart", Choice(HISTORY), 60),
            o("scale", "Scaling", Choice(SCALE), 0),
        ],
        Widget::BarChart => vec![
            o("label", "Label", Switch, 0),
            o("color", "Color", Color { from: 0, skip: bar_skip }, C_ACCENT),
            o("box", "Box", Switch, 1),
            o("frame", "Frame", Switch, 0),
        ],
        Widget::PieChart | Widget::Tachometer => vec![o("label", "Label", Switch, 0), o("monochrome", "Monochrome accent", Switch, 0)],
        Widget::Memory => vec![
            o("color", "Color", Color { from: 0, skip: &[C_CLUSTER] }, C_MONO),
            o("symbols", "Show symbols", Switch, 1),
            o("orderReversed", "Reverse order", Switch, 0),
        ],
        Widget::Speed => vec![
            o("displayValue", "Value", Choice(if m == Module::Storage { DISK_VALUE } else { NET_VALUE }), 0),
            o("mode", "Display mode", Choice(SPEED_MODE), 2),
            SECTION,
            // config.plist "Icon": Disk uses characters (R/W), Network the default dots.
            o("icon", "Pictogram", Choice(PICTOGRAM), if m == Module::Storage { 3 } else { 1 }),
            o("iconColor", "Colorize", Choice(&PICTO_COLOR[2..]), 1),
            o("iconAlignment", "Alignment", Choice(ALIGN_LR), A_LEFT),
            SECTION,
            o("value", "Value", Switch, 1),
            o("valueColor", "Colorize value", Choice(PICTO_COLOR), 0),
            o("valueAlignment", "Alignment", Choice(ALIGN), A_RIGHT),
            o("units", "Units", Switch, 1),
            SECTION,
            o("monochrome", "Monochrome accent", Switch, 0),
            o("downloadColor", "Color of download", Color { from: C_ACCENT, skip: &[] }, C_SECOND_BLUE),
            o("uploadColor", "Color of upload", Color { from: C_ACCENT, skip: &[] }, C_SECOND_RED),
        ],
        Widget::NetworkChart => vec![
            o("label", "Label", Switch, 0),
            o("box", "Box", Switch, 0),
            o("frame", "Frame", Switch, 0),
            o("reverseOrder", "Reverse order", Switch, 0),
            o("downloadColor", "Color of download", Color { from: C_ACCENT + 1, skip: &[] }, C_SECOND_BLUE),
            o("uploadColor", "Color of upload", Color { from: C_ACCENT + 1, skip: &[] }, C_SECOND_RED),
            o("gradientFill", "Gradient fill", Switch, 1),
            o("historyCount", "Number of reads in the chart", Choice(HISTORY), 60),
            o("scale", "Scaling", Choice(SCALE), 1),
        ],
        Widget::Battery => vec![
            o("additional", "Additional information", Choice(BAT_ADDITIONAL), 0),
            o("hideAdditionalWhenFull", "Hide additional information when full", Switch, 1),
            o("color", "Colorize", Switch, 0),
            o("xlSize", "XL size", Switch, 0),
            o("chargerInside", "Charger state inside the battery", Switch, 1),
        ],
        Widget::BatteryDetails => vec![o("mode", "Details", Choice(BAT_INFO), 0)],
        Widget::Sensors => vec![
            o("mode", "Display mode", Choice(STACK_MODE), 0),
            o("monospacedFont", "Monospaced font", Switch, 0),
            o("alignment", "Alignment", Choice(ALIGN), A_LEFT),
            o("size", "Static width", Switch, 0),
        ],
        Widget::Text => vec![o("format", "Text widget value", Text, 0)],
        Widget::Label | Widget::Icon | Widget::State => vec![],
    }
}

pub fn opt_key(m: Module, w: Widget, key: &str) -> String {
    format!("{}.wo.{}.{}", m.key(), w.key(), key)
}

/// Current value of a widget option (its Stats default until changed).
pub fn opt(m: Module, w: Widget, key: &str, p: &Prefs) -> i32 {
    p.get(&opt_key(m, w, key))
}

/// Integer default of an option pref key `<module>.wo.<widget>.<key>`; None = not an option.
pub fn opt_default(full: &str) -> Option<i32> {
    let mut it = full.splitn(4, '.');
    let (mk, wo, wk, key) = (it.next()?, it.next()?, it.next()?, it.next()?);
    let m = crate::engine::MODULES.into_iter().find(|m| m.key() == mk)?;
    let w = *catalog(m).iter().find(|w| w.key() == wk)?;
    (wo == "wo").then_some(())?;
    options(m, w).into_iter().find(|o| o.key == key && !matches!(o.kind, Kind::Text | Kind::Section)).map(|o| o.default)
}

/// Text widget format key and Stats' default per module (`<module>_textWidgetValue`).
pub fn text_key(m: Module) -> String {
    opt_key(m, Widget::Text, "format")
}
pub fn text_default(m: Module) -> &'static str {
    match m {
        Module::Gpu => "$usage - $fps",
        Module::Memory => "$mem.used/$mem.total ($pressure.value)",
        Module::Storage => "$capacity.free/$capacity.total",
        Module::Network => "$addr.public - $status",
        Module::Battery => "$battery.power",
        _ => "",
    }
}

/// Stats `TextWidget.parseText` + replace: each `$name` or `$name.sub` is replaced by
/// `value(name, sub)`; placeholders it doesn't know (None) stay as typed.
pub fn expand(fmt: &str, value: impl Fn(&str, &str) -> Option<String>) -> String {
    let word = |s: &str| s.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(s.len());
    let mut out = String::new();
    let mut rest = fmt;
    while let Some(i) = rest.find('$') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let n = word(after);
        if n == 0 {
            out.push('$');
            rest = after;
            continue;
        }
        let name = &after[..n];
        let mut used = 1 + n;
        let mut sub = "";
        if let Some(s) = after[n..].strip_prefix('.') {
            let k = word(s);
            if k > 0 {
                sub = &s[..k];
                used += 1 + k;
            }
        }
        match value(name, sub) {
            Some(v) => out.push_str(&v),
            None => out.push_str(&rest[i..i + used]),
        }
        rest = &rest[i + used..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::MODULES;

    #[test]
    fn expand_placeholders() {
        let v = |n: &str, s: &str| match (n, s) {
            ("mem", "used") => Some("8 GB".to_string()),
            ("usage", _) => Some("42%".to_string()),
            _ => None,
        };
        assert_eq!(expand("$mem.used/$mem.total ($usage)", v), "8 GB/$mem.total (42%)");
        assert_eq!(expand("cost $5 $ $usage.", v), "cost $5 $ 42%.");
        assert_eq!(expand("", v), "");
    }

    #[test]
    fn option_defaults_resolve() {
        assert_eq!(opt_default("cpu.wo.line_chart.box"), Some(1));
        assert_eq!(opt_default("battery.wo.mini.label"), Some(0));
        assert_eq!(opt_default("cpu.wo.mini.label"), Some(1));
        assert_eq!(opt_default("storage.wo.speed.icon"), Some(3));
        assert_eq!(opt_default("cpu.wo.speed.icon"), None); // CPU has no Speed widget
        assert_eq!(opt_default("cpu.wo.mini.bogus"), None);
        assert_eq!(opt_default("gpu.wo.text.format"), None); // string pref
        let p = Prefs::in_memory();
        assert_eq!(opt(Module::Network, Speed, "mode", &p), 2);
    }

    #[test]
    fn merged_off_by_default() {
        let p = Prefs::in_memory();
        assert!(MODULES.iter().all(|m| !merged(*m, &p)));
    }

    #[test]
    fn defaults_match_stats() {
        let p = Prefs::in_memory();
        assert_eq!(active(Module::Cpu, &p), [Mini]);
        assert_eq!(active(Module::Network, &p), [Speed]);
        assert_eq!(active(Module::Battery, &p), [Battery]);
        assert_eq!(active(Module::Sensors, &p), [Mini, Sensors]);
        assert_eq!(active(Module::Bluetooth, &p), [Sensors]);
        // Stats Clock config.plist: off, Stack on; Label (CLK) and Icon offered.
        assert_eq!(catalog(Module::Clock), [Label, Sensors, Icon]);
        assert_eq!(active(Module::Clock, &p), [Sensors]);
        assert!(!p.on("clock.show"));
    }

    #[test]
    fn catalog_keys_in_defaults() {
        for m in MODULES {
            for &w in catalog(m) {
                let k = pref_key(m, w);
                assert!(crate::prefs::DEFAULTS.iter().any(|(d, _)| *d == k), "{k}");
            }
        }
    }

    #[test]
    fn text_where_stats_has_it_no_ram_state() {
        assert!(!catalog(Module::Memory).contains(&State));
        assert!(catalog(Module::Network).contains(&State));
        for m in MODULES {
            let stats = matches!(m, Module::Gpu | Module::Memory | Module::Storage | Module::Network | Module::Battery);
            assert_eq!(catalog(m).contains(&Text), stats, "{m:?}");
        }
    }

    #[test]
    fn toggle_appends_and_compacts() {
        let mut p = Prefs::in_memory();
        set_active(Module::Network, State, true, &mut p);
        assert_eq!(active(Module::Network, &p), [Speed, State]);
        set_active(Module::Network, Speed, false, &mut p);
        assert_eq!(active(Module::Network, &p), [State]);
        assert_eq!(p.get("network.w.state"), 1);
    }

    #[test]
    fn toggle_on_enables_module() {
        let mut p = Prefs::in_memory();
        p.set("gpu.show", 0);
        set_active(Module::Gpu, LineChart, true, &mut p);
        assert_eq!(p.get("gpu.show"), 1);
    }

    #[test]
    fn reorder_sets_positions() {
        let mut p = Prefs::in_memory();
        reorder(Module::Cpu, &[LineChart, Mini], &mut p);
        assert_eq!(active(Module::Cpu, &p), [LineChart, Mini]);
        assert_eq!(p.get("cpu.w.bar_chart"), 0);
    }

    #[test]
    fn widget_names_match_stats() {
        let all = [Label, Mini, LineChart, BarChart, PieChart, NetworkChart, Speed, Battery, BatteryDetails, Sensors, Memory, Tachometer, State, Icon, Text];
        let names = ["Label widget", "Mini widget", "Line chart widget", "Bar chart widget", "Pie chart widget", "Network chart widget", "Speed widget", "Battery widget", "Battery details widget", "Stack widget", "Memory widget", "Tachometer widget", "State widget", "Icon widget", "Text widget"];
        for (w, n) in all.iter().zip(names) {
            assert_eq!(w.name(), n);
        }
    }

    #[test]
    fn old_style_key_ignored() {
        assert!(Prefs::parse("cpu.style=3\ncpu.w.mini=1\n").get("cpu.style").is_none());
    }
}
