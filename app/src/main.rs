//! Veyra — a lightweight native macOS menu bar system monitor.
//!
//!   veyra                         run as a menu bar app
//!   veyra --screenshot out.png    render a preview of the panels and exit
//!   veyra --self-test out.json    exercise the core loop and exit
//!   veyra --write-iconset dir     export the app icon
#![allow(unused_unsafe, clippy::missing_safety_doc)]

mod clock;
mod collect;
mod engine;
mod ffi;
mod format;
mod history;
mod notify;
mod prefs;
mod widgets;
mod ui;

use objc2::runtime::ProtocolObject;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
use std::path::PathBuf;
use ui::menubar::{AppDelegate, Mode};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).map(PathBuf::from);

    if let Some(dir) = value("--write-iconset") {
        ui::icon::write_iconset(&dir);
        return;
    }
    let mode = if let Some(p) = value("--screenshot") {
        Mode::Screenshot(p)
    } else if let Some(p) = value("--self-test") {
        Mode::SelfTest(p)
    } else if let Some(p) = value("--settings-shots") {
        Mode::SettingsShots(p)
    } else {
        Mode::Normal
    };
    let test = !matches!(mode, Mode::Normal);

    // Checks never read or overwrite the person's saved preferences.
    prefs::init(if test { None } else { Some(prefs::default_path()) });
    if test {
        let mut p = prefs::lock();
        for k in ["cpu", "gpu", "memory", "network", "storage", "sensors", "battery", "clock"] {
            p.set(&format!("{k}.show"), 1);
        }
        p.set("perf.diag", 1);
        // Developer aid: VEYRA_SHOTS_WIDGETS=all switches every widget on, so the
        // Widgets tab shots show every widget's options.
        if std::env::var("VEYRA_SHOTS_WIDGETS").is_ok_and(|v| v == "all") {
            for m in engine::MODULES {
                widgets::reorder(m, widgets::catalog(m), &mut p);
            }
        }
    }

    let mtm = MainThreadMarker::new().expect("must start on the main thread");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    let hw = engine::Hardware::detect();
    let mut ctl = ui::menubar::control_from(&prefs::lock(), test);
    if test {
        // Collect process and sensor data as if the CPU popover were open.
        ctl.popover = Some(engine::Module::Cpu);
    }
    engine::start(hw, ctl);
    ui::menubar::set_fast(test);

    let delegate = AppDelegate::new(mtm, mode);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    app.run();
}
