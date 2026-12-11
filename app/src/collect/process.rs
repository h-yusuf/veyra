//! Top processes by CPU, memory and disk I/O using libproc (proc_pid_rusage).
//! Memory is the physical footprint, the same figure Activity Monitor shows.
//! Only processes of the current user are readable without privileges.

use crate::ffi;
use std::collections::HashMap;
use std::time::Instant;

#[derive(Clone)]
pub struct Proc {
    pub name: String,
    pub path: Option<String>,
    pub cpu: f32,
    pub mem: u64,
    /// Disk read / write, bytes per second.
    pub read: f64,
    pub write: f64,
}

#[derive(Clone, Default)]
pub struct ProcSnap {
    pub top_cpu: Vec<Proc>,
    pub top_mem: Vec<Proc>,
    pub top_disk: Vec<Proc>,
}

pub struct ProcCollector {
    /// pid -> (cpu ns, disk bytes read, disk bytes written)
    prev: HashMap<i32, (u64, u64, u64)>,
    t0: Option<Instant>,
    ns_per_tick: f64,
}

/// (name, executable path). Name is the executable name, as Activity Monitor
/// lists processes ("Safari", "Safari Helper (Renderer)").
pub fn name_of(pid: i32) -> (String, Option<String>) {
    let mut buf = [0u8; 4096];
    let n = unsafe { ffi::proc_pidpath(pid, buf.as_mut_ptr() as *mut _, buf.len() as u32) };
    if n > 0 {
        let path = String::from_utf8_lossy(&buf[..n as usize]).into_owned();
        return (path.rsplit('/').next().unwrap_or(&path).to_string(), Some(path));
    }
    let n = unsafe { ffi::proc_name(pid, buf.as_mut_ptr() as *mut _, 64) };
    (if n > 0 { String::from_utf8_lossy(&buf[..n as usize]).into_owned() } else { format!("pid {pid}") }, None)
}

/// Stats "Combined processes": sum memory per responsible process (an app and
/// its helpers), keyed by the responsible pid. Input/output: (pid, footprint).
fn combine(rows: &[(i32, u64)], responsible: impl Fn(i32) -> i32) -> Vec<(i32, u64)> {
    let mut sum: HashMap<i32, u64> = HashMap::new();
    for &(pid, mem) in rows {
        *sum.entry(responsible(pid)).or_default() += mem;
    }
    sum.into_iter().collect()
}

/// `responsibility_get_pid_responsible_for_pid` (private libsystem symbol Stats
/// uses for the same grouping); the pid itself when unavailable.
fn responsible_pid(pid: i32) -> i32 {
    type F = unsafe extern "C" fn(i32) -> i32;
    static SYM: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let f = *SYM.get_or_init(|| unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"responsibility_get_pid_responsible_for_pid".as_ptr()) as usize });
    if f == 0 {
        return pid;
    }
    let r = unsafe { std::mem::transmute::<usize, F>(f)(pid) };
    if r > 0 { r } else { pid }
}

impl ProcCollector {
    pub fn new() -> Self {
        ProcCollector { prev: HashMap::new(), t0: None, ns_per_tick: ffi::timebase() }
    }

    pub fn reset(&mut self) {
        self.prev.clear();
        self.t0 = None;
    }

    pub fn sample(&mut self, n: usize, combined: bool) -> ProcSnap {
        let mut pids = vec![0i32; 4096];
        let bytes = (pids.len() * 4) as i32;
        let cnt = unsafe { ffi::proc_listallpids(pids.as_mut_ptr() as *mut _, bytes) };
        pids.truncate(cnt.max(0) as usize);
        let now = Instant::now();
        let dt_ns = self.t0.map(|t| now.duration_since(t).as_nanos() as f64).unwrap_or(0.0);
        let mut next = HashMap::with_capacity(pids.len());
        // (pid, cpu %, footprint, read B/s, write B/s)
        let mut all: Vec<(i32, f32, u64, f64, f64)> = Vec::with_capacity(pids.len());
        let secs = dt_ns / 1e9;
        for &pid in &pids {
            if pid <= 0 {
                continue;
            }
            let Some(r) = ffi::rusage(pid) else { continue };
            // ri_user_time/ri_system_time are Mach ticks on Apple Silicon.
            let cpu_ns = ((r.user_time + r.system_time) as f64 * self.ns_per_tick) as u64;
            let (rd, wr) = (r.diskio_bytesread, r.diskio_byteswritten);
            let (cpu, rr, wr_rate) = match (self.prev.get(&pid), dt_ns > 0.0) {
                (Some(&(c0, r0, w0)), true) => (
                    (cpu_ns.saturating_sub(c0) as f64 / dt_ns * 100.0) as f32,
                    rd.saturating_sub(r0) as f64 / secs,
                    wr.saturating_sub(w0) as f64 / secs,
                ),
                _ => (0.0, 0.0, 0.0),
            };
            next.insert(pid, (cpu_ns, rd, wr));
            all.push((pid, cpu, r.phys_footprint, rr, wr_rate));
        }
        self.prev = next;
        self.t0 = Some(now);
        let mk = |v: &[(i32, f32, u64, f64, f64)]| {
            v.iter()
                .map(|&(p, cpu, mem, read, write)| {
                    let (name, path) = name_of(p);
                    Proc { name, path, cpu, mem, read, write }
                })
                .collect()
        };
        let n = n.min(all.len());
        all.sort_by(|a, b| b.1.total_cmp(&a.1));
        let top_cpu = if dt_ns > 0.0 { mk(&all[..n]) } else { vec![] };
        all.sort_by(|a, b| b.2.cmp(&a.2));
        let top_mem = if combined {
            let mut g = combine(&all.iter().map(|a| (a.0, a.2)).collect::<Vec<_>>(), responsible_pid);
            g.sort_by(|a, b| b.1.cmp(&a.1));
            g.truncate(n);
            mk(&g.iter().map(|&(p, mem)| (p, 0.0, mem, 0.0, 0.0)).collect::<Vec<_>>())
        } else {
            mk(&all[..n])
        };
        // Stats: only processes with disk activity, busiest (larger of read/write) first.
        all.retain(|a| a.3 > 0.0 || a.4 > 0.0);
        all.sort_by(|a, b| b.3.max(b.4).total_cmp(&a.3.max(a.4)).then(b.3.min(b.4).total_cmp(&a.3.min(a.4))));
        let top_disk = if dt_ns > 0.0 { mk(&all[..n.min(all.len())]) } else { vec![] };
        ProcSnap { top_cpu, top_mem, top_disk }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn combined_groups_helpers_under_their_app() {
        // 10 = Safari, 11/12 its helpers; 20 stands alone.
        let resp = |p: i32| if p == 11 || p == 12 { 10 } else { p };
        let mut got = combine(&[(11, 300), (20, 500), (10, 100), (12, 200)], resp);
        got.sort();
        assert_eq!(got, vec![(10, 600), (20, 500)]);
    }
}
