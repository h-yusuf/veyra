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
        }
    }
}

use Widget::*;

pub fn catalog(m: Module) -> &'static [Widget] {
    match m {
        Module::Cpu => &[Label, Mini, LineChart, BarChart, PieChart, Tachometer, Icon],
        Module::Gpu => &[Label, Mini, LineChart, BarChart, Tachometer, Icon],
        Module::Memory => &[Label, Mini, LineChart, BarChart, PieChart, Memory, Tachometer, Icon],
        Module::Storage => &[Label, Mini, BarChart, PieChart, Memory, Speed, NetworkChart, Icon],
        Module::Network => &[Label, Speed, NetworkChart, State, Icon],
        Module::Battery => &[Label, Mini, BarChart, Battery, BatteryDetails, Icon],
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::MODULES;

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
    fn no_text_no_ram_state() {
        assert!(!catalog(Module::Memory).contains(&State));
        assert!(catalog(Module::Network).contains(&State));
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
        let all = [Label, Mini, LineChart, BarChart, PieChart, NetworkChart, Speed, Battery, BatteryDetails, Sensors, Memory, Tachometer, State, Icon];
        let names = ["Label widget", "Mini widget", "Line chart widget", "Bar chart widget", "Pie chart widget", "Network chart widget", "Speed widget", "Battery widget", "Battery details widget", "Stack widget", "Memory widget", "Tachometer widget", "State widget", "Icon widget"];
        for (w, n) in all.iter().zip(names) {
            assert_eq!(w.name(), n);
        }
    }

    #[test]
    fn old_style_key_ignored() {
        assert!(Prefs::parse("cpu.style=3\ncpu.w.mini=1\n").get("cpu.style").is_none());
    }
}
