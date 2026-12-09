//! Sensors: temperatures, power, voltage and fans from the SMC.
//! Keys are discovered at runtime; only keys that exist and return plausible
//! values are shown, so unsupported sensors stay hidden instead of faked.

use super::smc::{fourcc, key_str, Smc};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    Cpu,
    Gpu,
    Battery,
    Storage,
    Other,
}

impl Group {
    pub fn title(self) -> &'static str {
        match self {
            Group::Cpu => "CPU",
            Group::Gpu => "GPU",
            Group::Battery => "Battery",
            Group::Storage => "SSD",
            Group::Other => "Other",
        }
    }
}

#[derive(Clone)]
pub struct Sensor {
    pub key: String,
    pub group: Group,
    pub value: f64,
}

#[derive(Clone)]
pub struct Fan {
    pub id: usize,
    pub rpm: f64,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

#[derive(Clone, Default)]
pub struct SensorSnap {
    pub available: bool,
    pub temps: Vec<Sensor>,
    /// (label, value) in watts / volts / amps
    pub power: Vec<(&'static str, f64)>,
    pub voltage: Vec<(&'static str, f64)>,
    pub current: Vec<(&'static str, f64)>,
    pub fans: Vec<Fan>,
    pub fan_count: usize,
}

impl SensorSnap {
    fn stat(&self, g: Group) -> Option<(f64, f64)> {
        let v: Vec<f64> = self.temps.iter().filter(|s| s.group == g).map(|s| s.value).collect();
        (!v.is_empty()).then(|| (v.iter().sum::<f64>() / v.len() as f64, v.iter().cloned().fold(f64::MIN, f64::max)))
    }
    pub fn avg(&self, g: Group) -> Option<f64> {
        self.stat(g).map(|s| s.0)
    }
    pub fn max(&self, g: Group) -> Option<f64> {
        self.stat(g).map(|s| s.1)
    }
}

const POWER: &[(&str, &str)] = &[("PSTR", "System total"), ("PDTR", "Power adapter in"), ("PPBR", "Battery")];
const VOLT: &[(&str, &str)] = &[("VD0R", "Power adapter")];
const AMP: &[(&str, &str)] = &[("ID0R", "Power adapter")];

fn group_of(k: &str) -> Group {
    match &k[..2] {
        "Tp" | "Te" | "TC" => Group::Cpu,
        "Tg" | "TG" => Group::Gpu,
        "TB" => Group::Battery,
        "TH" => Group::Storage,
        _ => Group::Other,
    }
}

fn plausible_temp(v: f64) -> bool {
    (5.0..=125.0).contains(&v)
}

pub struct SensorCollector {
    smc: Option<Smc>,
    temp_keys: Vec<(u32, Group)>,
    power_keys: Vec<(u32, &'static str)>,
    volt_keys: Vec<(u32, &'static str)>,
    amp_keys: Vec<(u32, &'static str)>,
    fans: usize,
    discovered: bool,
}

impl SensorCollector {
    pub fn new() -> Self {
        SensorCollector { smc: None, temp_keys: vec![], power_keys: vec![], volt_keys: vec![], amp_keys: vec![], fans: 0, discovered: false }
    }

    /// One-time key enumeration (runs on the collector thread, ~tens of ms).
    fn discover(&mut self) {
        self.discovered = true;
        self.smc = Smc::open();
        let Some(smc) = self.smc.as_mut() else { return };
        let n = smc.key_count();
        let mut keys = Vec::new();
        for i in 0..n.min(8000) {
            if let Some(k) = smc.key_at(i) {
                keys.push(k);
            }
        }
        for k in keys {
            let s = key_str(k);
            if !s.starts_with('T') || !s.is_ascii() {
                continue;
            }
            let Some(info) = smc.key_info(k) else { continue };
            let t = key_str(info.typ);
            if t != "flt " && t != "sp78" {
                continue;
            }
            if smc.read(k).is_some_and(plausible_temp) {
                self.temp_keys.push((k, group_of(&s)));
            }
        }
        let find = |smc: &mut Smc, list: &[(&str, &'static str)], range: std::ops::RangeInclusive<f64>| {
            list.iter()
                .filter_map(|(k, l)| smc.read(fourcc(k)).filter(|v| range.contains(v)).map(|_| (fourcc(k), *l)))
                .collect::<Vec<_>>()
        };
        self.power_keys = find(smc, POWER, 0.0..=500.0);
        self.volt_keys = find(smc, VOLT, 0.0..=60.0);
        self.amp_keys = find(smc, AMP, 0.0..=20.0);
        self.fans = smc.read_str("FNum").map(|v| v as usize).unwrap_or(0).min(8);
    }

    pub fn sample(&mut self, include_other: bool) -> SensorSnap {
        if !self.discovered {
            self.discover();
        }
        let mut s = SensorSnap { fan_count: self.fans, ..Default::default() };
        let Some(smc) = self.smc.as_mut() else { return s };
        s.available = !self.temp_keys.is_empty() || !self.power_keys.is_empty() || self.fans > 0;
        for (k, g) in &self.temp_keys {
            if *g == Group::Other && !include_other {
                continue;
            }
            if let Some(v) = smc.read(*k).filter(|v| plausible_temp(*v)) {
                s.temps.push(Sensor { key: key_str(*k), group: *g, value: v });
            }
        }
        let read_all = |smc: &mut Smc, keys: &[(u32, &'static str)]| {
            keys.iter().filter_map(|(k, l)| smc.read(*k).map(|v| (*l, v.max(0.0)))).collect::<Vec<_>>()
        };
        s.power = read_all(smc, &self.power_keys);
        s.voltage = read_all(smc, &self.volt_keys);
        s.current = read_all(smc, &self.amp_keys);
        for i in 0..self.fans {
            if let Some(rpm) = smc.read_str(&format!("F{i}Ac")) {
                s.fans.push(Fan {
                    id: i,
                    rpm: rpm.max(0.0),
                    min: smc.read_str(&format!("F{i}Mn")),
                    max: smc.read_str(&format!("F{i}Mx")),
                });
            }
        }
        s
    }
}
