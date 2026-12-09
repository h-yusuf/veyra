//! Bluetooth: paired devices from IOBluetooth, battery levels from the
//! HID device-management registry entries. Disabled by default.

use crate::ffi;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::msg_send;
use objc2_foundation::{NSArray, NSString};

#[link(name = "IOBluetooth", kind = "framework")]
extern "C" {}

#[derive(Clone)]
pub struct BtDevice {
    pub name: String,
    pub connected: bool,
    pub battery: Option<i64>,
}

#[derive(Clone, Default)]
pub struct BtSnap {
    pub sampled: bool,
    pub available: bool,
    pub devices: Vec<BtDevice>,
}

fn batteries() -> Vec<(String, i64)> {
    let mut out = Vec::new();
    ffi::each_service("AppleDeviceManagementHIDEventService", |s| {
        if let Some(p) = ffi::props(s) {
            if let (Some(n), Some(b)) = (ffi::get_str(&p, "Product"), ffi::get_i64(&p, "BatteryPercent")) {
                out.push((n, b));
            }
        }
    });
    out
}

pub fn sample() -> BtSnap {
    let mut snap = BtSnap { sampled: true, ..Default::default() };
    let Some(cls) = AnyClass::get(c"IOBluetoothDevice") else { return snap };
    let devices: Option<Retained<NSArray<AnyObject>>> = unsafe { msg_send![cls, pairedDevices] };
    snap.available = true;
    let bats = batteries();
    for d in devices.iter().flat_map(|a| a.iter()) {
        let name: Option<Retained<NSString>> = unsafe { msg_send![&*d, name] };
        let connected: bool = unsafe { msg_send![&*d, isConnected] };
        let name = name.map(|n| n.to_string()).unwrap_or_else(|| "Unknown device".into());
        let battery = bats.iter().find(|(n, _)| *n == name).map(|(_, b)| *b);
        snap.devices.push(BtDevice { name, connected, battery });
    }
    snap.devices.sort_by_key(|d| (!d.connected, d.name.clone()));
    snap
}
