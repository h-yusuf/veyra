//! Central metrics engine: one background thread schedules every collector at
//! its own interval, sleeps on a condition variable until the next one is due
//! (no busy polling), skips collectors nothing currently needs, pauses during
//! system sleep and slows down in Low Power Mode.

use crate::collect::{
    battery::{self, BatSnap},
    bluetooth::{self, BtSnap},
    cpu::{CpuCollector, CpuSnap},
    gpu::{GpuCollector, GpuSnap},
    memory::{MemCollector, MemSnap},
    netextra::{ConnSnap, NetProc, NetTop, Probe},
    network::{NetCollector, NetSnap},
    process::{ProcCollector, ProcSnap},
    sensors::{Group, SensorCollector, SensorSnap},
    storage::{DiskIoCollector, DiskSnap, VolumeCollector},
};
use crate::ffi;
use crate::history::Ring;
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Module {
    Cpu,
    Gpu,
    Memory,
    Network,
    Storage,
    Sensors,
    Battery,
    Bluetooth,
    /// No collector: the time is read when drawn (see `clock`).
    Clock,
}

pub const NMOD: usize = 9;
pub const MODULES: [Module; NMOD] = [
    Module::Cpu,
    Module::Gpu,
    Module::Memory,
    Module::Network,
    Module::Storage,
    Module::Sensors,
    Module::Battery,
    Module::Bluetooth,
    Module::Clock,
];

impl Module {
    pub fn key(self) -> &'static str {
        match self {
            Module::Cpu => "cpu",
            Module::Gpu => "gpu",
            Module::Memory => "memory",
            Module::Network => "network",
            Module::Storage => "storage",
            Module::Sensors => "sensors",
            Module::Battery => "battery",
            Module::Bluetooth => "bluetooth",
            Module::Clock => "clock",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Module::Cpu => "CPU",
            Module::Gpu => "GPU",
            Module::Memory => "Memory",
            Module::Network => "Network",
            Module::Storage => "Storage",
            Module::Sensors => "Sensors",
            Module::Battery => "Battery",
            Module::Bluetooth => "Bluetooth",
            Module::Clock => "Clock",
        }
    }
    pub fn index(self) -> usize {
        MODULES.iter().position(|m| *m == self).unwrap()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Coll {
    Cpu,
    Gpu,
    Memory,
    Network,
    DiskIo,
    Volumes,
    Sensors,
    Battery,
    Bluetooth,
    Processes,
    Connectivity,
    Diagnostics,
}
pub const NCOLL: usize = 12;
pub const COLLS: [Coll; NCOLL] = [
    Coll::Cpu,
    Coll::Gpu,
    Coll::Memory,
    Coll::Network,
    Coll::DiskIo,
    Coll::Volumes,
    Coll::Sensors,
    Coll::Battery,
    Coll::Bluetooth,
    Coll::Processes,
    Coll::Connectivity,
    Coll::Diagnostics,
];
impl Coll {
    pub fn name(self) -> &'static str {
        match self {
            Coll::Cpu => "CPU",
            Coll::Gpu => "GPU",
            Coll::Memory => "Memory",
            Coll::Network => "Network",
            Coll::DiskIo => "Disk I/O",
            Coll::Volumes => "Volumes",
            Coll::Sensors => "Sensors",
            Coll::Battery => "Battery",
            Coll::Bluetooth => "Bluetooth",
            Coll::Processes => "Processes",
            Coll::Connectivity => "Internet",
            Coll::Diagnostics => "Self",
        }
    }
}

#[derive(Clone, Default)]
pub struct Hardware {
    pub model: String,
    pub chip: String,
    pub marketing: Option<String>,
    pub perf: Vec<bool>,
    pub logical: usize,
    pub memsize: u64,
    pub has_battery: bool,
    pub os: String,
}

impl Hardware {
    pub fn detect() -> Self {
        let perf = crate::collect::cpu::core_types();
        let marketing = unsafe {
            let e = ffi::IORegistryEntryFromPath(0, c"IODeviceTree:/product".as_ptr());
            let name = (e != 0).then(|| ffi::props(e)).flatten().and_then(|p| ffi::get_str(&p, "product-name"));
            if e != 0 {
                ffi::IOObjectRelease(e);
            }
            name
        };
        let os = objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersionString().to_string();
        Hardware {
            model: ffi::sysctl_string("hw.model").unwrap_or_default(),
            chip: ffi::sysctl_string("machdep.cpu.brand_string").unwrap_or_default(),
            marketing,
            logical: ffi::sysctl_u64("hw.logicalcpu").unwrap_or(perf.len() as u64) as usize,
            perf,
            memsize: ffi::sysctl_u64("hw.memsize").unwrap_or(0),
            has_battery: battery::sample().present,
            os,
        }
    }
    pub fn p_cores(&self) -> usize {
        self.perf.iter().filter(|p| **p).count()
    }
    pub fn e_cores(&self) -> usize {
        self.perf.iter().filter(|p| !**p).count()
    }
}

#[derive(Clone, Default)]
pub struct Hist {
    pub cpu: Ring,
    pub gpu: Ring,
    pub mem: Ring,
    pub net_rx: Ring,
    pub net_tx: Ring,
    pub disk_r: Ring,
    pub disk_w: Ring,
    pub temp: Ring,
}

impl Hist {
    fn new(n: usize) -> Self {
        let r = || Ring::new(n);
        Hist { cpu: r(), gpu: r(), mem: r(), net_rx: r(), net_tx: r(), disk_r: r(), disk_w: r(), temp: r() }
    }
    fn set_cap(&mut self, n: usize) {
        for r in [&mut self.cpu, &mut self.gpu, &mut self.mem, &mut self.net_rx, &mut self.net_tx, &mut self.disk_r, &mut self.disk_w, &mut self.temp] {
            r.set_cap(n);
        }
    }
}

#[derive(Clone, Default)]
pub struct Diag {
    pub app_cpu: f32,
    pub app_mem: u64,
    pub sample_us: [f32; NCOLL],
    pub samples: [u64; NCOLL],
    pub active: [bool; NCOLL],
    pub low_power: bool,
    pub paused: bool,
    pub wakeups: u64,
}

#[derive(Clone, Default)]
pub struct State {
    pub hw: Hardware,
    pub cpu: CpuSnap,
    pub gpu: GpuSnap,
    pub mem: MemSnap,
    pub net: NetSnap,
    pub disk: DiskSnap,
    pub bat: BatSnap,
    pub sensors: SensorSnap,
    pub bt: BtSnap,
    pub procs: ProcSnap,
    pub conn: ConnSnap,
    pub netprocs: Vec<NetProc>,
    pub h: Hist,
    pub diag: Diag,
    /// Incremented on every stored sample; lets the UI skip redundant redraws.
    pub seq: u64,
}

impl State {
    pub fn cpu_temp(&self) -> Option<f64> {
        self.sensors.avg(Group::Cpu)
    }
    pub fn battery_temp(&self) -> Option<f64> {
        self.bat.temp_c.or_else(|| self.sensors.avg(Group::Battery))
    }
}

#[derive(Clone)]
pub struct Control {
    pub show: [bool; NMOD],
    pub intervals_ms: [u32; NMOD],
    pub popover: Option<Module>,
    /// Module whose live overview the Settings window shows.
    pub viewing: Option<Module>,
    pub settings_open: bool,
    pub top_n: usize,
    pub net_top: usize,
    pub net_check: bool,
    pub public_ip: bool,
    pub history: usize,
    pub paused: bool,
    /// Paused from Settings (Stats "Pause the Stats"); persists, unlike `paused` (sleep).
    pub stopped: bool,
    /// "Update interval for top processes" per module, ms (0 = follow the CPU interval).
    pub top_ms: [u32; NMOD],
    /// RAM "Combined processes".
    pub combined: bool,
    pub smart: bool,
    pub smart_ms: u32,
    /// Internet check interval, ms.
    pub check_ms: u32,
    /// "Auto-refresh public IP address", hours (0 = never).
    pub ip_refresh_h: u32,
    pub lowpower_reduce: bool,
    pub fast: bool,
    pub gen: u64,
}

pub struct Shared {
    state: Mutex<State>,
    ctl: Mutex<Control>,
    cv: Condvar,
}

static SHARED: OnceLock<Shared> = OnceLock::new();

pub fn state() -> MutexGuard<'static, State> {
    SHARED.get().expect("engine not started").state.lock().unwrap_or_else(|e| e.into_inner())
}

/// Change what the engine collects and wake it so the change applies now.
pub fn update(f: impl FnOnce(&mut Control)) {
    let sh = SHARED.get().expect("engine not started");
    let mut g = sh.ctl.lock().unwrap_or_else(|e| e.into_inner());
    f(&mut g);
    g.gen += 1;
    drop(g);
    sh.cv.notify_all();
}

impl Control {
    /// Module shown live: the open popover, else the Settings overview.
    fn pop(&self) -> Option<Module> {
        self.popover.or(self.viewing)
    }
    fn shown(&self, m: Module) -> bool {
        self.show[m.index()] || self.pop() == Some(m)
    }
    fn needs(&self, c: Coll, hw: &Hardware) -> bool {
        use Module as M;
        match c {
            Coll::Cpu => self.shown(M::Cpu),
            Coll::Gpu => self.shown(M::Gpu),
            Coll::Memory => self.shown(M::Memory),
            Coll::Network => self.shown(M::Network),
            Coll::DiskIo | Coll::Volumes => self.shown(M::Storage),
            Coll::Sensors => {
                self.shown(M::Sensors)
                    || self.settings_open
                    || matches!(self.pop(), Some(M::Cpu | M::Gpu | M::Storage | M::Battery))
            }
            Coll::Battery => hw.has_battery && self.shown(M::Battery),
            Coll::Bluetooth => self.shown(M::Bluetooth),
            Coll::Processes => self.top_n > 0 && matches!(self.pop(), Some(M::Cpu | M::Memory | M::Storage)),
            Coll::Connectivity => self.net_check && self.shown(M::Network),
            Coll::Diagnostics => true,
        }
    }
    fn interval(&self, c: Coll, low_power: bool) -> Duration {
        let iv = |m: Module| self.intervals_ms[m.index()];
        let ms = match c {
            Coll::Cpu => iv(Module::Cpu),
            Coll::Gpu => iv(Module::Gpu),
            Coll::Memory => iv(Module::Memory),
            Coll::Network => iv(Module::Network),
            Coll::DiskIo => (iv(Module::Storage) / 5).max(1000),
            Coll::Volumes => iv(Module::Storage),
            Coll::Sensors => iv(Module::Sensors),
            Coll::Battery => iv(Module::Battery),
            Coll::Bluetooth => iv(Module::Bluetooth),
            Coll::Processes => match self.pop().map(|m| self.top_ms[m.index()]) {
                Some(ms) if ms > 0 => ms,
                _ => iv(Module::Cpu).max(2000),
            },
            // Internet probe, one grid cell per probe: the check interval (5 s
            // default), at most the network interval while the Network popover is open.
            Coll::Connectivity => {
                if self.pop() == Some(Module::Network) { iv(Module::Network).max(1000).min(self.check_ms) } else { self.check_ms }
            }
            Coll::Diagnostics => 2000,
        };
        let ms = if self.fast && c != Coll::Bluetooth { 250 } else { ms.max(250) };
        let scale = if low_power && self.lowpower_reduce { 2 } else { 1 };
        Duration::from_millis(ms as u64 * scale)
    }
}

struct Collectors {
    cpu: CpuCollector,
    gpu: GpuCollector,
    volumes: VolumeCollector,
    mem: MemCollector,
    net: NetCollector,
    disk: DiskIoCollector,
    sensors: SensorCollector,
    procs: ProcCollector,
    probe: Probe,
    nettop: NetTop,
    self_cpu: Option<(Instant, f64)>,
    smart: Option<crate::collect::smart::Smart>,
    smart_at: Option<Instant>,
}

fn self_cpu_secs() -> f64 {
    let mut ru: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut ru) };
    let tv = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 / 1e6;
    tv(ru.ru_utime) + tv(ru.ru_stime)
}

impl Collectors {
    fn run(&mut self, c: Coll, ctl: &Control) {
        let top_n = ctl.top_n;
        match c {
            Coll::Cpu => {
                let s = self.cpu.sample();
                let mut st = state();
                st.h.cpu.push(s.total);
                st.cpu = s;
            }
            Coll::Gpu => {
                let s = self.gpu.sample();
                let mut st = state();
                st.h.gpu.push(s.util);
                st.gpu = s;
            }
            Coll::Memory => {
                let s = self.mem.sample();
                let mut st = state();
                st.h.mem.push(if s.total > 0 { s.used as f32 / s.total as f32 } else { 0.0 });
                st.mem = s;
            }
            Coll::Network => {
                let s = self.net.sample();
                // Per-process traffic only while the Network popover is open (and in checks).
                let want = (ctl.pop() == Some(Module::Network) || ctl.fast) && ctl.net_top > 0;
                self.nettop.poll(want);
                let top = if want { self.nettop.top(ctl.net_top) } else { Vec::new() };
                let mut st = state();
                st.netprocs = top;
                st.h.net_rx.push(s.rx_rate as f32);
                st.h.net_tx.push(s.tx_rate as f32);
                st.net = s;
            }
            Coll::DiskIo => {
                let (r, w, rt, wt) = self.disk.sample();
                let mut st = state();
                st.h.disk_r.push(r as f32);
                st.h.disk_w.push(w as f32);
                st.disk.read_rate = r;
                st.disk.write_rate = w;
                st.disk.read_total = rt;
                st.disk.write_total = wt;
            }
            Coll::Volumes => {
                let v = self.volumes.sample();
                // SMART at its own interval (Stats Disk_updateSMARTInterval, 30 s default).
                if !ctl.smart {
                    self.smart = None;
                    self.smart_at = None;
                } else if self.smart_at.is_none_or(|t| t.elapsed() >= Duration::from_millis(ctl.smart_ms as u64)) {
                    self.smart_at = Some(Instant::now());
                    self.smart = crate::collect::smart::root_bsd().and_then(|b| crate::collect::smart::read(&b));
                }
                let mut st = state();
                st.disk.volumes = v;
                st.disk.smart = self.smart;
            }
            Coll::Sensors => {
                // Unclassified sensors are only read while the Sensors panel is open.
                let s = self.sensors.sample(ctl.pop() == Some(Module::Sensors));
                let mut st = state();
                if let Some(t) = s.avg(Group::Cpu) {
                    st.h.temp.push(t as f32);
                }
                st.sensors = s;
            }
            Coll::Battery => {
                let b = battery::sample();
                state().bat = b;
            }
            Coll::Bluetooth => {
                let b = bluetooth::sample();
                state().bt = b;
            }
            Coll::Processes => {
                let p = self.procs.sample(top_n, ctl.combined);
                state().procs = p;
            }
            Coll::Connectivity => {
                let (route, ip) = {
                    let st = state();
                    (st.net.iface.is_some(), st.net.ip.clone())
                };
                let c = self.probe.sample(route, ctl.public_ip, ip.as_deref(), ctl.ip_refresh_h);
                state().conn = c;
            }
            Coll::Diagnostics => {
                let now = Instant::now();
                let cpu = self_cpu_secs();
                let pct = match self.self_cpu {
                    Some((t0, c0)) => ((cpu - c0) / now.duration_since(t0).as_secs_f64() * 100.0) as f32,
                    None => 0.0,
                };
                self.self_cpu = Some((now, cpu));
                let mem = ffi::rusage(std::process::id() as i32).map(|r| r.phys_footprint).unwrap_or(0);
                let mut st = state();
                st.diag.app_cpu = pct.max(0.0);
                st.diag.app_mem = mem;
                // VEYRA_DIAG=1 prints the diagnostics panel to stderr (for measurements).
                if std::env::var_os("VEYRA_DIAG").is_some() {
                    let d = &st.diag;
                    let per: Vec<String> = COLLS
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| d.active[*i])
                        .map(|(i, c)| format!("{}={:.0}us", c.name(), d.sample_us[i]))
                        .collect();
                    eprintln!("cpu={:.2}% mem={}KB {}", d.app_cpu, d.app_mem / 1024, per.join(" "));
                }
            }
        }
    }
}

fn low_power_enabled() -> bool {
    objc2_foundation::NSProcessInfo::processInfo().isLowPowerModeEnabled()
}

pub fn start(hw: Hardware, ctl: Control) {
    let retention_days = crate::prefs::lock().get("history.retention_days").clamp(1, 7) as usize;
    let mut hist = Hist::new(ctl.history.max(retention_days * 1440));
    let persistent = crate::history::Persistent::new(retention_days as u64, !ctl.fast);
    for sample in persistent.load() {
        hist.cpu.push(sample.values[0]);
        hist.gpu.push(sample.values[1]);
        hist.mem.push(sample.values[2]);
        hist.net_rx.push(sample.values[3]);
        hist.net_tx.push(sample.values[4]);
        hist.disk_r.push(sample.values[5]);
        hist.disk_w.push(sample.values[6]);
        hist.temp.push(sample.values[7]);
    }
    let perf = hw.perf.clone();
    let st = State { hw, h: hist, ..Default::default() };
    let _ = SHARED.set(Shared { state: Mutex::new(st), ctl: Mutex::new(ctl), cv: Condvar::new() });
    std::thread::Builder::new()
        .name("veyra-collector".into())
        .spawn(move || run_loop(perf, persistent))
        .expect("spawn collector thread");
}

fn run_loop(perf: Vec<bool>, mut persistent: crate::history::Persistent) {
    let sh = SHARED.get().unwrap();
    let mut cols = Collectors {
        cpu: CpuCollector::new(perf),
        gpu: GpuCollector::new(),
        volumes: VolumeCollector::new(),
        mem: MemCollector::new(),
        net: NetCollector::new(),
        disk: DiskIoCollector::new(),
        sensors: SensorCollector::new(),
        procs: ProcCollector::new(),
        probe: Probe::new(),
        nettop: NetTop::new(),
        self_cpu: None,
        smart: None,
        smart_at: None,
    };
    let hw = state().hw.clone();
    let mut next = [Instant::now(); NCOLL];
    let mut low_power = low_power_enabled();
    let mut lp_checked = Instant::now();
    let mut history = 0usize;
    let mut retention_days = 0usize;
    let mut notify = crate::notify::Notify::default();
    let mut last_history_write = std::time::SystemTime::UNIX_EPOCH;
    loop {
        objc2::rc::autoreleasepool(|_| {
            // Sleep: block until woken, then resample everything fresh.
            let ctl = {
                let mut g = sh.ctl.lock().unwrap_or_else(|e| e.into_inner());
                if g.paused || g.stopped {
                    cols.nettop.poll(false);
                    state().diag.paused = true;
                    while g.paused || g.stopped {
                        g = sh.cv.wait(g).unwrap_or_else(|e| e.into_inner());
                    }
                    state().diag.paused = false;
                    next = [Instant::now(); NCOLL];
                    cols.procs.reset();
                }
                g.clone()
            };
            notify.sync(ctl.gen);
            if lp_checked.elapsed() > Duration::from_secs(10) {
                low_power = low_power_enabled();
                lp_checked = Instant::now();
            }
            if ctl.history != history {
                history = ctl.history;
            }
            let selected_retention = crate::prefs::lock().get("history.retention_days").clamp(1, 7) as usize;
            if selected_retention != retention_days {
                retention_days = selected_retention;
                persistent.set_retention_days(retention_days as u64);
            }
            state().h.set_cap(history.max(retention_days * 1440));
            let now = Instant::now();
            let mut wake = now + Duration::from_secs(60);
            let mut active = [false; NCOLL];
            for (i, c) in COLLS.iter().enumerate() {
                if !ctl.needs(*c, &hw) {
                    next[i] = now;
                    if *c == Coll::Processes {
                        cols.procs.reset();
                    }
                    continue;
                }
                active[i] = true;
                if now >= next[i] {
                    let t0 = Instant::now();
                    cols.run(*c, &ctl);
                    let us = t0.elapsed().as_secs_f32() * 1e6;
                    let mut st = state();
                    let d = &mut st.diag;
                    d.sample_us[i] = if d.samples[i] == 0 { us } else { d.sample_us[i] * 0.8 + us * 0.2 };
                    d.samples[i] += 1;
                    st.seq += 1;
                    let acts = notify.check(*c, &ctl.show, &st);
                    drop(st);
                    crate::notify::post(acts);
                    next[i] = now + ctl.interval(*c, low_power);
                }
                wake = wake.min(next[i]);
            }
            {
                let mut st = state();
                let now = std::time::SystemTime::now();
                if st.seq > 0 && now.duration_since(last_history_write).is_ok_and(|elapsed| elapsed >= Duration::from_secs(60)) {
                    let latest = |ring: &Ring| ring.last().unwrap_or(0.0);
                    persistent.append(crate::history::Sample {
                        timestamp: now.duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs(),
                        values: [latest(&st.h.cpu), latest(&st.h.gpu), latest(&st.h.mem), latest(&st.h.net_rx), latest(&st.h.net_tx), latest(&st.h.disk_r), latest(&st.h.disk_w), latest(&st.h.temp)],
                    });
                    last_history_write = now;
                }
                st.diag.active = active;
                st.diag.low_power = low_power;
                st.diag.wakeups += 1;
            }
            let g = sh.ctl.lock().unwrap_or_else(|e| e.into_inner());
            let dur = wake.saturating_duration_since(Instant::now());
            if !dur.is_zero() && g.gen == ctl.gen {
                let _ = sh.cv.wait_timeout(g, dur);
            }
        });
    }
}
