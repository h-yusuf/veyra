//! NVMe SMART log of the internal SSD, read the way Stats does
//! (`getSMARTDetails` / `getNVMeSMART` in Modules/Disk/readers.swift).
//! Totals are lifetime SMART counters, not the since-boot IOBlockStorageDriver bytes.

#[derive(Clone, Copy, Default, Debug)]
pub struct Smart {
    pub temperature: i32,
    pub life: i32,
}

use crate::ffi::{cast, owned, IOObjectRelease, IORegistryEntryCreateCFProperty, IORegistryEntryGetParentEntry, IOServiceGetMatchingService};
use objc2::runtime::AnyObject;
use objc2_foundation::{NSNumber, NSString};
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr::{null, null_mut};

/// `struct nvme_smart_log` from Stats' Modules/Disk/header.h (NVMe spec, log page 02h).
#[repr(C)]
#[allow(dead_code)] // full layout kept so the 512-byte size is checked, only a few fields are read
struct NvmeSmartLog {
    critical_warning: u8,
    temperature: [u8; 2],
    avail_spare: u8,
    spare_thresh: u8,
    percent_used: u8,
    rsvd6: [u8; 26],
    data_units_read: [u8; 16],
    data_units_written: [u8; 16],
    host_reads: [u8; 16],
    host_writes: [u8; 16],
    ctrl_busy_time: [u8; 16],
    power_cycles: [u32; 4],
    power_on_hours: [u32; 4],
    unsafe_shutdowns: [u32; 4],
    media_errors: [u32; 4],
    num_err_log_entries: [u8; 16],
    warning_temp_time: u32,
    critical_comp_time: u32,
    temp_sensor: [u16; 8],
    thm_temp1_trans_count: u32,
    thm_temp2_trans_count: u32,
    thm_temp1_total_time: u32,
    thm_temp2_total_time: u32,
    rsvd232: [u8; 280],
}
const _: () = assert!(std::mem::size_of::<NvmeSmartLog>() == 512);
const _: () = assert!(std::mem::offset_of!(NvmeSmartLog, power_cycles) == 112);

/// Raw log bytes -> Smart (all multi-byte NVMe fields are little-endian).
fn decode(b: &[u8; 512]) -> Smart {
    Smart {
        temperature: (i32::from(u16::from_le_bytes([b[1], b[2]])) - 273).max(0),
        life: (100 - i32::from(b[5])).max(0),
    }
}

// CFPlugIn COM-style vtables (IOCFPlugIn.h / NVMeSMARTLibExternal.h).
#[repr(C)]
#[derive(Clone, Copy)]
struct CFUUIDBytes([u8; 16]);

#[repr(C)]
struct IUnknownVtbl {
    _reserved: *mut c_void,
    query_interface: unsafe extern "C" fn(this: *mut c_void, iid: CFUUIDBytes, out: *mut *mut c_void) -> i32,
    add_ref: unsafe extern "C" fn(this: *mut c_void) -> u32,
    release: unsafe extern "C" fn(this: *mut c_void) -> u32,
}

#[repr(C)]
struct NvmeSmartVtbl {
    base: IUnknownVtbl,
    version: u16,
    revision: u16,
    smart_read_data: unsafe extern "C" fn(this: *mut c_void, log: *mut NvmeSmartLog) -> i32,
    // GetIdentifyData, GetLogPage, ... follow; not used.
}

const NVME_SMART_USER_CLIENT_TYPE: [u8; 16] = [0xAA, 0x0F, 0xA6, 0xF9, 0xC2, 0xD6, 0x45, 0x7F, 0xB1, 0x0B, 0x59, 0xA1, 0x32, 0x53, 0x29, 0x2F];
const NVME_SMART_INTERFACE: [u8; 16] = [0xCC, 0xD1, 0xDB, 0x19, 0xFD, 0x9A, 0x4D, 0xAF, 0xBF, 0x95, 0x12, 0x45, 0x4B, 0x23, 0x0A, 0xB6];
const CF_PLUGIN_INTERFACE: [u8; 16] = [0xC2, 0x44, 0xE8, 0x58, 0x10, 0x9C, 0x11, 0xD4, 0x91, 0xD4, 0x00, 0x50, 0xE4, 0xC6, 0x42, 0x6F];

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOBSDNameMatching(main: u32, options: u32, bsd: *const c_char) -> *mut c_void;
    fn IOObjectConformsTo(o: u32, class: *const c_char) -> u32;
    fn IOCreatePlugInInterfaceForService(s: u32, plugin_type: *const c_void, iface_type: *const c_void, iface: *mut *mut *const IUnknownVtbl, score: *mut i32) -> i32;
    fn IODestroyPlugInInterface(iface: *mut *const IUnknownVtbl) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    #[rustfmt::skip]
    fn CFUUIDGetConstantUUIDWithBytes(alloc: *const c_void,
        b0: u8, b1: u8, b2: u8, b3: u8, b4: u8, b5: u8, b6: u8, b7: u8,
        b8: u8, b9: u8, b10: u8, b11: u8, b12: u8, b13: u8, b14: u8, b15: u8) -> *const c_void;
}

/// Constant (never freed) CFUUIDRef.
fn uuid(b: [u8; 16]) -> *const c_void {
    unsafe { CFUUIDGetConstantUUIDWithBytes(null(), b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]) }
}

/// SMART of the physical disk behind the BSD name (e.g. "disk3s1s1" or "disk0").
/// None if not NVMe / not readable.
pub fn read(bsd: &str) -> Option<Smart> {
    let name = CString::new(bsd).ok()?;
    let mut disk = unsafe { IOServiceGetMatchingService(0, IOBSDNameMatching(0, 0, name.as_ptr())) };
    if disk == 0 {
        return None;
    }
    // Walk up the service plane to the IOBlockStorageDevice (the NVMe namespace).
    while unsafe { IOObjectConformsTo(disk, c"IOBlockStorageDevice".as_ptr()) } == 0 {
        let mut parent = 0u32;
        let err = unsafe { IORegistryEntryGetParentEntry(disk, c"IOService".as_ptr(), &mut parent) };
        unsafe { IOObjectRelease(disk) };
        if err != 0 || parent == 0 {
            return None;
        }
        disk = parent;
    }
    let smart = nvme_smart(disk);
    unsafe { IOObjectRelease(disk) };
    smart
}

fn nvme_smart(disk: u32) -> Option<Smart> {
    let key = NSString::from_str("NVMe SMART Capable");
    let capable: objc2::rc::Retained<AnyObject> =
        unsafe { owned(IORegistryEntryCreateCFProperty(disk, objc2::rc::Retained::as_ptr(&key) as *const c_void, null(), 0))? };
    if !cast::<NSNumber>(&capable)?.boolValue() {
        return None;
    }
    unsafe {
        let mut plugin: *mut *const IUnknownVtbl = null_mut();
        let mut score = 0i32;
        if IOCreatePlugInInterfaceForService(disk, uuid(NVME_SMART_USER_CLIENT_TYPE), uuid(CF_PLUGIN_INTERFACE), &mut plugin, &mut score) != 0
            || plugin.is_null()
        {
            return None;
        }
        let mut iface: *mut c_void = null_mut();
        let qi = ((**plugin).query_interface)(plugin as *mut c_void, CFUUIDBytes(NVME_SMART_INTERFACE), &mut iface);
        let mut out = None;
        if qi == 0 && !iface.is_null() {
            let vt = *(iface as *mut *const NvmeSmartVtbl);
            let mut log: NvmeSmartLog = std::mem::zeroed();
            if ((*vt).smart_read_data)(iface, &mut log) == 0 {
                out = Some(decode(&*(&log as *const NvmeSmartLog as *const [u8; 512])));
            }
            ((*vt).base.release)(iface);
        }
        IODestroyPlugInInterface(plugin);
        out
    }
}

/// BSD device name of the volume mounted at `/` (statfs f_mntfromname without "/dev/").
pub fn root_bsd() -> Option<String> {
    let mut st: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(c"/".as_ptr(), &mut st) } != 0 {
        return None;
    }
    let from = unsafe { CStr::from_ptr(st.f_mntfromname.as_ptr()) }.to_str().ok()?;
    Some(from.strip_prefix("/dev/").unwrap_or(from).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smart_decode_known_log() {
        let mut b = [0u8; 512];
        b[1..3].copy_from_slice(&310u16.to_le_bytes()); // 310 K = 37 °C
        b[5] = 17; // percent_used
        let s = decode(&b);
        assert_eq!(s.temperature, 37);
        assert_eq!(s.life, 83);

        b[5] = 120; // worn past 100 % never goes negative
        assert_eq!(decode(&b).life, 0);
    }

    #[test]
    #[ignore]
    fn smart_root_disk() {
        let bsd = root_bsd().unwrap();
        println!("root bsd = {bsd}");
        println!("{:?}", read(&bsd));
    }
}
