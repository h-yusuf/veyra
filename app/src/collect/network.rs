//! Network: 64-bit interface byte counters via sysctl NET_RT_IFLIST2, the
//! primary interface from SystemConfiguration, local IPv4 from getifaddrs and
//! Wi-Fi details from CoreWLAN.

use crate::ffi;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::msg_send;
use objc2_foundation::NSString;
use std::collections::HashMap;
use std::ffi::{c_void, CStr};
use std::time::Instant;

#[link(name = "CoreWLAN", kind = "framework")]
extern "C" {}

#[derive(Clone, Default)]
pub struct WifiInfo {
    pub ssid: Option<String>,
    pub rssi: i64,
    pub channel: i64,
    pub band_ghz: &'static str,
}

#[derive(Clone, Default)]
pub struct NetSnap {
    pub iface: Option<String>,
    pub kind: &'static str,
    pub ip: Option<String>,
    pub rx_rate: f64,
    pub tx_rate: f64,
    pub rx_total: u64,
    pub tx_total: u64,
    pub wifi: Option<WifiInfo>,
    pub active: Vec<String>,
    pub mac: Option<String>,
    pub link_up: bool,
}

pub struct NetCollector {
    store: *mut c_void,
    prev: Option<(Instant, u64, u64, String)>,
    meta_age: u32,
    meta: (Option<String>, Option<String>, Option<WifiInfo>, &'static str, Vec<String>),
    link: (Option<String>, bool),
}

unsafe impl Send for NetCollector {}

impl Drop for NetCollector {
    fn drop(&mut self) {
        if !self.store.is_null() {
            unsafe { ffi::CFRelease(self.store) };
        }
    }
}

/// name -> (rx, tx, is_up)
fn counters() -> HashMap<String, (u64, u64, bool)> {
    let mut mib = [libc::CTL_NET, libc::PF_ROUTE, 0, 0, libc::NET_RT_IFLIST2, 0];
    let mut len = 0usize;
    let mut out = HashMap::new();
    unsafe {
        if libc::sysctl(mib.as_mut_ptr(), 6, std::ptr::null_mut(), &mut len, std::ptr::null_mut(), 0) != 0 {
            return out;
        }
        let mut buf = vec![0u8; len + 512];
        len = buf.len();
        if libc::sysctl(mib.as_mut_ptr(), 6, buf.as_mut_ptr() as *mut c_void, &mut len, std::ptr::null_mut(), 0) != 0 {
            return out;
        }
        let mut off = 0usize;
        while off + std::mem::size_of::<libc::if_msghdr>() <= len {
            let hdr = std::ptr::read_unaligned(buf.as_ptr().add(off) as *const libc::if_msghdr);
            if hdr.ifm_msglen == 0 {
                break;
            }
            if hdr.ifm_type as i32 == libc::RTM_IFINFO2 && off + std::mem::size_of::<libc::if_msghdr2>() <= len {
                let m = std::ptr::read_unaligned(buf.as_ptr().add(off) as *const libc::if_msghdr2);
                let mut name = [0 as libc::c_char; libc::IF_NAMESIZE];
                if !libc::if_indextoname(m.ifm_index as u32, name.as_mut_ptr()).is_null() {
                    let n = CStr::from_ptr(name.as_ptr()).to_string_lossy().into_owned();
                    let up = (m.ifm_flags & libc::IFF_UP) != 0 && (m.ifm_flags & libc::IFF_RUNNING) != 0;
                    out.insert(n, (m.ifm_data.ifi_ibytes, m.ifm_data.ifi_obytes, up));
                }
            }
            off += hdr.ifm_msglen as usize;
        }
    }
    out
}

/// Full 64-bit byte counters for one interface from the interface MIB
/// (net.link.generic.ifdata). The routing-socket list truncates input bytes
/// to 32 bits on current macOS, so it is only used for discovery.
fn ifmib_bytes(name: &str) -> Option<(u64, u64)> {
    let c = std::ffi::CString::new(name).ok()?;
    let index = unsafe { libc::if_nametoindex(c.as_ptr()) };
    if index == 0 {
        return None;
    }
    // CTL_NET, PF_LINK, NETLINK_GENERIC, IFMIB_IFDATA, index, IFDATA_GENERAL
    let mut mib = [libc::CTL_NET, libc::AF_LINK, 0, 2, index as i32, 1];
    let mut buf = [0u8; 512];
    let mut len = buf.len();
    let r = unsafe { libc::sysctl(mib.as_mut_ptr(), 6, buf.as_mut_ptr() as *mut c_void, &mut len, std::ptr::null_mut(), 0) };
    // struct ifmibdata: name[16] + 9 x u32 = 52, then if_data64 (pack 4): ibytes at +64, obytes at +72.
    if r != 0 || len < 132 {
        return None;
    }
    let rd = |o: usize| u64::from_ne_bytes(buf[o..o + 8].try_into().unwrap());
    Some((rd(116), rd(124)))
}

fn ipv4_addrs() -> HashMap<String, String> {
    let mut out = HashMap::new();
    unsafe {
        let mut ifa: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut ifa) != 0 {
            return out;
        }
        let mut p = ifa;
        while !p.is_null() {
            let a = &*p;
            if !a.ifa_addr.is_null() && (*a.ifa_addr).sa_family as i32 == libc::AF_INET {
                let sin = &*(a.ifa_addr as *const libc::sockaddr_in);
                let ip = std::net::Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr));
                let name = CStr::from_ptr(a.ifa_name).to_string_lossy().into_owned();
                out.entry(name).or_insert(ip.to_string());
            }
            p = a.ifa_next;
        }
        libc::freeifaddrs(ifa);
    }
    out
}

fn wifi() -> Option<(String, WifiInfo)> {
    unsafe {
        let cls = AnyClass::get(c"CWWiFiClient")?;
        let client: Option<Retained<AnyObject>> = msg_send![cls, sharedWiFiClient];
        let iface: Option<Retained<AnyObject>> = msg_send![&*client?, interface];
        let iface = iface?;
        let name: Option<Retained<NSString>> = msg_send![&*iface, interfaceName];
        let ssid: Option<Retained<NSString>> = msg_send![&*iface, ssid];
        let rssi: isize = msg_send![&*iface, rssiValue];
        let tx: f64 = msg_send![&*iface, transmitRate];
        let ch: Option<Retained<AnyObject>> = msg_send![&*iface, wlanChannel];
        let (channel, band) = match ch {
            Some(c) => {
                let n: isize = msg_send![&*c, channelNumber];
                let b: isize = msg_send![&*c, channelBand];
                (n as i64, match b { 1 => "2.4 GHz", 2 => "5 GHz", 3 => "6 GHz", _ => "" })
            }
            None => (0, ""),
        };
        if rssi == 0 && tx == 0.0 {
            return None; // Wi-Fi off or not associated.
        }
        Some((
            name?.to_string(),
            WifiInfo { ssid: ssid.map(|s| s.to_string()), rssi: rssi as i64, channel, band_ghz: band },
        ))
    }
}

fn skip_iface(n: &str) -> bool {
    ["lo", "utun", "awdl", "llw", "gif", "stf", "anpi", "ap", "bridge", "ipsec"].iter().any(|p| n.starts_with(p))
}

impl NetCollector {
    pub fn new() -> Self {
        let name = NSString::from_str("Veyra");
        let store = unsafe {
            ffi::SCDynamicStoreCreate(std::ptr::null(), Retained::as_ptr(&name) as *const c_void, std::ptr::null(), std::ptr::null())
        };
        NetCollector { store, prev: None, meta_age: u32::MAX, meta: (None, None, None, "", vec![]), link: (None, false) }
    }

    fn primary(&self) -> Option<String> {
        if self.store.is_null() {
            return None;
        }
        for key in ["State:/Network/Global/IPv4", "State:/Network/Global/IPv6"] {
            let k = NSString::from_str(key);
            let v = unsafe { ffi::SCDynamicStoreCopyValue(self.store, Retained::as_ptr(&k) as *const c_void) };
            if let Some(d) = unsafe { ffi::owned::<ffi::Dict>(v) } {
                if let Some(s) = ffi::get_str(&d, "PrimaryInterface") {
                    return Some(s);
                }
            }
        }
        None
    }

    /// Interface, IP and Wi-Fi details refresh every ~10 samples; byte counters every sample.
    pub fn sample(&mut self) -> NetSnap {
        self.meta_age = self.meta_age.saturating_add(1);
        let refresh = self.meta_age > 10;
        let c = if refresh { counters() } else { HashMap::new() };
        if refresh {
            self.meta_age = 0;
            let primary = self.primary();
            let ips = ipv4_addrs();
            let w = wifi();
            let kind = match (&primary, &w) {
                (Some(p), Some((wn, _))) if p == wn => "Wi-Fi",
                (Some(p), _) if p.starts_with("en") => "Ethernet",
                (Some(p), _) if p.starts_with("utun") || p.starts_with("ipsec") => "VPN",
                (Some(p), _) if p.starts_with("bridge") || p.starts_with("ap") => "Bridge",
                (Some(_), _) => "Other",
                _ => "",
            };
            let wifi = match (&primary, w) {
                (Some(p), Some((wn, info))) if *p == wn => Some(info),
                _ => None,
            };
            let mut active: Vec<String> = c
                .iter()
                .filter(|(n, (rx, tx, up))| *up && !skip_iface(n) && (*rx > 0 || *tx > 0) && ips.contains_key(*n))
                .map(|(n, _)| n.clone())
                .collect();
            active.sort();
            let ip = primary.as_ref().and_then(|p| ips.get(p).cloned());
            self.link = primary.as_deref().map(super::netextra::link_info).unwrap_or((None, false));
            self.meta = (primary, ip, wifi, kind, active);
        }
        let (iface, ip, wifi, kind, active) = self.meta.clone();
        let (mac, link_up) = self.link.clone();
        let mut s = NetSnap { iface: iface.clone(), ip, wifi, kind, active, mac, link_up, ..Default::default() };
        if let Some(name) = &iface {
            if let Some((rx, tx)) = ifmib_bytes(name).or_else(|| c.get(name).map(|v| (v.0, v.1))) {
                let (rx, tx) = (&rx, &tx);
                s.rx_total = *rx;
                s.tx_total = *tx;
                let now = Instant::now();
                if let Some((t0, prx, ptx, pname)) = &self.prev {
                    let dt = now.duration_since(*t0).as_secs_f64();
                    if pname == name && dt > 0.05 {
                        s.rx_rate = rx.saturating_sub(*prx) as f64 / dt;
                        s.tx_rate = tx.saturating_sub(*ptx) as f64 / dt;
                    }
                }
                self.prev = Some((now, *rx, *tx, name.clone()));
            }
        }
        s
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn ifmib_matches_counters_for_loopback() {
        let (rx, tx) = super::ifmib_bytes("lo0").expect("lo0 mib");
        let (lrx, ltx, _) = super::counters()["lo0"];
        // lo0 traffic is symmetric; both sources must agree (modulo 32-bit wrap of the list).
        assert!((rx as u32).abs_diff(lrx as u32) < 1_000_000, "{rx} vs {lrx}");
        assert!((tx as u32).abs_diff(ltx as u32) < 1_000_000, "{tx} vs {ltx}");
        if let Some((erx, etx)) = super::ifmib_bytes("en0") {
            println!("en0 ifmib rx={erx} tx={etx}");
        }
    }
}
