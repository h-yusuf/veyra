//! Preferences: a flat key -> integer map persisted as `key=value` lines in
//! ~/Library/Application Support/Veyra/settings.conf.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

pub const DEFAULTS: &[(&str, i32)] = &[
    ("general.dock", 0),
    ("general.lowpower", 1),
    ("appearance.labels", 1),
    ("appearance.color", 0),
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
    ("cpu.top", 5),
    ("gpu.show", 0),
    ("gpu.w.label", 0),
    ("gpu.w.mini", 1),
    ("gpu.w.line_chart", 0),
    ("gpu.w.bar_chart", 0),
    ("gpu.w.tachometer", 0),
    ("gpu.w.icon", 0),
    ("gpu.interval", 2000),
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
    ("memory.top", 5),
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
    ("battery.show", 1),
    ("battery.w.label", 0),
    ("battery.w.mini", 0),
    ("battery.w.bar_chart", 0),
    ("battery.w.battery", 1),
    ("battery.w.battery_details", 0),
    ("battery.w.icon", 0),
    ("battery.interval", 30000),
    ("bluetooth.show", 0),
    ("bluetooth.w.label", 0),
    ("bluetooth.w.sensors", 1),
    ("bluetooth.w.icon", 0),
    ("bluetooth.interval", 60000),
    ("perf.history", 120),
    ("perf.diag", 0),
    ("perf.adaptive", 2),
];

pub struct Prefs {
    map: BTreeMap<String, i32>,
    path: Option<PathBuf>,
}

impl Prefs {
    #[cfg(test)]
    pub fn in_memory() -> Prefs {
        Prefs { map: BTreeMap::new(), path: None }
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
    }

    pub fn parse(text: &str) -> BTreeMap<String, i32> {
        text.lines()
            .filter_map(|l| {
                let (k, v) = l.split_once('=')?;
                let k = k.trim();
                // Unknown keys from older versions are dropped.
                DEFAULTS.iter().any(|(d, _)| *d == k).then_some(())?;
                Some((k.to_string(), v.trim().parse().ok()?))
            })
            .collect()
    }

    pub fn serialize(&self) -> String {
        DEFAULTS.iter().map(|(k, _)| format!("{}={}\n", k, self.get(k))).collect()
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
            self.map = std::fs::read_to_string(p).map(|t| Self::parse(&t)).unwrap_or_default();
        }
    }
}

pub fn default(key: &str) -> i32 {
    DEFAULTS.iter().find(|(k, _)| *k == key).map(|(_, v)| *v).unwrap_or_else(|| {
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
    let mut p = Prefs { map: BTreeMap::new(), path };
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
        let mut p = Prefs { map: BTreeMap::new(), path: Some(path.clone()) };
        assert_eq!(p.get("cpu.interval"), 1000);
        p.set("cpu.interval", 3000);
        p.set("gpu.show", 1);
        p.save();
        let mut q = Prefs { map: BTreeMap::new(), path: Some(path) };
        q.reload();
        assert_eq!(q.get("cpu.interval"), 3000);
        assert!(q.on("gpu.show"));
        q.reset();
        assert_eq!(q.get("cpu.interval"), 1000);
        assert!(Prefs::parse("bogus=1\ncpu.top=x\ncpu.top=3").get("cpu.top") == Some(&3));
        let _ = std::fs::remove_dir_all(dir);
    }
}
