//! Top processes by CPU and memory using libproc (proc_pid_rusage).
//! Memory is the physical footprint, the same figure Activity Monitor shows.
//! Only processes of the current user are readable without privileges.

use crate::ffi;
use std::collections::HashMap;
use std::time::Instant;

#[derive(Clone)]
pub struct Proc {
    pub name: String,
    pub cpu: f32,
    pub mem: u64,
}

#[derive(Clone, Default)]
pub struct ProcSnap {
    pub top_cpu: Vec<Proc>,
    pub top_mem: Vec<Proc>,
}

pub struct ProcCollector {
    prev: HashMap<i32, u64>,
    t0: Option<Instant>,
    ns_per_tick: f64,
}

pub fn name_of(pid: i32) -> String {
    let mut buf = [0u8; 4096];
    let n = unsafe { ffi::proc_pidpath(pid, buf.as_mut_ptr() as *mut _, buf.len() as u32) };
    if n > 0 {
        // Executable name, as Activity Monitor lists processes ("Safari", "Safari Helper (Renderer)").
        let path = String::from_utf8_lossy(&buf[..n as usize]).into_owned();
        return path.rsplit('/').next().unwrap_or(&path).to_string();
    }
    let n = unsafe { ffi::proc_name(pid, buf.as_mut_ptr() as *mut _, 64) };
    if n > 0 { String::from_utf8_lossy(&buf[..n as usize]).into_owned() } else { format!("pid {pid}") }
}

impl ProcCollector {
    pub fn new() -> Self {
        ProcCollector { prev: HashMap::new(), t0: None, ns_per_tick: ffi::timebase() }
    }

    pub fn reset(&mut self) {
        self.prev.clear();
        self.t0 = None;
    }

    pub fn sample(&mut self, n: usize) -> ProcSnap {
        let mut pids = vec![0i32; 4096];
        let bytes = (pids.len() * 4) as i32;
        let cnt = unsafe { ffi::proc_listallpids(pids.as_mut_ptr() as *mut _, bytes) };
        pids.truncate(cnt.max(0) as usize);
        let now = Instant::now();
        let dt_ns = self.t0.map(|t| now.duration_since(t).as_nanos() as f64).unwrap_or(0.0);
        let mut next = HashMap::with_capacity(pids.len());
        let mut all: Vec<(i32, f32, u64)> = Vec::with_capacity(pids.len());
        for &pid in &pids {
            if pid <= 0 {
                continue;
            }
            let Some(r) = ffi::rusage(pid) else { continue };
            // ri_user_time/ri_system_time are Mach ticks on Apple Silicon.
            let cpu_ns = ((r.user_time + r.system_time) as f64 * self.ns_per_tick) as u64;
            let cpu = match (self.prev.get(&pid), dt_ns > 0.0) {
                (Some(p), true) => (cpu_ns.saturating_sub(*p) as f64 / dt_ns * 100.0) as f32,
                _ => 0.0,
            };
            next.insert(pid, cpu_ns);
            all.push((pid, cpu, r.phys_footprint));
        }
        self.prev = next;
        self.t0 = Some(now);
        let mk = |v: &[(i32, f32, u64)]| v.iter().map(|(p, c, m)| Proc { name: name_of(*p), cpu: *c, mem: *m }).collect();
        all.sort_by(|a, b| b.1.total_cmp(&a.1));
        let top_cpu = if dt_ns > 0.0 { mk(&all[..n.min(all.len())]) } else { vec![] };
        all.sort_by(|a, b| b.2.cmp(&a.2));
        let top_mem = mk(&all[..n.min(all.len())]);
        ProcSnap { top_cpu, top_mem }
    }
}
