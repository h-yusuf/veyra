//! Memory: host_statistics64 page counts, computed the way Stats presents them
//! (App / Wired / Compressed / Free), plus pressure and swap.

use crate::ffi;

#[derive(Clone, Default)]
pub struct MemSnap {
    pub total: u64,
    pub used: u64,
    pub app: u64,
    pub wired: u64,
    pub compressed: u64,
    pub cached: u64,
    pub free: u64,
    /// 1 normal, 2 warning, 4 critical (kern.memorystatus_vm_pressure_level).
    pub pressure_level: i32,
    /// 0..1, 1 - kern.memorystatus_level/100.
    pub pressure: f32,
    pub swap_used: u64,
    pub swap_total: u64,
}

#[repr(C, align(8))]
#[derive(Default)]
struct VmStats64 {
    free_count: u32,
    active_count: u32,
    inactive_count: u32,
    wire_count: u32,
    zero_fill_count: u64,
    reactivations: u64,
    pageins: u64,
    pageouts: u64,
    faults: u64,
    cow_faults: u64,
    lookups: u64,
    hits: u64,
    purges: u64,
    purgeable_count: u32,
    speculative_count: u32,
    decompressions: u64,
    compressions: u64,
    swapins: u64,
    swapouts: u64,
    compressor_page_count: u32,
    throttled_count: u32,
    external_page_count: u32,
    internal_page_count: u32,
    total_uncompressed_pages_in_compressor: u64,
}

#[repr(C)]
#[derive(Default)]
struct XswUsage {
    total: u64,
    avail: u64,
    used: u64,
    pagesize: u32,
    encrypted: u8,
}

pub struct MemCollector {
    page: u64,
    total: u64,
}

impl MemCollector {
    pub fn new() -> Self {
        MemCollector {
            page: ffi::sysctl_u64("hw.pagesize").unwrap_or(16384),
            total: ffi::sysctl_u64("hw.memsize").unwrap_or(0),
        }
    }

    pub fn sample(&mut self) -> MemSnap {
        let mut vm = VmStats64::default();
        let mut cnt = (std::mem::size_of::<VmStats64>() / 4) as u32;
        // HOST_VM_INFO64 = 4
        let kr = unsafe { ffi::host_statistics64(ffi::host(), 4, &mut vm as *mut _ as *mut i32, &mut cnt) };
        let mut s = MemSnap { total: self.total, ..Default::default() };
        if kr == 0 {
            // Stats (Modules/RAM/readers.swift): used = active + inactive + speculative
            // + wired + compressed - purgeable - external; app = used - wired - compressed.
            let pg = self.page;
            let n = |c: u32| c as u64 * pg;
            s.wired = n(vm.wire_count);
            s.compressed = n(vm.compressor_page_count);
            s.cached = n(vm.purgeable_count) + n(vm.external_page_count);
            s.used = (n(vm.active_count) + n(vm.inactive_count) + n(vm.speculative_count) + s.wired + s.compressed).saturating_sub(s.cached);
            s.app = s.used.saturating_sub(s.wired + s.compressed);
            s.free = self.total.saturating_sub(s.used);
        }
        s.pressure_level = ffi::sysctl_i32("kern.memorystatus_vm_pressure_level").unwrap_or(0);
        if let Some(lvl) = ffi::sysctl_i32("kern.memorystatus_level") {
            s.pressure = (1.0 - lvl as f32 / 100.0).clamp(0.0, 1.0);
        }
        let mut sw = XswUsage::default();
        let buf = unsafe {
            std::slice::from_raw_parts_mut(&mut sw as *mut _ as *mut u8, std::mem::size_of::<XswUsage>())
        };
        if ffi::sysctl_raw("vm.swapusage", buf).is_some() {
            s.swap_used = sw.used;
            s.swap_total = sw.total;
        }
        s
    }
}
