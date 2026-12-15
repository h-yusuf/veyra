//! Network extras for the Network popover: link details (MAC, up/down),
//! an internet reachability probe (latency, jitter, connectivity history),
//! an opt-in public IP lookup and per-process traffic.
//!
//! Network traffic this module causes, and only while it is enabled:
//! * probe: one TCP handshake to 1.1.1.1:443 (no payload) per interval;
//! * public IP (off by default): one plain HTTP GET to ipinfo.io every 10 min.
//!
//! Per-process traffic has no public API, so a one-shot `nettop` snapshot is
//! taken every 2 s, only while the Network popover is open.

use std::collections::VecDeque;
use std::ffi::CStr;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const CONN_SLOTS: usize = 90;
const PROBE_TARGET: ([u8; 4], u16) = ([1, 1, 1, 1], 443);
const PROBE_TIMEOUT: Duration = Duration::from_millis(900);

/// Hardware address and administrative state of an interface.
/// getifaddrs masks link addresses (02:00:00:00:00:00) for normal apps, so the
/// address comes from the interface's IOKit controller (IOMACAddress), cached.
pub fn link_info(iface: &str) -> (Option<String>, bool) {
    let mut up = false;
    unsafe {
        let mut ifa: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut ifa) == 0 {
            let mut p = ifa;
            while !p.is_null() {
                let a = &*p;
                if CStr::from_ptr(a.ifa_name).to_bytes() == iface.as_bytes() {
                    up |= a.ifa_flags & (libc::IFF_UP as u32) != 0 && a.ifa_flags & (libc::IFF_RUNNING as u32) != 0;
                }
                p = a.ifa_next;
            }
            libc::freeifaddrs(ifa);
        }
    }
    static MACS: std::sync::OnceLock<Mutex<std::collections::HashMap<String, Option<String>>>> = std::sync::OnceLock::new();
    let cache = MACS.get_or_init(Default::default);
    let mac = cache.lock().unwrap_or_else(|e| e.into_inner()).entry(iface.to_string()).or_insert_with(|| hw_mac(iface)).clone();
    (mac, up)
}

fn hw_mac(iface: &str) -> Option<String> {
    use crate::ffi;
    let mut found = None;
    ffi::each_service("IOEthernetInterface", |s| {
        if found.is_some() || ffi::props(s).and_then(|d| ffi::get_str(&d, "BSD Name")).as_deref() != Some(iface) {
            return;
        }
        let mut parent = 0u32;
        if unsafe { ffi::IORegistryEntryGetParentEntry(s, c"IOService".as_ptr(), &mut parent) } != 0 || parent == 0 {
            return;
        }
        if let Some(d) = ffi::props(parent) {
            if let Some(data) = ffi::get(&d, "IOMACAddress").and_then(|o| ffi::cast::<objc2_foundation::NSData>(&o).map(|d| d.to_vec())) {
                if data.len() == 6 {
                    found = Some(data.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(":"));
                }
            }
        }
        unsafe { ffi::IOObjectRelease(parent) };
    });
    found
}

#[derive(Clone, Default)]
pub struct ConnSnap {
    pub probed: bool,
    pub online: bool,
    pub latency_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    /// Oldest first; true = reachable.
    pub history: VecDeque<bool>,
    pub public_ip: Option<String>,
    pub country: Option<String>,
}

pub struct Probe {
    snap: ConnSnap,
    lat: VecDeque<f64>,
    public: Arc<Mutex<(Option<String>, Option<String>)>>,
    public_at: Option<(Instant, Option<String>)>,
}

impl Probe {
    pub fn new() -> Self {
        Probe { snap: ConnSnap::default(), lat: VecDeque::new(), public: Arc::default(), public_at: None }
    }

    /// `has_route` false = no primary interface; skip the probe and record offline.
    /// ponytail: the connect runs inline on the collector thread; only a route
    /// without internet hits the 0.9 s timeout. Move to its own thread if that stalls sampling.
    /// `refresh_h`: Stats "Auto-refresh public IP address" in hours (0 = never:
    /// only on start and when the local address changes).
    pub fn sample(&mut self, has_route: bool, want_public: bool, local_ip: Option<&str>, refresh_h: u32) -> ConnSnap {
        let rtt = if has_route {
            let addr = SocketAddr::from(PROBE_TARGET);
            let t0 = Instant::now();
            TcpStream::connect_timeout(&addr, PROBE_TIMEOUT).ok().map(|_| t0.elapsed().as_secs_f64() * 1000.0)
        } else {
            None
        };
        let s = &mut self.snap;
        s.probed = true;
        s.online = rtt.is_some();
        s.history.push_back(s.online);
        while s.history.len() > CONN_SLOTS {
            s.history.pop_front();
        }
        match rtt {
            Some(ms) => {
                self.lat.push_back(ms);
                while self.lat.len() > 10 {
                    self.lat.pop_front();
                }
                s.latency_ms = Some(ms);
                s.jitter_ms = jitter(self.lat.make_contiguous());
            }
            None => {
                s.latency_ms = None;
                s.jitter_ms = None;
            }
        }
        // Public IP: opt-in, fetched when the local address changes and every `refresh_h` hours.
        if want_public && s.online {
            let every = (refresh_h > 0).then(|| Duration::from_secs(refresh_h as u64 * 3600));
            let stale = self.public_at.as_ref().is_none_or(|(t, ip)| every.is_some_and(|e| t.elapsed() > e) || ip.as_deref() != local_ip);
            if stale {
                self.public_at = Some((Instant::now(), local_ip.map(str::to_string)));
                let out = self.public.clone();
                std::thread::spawn(move || {
                    if let Some(v) = fetch_public_ip() {
                        *out.lock().unwrap_or_else(|e| e.into_inner()) = (Some(v.0), v.1);
                    }
                });
            }
            let (ip, cc) = self.public.lock().unwrap_or_else(|e| e.into_inner()).clone();
            s.public_ip = ip;
            s.country = cc;
        } else if !want_public {
            self.public_at = None;
            s.public_ip = None;
            s.country = None;
        }
        s.clone()
    }
}

/// Mean absolute difference between consecutive round trips.
fn jitter(v: &[f64]) -> Option<f64> {
    (v.len() >= 2).then(|| v.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f64>() / (v.len() - 1) as f64)
}

fn json_str(body: &str, key: &str) -> Option<String> {
    let k = format!("\"{key}\"");
    let rest = &body[body.find(&k)? + k.len()..];
    let rest = &rest[rest.find('"')? + 1..];
    Some(rest[..rest.find('"')?].to_string())
}

fn fetch_public_ip() -> Option<(String, Option<String>)> {
    let addr = ("ipinfo.io", 80).to_socket_addrs().ok()?.next()?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    s.write_all(b"GET /json HTTP/1.0\r\nHost: ipinfo.io\r\nAccept: application/json\r\nUser-Agent: Veyra\r\n\r\n").ok()?;
    let mut body = String::new();
    s.take(16 * 1024).read_to_string(&mut body).ok()?;
    let ip = json_str(&body, "ip")?;
    ip.parse::<std::net::IpAddr>().ok()?;
    Some((ip, json_str(&body, "country").filter(|c| c.len() == 2)))
}

/// Regional-indicator flag for a two-letter country code ("ID" -> 🇮🇩).
pub fn flag(cc: &str) -> String {
    cc.chars().filter(|c| c.is_ascii_alphabetic()).map(|c| char::from_u32(0x1F1E6 + (c.to_ascii_uppercase() as u32 - 'A' as u32)).unwrap_or(' ')).collect()
}

#[derive(Clone, Default)]
pub struct NetProc {
    pub name: String,
    pub path: Option<String>,
    pub rx_rate: f64,
    pub tx_rate: f64,
}

/// Per-process traffic from one-shot `nettop -L 1` snapshots (about 10 ms each),
/// taken at most every 2 s and only while wanted. A long-running `nettop`
/// costs over 100 % CPU, so it is never left streaming.
pub struct NetTop {
    prev: HashMap<i32, (u64, u64)>,
    last: Option<Instant>,
    data: Vec<NetProc>,
}

const NETTOP_EVERY: Duration = Duration::from_secs(2);

impl NetTop {
    pub fn new() -> Self {
        NetTop { prev: HashMap::new(), last: None, data: Vec::new() }
    }

    pub fn poll(&mut self, want: bool) {
        if !want {
            if self.last.is_some() {
                *self = Self::new();
            }
            return;
        }
        let now = Instant::now();
        let dt = match self.last {
            Some(t) if now.duration_since(t) < NETTOP_EVERY => return,
            // A long gap (popover was closed) would average over minutes: start fresh.
            Some(t) if now.duration_since(t) < NETTOP_EVERY * 3 => now.duration_since(t).as_secs_f64(),
            _ => 0.0,
        };
        let Ok(out) = nettop().output() else {
            return;
        };
        self.last = Some(now);
        let mut cur = HashMap::new();
        let mut list = Vec::new();
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let Some((pid, name, rx, tx)) = parse_line(line) else { continue };
            cur.insert(pid, (rx, tx));
            if dt > 0.0 {
                if let Some((prx, ptx)) = self.prev.get(&pid) {
                    let (r, t) = (rx.saturating_sub(*prx) as f64 / dt, tx.saturating_sub(*ptx) as f64 / dt);
                    list.push(describe(pid, name, r, t));
                }
            }
        }
        list.sort_by(|a, b| (b.rx_rate + b.tx_rate).total_cmp(&(a.rx_rate + a.tx_rate)).then(a.name.cmp(&b.name)));
        list.truncate(16);
        self.prev = cur;
        if dt > 0.0 {
            self.data = list;
        }
    }

    pub fn top(&self, n: usize) -> Vec<NetProc> {
        self.data.iter().take(n).cloned().collect()
    }
}

fn nettop() -> Command {
    let mut command = Command::new("/usr/bin/nettop");
    command.args(["-P", "-L", "1", "-x", "-n", "-J", "bytes_in,bytes_out"]).stdin(Stdio::null()).stderr(Stdio::null());
    command
}

/// Byte counters for one process, sampled only while the on-demand speed test runs.
pub fn process_bytes(pid: i32) -> Option<(u64, u64)> {
    let out = nettop().args(["-p", &pid.to_string()]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(parse_line)
        .find_map(|(id, _, rx, tx)| (id == pid).then_some((rx, tx)))
}

/// "Google Chrome H.1234,5678,910," -> pid, nettop's (truncated) name, byte totals.
fn parse_line(line: &str) -> Option<(i32, &str, u64, u64)> {
    let mut f = line.trim_end_matches(',').rsplitn(3, ',');
    let tx: u64 = f.next()?.trim().parse().ok()?;
    let rx: u64 = f.next()?.trim().parse().ok()?;
    let (name, pid) = f.next()?.rsplit_once('.')?;
    Some((pid.parse().ok()?, name, rx, tx))
}

fn describe(pid: i32, name: &str, rx_rate: f64, tx_rate: f64) -> NetProc {
    let path = {
        let mut buf = vec![0u8; 4096];
        let n = unsafe { crate::ffi::proc_pidpath(pid, buf.as_mut_ptr() as *mut _, buf.len() as u32) };
        (n > 0).then(|| String::from_utf8_lossy(&buf[..n as usize]).into_owned())
    };
    // nettop truncates names; prefer the app bundle or executable name.
    let full = path.as_deref().and_then(|p| {
        p.split('/').find(|c| c.ends_with(".app")).map(|a| a.trim_end_matches(".app").to_string()).or_else(|| p.rsplit('/').next().map(str::to_string))
    });
    NetProc { name: full.unwrap_or_else(|| name.to_string()), path, rx_rate, tx_rate }
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_nettop_and_jitter() {
        assert_eq!(super::parse_line("OrbStack Helper.872,4000,1000,"), Some((872, "OrbStack Helper", 4000, 1000)));
        assert_eq!(super::jitter(&[10.0, 14.0, 12.0]), Some(3.0));
        assert_eq!(super::flag("ID"), "🇮🇩");
        assert_eq!(super::json_str("{\n  \"ip\": \"1.2.3.4\",\n \"country\": \"ID\"}", "country").as_deref(), Some("ID"));
    }
}
