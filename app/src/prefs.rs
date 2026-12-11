//! Preferences: a flat key -> integer map persisted as `key=value` lines in
//! ~/Library/Application Support/Veyra/settings.conf.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

pub const DEFAULTS: &[(&str, i32)] = &[
    ("general.dock", 0),
    ("general.lowpower", 1),
    ("general.pause", 0),
    ("appearance.compact", 0),
    ("cpu.show", 1),
    ("cpu.w.label", 0),
    ("cpu.w.mini", 1),
    ("cpu.w.line_chart", 0),
    ("cpu.w.bar_chart", 0),
    ("cpu.w.pie_chart", 0),
    ("cpu.w.tachometer", 0),
    ("cpu.w.icon", 0),
    ("cpu.percore", 0),
    ("cpu.interval", 1000),
    ("cpu.top", 8),
    ("cpu.top_interval", 1000),
    ("cpu.shortcut", 0),
    ("cpu.color_system", 10),
    ("cpu.color_user", 14),
    ("cpu.color_idle", 8),
    ("cpu.color_ecores", 26),
    ("cpu.color_pcores", 27),
    ("cpu.chart_color", 0),
    ("cpu.chart_history", 180),
    ("cpu.chart_scale", 0),
    ("cpu.chart_fixed", 100),
    ("gpu.show", 0),
    ("gpu.w.label", 0),
    ("gpu.w.mini", 1),
    ("gpu.w.line_chart", 0),
    ("gpu.w.bar_chart", 0),
    ("gpu.w.tachometer", 0),
    ("gpu.w.icon", 0),
    ("gpu.interval", 2000),
    ("gpu.shortcut", 0),
    ("memory.show", 1),
    ("memory.value", 0),
    ("memory.w.label", 0),
    ("memory.w.mini", 1),
    ("memory.w.line_chart", 0),
    ("memory.w.bar_chart", 0),
    ("memory.w.pie_chart", 0),
    ("memory.w.memory", 0),
    ("memory.w.tachometer", 0),
    ("memory.w.icon", 0),
    ("memory.interval", 2000),
    ("memory.top", 8),
    ("memory.top_interval", 1000),
    ("memory.combined", 0),
    ("memory.shortcut", 0),
    ("memory.color_app", 14),
    ("memory.color_wired", 18),
    ("memory.color_compressed", 25),
    ("memory.color_free", 8),
    ("memory.chart_color", 0),
    ("memory.chart_history", 180),
    ("memory.chart_scale", 0),
    ("memory.chart_fixed", 100),
    ("network.show", 1),
    ("network.units", 0),
    ("network.w.label", 0),
    ("network.w.speed", 1),
    ("network.w.network_chart", 0),
    ("network.w.state", 0),
    ("network.w.icon", 0),
    ("network.interval", 1000),
    ("network.top", 8),
    ("network.check", 1),
    ("network.publicip", 0),
    ("network.ip_refresh", 0),
    ("network.check_interval", 5000),
    ("network.shortcut", 0),
    ("network.color_download", 14),
    ("network.color_upload", 10),
    ("network.reverse", 0),
    ("network.chart_history", 180),
    ("network.chart_scale", 0),
    ("network.chart_fixed", 12),
    ("network.chart_fixed_unit", 2),
    ("network.countrycode", 0),
    ("storage.show", 0),
    ("storage.w.label", 0),
    ("storage.w.mini", 1),
    ("storage.w.bar_chart", 0),
    ("storage.w.pie_chart", 0),
    ("storage.w.memory", 0),
    ("storage.w.speed", 0),
    ("storage.w.network_chart", 0),
    ("storage.w.icon", 0),
    ("storage.interval", 5000),
    ("storage.top", 5),
    ("storage.removable", 0),
    ("storage.smart", 1),
    ("storage.smart_interval", 30000),
    ("storage.shortcut", 0),
    ("storage.color_main", 14),
    ("storage.color_write", 10),
    ("storage.color_read", 14),
    ("storage.chart_history", 180),
    ("storage.reverse", 0),
    ("sensors.show", 0),
    ("sensors.source", 0),
    ("sensors.unit", 0),
    ("sensors.fans", 1),
    ("sensors.w.label", 0),
    ("sensors.w.mini", 1),
    ("sensors.w.sensors", 2),
    ("sensors.w.bar_chart", 0),
    ("sensors.w.icon", 0),
    ("sensors.interval", 5000),
    ("sensors.unknown", 0),
    ("sensors.shortcut", 0),
    ("sensors.popup_fanvalue", 1),
    ("battery.show", 1),
    ("battery.w.label", 0),
    ("battery.w.mini", 0),
    ("battery.w.bar_chart", 0),
    ("battery.w.battery", 1),
    ("battery.w.battery_details", 0),
    ("battery.w.icon", 0),
    ("battery.interval", 30000),
    ("battery.timeformat", 0),
    ("battery.shortcut", 0),
    ("bluetooth.show", 0),
    ("bluetooth.w.label", 0),
    ("bluetooth.w.sensors", 1),
    ("bluetooth.w.icon", 0),
    ("bluetooth.interval", 60000),
    // Stats Clock config.plist: module off, Stack widget on.
    ("clock.show", 0),
    ("clock.w.label", 0),
    ("clock.w.sensors", 1),
    ("clock.w.icon", 0),
    // Stats ClockReader ticks every second; menubar paints only text changes.
    ("clock.interval", 1000),
    ("clock.calendar", 1),
    ("clock.weeknumbers", 0),
    ("perf.history", 120),
    ("history.retention_days", 1),
    ("perf.diag", 0),
    ("perf.adaptive", 2),
    // Notifications (Stats Modules/*/notifications.swift): `x.n.k` on/off, `x.n.k.v` value.
    ("cpu.n.total", 0),
    ("cpu.n.total.v", 75),
    ("cpu.n.system", 0),
    ("cpu.n.system.v", 75),
    ("cpu.n.user", 0),
    ("cpu.n.user.v", 75),
    ("cpu.n.ecores", 0),
    ("cpu.n.ecores.v", 75),
    ("cpu.n.pcores", 0),
    ("cpu.n.pcores.v", 75),
    ("gpu.n.usage", 0),
    ("gpu.n.usage.v", 75),
    ("memory.n.usage", 0),
    ("memory.n.usage.v", 75),
    ("memory.n.free", 0),
    ("memory.n.free.v", 75),
    ("memory.n.pressure", 0),
    ("memory.n.pressure.v", 2),
    ("memory.n.swap", 0),
    ("memory.n.swap.v", 1),
    ("memory.n.swap.unit", 3),
    ("storage.n.usage", 0),
    ("storage.n.usage.v", 80),
    ("network.n.status", 0),
    ("network.n.status.v", 2),
    ("network.n.interface", 0),
    ("network.n.localip", 0),
    ("network.n.publicip", 0),
    ("network.n.wifi", 0),
    ("battery.n.low", 0),
    ("battery.n.high", 0),
    // Widgets tab: Text widget slots and Stats "Merge widgets" (oneView, off by default).
    // Per-widget options (`<module>.wo.<widget>.<option>`) come from `widgets::options`.
    ("gpu.w.text", 0),
    ("memory.w.text", 0),
    ("storage.w.text", 0),
    ("network.w.text", 0),
    ("battery.w.text", 0),
    ("cpu.oneview", 0),
    ("gpu.oneview", 0),
    ("memory.oneview", 0),
    ("storage.oneview", 0),
    ("network.oneview", 0),
    ("battery.oneview", 0),
    ("sensors.oneview", 0),
    ("bluetooth.oneview", 0),
    ("clock.oneview", 0),
];

/// String-list prefs (selected sensors / devices, clocks), stored joined by US (0x1f).
/// `*.notify` entries are "id:threshold" (sensor °C, device battery %).
pub const LISTS: &[&str] = &["sensors.list", "bluetooth.list", "sensors.notify", "bluetooth.notify", "clock.list"];
const SEP: char = '\u{1f}';

pub struct Prefs {
    map: BTreeMap<String, i32>,
    lists: BTreeMap<String, Vec<String>>,
    path: Option<PathBuf>,
}

impl Prefs {
    #[cfg(test)]
    pub fn in_memory() -> Prefs {
        Prefs { map: BTreeMap::new(), lists: BTreeMap::new(), path: None }
    }
    pub fn get(&self, key: &str) -> i32 {
        self.map.get(key).copied().unwrap_or_else(|| default(key))
    }
    pub fn on(&self, key: &str) -> bool {
        self.get(key) != 0
    }
    pub fn set(&mut self, key: &str, v: i32) {
        self.map.insert(key.to_string(), v);
    }
    pub fn reset(&mut self) {
        self.map.clear();
        self.lists.clear();
    }
    pub fn list(&self, key: &str) -> Vec<String> {
        self.lists.get(key).cloned().unwrap_or_default()
    }
    /// String pref (Text widget format); its default until set.
    pub fn string(&self, key: &str) -> String {
        match self.lists.get(key) {
            Some(v) => v.join(""),
            None => string_default(key).unwrap_or_default().to_string(),
        }
    }
    pub fn set_string(&mut self, key: &str, v: &str) {
        debug_assert!(string_default(key).is_some(), "unknown string pref {key}");
        // Single line: the file is line based and the list separator never appears in typed text.
        self.lists.insert(key.to_string(), vec![v.replace(['\n', '\r', SEP], " ")]);
    }
    pub fn set_list(&mut self, key: &str, v: Vec<String>) {
        debug_assert!(LISTS.contains(&key), "unknown list pref {key}");
        self.lists.insert(key.to_string(), v);
    }
    pub fn parse_lists(text: &str) -> BTreeMap<String, Vec<String>> {
        text.lines()
            .filter_map(|l| {
                let (k, v) = l.split_once('=')?;
                let k = k.trim();
                if string_default(k).is_some() {
                    return Some((k.to_string(), vec![v.to_string()]));
                }
                LISTS.contains(&k).then_some(())?;
                Some((k.to_string(), v.split(SEP).map(String::from).collect()))
            })
            .collect()
    }

    pub fn parse(text: &str) -> BTreeMap<String, i32> {
        text.lines()
            .filter_map(|l| {
                let (k, v) = l.split_once('=')?;
                let k = k.trim();
                // Unknown keys from older versions are dropped.
                known(k).then_some(())?;
                Some((k.to_string(), v.trim().parse().ok()?))
            })
            .collect()
    }

    pub fn serialize(&self) -> String {
        let mut s: String = DEFAULTS.iter().map(|(k, _)| format!("{}={}\n", k, self.get(k))).collect();
        for (k, v) in self.map.iter().filter(|(k, _)| !DEFAULTS.iter().any(|(d, _)| d == k)) {
            s += &format!("{k}={v}\n");
        }
        for (k, v) in self.lists.iter().filter(|(_, v)| !v.is_empty()) {
            s += &format!("{}={}\n", k, v.join(&SEP.to_string()));
        }
        s
    }

    pub fn save(&self) {
        if let Some(p) = &self.path {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            // Write-then-rename so a crash never leaves a half-written file.
            let tmp = p.with_extension("tmp");
            if std::fs::write(&tmp, self.serialize()).is_ok() {
                let _ = std::fs::rename(&tmp, p);
            }
        }
    }

    pub fn reload(&mut self) {
        if let Some(p) = &self.path {
            let t = std::fs::read_to_string(p).unwrap_or_default();
            self.map = Self::parse(&t);
            self.lists = Self::parse_lists(&t);
        }
    }
}

/// Keys stored in the integer map: DEFAULTS plus per-widget options.
fn known(key: &str) -> bool {
    DEFAULTS.iter().any(|(d, _)| *d == key) || crate::widgets::opt_default(key).is_some()
}

/// String prefs: the Text widget format of modules that have a Text widget.
fn string_default(key: &str) -> Option<&'static str> {
    crate::engine::MODULES.into_iter().find(|m| crate::widgets::text_key(*m) == key && crate::widgets::catalog(*m).contains(&crate::widgets::Widget::Text)).map(crate::widgets::text_default)
}

pub fn default(key: &str) -> i32 {
    DEFAULTS.iter().find(|(k, _)| *k == key).map(|(_, v)| *v).or_else(|| crate::widgets::opt_default(key)).unwrap_or_else(|| {
        debug_assert!(false, "unknown pref {key}");
        0
    })
}

static PREFS: OnceLock<Mutex<Prefs>> = OnceLock::new();

pub fn default_path() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/tmp".into());
    home.join("Library/Application Support/Veyra/settings.conf")
}

/// `path` = None keeps preferences in memory only (screenshot/self-test runs).
pub fn init(path: Option<PathBuf>) {
    let mut p = Prefs { map: BTreeMap::new(), lists: BTreeMap::new(), path };
    p.reload();
    let _ = PREFS.set(Mutex::new(p));
}

pub fn lock() -> MutexGuard<'static, Prefs> {
    PREFS.get().expect("prefs::init not called").lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip_and_defaults() {
        let dir = std::env::temp_dir().join(format!("veyra-test-{}", std::process::id()));
        let path = dir.join("settings.conf");
        let mut p = Prefs { map: BTreeMap::new(), lists: BTreeMap::new(), path: Some(path.clone()) };
        assert_eq!(p.get("cpu.interval"), 1000);
        p.set("cpu.interval", 3000);
        p.set("gpu.show", 1);
        p.save();
        let mut q = Prefs { map: BTreeMap::new(), lists: BTreeMap::new(), path: Some(path) };
        q.reload();
        assert_eq!(q.get("cpu.interval"), 3000);
        assert!(q.on("gpu.show"));
        q.reset();
        assert_eq!(q.get("cpu.interval"), 1000);
        assert!(Prefs::parse("bogus=1\ncpu.top=x\ncpu.top=3").get("cpu.top") == Some(&3));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn list_roundtrip() {
        let mut p = Prefs::in_memory();
        let v = vec!["Magic Mouse, Yusuf".to_string(), "a=b".to_string()];
        p.set_list("bluetooth.list", v.clone());
        let mut q = Prefs::in_memory();
        q.lists = Prefs::parse_lists(&p.serialize());
        assert_eq!(q.list("bluetooth.list"), v);
    }

    #[test]
    fn reset_clears_lists_and_widgets() {
        use crate::engine::Module;
        use crate::widgets::{active, Widget};
        let mut p = Prefs::in_memory();
        p.set_list("sensors.list", vec!["Tp01".into()]);
        p.set("cpu.w.line_chart", 2);
        p.reset();
        assert!(p.list("sensors.list").is_empty());
        assert_eq!(active(Module::Cpu, &p), vec![Widget::Mini]);
    }

    #[test]
    fn widget_options_and_text_roundtrip() {
        let mut p = Prefs::in_memory();
        assert_eq!(p.get("cpu.wo.line_chart.historyCount"), 60);
        assert_eq!(p.string("memory.wo.text.format"), "$mem.used/$mem.total ($pressure.value)");
        p.set("cpu.wo.line_chart.historyCount", 120);
        p.set_string("gpu.wo.text.format", "GPU $usage\nx");
        let text = p.serialize();
        let mut q = Prefs::in_memory();
        q.map = Prefs::parse(&text);
        q.lists = Prefs::parse_lists(&text);
        assert_eq!(q.get("cpu.wo.line_chart.historyCount"), 120);
        assert_eq!(q.string("gpu.wo.text.format"), "GPU $usage x");
        q.set_string("gpu.wo.text.format", "");
        let mut r = Prefs::in_memory();
        r.lists = Prefs::parse_lists(&q.serialize());
        assert_eq!(r.string("gpu.wo.text.format"), "", "empty format survives");
        assert!(Prefs::parse("cpu.wo.mini.bogus=1\ncpu.wo.text.format=x\n").is_empty());
        assert!(Prefs::parse_lists("cpu.wo.text.format=x\n").is_empty(), "CPU has no Text widget");
    }

    #[test]
    fn unknown_list_dropped() {
        assert!(Prefs::parse_lists("foo.list=x\n").is_empty());
    }
}
