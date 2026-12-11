//! Global keyboard shortcuts that open a module's popup (Stats popup
//! "Keyboard shortcut"), via Carbon RegisterEventHotKey: no Accessibility
//! permission needed. Prefs value: key code | Carbon modifiers << 16; 0 = off.

use crate::engine::{Module, MODULES};
use crate::prefs;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSButton, NSEvent, NSEventMask, NSEventModifierFlags, NSImage};
use objc2_foundation::NSString;
use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::{null_mut, NonNull};

/// Modules whose popup has a "Keyboard shortcut" row (Stats: all but Bluetooth).
pub const MODULES_WITH_SHORTCUT: [Module; 7] =
    [Module::Cpu, Module::Gpu, Module::Memory, Module::Network, Module::Storage, Module::Sensors, Module::Battery];

// Carbon modifier bits (Events.h).
const CMD: i32 = 0x100;
const SHIFT: i32 = 0x200;
const OPTION: i32 = 0x800;
const CONTROL: i32 = 0x1000;

#[repr(C)]
struct EventTypeSpec {
    class: u32,
    kind: u32,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct HotKeyId {
    sig: u32,
    id: u32,
}

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn GetApplicationEventTarget() -> *mut c_void;
    fn InstallEventHandler(
        target: *mut c_void,
        handler: extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32,
        n: usize, // ItemCount
        list: *const EventTypeSpec,
        user: *mut c_void,
        out: *mut *mut c_void,
    ) -> i32;
    fn RegisterEventHotKey(code: u32, mods: u32, id: HotKeyId, target: *mut c_void, opts: u32, out: *mut *mut c_void) -> i32;
    fn UnregisterEventHotKey(r: *mut c_void) -> i32;
    fn GetEventParameter(ev: *mut c_void, name: u32, typ: u32, out_type: *mut u32, size: usize, out_size: *mut usize, data: *mut c_void) -> i32;
}

fn fourcc(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}

struct Rec {
    key: String,
    button: Retained<NSButton>,
    monitor: Retained<AnyObject>,
    value: i32,
}

thread_local! {
    /// (pref value, hot key ref) per module index.
    static REGISTERED: RefCell<Vec<(i32, *mut c_void)>> = RefCell::new(vec![(0, null_mut()); MODULES.len()]);
    static HANDLER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static RECORDING: RefCell<Option<Rec>> = const { RefCell::new(None) };
}

fn key_name(code: i32) -> Option<&'static str> {
    const KEYS: &[(i32, &str)] = &[
        (0, "A"), (1, "S"), (2, "D"), (3, "F"), (4, "H"), (5, "G"), (6, "Z"), (7, "X"), (8, "C"), (9, "V"), (11, "B"), (12, "Q"),
        (13, "W"), (14, "E"), (15, "R"), (16, "Y"), (17, "T"), (18, "1"), (19, "2"), (20, "3"), (21, "4"), (22, "6"), (23, "5"),
        (24, "="), (25, "9"), (26, "7"), (27, "-"), (28, "8"), (29, "0"), (30, "]"), (31, "O"), (32, "U"), (33, "["), (34, "I"),
        (35, "P"), (36, "Return"), (37, "L"), (38, "J"), (39, "'"), (40, "K"), (41, ";"), (42, "\\"), (43, ","), (44, "/"),
        (45, "N"), (46, "M"), (47, "."), (48, "Tab"), (49, "Space"), (50, "`"), (51, "Delete"), (96, "F5"), (97, "F6"),
        (98, "F7"), (99, "F3"), (100, "F8"), (101, "F9"), (103, "F11"), (109, "F10"), (111, "F12"), (115, "Home"),
        (116, "Page Up"), (117, "Forward Delete"), (118, "F4"), (119, "End"), (120, "F2"), (121, "Page Down"), (122, "F1"),
        (123, "Left"), (124, "Right"), (125, "Down"), (126, "Up"),
    ];
    KEYS.iter().find(|(c, _)| *c == code).map(|(_, n)| *n)
}

/// "Control + Shift + C"-style label, as Stats' KeyboardShartcutView shows it
/// (modifiers in Stats' order: Control, Shift, Command, Option).
pub fn label(v: i32) -> String {
    if v == 0 {
        return "Disabled".into();
    }
    let (code, mods) = (v & 0xffff, v >> 16);
    let mut parts: Vec<String> =
        [(CONTROL, "Control"), (SHIFT, "Shift"), (CMD, "Command"), (OPTION, "Option")].iter().filter(|(b, _)| mods & b != 0).map(|(_, n)| n.to_string()).collect();
    parts.push(key_name(code).map(str::to_string).unwrap_or_else(|| format!("Key {code}")));
    parts.join(" + ")
}

extern "C" fn on_hotkey(_call: *mut c_void, ev: *mut c_void, _user: *mut c_void) -> i32 {
    let mut id = HotKeyId { sig: 0, id: 0 };
    let ok = unsafe {
        GetEventParameter(
            ev,
            fourcc(b"----"),
            fourcc(b"hkid"),
            null_mut(),
            std::mem::size_of::<HotKeyId>(),
            null_mut(),
            &mut id as *mut HotKeyId as *mut c_void,
        )
    } == 0;
    if let (true, Some(m)) = (ok, MODULES.get(id.id as usize)) {
        // Only modules that are in the menu bar have a popover to open.
        let shown = super::menubar::UI.with(|u| u.borrow().as_ref().is_some_and(|u| u.shown[m.index()]));
        if shown {
            super::menubar::toggle_popover(*m, None);
        }
    }
    0
}

fn unregister_all() {
    REGISTERED.with(|r| {
        for slot in r.borrow_mut().iter_mut() {
            if !slot.1.is_null() {
                unsafe { UnregisterEventHotKey(slot.1) };
            }
            *slot = (0, null_mut());
        }
    });
}

/// Register the shortcuts saved in preferences (called whenever prefs apply).
pub fn sync() {
    if RECORDING.with(|r| r.borrow().is_some()) {
        return; // re-registered when recording stops
    }
    let want: Vec<(usize, i32)> = {
        let p = prefs::lock();
        MODULES_WITH_SHORTCUT.iter().map(|m| (m.index(), p.get(&format!("{}.shortcut", m.key())))).collect()
    };
    if want.iter().all(|(_, v)| *v == 0) && REGISTERED.with(|r| r.borrow().iter().all(|s| s.1.is_null())) {
        return; // nothing to do; never touch Carbon
    }
    if !HANDLER.with(|h| h.replace(true)) {
        let spec = EventTypeSpec { class: fourcc(b"keyb"), kind: 5 }; // kEventHotKeyPressed
        unsafe { InstallEventHandler(GetApplicationEventTarget(), on_hotkey, 1, &spec, null_mut(), null_mut()) };
    }
    REGISTERED.with(|r| {
        let mut r = r.borrow_mut();
        for (i, v) in want {
            if r[i].0 == v {
                continue;
            }
            if !r[i].1.is_null() {
                unsafe { UnregisterEventHotKey(r[i].1) };
            }
            let mut out = null_mut();
            if v != 0 {
                let id = HotKeyId { sig: fourcc(b"VEYR"), id: i as u32 };
                let err = unsafe { RegisterEventHotKey((v & 0xffff) as u32, (v >> 16) as u32, id, GetApplicationEventTarget(), 0, &mut out) };
                if err != 0 {
                    eprintln!("keyboard shortcut {}: already in use ({err})", label(v));
                    out = null_mut();
                }
            }
            r[i] = (v, out);
        }
    });
}

fn set_button(b: &NSButton, title: &str, symbol: &str) {
    b.setTitle(&NSString::from_str(title));
    if let Some(img) = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(symbol), None) {
        b.setImage(Some(&img));
    }
}

/// Recorder button for the "Keyboard shortcut" row (Stats: value + record/stop icon).
pub fn button(key: &str, target: &AnyObject, action: objc2::runtime::Sel, tag: isize, mtm: objc2::MainThreadMarker) -> Retained<NSButton> {
    let b = unsafe { NSButton::buttonWithTitle_target_action(&NSString::from_str(""), Some(target), Some(action), mtm) };
    b.setBordered(false);
    b.setImagePosition(objc2_app_kit::NSCellImagePosition::ImageRight);
    b.setTag(tag);
    set_button(&b, &label(prefs::lock().get(key)), "record.circle");
    b
}

/// Start recording into `key`, or stop (and save) if already recording.
pub fn toggle_record(key: &str, b: &NSButton) {
    if let Some(rec) = RECORDING.with(|r| r.borrow_mut().take()) {
        unsafe { NSEvent::removeMonitor(&rec.monitor) };
        // Stats: stopping without pressing a key disables the shortcut.
        {
            let mut p = prefs::lock();
            p.set(&rec.key, rec.value);
            p.save();
        }
        set_button(&rec.button, &label(rec.value), "record.circle");
        sync();
        if rec.key == key {
            return;
        }
    }
    unregister_all(); // so the current shortcut reaches the recorder
    let block = RcBlock::new(|e: NonNull<NSEvent>| -> *mut NSEvent {
        let ev = unsafe { e.as_ref() };
        let f = ev.modifierFlags();
        let mut mods = 0;
        for (flag, bit) in [
            (NSEventModifierFlags::Command, CMD),
            (NSEventModifierFlags::Shift, SHIFT),
            (NSEventModifierFlags::Option, OPTION),
            (NSEventModifierFlags::Control, CONTROL),
        ] {
            if f.contains(flag) {
                mods |= bit;
            }
        }
        // A global shortcut needs Command, Option or Control, or it would eat typing.
        if mods & (CMD | OPTION | CONTROL) == 0 {
            return e.as_ptr();
        }
        let v = ev.keyCode() as i32 | (mods << 16);
        RECORDING.with(|r| {
            if let Some(rec) = r.borrow_mut().as_mut() {
                rec.value = v;
                rec.button.setTitle(&NSString::from_str(&label(v)));
            }
        });
        null_mut()
    });
    let Some(monitor) = (unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &block) }) else { return };
    set_button(b, "Listening...", "stop.circle.fill");
    RECORDING.with(|r| *r.borrow_mut() = Some(Rec { key: key.to_string(), button: objc2::Message::retain(b), monitor, value: 0 }));
}

/// Abandon a recording without saving (the recorder button is going away).
pub fn cancel_record() {
    if let Some(rec) = RECORDING.with(|r| r.borrow_mut().take()) {
        unsafe { NSEvent::removeMonitor(&rec.monitor) };
        sync();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn labels() {
        assert_eq!(label(0), "Disabled");
        // cmdKey 0x100 | shiftKey 0x200, key code 8 = C
        assert_eq!(label(8 | (0x300 << 16)), "Shift + Command + C");
        // controlKey 0x1000 | optionKey 0x800, key code 18 = 1
        assert_eq!(label(18 | (0x1800 << 16)), "Control + Option + 1");
        assert_eq!(label(122 | (0x100 << 16)), "Command + F1");
    }
}
