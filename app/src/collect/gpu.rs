//! GPU: utilisation from the IOAccelerator "PerformanceStatistics" dictionary.
//! Frequency and power need private interfaces and are reported as unavailable.

use crate::ffi;

#[derive(Clone, Default)]
pub struct GpuSnap {
    pub available: bool,
    pub name: String,
    pub cores: Option<i64>,
    pub util: f32,
    pub renderer: Option<f32>,
    pub tiler: Option<f32>,
    pub mem_used: Option<u64>,
}

/// Accelerator services are looked up once; each sample then reads a single
/// registry property instead of the whole (large) property table.
pub struct GpuCollector {
    gpus: Vec<(u32, String, Option<i64>)>,
}

impl Drop for GpuCollector {
    fn drop(&mut self) {
        for (s, _, _) in &self.gpus {
            unsafe { ffi::IOObjectRelease(*s) };
        }
    }
}

impl GpuCollector {
    pub fn new() -> Self {
        let gpus = ffi::services("IOAccelerator")
            .into_iter()
            .map(|s| {
                let p = ffi::props(s);
                let name = p.as_ref().and_then(|p| ffi::get_str(p, "model")).unwrap_or_else(|| "GPU".into());
                let cores = p.as_ref().and_then(|p| ffi::get_i64(p, "gpu-core-count"));
                (s, name, cores)
            })
            .collect();
        GpuCollector { gpus }
    }

    pub fn sample(&mut self) -> GpuSnap {
        let mut best = GpuSnap::default();
        for (s, name, cores) in &self.gpus {
            let Some(ps) = ffi::prop_dict(*s, "PerformanceStatistics") else { continue };
            let Some(util) = ffi::get_f64(&ps, "Device Utilization %") else { continue };
            let g = GpuSnap {
                available: true,
                name: name.clone(),
                cores: *cores,
                util: (util / 100.0).clamp(0.0, 1.0) as f32,
                renderer: ffi::get_f64(&ps, "Renderer Utilization %").map(|v| (v / 100.0) as f32),
                tiler: ffi::get_f64(&ps, "Tiler Utilization %").map(|v| (v / 100.0) as f32),
                mem_used: ffi::get_i64(&ps, "In use system memory").map(|v| v.max(0) as u64),
            };
            // Several GPUs (Intel + discrete): report the busiest.
            if !best.available || g.util > best.util {
                best = g;
            }
        }
        best
    }
}
