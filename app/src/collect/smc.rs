//! Read-only access to the System Management Controller (AppleSMC user client).
//! Undocumented interface: everything here is capability-checked and only
//! READ commands are ever issued. No write command exists in this module.

use crate::ffi;
use std::collections::HashMap;
use std::ffi::c_void;

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Vers {
    major: u8,
    minor: u8,
    build: u8,
    reserved: u8,
    release: u16,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct PLimit {
    version: u16,
    length: u16,
    cpu: u32,
    gpu: u32,
    mem: u32,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct KeyInfo {
    pub size: u32,
    pub typ: u32,
    attr: u8,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct KeyData {
    key: u32,
    vers: Vers,
    plimit: PLimit,
    info: KeyInfo,
    result: u8,
    status: u8,
    data8: u8,
    data32: u32,
    bytes: [u8; 32],
}

const CMD_READ_BYTES: u8 = 5;
const CMD_READ_INDEX: u8 = 8;
const CMD_READ_KEYINFO: u8 = 9;

pub fn fourcc(s: &str) -> u32 {
    let b = s.as_bytes();
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}
pub fn key_str(k: u32) -> String {
    String::from_utf8_lossy(&k.to_be_bytes()).into_owned()
}

pub struct Smc {
    conn: u32,
    info: HashMap<u32, Option<KeyInfo>>,
}

unsafe impl Send for Smc {}

impl Drop for Smc {
    fn drop(&mut self) {
        unsafe { ffi::IOServiceClose(self.conn) };
    }
}

impl Smc {
    pub fn open() -> Option<Smc> {
        let svc = ffi::first_service("AppleSMC")?;
        let mut conn = 0;
        let kr = unsafe { ffi::IOServiceOpen(svc, ffi::mach_task_self_, 0, &mut conn) };
        unsafe { ffi::IOObjectRelease(svc) };
        (kr == 0 && conn != 0).then(|| Smc { conn, info: HashMap::new() })
    }

    fn call(&self, inp: &KeyData) -> Option<KeyData> {
        let mut out = KeyData::default();
        let mut size = std::mem::size_of::<KeyData>();
        let kr = unsafe {
            ffi::IOConnectCallStructMethod(
                self.conn,
                2, // kSMCHandleYPCEvent
                inp as *const _ as *const c_void,
                std::mem::size_of::<KeyData>(),
                &mut out as *mut _ as *mut c_void,
                &mut size,
            )
        };
        (kr == 0 && out.result == 0).then_some(out)
    }

    pub fn key_info(&mut self, key: u32) -> Option<KeyInfo> {
        if let Some(i) = self.info.get(&key) {
            return *i;
        }
        let inp = KeyData { key, data8: CMD_READ_KEYINFO, ..Default::default() };
        let i = self.call(&inp).map(|o| o.info).filter(|i| i.size > 0 && i.size <= 32);
        self.info.insert(key, i);
        i
    }

    fn read_raw(&mut self, key: u32) -> Option<(KeyInfo, [u8; 32])> {
        let info = self.key_info(key)?;
        let mut inp = KeyData { key, data8: CMD_READ_BYTES, ..Default::default() };
        inp.info.size = info.size;
        self.call(&inp).map(|o| (info, o.bytes))
    }

    pub fn read(&mut self, key: u32) -> Option<f64> {
        let (info, b) = self.read_raw(key)?;
        let t = key_str(info.typ);
        let v = match t.as_str() {
            "flt " if info.size == 4 => f32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
            "sp78" => i16::from_be_bytes([b[0], b[1]]) as f64 / 256.0,
            "fpe2" => u16::from_be_bytes([b[0], b[1]]) as f64 / 4.0,
            "ui8 " => b[0] as f64,
            "ui16" => u16::from_be_bytes([b[0], b[1]]) as f64,
            "ui32" => u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as f64,
            _ => return None,
        };
        v.is_finite().then_some(v)
    }

    pub fn read_str(&mut self, key: &str) -> Option<f64> {
        self.read(fourcc(key))
    }

    pub fn key_count(&mut self) -> u32 {
        self.read_str("#KEY").unwrap_or(0.0) as u32
    }

    pub fn key_at(&self, index: u32) -> Option<u32> {
        let inp = KeyData { data8: CMD_READ_INDEX, data32: index, ..Default::default() };
        self.call(&inp).map(|o| o.key)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn layout_matches_kernel_struct() {
        assert_eq!(std::mem::size_of::<super::KeyData>(), 80);
        assert_eq!(super::key_str(super::fourcc("TB0T")), "TB0T");
    }
}
