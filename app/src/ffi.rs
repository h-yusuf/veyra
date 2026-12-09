//! Thin, read-only bindings to IOKit, Mach, sysctl and SystemConfiguration.
//! CoreFoundation objects returned by IOKit are toll-free bridged to Foundation,
//! so they are read through NSDictionary / NSNumber / NSString.
#![allow(non_upper_case_globals, dead_code)]

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{msg_send, ClassType};
use objc2_foundation::{NSData, NSDictionary, NSNumber, NSString};
use std::ffi::{c_char, c_void, CString};
use std::ptr::{null, null_mut};

pub type Dict = NSDictionary<NSString, AnyObject>;

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    pub fn IOServiceMatching(name: *const c_char) -> *mut c_void;
    pub fn IOServiceGetMatchingServices(main: u32, matching: *mut c_void, it: *mut u32) -> i32;
    pub fn IOServiceGetMatchingService(main: u32, matching: *mut c_void) -> u32;
    pub fn IOIteratorNext(it: u32) -> u32;
    pub fn IOObjectRelease(o: u32) -> i32;
    pub fn IORegistryEntryCreateCFProperties(e: u32, props: *mut *mut c_void, alloc: *const c_void, opts: u32) -> i32;
    pub fn IORegistryEntryCreateCFProperty(e: u32, key: *const c_void, alloc: *const c_void, opts: u32) -> *mut c_void;
    pub fn IORegistryEntryFromPath(main: u32, path: *const c_char) -> u32;
    pub fn IORegistryEntryGetParentEntry(e: u32, plane: *const c_char, parent: *mut u32) -> i32;
    pub fn IORegistryEntryGetChildIterator(e: u32, plane: *const c_char, it: *mut u32) -> i32;
    pub fn IOServiceOpen(s: u32, task: u32, typ: u32, conn: *mut u32) -> i32;
    pub fn IOServiceClose(c: u32) -> i32;
    pub fn IOConnectCallStructMethod(c: u32, sel: u32, inp: *const c_void, in_size: usize, out: *mut c_void, out_size: *mut usize) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    pub fn CFRelease(o: *const c_void);
}

#[link(name = "SystemConfiguration", kind = "framework")]
extern "C" {
    pub fn SCDynamicStoreCreate(alloc: *const c_void, name: *const c_void, callout: *const c_void, ctx: *const c_void) -> *mut c_void;
    pub fn SCDynamicStoreCopyValue(store: *mut c_void, key: *const c_void) -> *mut c_void;
}

extern "C" {
    pub static mach_task_self_: u32;
    pub fn mach_host_self() -> u32;
    pub fn host_processor_info(host: u32, flavor: i32, count: *mut u32, info: *mut *mut i32, cnt: *mut u32) -> i32;
    pub fn host_statistics64(host: u32, flavor: i32, info: *mut i32, cnt: *mut u32) -> i32;
    pub fn vm_deallocate(task: u32, addr: usize, size: usize) -> i32;
    pub fn mach_timebase_info(info: *mut [u32; 2]) -> i32;
    pub fn proc_listallpids(buf: *mut c_void, size: i32) -> i32;
    pub fn proc_pid_rusage(pid: i32, flavor: i32, buf: *mut c_void) -> i32;
    pub fn proc_pidpath(pid: i32, buf: *mut c_void, size: u32) -> i32;
    pub fn proc_name(pid: i32, buf: *mut c_void, size: u32) -> i32;
}

/// Take ownership of a +1 CoreFoundation object as a Foundation object.
pub unsafe fn owned<T: objc2::Message>(p: *mut c_void) -> Option<Retained<T>> {
    if p.is_null() {
        None
    } else {
        Retained::from_raw(p as *mut T)
    }
}

pub fn props(entry: u32) -> Option<Retained<Dict>> {
    let mut d = null_mut();
    unsafe {
        if IORegistryEntryCreateCFProperties(entry, &mut d, null(), 0) != 0 {
            return None;
        }
        owned(d)
    }
}

/// One registry property (much cheaper than copying the whole property table).
pub fn prop_dict(entry: u32, key: &str) -> Option<Retained<Dict>> {
    let k = NSString::from_str(key);
    let p = unsafe { IORegistryEntryCreateCFProperty(entry, Retained::as_ptr(&k) as *const c_void, null(), 0) };
    let o: Retained<AnyObject> = unsafe { owned(p)? };
    cast::<NSDictionary>(&o)?;
    Some(unsafe { Retained::cast_unchecked(o) })
}

/// Registry services of a class, retained for repeated cheap property reads.
pub fn services(class: &str) -> Vec<u32> {
    let c = CString::new(class).unwrap();
    let mut out = Vec::new();
    unsafe {
        let m = IOServiceMatching(c.as_ptr());
        let mut it = 0u32;
        if m.is_null() || IOServiceGetMatchingServices(0, m, &mut it) != 0 {
            return out;
        }
        loop {
            let s = IOIteratorNext(it);
            if s == 0 {
                break;
            }
            out.push(s); // caller owns the reference
        }
        IOObjectRelease(it);
    }
    out
}

/// Call `f` for every registry service of an IOKit class.
pub fn each_service(class: &str, mut f: impl FnMut(u32)) {
    let c = CString::new(class).unwrap();
    unsafe {
        let m = IOServiceMatching(c.as_ptr());
        let mut it = 0u32;
        if m.is_null() || IOServiceGetMatchingServices(0, m, &mut it) != 0 {
            return;
        }
        loop {
            let s = IOIteratorNext(it);
            if s == 0 {
                break;
            }
            f(s);
            IOObjectRelease(s);
        }
        IOObjectRelease(it);
    }
}

pub fn first_service(class: &str) -> Option<u32> {
    let c = CString::new(class).unwrap();
    let s = unsafe { IOServiceGetMatchingService(0, IOServiceMatching(c.as_ptr())) };
    (s != 0).then_some(s)
}

pub fn cast<T: ClassType>(o: &AnyObject) -> Option<&T> {
    let ok: bool = unsafe { msg_send![o, isKindOfClass: T::class()] };
    ok.then(|| unsafe { &*(o as *const AnyObject as *const T) })
}

pub fn get(d: &Dict, k: &str) -> Option<Retained<AnyObject>> {
    d.objectForKey(&NSString::from_str(k))
}
pub fn get_f64(d: &Dict, k: &str) -> Option<f64> {
    get(d, k).and_then(|o| cast::<NSNumber>(&o).map(|n| n.doubleValue()))
}
pub fn get_i64(d: &Dict, k: &str) -> Option<i64> {
    get(d, k).and_then(|o| cast::<NSNumber>(&o).map(|n| n.longLongValue()))
}
pub fn get_bool(d: &Dict, k: &str) -> Option<bool> {
    get(d, k).and_then(|o| cast::<NSNumber>(&o).map(|n| n.boolValue()))
}
pub fn get_str(d: &Dict, k: &str) -> Option<String> {
    get(d, k).and_then(|o| {
        if let Some(s) = cast::<NSString>(&o) {
            return Some(s.to_string());
        }
        // Device-tree strings are NUL-terminated data blobs.
        cast::<NSData>(&o).map(|d| {
            let b = d.to_vec();
            String::from_utf8_lossy(&b).trim_end_matches('\0').to_string()
        })
    })
}
pub fn get_dict(d: &Dict, k: &str) -> Option<Retained<Dict>> {
    let o = get(d, k)?;
    if cast::<NSDictionary>(&o).is_some() { Some(unsafe { Retained::cast_unchecked::<Dict>(o) }) } else { None }
}

// ---- sysctl ----
pub fn sysctl_raw(name: &str, buf: &mut [u8]) -> Option<usize> {
    let c = CString::new(name).ok()?;
    let mut len = buf.len();
    let r = unsafe { libc::sysctlbyname(c.as_ptr(), buf.as_mut_ptr() as *mut c_void, &mut len, null_mut(), 0) };
    (r == 0).then_some(len)
}
pub fn sysctl_u64(name: &str) -> Option<u64> {
    let mut b = [0u8; 8];
    let n = sysctl_raw(name, &mut b)?;
    Some(match n {
        4 => u32::from_ne_bytes(b[..4].try_into().unwrap()) as u64,
        8 => u64::from_ne_bytes(b),
        _ => return None,
    })
}
pub fn sysctl_i32(name: &str) -> Option<i32> {
    let mut b = [0u8; 4];
    sysctl_raw(name, &mut b).map(|_| i32::from_ne_bytes(b))
}
pub fn sysctl_string(name: &str) -> Option<String> {
    let mut b = [0u8; 256];
    let n = sysctl_raw(name, &mut b)?;
    Some(String::from_utf8_lossy(&b[..n]).trim_end_matches('\0').to_string())
}

pub fn host() -> u32 {
    use std::sync::OnceLock;
    static H: OnceLock<u32> = OnceLock::new();
    *H.get_or_init(|| unsafe { mach_host_self() })
}

/// Mach absolute time ticks -> nanoseconds factor.
pub fn timebase() -> f64 {
    let mut tb = [0u32; 2];
    unsafe { mach_timebase_info(&mut tb) };
    if tb[1] == 0 { 1.0 } else { tb[0] as f64 / tb[1] as f64 }
}

#[repr(C)]
#[derive(Default)]
pub struct RusageV2 {
    pub uuid: [u8; 16],
    pub user_time: u64,
    pub system_time: u64,
    pub pkg_idle_wkups: u64,
    pub interrupt_wkups: u64,
    pub pageins: u64,
    pub wired_size: u64,
    pub resident_size: u64,
    pub phys_footprint: u64,
    pub proc_start_abstime: u64,
    pub proc_exit_abstime: u64,
    pub child_user_time: u64,
    pub child_system_time: u64,
    pub child_pkg_idle_wkups: u64,
    pub child_interrupt_wkups: u64,
    pub child_pageins: u64,
    pub child_elapsed_abstime: u64,
    pub diskio_bytesread: u64,
    pub diskio_byteswritten: u64,
}

pub fn rusage(pid: i32) -> Option<RusageV2> {
    let mut r = RusageV2::default();
    let ok = unsafe { proc_pid_rusage(pid, 2, &mut r as *mut _ as *mut c_void) } == 0;
    ok.then_some(r)
}
