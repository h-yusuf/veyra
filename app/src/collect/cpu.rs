//! CPU: per-core load from Mach host_processor_info, load averages, core types
//! from the IODeviceTree (E/P clusters).

use crate::ffi;

#[derive(Clone, Default)]
pub struct CpuSnap {
    pub total: f32,
    pub user: f32,
    pub system: f32,
    /// Per logical CPU, 0..1.
    pub cores: Vec<f32>,
    pub load: [f64; 3],
    pub e_avg: Option<f32>,
    pub p_avg: Option<f32>,
}

pub struct CpuCollector {
    prev: Vec<[u32; 4]>,
    /// true = performance core, per logical CPU index.
    perf: Vec<bool>,
}

/// Core types per logical CPU id. Empty when the device tree has no cluster info (Intel).
pub fn core_types() -> Vec<bool> {
    let mut out: Vec<(i64, bool)> = Vec::new();
    unsafe {
        let cpus = ffi::IORegistryEntryFromPath(0, c"IODeviceTree:/cpus".as_ptr());
        if cpus == 0 {
            return vec![];
        }
        let mut it = 0;
        if ffi::IORegistryEntryGetChildIterator(cpus, c"IODeviceTree".as_ptr(), &mut it) == 0 {
            loop {
                let c = ffi::IOIteratorNext(it);
                if c == 0 {
                    break;
                }
                if let Some(p) = ffi::props(c) {
                    let id = ffi::get_i64(&p, "logical-cpu-id");
                    let ty = ffi::get_str(&p, "cluster-type");
                    if let (Some(id), Some(ty)) = (id, ty) {
                        out.push((id, ty.starts_with('P')));
                    }
                }
                ffi::IOObjectRelease(c);
            }
            ffi::IOObjectRelease(it);
        }
        ffi::IOObjectRelease(cpus);
    }
    out.sort();
    out.into_iter().map(|(_, p)| p).collect()
}

fn ticks() -> Vec<[u32; 4]> {
    let mut count = 0u32;
    let mut info: *mut i32 = std::ptr::null_mut();
    let mut cnt = 0u32;
    // PROCESSOR_CPU_LOAD_INFO = 2
    let kr = unsafe { ffi::host_processor_info(ffi::host(), 2, &mut count, &mut info, &mut cnt) };
    if kr != 0 || info.is_null() {
        return vec![];
    }
    let s = unsafe { std::slice::from_raw_parts(info as *const u32, cnt as usize) };
    let out = s.chunks_exact(4).take(count as usize).map(|c| [c[0], c[1], c[2], c[3]]).collect();
    unsafe { ffi::vm_deallocate(ffi::mach_task_self_, info as usize, cnt as usize * 4) };
    out
}

impl CpuCollector {
    pub fn new(perf: Vec<bool>) -> Self {
        CpuCollector { prev: ticks(), perf }
    }

    pub fn sample(&mut self) -> CpuSnap {
        let now = ticks();
        let mut snap = CpuSnap::default();
        let (mut tu, mut ts, mut tall) = (0u64, 0u64, 0u64);
        for (i, t) in now.iter().enumerate() {
            let p = self.prev.get(i).copied().unwrap_or([0; 4]);
            // [user, system, idle, nice]; wrapping_sub copes with 32-bit counter wrap.
            let d: Vec<u64> = (0..4).map(|k| t[k].wrapping_sub(p[k]) as u64).collect();
            let busy = d[0] + d[1] + d[3];
            let all = busy + d[2];
            snap.cores.push(if all == 0 { 0.0 } else { busy as f32 / all as f32 });
            tu += d[0] + d[3];
            ts += d[1];
            tall += all;
        }
        if tall > 0 {
            snap.user = tu as f32 / tall as f32;
            snap.system = ts as f32 / tall as f32;
            snap.total = snap.user + snap.system;
        }
        let avg = |want: bool| {
            let v: Vec<f32> = snap.cores.iter().zip(&self.perf).filter(|(_, p)| **p == want).map(|(c, _)| *c).collect();
            (!v.is_empty()).then(|| v.iter().sum::<f32>() / v.len() as f32)
        };
        snap.p_avg = avg(true);
        snap.e_avg = avg(false);
        let mut la = [0f64; 3];
        if unsafe { libc::getloadavg(la.as_mut_ptr(), 3) } == 3 {
            snap.load = la;
        }
        self.prev = now;
        snap
    }
}
