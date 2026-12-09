//! Battery: read-only properties of the AppleSmartBattery registry entry.
//! Newer macOS versions move some keys into the "BatteryData" sub-dictionary,
//! so every lookup tries the top level first and then BatteryData.

use crate::ffi::{self, Dict};

#[derive(Clone, Default)]
pub struct BatSnap {
    pub present: bool,
    pub percent: f64,
    pub charging: bool,
    pub external: bool,
    pub full: bool,
    pub cycles: Option<i64>,
    pub design_mah: Option<i64>,
    pub max_mah: Option<i64>,
    pub current_mah: Option<i64>,
    /// Maximum capacity relative to design, 0..100.
    pub health: Option<f64>,
    pub temp_c: Option<f64>,
    pub voltage: Option<f64>,
    pub amperage_ma: Option<f64>,
    /// Watts; positive = charging, negative = discharging.
    pub power_w: Option<f64>,
    pub minutes: Option<i64>,
    pub adapter_name: Option<String>,
    pub adapter_watts: Option<i64>,
}

fn find_i64(top: &Dict, sub: Option<&Dict>, k: &str) -> Option<i64> {
    ffi::get_i64(top, k).or_else(|| sub.and_then(|s| ffi::get_i64(s, k)))
}

pub fn sample() -> BatSnap {
    let Some(svc) = ffi::first_service("AppleSmartBattery") else { return BatSnap::default() };
    let p = ffi::props(svc);
    unsafe { ffi::IOObjectRelease(svc) };
    let Some(p) = p else { return BatSnap::default() };
    if ffi::get_bool(&p, "BatteryInstalled") == Some(false) {
        return BatSnap::default();
    }
    let bd = ffi::get_dict(&p, "BatteryData");
    let bd = bd.as_deref();
    let g = |k: &str| find_i64(&p, bd, k);

    let mut s = BatSnap { present: true, ..Default::default() };
    let cur = g("CurrentCapacity").unwrap_or(0);
    let max = g("MaxCapacity").unwrap_or(100);
    s.percent = if max > 0 { (cur as f64 * 100.0 / max as f64).clamp(0.0, 100.0) } else { 0.0 };
    s.external = ffi::get_bool(&p, "ExternalConnected").unwrap_or(false);
    s.charging = ffi::get_bool(&p, "IsCharging")
        .or_else(|| ffi::get_dict(&p, "ChargerData").and_then(|c| ffi::get_bool(&c, "IsCharging")))
        .unwrap_or(false);
    s.full = ffi::get_bool(&p, "FullyCharged").unwrap_or(false);
    s.cycles = g("CycleCount");
    s.design_mah = g("DesignCapacity").filter(|v| *v > 0);
    s.max_mah = g("AppleRawMaxCapacity").filter(|v| *v > 0);
    s.current_mah = g("AppleRawCurrentCapacity");
    let nominal = g("NominalChargeCapacity").filter(|v| *v > 0).or(s.max_mah);
    if let (Some(n), Some(d)) = (nominal, s.design_mah) {
        s.health = Some((n as f64 * 100.0 / d as f64).min(100.0));
    }
    // Temperature in centi-degrees, absent on some macOS versions (the sensor collector fills it in).
    s.temp_c = g("Temperature").filter(|t| *t > 0).map(|t| t as f64 / 100.0);
    s.voltage = g("Voltage").filter(|v| *v > 0).map(|v| v as f64 / 1000.0);
    s.amperage_ma = g("InstantAmperage").or_else(|| g("Amperage")).map(|a| a as f64);
    if let (Some(v), Some(a)) = (s.voltage, s.amperage_ma) {
        s.power_w = Some(v * a / 1000.0);
    }
    let valid = |m: Option<i64>| m.filter(|m| *m > 0 && *m < 65535);
    s.minutes = if s.charging {
        valid(g("AvgTimeToFull")).or(valid(g("TimeRemaining")))
    } else if !s.external {
        valid(g("AvgTimeToEmpty")).or(valid(g("TimeRemaining")))
    } else {
        None
    };
    if s.external {
        if let Some(a) = ffi::get_dict(&p, "AdapterDetails") {
            s.adapter_watts = ffi::get_i64(&a, "Watts").filter(|w| *w > 0);
            s.adapter_name = ffi::get_str(&a, "Name").or_else(|| ffi::get_str(&a, "Description"));
        }
    }
    s
}
