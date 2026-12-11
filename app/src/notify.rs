//! Threshold notifications, ported from Stats (Kit/module/notifications.swift
//! and Modules/*/notifications.swift). The engine calls `check` after each
//! stored sample; `post` hands the result to UNUserNotificationCenter.

use crate::engine::{Coll, Module, State};
use crate::prefs::Prefs;
use std::collections::HashMap;

#[derive(Debug, PartialEq)]
pub enum Act {
    Show { id: String, title: String, subtitle: Option<String> },
    Remove(String),
}

/// Thresholds the user enabled. None / empty = disabled.
#[derive(Default)]
pub struct Cfg {
    /// Total, System, User, Efficiency cores, Performance cores (fractions).
    cpu: [Option<f64>; 5],
    gpu: Option<f64>,
    mem_usage: Option<f64>,
    mem_free: Option<f64>,
    /// kern.memorystatus level: 2 warning, 4 critical.
    mem_pressure: Option<f64>,
    /// (threshold, unit index into Bytes/KB/MB/GB/TB).
    mem_swap: Option<(f64, u32)>,
    disk: Option<f64>,
    /// Consecutive probes before "connection lost/established".
    net_status: Option<u32>,
    net_iface: bool,
    net_local: bool,
    net_public: bool,
    net_wifi: bool,
    bat_low: Option<f64>,
    bat_high: Option<f64>,
    /// (sensor key, °C).
    sensors: Vec<(String, f64)>,
    /// (device name, fraction).
    bt: Vec<(String, f64)>,
    fahrenheit: bool,
}

/// Parses "id:value" entries of the per-sensor / per-device lists.
pub fn entries(list: &[String]) -> Vec<(String, i32)> {
    list.iter().filter_map(|e| e.rsplit_once(':')).filter_map(|(k, v)| Some((k.to_string(), v.parse().ok()?))).filter(|(_, v)| *v > 0).collect()
}

impl Cfg {
    pub fn from_prefs(p: &Prefs) -> Cfg {
        let on = |k: &str| p.on(k).then(|| p.get(&format!("{k}.v")) as f64);
        let pct = |k: &str| on(k).map(|v| v / 100.0);
        let level = |k: &str| (p.get(k) > 0).then(|| p.get(k) as f64 / 100.0);
        Cfg {
            cpu: ["total", "system", "user", "ecores", "pcores"].map(|n| pct(&format!("cpu.n.{n}"))),
            gpu: pct("gpu.n.usage"),
            mem_usage: pct("memory.n.usage"),
            mem_free: pct("memory.n.free"),
            mem_pressure: on("memory.n.pressure"),
            mem_swap: on("memory.n.swap").map(|v| (v, p.get("memory.n.swap.unit").clamp(0, 4) as u32)),
            disk: pct("storage.n.usage"),
            net_status: on("network.n.status").map(|v| v as u32),
            net_iface: p.on("network.n.interface"),
            net_local: p.on("network.n.localip"),
            net_public: p.on("network.n.publicip"),
            net_wifi: p.on("network.n.wifi"),
            bat_low: level("battery.n.low"),
            bat_high: level("battery.n.high"),
            sensors: entries(&p.list("sensors.notify")).into_iter().map(|(k, v)| (k, v as f64)).collect(),
            bt: entries(&p.list("bluetooth.notify")).into_iter().map(|(k, v)| (k, v as f64 / 100.0)).collect(),
            fahrenheit: p.get("sensors.unit") == 1,
        }
    }

    fn net_any(&self) -> bool {
        self.net_iface || self.net_local || self.net_public || self.net_wifi
    }

    fn any(&self) -> bool {
        self.cpu.iter().any(Option::is_some)
            || self.gpu.is_some()
            || self.mem_usage.is_some()
            || self.mem_free.is_some()
            || self.mem_pressure.is_some()
            || self.mem_swap.is_some()
            || self.disk.is_some()
            || self.net_status.is_some()
            || self.net_any()
            || self.bat_low.is_some()
            || self.bat_high.is_some()
            || !self.sensors.is_empty()
            || !self.bt.is_empty()
    }
}

/// Stats NotificationsWrapper state for one id: delivered, and the run of
/// consecutive samples past the threshold.
#[derive(Default)]
struct Trig {
    fired: bool,
    streak: u32,
}

/// Stats Modules/Net/notifications.swift state.
#[derive(Default)]
struct Net {
    iface: Option<String>,
    local: Option<String>,
    public: Option<String>,
    wifi: Option<String>,
    init: [bool; 4],
    local_n: u32,
    public_n: u32,
    conn: Option<bool>,
    conn_n: u32,
}

#[derive(Default)]
pub struct Notify {
    cfg: Cfg,
    gen: Option<u64>,
    trig: HashMap<String, Trig>,
    net: Net,
    asked: bool,
}

/// Stats double.printSecondsToHoursMinutesSeconds() for minutes.
fn hm(min: i64) -> String {
    let (h, m) = (min / 60, min % 60);
    if h == 0 {
        format!("{m:02}min")
    } else if m == 0 {
        format!("{h}h")
    } else {
        format!("{h}h {m:02}min")
    }
}

fn pct(v: f64) -> i64 {
    (v * 100.0).round() as i64
}

impl Notify {
    /// Reload the thresholds after a preference change (Control.gen moved).
    /// Asks for notification permission once something is enabled.
    pub fn sync(&mut self, gen: u64) {
        if self.gen == Some(gen) {
            return;
        }
        self.gen = Some(gen);
        self.cfg = Cfg::from_prefs(&crate::prefs::lock());
        if self.cfg.any() && !self.asked {
            self.asked = true;
            un::request();
        }
    }

    /// Stats checkDouble: fires after `consecutive` (2) samples at or past the
    /// threshold, once; strictly back inside removes it and re-arms.
    #[allow(clippy::too_many_arguments)]
    fn double(&mut self, out: &mut Vec<Act>, id: &str, v: f64, t: f64, less: bool, title: &str, sub: impl FnOnce() -> String) {
        let tr = self.trig.entry(id.to_string()).or_default();
        let (inside, past) = if less { (v > t, v <= t) } else { (v < t, v >= t) };
        if tr.fired && inside {
            out.push(Act::Remove(id.to_string()));
            tr.fired = false;
        }
        if inside {
            tr.streak = 0;
        }
        if !tr.fired && past {
            tr.streak += 1;
            if tr.streak >= 2 {
                out.push(Act::Show { id: id.to_string(), title: title.into(), subtitle: Some(sub()) });
                tr.fired = true;
                tr.streak = 0;
            }
        }
    }

    /// Stats hideNotification.
    fn hide(&mut self, out: &mut Vec<Act>, id: &str) {
        if let Some(tr) = self.trig.get_mut(id).filter(|t| t.fired) {
            tr.fired = false;
            out.push(Act::Remove(id.to_string()));
        }
    }

    /// Notifications due after collector `c` stored a sample. `show` = enabled
    /// modules; like Stats, a disabled module never notifies.
    pub fn check(&mut self, c: Coll, show: &[bool; crate::engine::NMOD], st: &State) -> Vec<Act> {
        if !self.cfg.any() {
            return Vec::new();
        }
        let mut out = Vec::new();
        let on = |m: Module| show[m.index()];
        let cfg = std::mem::take(&mut self.cfg);
        match c {
            Coll::Cpu if on(Module::Cpu) => {
                let names = ["Total load", "System load", "User load", "Efficiency cores load", "Performance cores load"];
                let ids = ["totalUsage", "systemUsage", "userUsage", "eCoresUsage", "pCoresUsage"];
                let vals = [Some(st.cpu.total), Some(st.cpu.system), Some(st.cpu.user), st.cpu.e_avg, st.cpu.p_avg];
                for i in 0..5 {
                    if let (Some(t), Some(v)) = (cfg.cpu[i], vals[i]) {
                        let v = v as f64;
                        self.double(&mut out, &format!("CPU_{}", ids[i]), v, t, false, "CPU usage threshold", || format!("{}: {}%", names[i], pct(v)));
                    }
                }
            }
            Coll::Gpu if on(Module::Gpu) && st.gpu.available => {
                if let Some(t) = cfg.gpu {
                    let v = st.gpu.util as f64;
                    self.double(&mut out, "GPU_usage", v, t, false, "GPU usage threshold", || format!("GPU usage is {}%", pct(v)));
                }
            }
            Coll::Memory if on(Module::Memory) && st.mem.total > 0 => {
                let m = &st.mem;
                let title = "RAM utilization threshold";
                if let Some(t) = cfg.mem_usage {
                    let v = m.used as f64 / m.total as f64;
                    self.double(&mut out, "RAM_totalUsage", v, t, false, title, || format!("RAM utilization is {}%", pct(v)));
                }
                if let Some(t) = cfg.mem_free {
                    let v = m.free as f64 / m.total as f64;
                    self.double(&mut out, "RAM_free", v, t, true, title, || format!("Free RAM is {}%", pct(v)));
                }
                if let Some(t) = cfg.mem_pressure {
                    let name = if t >= 4.0 { "Critical" } else { "Warning" };
                    self.double(&mut out, "RAM_pressure", m.pressure_level as f64, t, false, title, || format!("Memory pressure: {name}"));
                }
                if let Some((t, unit)) = cfg.mem_swap {
                    let v = m.swap_used as f64 / 1000f64.powi(unit as i32);
                    self.double(&mut out, "RAM_swap", v, t, false, title, || format!("Swap size: {}", crate::format::bytes(m.swap_used)));
                }
            }
            Coll::Volumes if on(Module::Storage) => {
                let root = st.disk.volumes.iter().find(|v| v.root).or(st.disk.volumes.first());
                if let (Some(t), Some(d)) = (cfg.disk, root.filter(|d| d.total > 0)) {
                    let v = d.total.saturating_sub(d.available) as f64 / d.total as f64;
                    self.double(&mut out, "Disk_usage", v, t, false, "Disk utilization threshold", || format!("Disk utilization is {}%", pct(v)));
                }
            }
            Coll::Sensors if on(Module::Sensors) => {
                for (key, t) in &cfg.sensors {
                    if let Some(s) = st.sensors.temps.iter().find(|s| s.key == *key) {
                        let sub = || format!("{} {}: {}", s.group.title(), s.key, crate::format::temp(s.value, cfg.fahrenheit));
                        self.double(&mut out, &format!("Sensors_{key}"), s.value, *t, false, "Sensor threshold", sub);
                    }
                }
            }
            Coll::Battery if on(Module::Battery) && st.bat.present => self.battery(&mut out, &cfg, st),
            Coll::Bluetooth if on(Module::Bluetooth) => {
                for (name, t) in &cfg.bt {
                    if let Some(b) = st.bt.devices.iter().find(|d| d.name == *name).and_then(|d| d.battery) {
                        let v = b as f64 / 100.0;
                        self.double(&mut out, &format!("Bluetooth_{name}"), v, *t, true, "Bluetooth threshold", || format!("{name}: {b}%"));
                    }
                }
            }
            Coll::Network if on(Module::Network) && cfg.net_any() => self.network(&mut out, &cfg, st),
            Coll::Connectivity if on(Module::Network) && st.conn.probed => {
                if let Some(n) = cfg.net_status {
                    self.connectivity(&mut out, n, st.conn.online);
                }
            }
            _ => {}
        }
        self.cfg = cfg;
        out
    }

    /// Stats Modules/Battery/notifications.swift usageCallback.
    fn battery(&mut self, out: &mut Vec<Act>, cfg: &Cfg, st: &State) {
        let b = &st.bat;
        let level = b.percent / 100.0;
        let on_battery = !b.external;
        let time = |m: Option<i64>| m.filter(|m| *m > 0).map(|m| format!(" ({})", hm(m))).unwrap_or_default();
        if b.charging || !on_battery {
            self.hide(out, "Battery_low");
        }
        if let (Some(t), false) = (cfg.bat_low, b.charging) {
            let sub = || format!("{}% remaining{}", pct(level), time(b.minutes));
            self.double(out, "Battery_low", level, t, true, "Low battery", sub);
        }
        if on_battery {
            self.hide(out, "Battery_high");
        }
        if let (Some(t), true) = (cfg.bat_high, b.charging) {
            let sub = || format!("{}% to full charge{}", pct(1.0 - level), time(b.minutes));
            self.double(out, "Battery_high", level, t, false, "High battery", sub);
        }
    }

    /// Stats Modules/Net/notifications.swift usageCallback.
    fn network(&mut self, out: &mut Vec<Act>, cfg: &Cfg, st: &State) {
        let n = &mut self.net;
        let iface = st.net.iface.clone();
        // validLocalIP: link-local IPv6 doesn't count.
        let local = st.net.ip.clone().filter(|a| !a.is_empty() && !a.starts_with("fe80::"));
        let public = st.conn.public_ip.clone();
        let wifi = st.net.wifi.as_ref().and_then(|w| w.ssid.clone());
        for (i, (slot, v)) in [(&mut n.iface, &iface), (&mut n.local, &local), (&mut n.public, &public), (&mut n.wifi, &wifi)].into_iter().enumerate() {
            if !n.init[i] && v.is_some() {
                *slot = v.clone();
                n.init[i] = true;
            }
        }
        let show = |out: &mut Vec<Act>, id: &str, title: &str, sub: Option<String>| {
            out.push(Act::Show { id: format!("Network_{id}"), title: title.into(), subtitle: sub })
        };
        if cfg.net_iface && iface.is_some() && iface != n.iface {
            show(out, "interface", "Network interface changed", None);
            n.iface = iface;
        }
        if cfg.net_local {
            if local.is_some() && local != n.local {
                n.local_n += 1;
                if n.local_n >= 3 {
                    let mut sub = format!("New IP: {}", local.as_deref().unwrap_or_default());
                    if let Some(prev) = &n.local {
                        sub = format!("Previous IP: {prev}\n{sub}");
                    }
                    show(out, "localIP", "Local IP changed", Some(sub));
                    n.local = local;
                    n.local_n = 0;
                }
            } else if local == n.local {
                n.local_n = 0;
            }
        }
        if cfg.net_public {
            if public != n.public {
                n.public_n += 1;
                if n.public_n >= 3 {
                    let lines: Vec<String> =
                        [n.public.as_ref().map(|p| format!("Previous IP: {p}")), public.as_ref().map(|p| format!("New IP: {p}"))].into_iter().flatten().collect();
                    show(out, "publicIP", "Public IP changed", Some(lines.join("\n")));
                    n.public = public;
                    n.public_n = 0;
                }
            } else {
                n.public_n = 0;
            }
        }
        if cfg.net_wifi && wifi.is_some() {
            if wifi != n.wifi {
                show(out, "wifi", "WiFi network changed", None);
            }
            n.wifi = wifi;
        }
    }

    /// Stats connectivityCallback: `threshold` consecutive probes disagreeing
    /// with the last known state.
    fn connectivity(&mut self, out: &mut Vec<Act>, threshold: u32, online: bool) {
        let n = &mut self.net;
        let Some(prev) = n.conn else {
            n.conn = Some(online);
            return;
        };
        n.conn_n = if prev != online { n.conn_n + 1 } else { 0 };
        if n.conn_n >= threshold {
            let title = if online { "Internet connection established" } else { "Internet connection lost" };
            out.push(Act::Show { id: "Network_connection".into(), title: title.into(), subtitle: None });
            n.conn = Some(online);
            n.conn_n = 0;
        }
    }
}

/// Deliver `acts` (collector thread; UNUserNotificationCenter is thread-safe).
pub fn post(acts: Vec<Act>) {
    if !acts.is_empty() {
        un::post(acts);
    }
}

/// UNUserNotificationCenter through the Objective-C runtime. It only works from
/// an .app bundle (it raises otherwise), so outside one each call logs once and
/// does nothing.
mod un {
    use super::Act;
    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2::msg_send;
    use objc2_foundation::{NSArray, NSBundle, NSString};
    use std::sync::OnceLock;

    #[link(name = "UserNotifications", kind = "framework")]
    extern "C" {}

    fn center() -> Option<Retained<AnyObject>> {
        static BUNDLED: OnceLock<bool> = OnceLock::new();
        let ok = *BUNDLED.get_or_init(|| {
            let b = NSBundle::mainBundle();
            let ok = b.bundleIdentifier().is_some() && b.bundlePath().to_string().ends_with(".app");
            if !ok {
                eprintln!("notifications: not running from Veyra.app, notifications are logged here instead");
            }
            ok
        });
        if !ok {
            return None;
        }
        let cls = AnyClass::get(c"UNUserNotificationCenter")?;
        unsafe { msg_send![cls, currentNotificationCenter] }
    }

    pub fn request() {
        let Some(c) = center() else { return };
        let done = RcBlock::new(|_granted: Bool, _err: *mut AnyObject| {});
        // UNAuthorizationOptionSound (2) | UNAuthorizationOptionAlert (4), as Stats.
        let _: () = unsafe { msg_send![&*c, requestAuthorizationWithOptions: 6usize, completionHandler: &*done] };
    }

    pub fn post(acts: Vec<Act>) {
        let Some(c) = center() else {
            for a in acts {
                if let Act::Show { title, subtitle, .. } = a {
                    eprintln!("notification: {title}: {}", subtitle.unwrap_or_default());
                }
            }
            return;
        };
        for a in acts {
            match a {
                Act::Remove(id) => {
                    let ids = NSArray::from_retained_slice(&[ident(&id)]);
                    let _: () = unsafe { msg_send![&*c, removeDeliveredNotificationsWithIdentifiers: &*ids] };
                }
                Act::Show { id, title, subtitle } => {
                    let Some(req) = build(&id, &title, subtitle.as_deref()) else { continue };
                    let done = RcBlock::new(|err: *mut AnyObject| {
                        if !err.is_null() {
                            eprintln!("notification: delivery failed");
                        }
                    });
                    let _: () = unsafe { msg_send![&*c, addNotificationRequest: &*req, withCompletionHandler: &*done] };
                }
            }
        }
    }

    /// Delivered-notification identifier (Stats: "Stats_<module>_<id>").
    fn ident(id: &str) -> Retained<NSString> {
        NSString::from_str(&format!("Veyra_{id}"))
    }

    /// UNNotificationRequest with the default sound, delivered immediately.
    pub(super) fn build(id: &str, title: &str, subtitle: Option<&str>) -> Option<Retained<AnyObject>> {
        let content_cls = AnyClass::get(c"UNMutableNotificationContent")?;
        let sound_cls = AnyClass::get(c"UNNotificationSound")?;
        let req_cls = AnyClass::get(c"UNNotificationRequest")?;
        unsafe {
            let content: Retained<AnyObject> = msg_send![content_cls, new];
            let _: () = msg_send![&*content, setTitle: &*NSString::from_str(title)];
            if let Some(s) = subtitle {
                let _: () = msg_send![&*content, setSubtitle: &*NSString::from_str(s)];
            }
            let sound: Retained<AnyObject> = msg_send![sound_cls, defaultSound];
            let _: () = msg_send![&*content, setSound: &*sound];
            msg_send![req_cls, requestWithIdentifier: &*ident(id), content: &*content, trigger: std::ptr::null::<AnyObject>()]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collect::bluetooth::BtDevice;
    use crate::collect::sensors::{Group, Sensor};

    const ALL: [bool; crate::engine::NMOD] = [true; crate::engine::NMOD];

    fn shows(acts: &[Act]) -> Vec<(&str, &str)> {
        acts.iter()
            .filter_map(|a| match a {
                Act::Show { title, subtitle, .. } => Some((title.as_str(), subtitle.as_deref().unwrap_or(""))),
                _ => None,
            })
            .collect()
    }

    fn cpu(n: &mut Notify, total: f32) -> Vec<Act> {
        let mut st = State::default();
        st.cpu.total = total;
        n.check(Coll::Cpu, &ALL, &st)
    }

    #[test]
    fn fires_once_after_two_samples_and_rearms_below() {
        let mut n = Notify::default();
        n.cfg.cpu[0] = Some(0.75);
        assert!(cpu(&mut n, 0.80).is_empty(), "one sample is not enough");
        assert_eq!(shows(&cpu(&mut n, 0.80)), [("CPU usage threshold", "Total load: 80%")]);
        assert!(cpu(&mut n, 0.95).is_empty(), "already delivered");
        assert!(cpu(&mut n, 0.75).is_empty(), "equal is still past, no re-arm");
        assert_eq!(cpu(&mut n, 0.50), [Act::Remove("CPU_totalUsage".into())]);
        assert!(cpu(&mut n, 0.90).is_empty());
        assert_eq!(shows(&cpu(&mut n, 0.90)).len(), 1, "re-armed");
    }

    #[test]
    fn a_dip_resets_the_streak() {
        let mut n = Notify::default();
        n.cfg.cpu[0] = Some(0.75);
        cpu(&mut n, 0.9);
        cpu(&mut n, 0.1);
        assert!(cpu(&mut n, 0.9).is_empty());
    }

    #[test]
    fn disabled_threshold_or_hidden_module_is_silent() {
        let mut n = Notify::default();
        for _ in 0..3 {
            assert!(cpu(&mut n, 1.0).is_empty());
        }
        n.cfg.cpu[0] = Some(0.5);
        let mut st = State::default();
        st.cpu.total = 1.0;
        let hidden = [false; crate::engine::NMOD];
        for _ in 0..3 {
            assert!(n.check(Coll::Cpu, &hidden, &st).is_empty());
        }
    }

    #[test]
    fn free_memory_fires_below() {
        let mut n = Notify::default();
        n.cfg.mem_free = Some(0.20);
        let mut st = State::default();
        st.mem.total = 100;
        st.mem.used = 85;
        st.mem.free = 15;
        n.check(Coll::Memory, &ALL, &st);
        assert_eq!(shows(&n.check(Coll::Memory, &ALL, &st)), [("RAM utilization threshold", "Free RAM is 15%")]);
    }

    #[test]
    fn low_battery_and_charger_hides_it() {
        let mut n = Notify::default();
        n.cfg.bat_low = Some(0.20);
        let mut st = State::default();
        st.bat.present = true;
        st.bat.percent = 10.0;
        st.bat.minutes = Some(65);
        n.check(Coll::Battery, &ALL, &st);
        assert_eq!(shows(&n.check(Coll::Battery, &ALL, &st)), [("Low battery", "10% remaining (1h 05min)")]);
        st.bat.external = true;
        st.bat.charging = true;
        assert_eq!(n.check(Coll::Battery, &ALL, &st), [Act::Remove("Battery_low".into())]);
    }

    #[test]
    fn high_battery_only_while_charging() {
        let mut n = Notify::default();
        n.cfg.bat_high = Some(0.80);
        let mut st = State::default();
        st.bat.present = true;
        st.bat.percent = 85.0;
        for _ in 0..3 {
            assert!(n.check(Coll::Battery, &ALL, &st).is_empty(), "discharging");
        }
        st.bat.charging = true;
        st.bat.external = true;
        n.check(Coll::Battery, &ALL, &st);
        assert_eq!(shows(&n.check(Coll::Battery, &ALL, &st)), [("High battery", "15% to full charge")]);
    }

    #[test]
    fn sensor_and_bluetooth_lists() {
        let mut n = Notify::default();
        n.cfg.sensors = vec![("Tp01".into(), 80.0)];
        n.cfg.bt = vec![("Mouse".into(), 0.10)];
        let mut st = State::default();
        st.sensors.temps = vec![Sensor { key: "Tp01".into(), group: Group::Cpu, value: 91.0 }];
        st.bt.devices = vec![BtDevice { name: "Mouse".into(), connected: true, battery: Some(5) }];
        n.check(Coll::Sensors, &ALL, &st);
        assert_eq!(shows(&n.check(Coll::Sensors, &ALL, &st)), [("Sensor threshold", "CPU Tp01: 91°C")]);
        n.check(Coll::Bluetooth, &ALL, &st);
        assert_eq!(shows(&n.check(Coll::Bluetooth, &ALL, &st)), [("Bluetooth threshold", "Mouse: 5%")]);
    }

    #[test]
    fn network_changes() {
        let mut n = Notify::default();
        n.cfg.net_iface = true;
        n.cfg.net_local = true;
        let mut st = State::default();
        st.net.iface = Some("en0".into());
        st.net.ip = Some("10.0.0.2".into());
        assert!(n.check(Coll::Network, &ALL, &st).is_empty(), "first sample only records");
        st.net.iface = Some("en1".into());
        st.net.ip = Some("10.0.0.9".into());
        assert_eq!(shows(&n.check(Coll::Network, &ALL, &st)), [("Network interface changed", "")]);
        assert!(n.check(Coll::Network, &ALL, &st).is_empty(), "local IP needs 3 samples");
        assert_eq!(shows(&n.check(Coll::Network, &ALL, &st)), [("Local IP changed", "Previous IP: 10.0.0.2\nNew IP: 10.0.0.9")]);
    }

    #[test]
    fn connection_lost_after_threshold_probes() {
        let mut n = Notify::default();
        n.cfg.net_status = Some(2);
        let mut st = State::default();
        st.conn.probed = true;
        st.conn.online = true;
        assert!(n.check(Coll::Connectivity, &ALL, &st).is_empty());
        st.conn.online = false;
        assert!(n.check(Coll::Connectivity, &ALL, &st).is_empty());
        assert_eq!(shows(&n.check(Coll::Connectivity, &ALL, &st)), [("Internet connection lost", "")]);
        assert!(n.check(Coll::Connectivity, &ALL, &st).is_empty());
    }

    #[test]
    fn notification_request_builds() {
        // Content and request need no app bundle (only the center does);
        // debug builds check the message signatures.
        let req = un::build("CPU_totalUsage", "CPU usage threshold", Some("Total load: 80%")).expect("request");
        let id: objc2::rc::Retained<objc2_foundation::NSString> = unsafe { objc2::msg_send![&*req, identifier] };
        assert_eq!(id.to_string(), "Veyra_CPU_totalUsage");
    }

    #[test]
    fn defaults_are_disabled_and_lists_parse() {
        let mut p = Prefs::in_memory();
        assert!(!Cfg::from_prefs(&p).any());
        p.set("cpu.n.user", 1);
        p.set_list("sensors.notify", vec!["Tp01:80".into(), "bad".into(), "Tg0D:0".into()]);
        let c = Cfg::from_prefs(&p);
        assert_eq!(c.cpu[2], Some(0.75));
        assert_eq!(c.sensors, vec![("Tp01".to_string(), 80.0)]);
    }
}
