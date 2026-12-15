//! Settings window: native sidebar (NSSplitViewController + source-list table)
//! and one pane per section built from a declarative row table.

use super::menubar;
use super::panel::PanelView;
use crate::engine::{self, Module, COLLS};
use crate::format;
use crate::prefs;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, ProtocolObject};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSButton, NSColor, NSControlSize, NSControlTextEditingDelegate, NSFont, NSImage, NSImageView,
    NSLayoutAttribute, NSObjectNSKeyValueBindingCreation, NSPopUpButton, NSScrollView, NSSplitViewController, NSSplitViewItem, NSStackView, NSSwitch,
    NSTableCellView, NSTableColumn, NSTableView, NSTableViewDataSource, NSTableViewDelegate, NSTableViewStyle,
    NSTextField, NSUserInterfaceItemIdentification, NSUserInterfaceLayoutOrientation, NSView, NSViewController, NSWindow, NSWindowDelegate,
    NSWindowStyleMask,
};
use objc2_foundation::{NSBundle, NSError, NSIndexSet, NSInteger, NSNotification, NSObject, NSObjectProtocol, NSSize, NSString};
use std::cell::{Cell, RefCell};

#[link(name = "ServiceManagement", kind = "framework")]
extern "C" {}

/// Sidebar, in Stats' order: Dashboard, the modules, then app settings.
pub const PANES: [(&str, &str); 14] = [
    ("Dashboard", "square.grid.3x3.fill"),
    ("CPU", "cpu"),
    ("GPU", "square.stack.3d.up"),
    ("RAM", "memorychip"),
    ("Disk", "internaldrive"),
    ("Sensors", "thermometer.medium"),
    ("Network", "network"),
    ("Battery", "battery.75percent"),
    ("Bluetooth", "antenna.radiowaves.left.and.right"),
    ("Clock", "clock"),
    ("General", "gearshape"),
    ("Appearance", "paintbrush"),
    ("Performance", "gauge.with.dots.needle.33percent"),
    ("About", "info.circle"),
];
const DASHBOARD: usize = 0;
const CPU: usize = 1;
const GPU: usize = 2;
const RAM: usize = 3;
const DISK: usize = 4;
const SENSORS: usize = 5;
const NETWORK: usize = 6;
const BATTERY: usize = 7;
const BLUETOOTH: usize = 8;
const CLOCK: usize = 9;
const GENERAL: usize = 10;
const APPEARANCE: usize = 11;
const PERFORMANCE: usize = 12;
const ABOUT: usize = 13;

/// The module a sidebar pane belongs to.
fn pane_module(idx: usize) -> Option<Module> {
    Some(match idx {
        CPU => Module::Cpu,
        GPU => Module::Gpu,
        RAM => Module::Memory,
        DISK => Module::Storage,
        SENSORS => Module::Sensors,
        NETWORK => Module::Network,
        BATTERY => Module::Battery,
        BLUETOOTH => Module::Bluetooth,
        CLOCK => Module::Clock,
        _ => return None,
    })
}

/// Module settings tabs, in Stats' order (Kit/module/window.swift).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Module,
    Widgets,
    Popup,
    Notifications,
}
const TABS: [(Tab, &str, &str); 4] = [
    (Tab::Module, "Module", ""),
    (Tab::Widgets, "Widgets", "No available widgets to configure"),
    (Tab::Popup, "Popup", "No options to configure for the popup in this module"),
    (Tab::Notifications, "Notifications", "No notifications available in this module"),
];

pub enum Ctl {
    Toggle(&'static str),
    Choice(&'static str, &'static [(&'static str, i32)]),
    LaunchAtLogin,
    Reset,
    Quit,
    Note(&'static str),
    /// Group title; following labelled rows go in a new card.
    Section(&'static str),
    /// One checkbox per sensor / device for a string-list pref.
    Pick(&'static str),
    /// Stats sliderView: 1–100 %.
    Slider(&'static str),
    /// Stats StepperInput: 1–1023 plus a size unit popup (value key, unit key).
    Stepper(&'static str, &'static str),
    /// Stats KeyboardShartcutView.
    Shortcut(&'static str),
    FanNote,
    /// Clock list editor (Stats Clock settings table).
    Clocks,
    /// Which clocks the Clock popup lists.
    ClockPopup,
    Diag,
    About,
    CheckForUpdates,
    AutomaticUpdateChecks,
    AutomaticInstallation,
    /// Stats PreferencesSwitch: switch `key` plus a value control for `key.v`,
    /// enabled only while the switch is on.
    Alert(&'static str, Val),
    /// One threshold popup per sensor / device, stored "id:value" in a list pref.
    Levels(&'static str),
}

/// Value control of an `Alert` row.
pub enum Val {
    /// Stats StepperInput: 1..=max with a unit label ("" = none).
    Step(i32, &'static str),
    /// StepperInput with a unit popup stored in the given key.
    Units(i32, &'static str, &'static [(&'static str, i32)]),
    Pick(&'static [(&'static str, i32)]),
}

pub struct Row {
    pub pane: usize,
    /// Tab of a module pane; ignored on other panes (use Tab::Module).
    pub tab: Tab,
    pub label: &'static str,
    pub ctl: Ctl,
}

const IV_FAST: &[(&str, i32)] = &[("0.5 s", 500), ("1 s", 1000), ("2 s", 2000), ("3 s", 3000), ("5 s", 5000), ("10 s", 10000)];
const IV_SLOW: &[(&str, i32)] = &[("1 s", 1000), ("2 s", 2000), ("5 s", 5000), ("10 s", 10000), ("30 s", 30000), ("1 min", 60000)];
const IV_VSLOW: &[(&str, i32)] = &[("10 s", 10000), ("30 s", 30000), ("1 min", 60000), ("2 min", 120000), ("5 min", 300000)];
/// Stats NumbersOfProcesses.
const TOP: &[(&str, i32)] = &[("0", 0), ("3", 3), ("5", 5), ("8", 8), ("10", 10), ("15", 15)];
/// Stats ReaderUpdateIntervals.
const IV_STATS: &[(&str, i32)] = &[
    ("1 sec", 1000),
    ("2 sec", 2000),
    ("3 sec", 3000),
    ("5 sec", 5000),
    ("10 sec", 10000),
    ("15 sec", 15000),
    ("30 sec", 30000),
    ("60 sec", 60000),
];
/// Stats LineChartHistory.
const HISTORY: &[(&str, i32)] = &[("1 minute", 60), ("2 minutes", 120), ("3 minutes", 180), ("5 minutes", 300), ("10 minutes", 600)];
/// Stats Scale.allCases (separators dropped).
const SCALE: &[(&str, i32)] = &[("None", 0), ("Linear", 1), ("Square", 2), ("Cube", 3), ("Logarithmic", 4), ("Fixed scale", 5)];
/// Stats SizeUnit.allCases (power of 1000).
const SIZE_UNITS: &[(&str, i32)] = &[("Bytes", 0), ("KB", 1), ("MB", 2), ("GB", 3), ("TB", 4)];
const COLORS: &[(&str, i32)] = super::panel::COLORS;
/// Stats notificationLevels (Kit/types.swift), in percent; 0 = Disabled.
const LEVELS: &[(&str, i32)] = &[
    ("Disabled", 0), ("3%", 3), ("5%", 5), ("10%", 10), ("15%", 15), ("20%", 20), ("25%", 25), ("30%", 30), ("35%", 35), ("40%", 40),
    ("45%", 45), ("50%", 50), ("55%", 55), ("60%", 60), ("65%", 65), ("70%", 70), ("75%", 75), ("80%", 80), ("85%", 85), ("90%", 90),
    ("95%", 95), ("97%", 97), ("100%", 100),
];
/// Stats Sensors temperatureList, °C.
const TEMPS: &[i32] = &[30, 35, 40, 45, 50, 55, 60, 65, 70, 75, 80, 85, 90, 96, 100, 105, 110];
const PCT: Val = Val::Step(100, "%");

pub const ROWS: &[Row] = &[
    Row { pane: GENERAL, tab: Tab::Module, label: "Launch at login", ctl: Ctl::LaunchAtLogin },
    Row { pane: GENERAL, tab: Tab::Module, label: "Show icon in Dock", ctl: Ctl::Toggle("general.dock") },
    Row { pane: GENERAL, tab: Tab::Module, label: "Slow down in Low Power Mode", ctl: Ctl::Toggle("general.lowpower") },
    Row { pane: GENERAL, tab: Tab::Module, label: "", ctl: Ctl::Section("Menu bar") },
    Row { pane: GENERAL, tab: Tab::Module, label: "CPU", ctl: Ctl::Toggle("cpu.show") },
    Row { pane: GENERAL, tab: Tab::Module, label: "GPU", ctl: Ctl::Toggle("gpu.show") },
    Row { pane: GENERAL, tab: Tab::Module, label: "RAM", ctl: Ctl::Toggle("memory.show") },
    Row { pane: GENERAL, tab: Tab::Module, label: "Disk", ctl: Ctl::Toggle("storage.show") },
    Row { pane: GENERAL, tab: Tab::Module, label: "Sensors", ctl: Ctl::Toggle("sensors.show") },
    Row { pane: GENERAL, tab: Tab::Module, label: "Network", ctl: Ctl::Toggle("network.show") },
    Row { pane: GENERAL, tab: Tab::Module, label: "Battery", ctl: Ctl::Toggle("battery.show") },
    Row { pane: GENERAL, tab: Tab::Module, label: "Bluetooth", ctl: Ctl::Toggle("bluetooth.show") },
    Row { pane: GENERAL, tab: Tab::Module, label: "Clock", ctl: Ctl::Toggle("clock.show") },
    Row { pane: GENERAL, tab: Tab::Module, label: "", ctl: Ctl::Note("Hidden modules stop sampling. Hold ⌘ and drag items in the menu bar to reorder them.") },
    Row { pane: GENERAL, tab: Tab::Module, label: "", ctl: Ctl::Section("") },
    Row { pane: GENERAL, tab: Tab::Module, label: "Settings", ctl: Ctl::Reset },
    Row { pane: GENERAL, tab: Tab::Module, label: "Veyra", ctl: Ctl::Quit },
    Row { pane: CPU, tab: Tab::Module, label: "Per-core bars", ctl: Ctl::Toggle("cpu.percore") },
    Row { pane: CPU, tab: Tab::Module, label: "Update interval", ctl: Ctl::Choice("cpu.interval", IV_FAST) },
    Row { pane: CPU, tab: Tab::Module, label: "Update interval for top processes", ctl: Ctl::Choice("cpu.top_interval", IV_STATS) },
    Row { pane: CPU, tab: Tab::Module, label: "", ctl: Ctl::Section("") },
    Row { pane: CPU, tab: Tab::Module, label: "Number of top processes", ctl: Ctl::Choice("cpu.top", TOP) },
    Row { pane: CPU, tab: Tab::Module, label: "", ctl: Ctl::Note("Frequency is not exposed by public macOS interfaces on Apple Silicon and is shown as not available.") },
    Row { pane: CPU, tab: Tab::Popup, label: "Keyboard shortcut", ctl: Ctl::Shortcut("cpu.shortcut") },
    Row { pane: CPU, tab: Tab::Popup, label: "", ctl: Ctl::Section("") },
    Row { pane: CPU, tab: Tab::Popup, label: "System color", ctl: Ctl::Choice("cpu.color_system", COLORS) },
    Row { pane: CPU, tab: Tab::Popup, label: "User color", ctl: Ctl::Choice("cpu.color_user", COLORS) },
    Row { pane: CPU, tab: Tab::Popup, label: "Idle color", ctl: Ctl::Choice("cpu.color_idle", COLORS) },
    Row { pane: CPU, tab: Tab::Popup, label: "", ctl: Ctl::Section("") },
    Row { pane: CPU, tab: Tab::Popup, label: "Efficiency cores color", ctl: Ctl::Choice("cpu.color_ecores", COLORS) },
    Row { pane: CPU, tab: Tab::Popup, label: "Performance cores color", ctl: Ctl::Choice("cpu.color_pcores", COLORS) },
    Row { pane: CPU, tab: Tab::Popup, label: "", ctl: Ctl::Section("") },
    Row { pane: CPU, tab: Tab::Popup, label: "Chart color", ctl: Ctl::Choice("cpu.chart_color", COLORS) },
    Row { pane: CPU, tab: Tab::Popup, label: "Chart history", ctl: Ctl::Choice("cpu.chart_history", HISTORY) },
    Row { pane: CPU, tab: Tab::Popup, label: "Main chart scaling", ctl: Ctl::Choice("cpu.chart_scale", SCALE) },
    Row { pane: CPU, tab: Tab::Popup, label: "Scale value", ctl: Ctl::Slider("cpu.chart_fixed") },
    Row { pane: GPU, tab: Tab::Module, label: "Update interval", ctl: Ctl::Choice("gpu.interval", IV_FAST) },
    Row { pane: GPU, tab: Tab::Popup, label: "Keyboard shortcut", ctl: Ctl::Shortcut("gpu.shortcut") },
    Row { pane: RAM, tab: Tab::Module, label: "Value", ctl: Ctl::Choice("memory.value", &[("Used %", 0), ("Used GB", 1), ("Pressure %", 2)]) },
    Row { pane: RAM, tab: Tab::Module, label: "Update interval", ctl: Ctl::Choice("memory.interval", IV_FAST) },
    Row { pane: RAM, tab: Tab::Module, label: "Update interval for top processes", ctl: Ctl::Choice("memory.top_interval", IV_STATS) },
    Row { pane: RAM, tab: Tab::Module, label: "", ctl: Ctl::Section("") },
    Row { pane: RAM, tab: Tab::Module, label: "Combined processes", ctl: Ctl::Toggle("memory.combined") },
    Row { pane: RAM, tab: Tab::Module, label: "Number of top processes", ctl: Ctl::Choice("memory.top", TOP) },
    Row { pane: RAM, tab: Tab::Popup, label: "Keyboard shortcut", ctl: Ctl::Shortcut("memory.shortcut") },
    Row { pane: RAM, tab: Tab::Popup, label: "", ctl: Ctl::Section("") },
    Row { pane: RAM, tab: Tab::Popup, label: "App color", ctl: Ctl::Choice("memory.color_app", COLORS) },
    Row { pane: RAM, tab: Tab::Popup, label: "Wired color", ctl: Ctl::Choice("memory.color_wired", COLORS) },
    Row { pane: RAM, tab: Tab::Popup, label: "Compressed color", ctl: Ctl::Choice("memory.color_compressed", COLORS) },
    Row { pane: RAM, tab: Tab::Popup, label: "Free color", ctl: Ctl::Choice("memory.color_free", COLORS) },
    Row { pane: RAM, tab: Tab::Popup, label: "", ctl: Ctl::Section("") },
    Row { pane: RAM, tab: Tab::Popup, label: "Chart color", ctl: Ctl::Choice("memory.chart_color", COLORS) },
    Row { pane: RAM, tab: Tab::Popup, label: "Chart history", ctl: Ctl::Choice("memory.chart_history", HISTORY) },
    Row { pane: RAM, tab: Tab::Popup, label: "Main chart scaling", ctl: Ctl::Choice("memory.chart_scale", SCALE) },
    Row { pane: RAM, tab: Tab::Popup, label: "Scale value", ctl: Ctl::Slider("memory.chart_fixed") },
    Row { pane: NETWORK, tab: Tab::Module, label: "Update interval", ctl: Ctl::Choice("network.interval", IV_FAST) },
    Row { pane: NETWORK, tab: Tab::Module, label: "Number of top processes", ctl: Ctl::Choice("network.top", TOP) },
    Row { pane: NETWORK, tab: Tab::Module, label: "", ctl: Ctl::Section("") },
    Row { pane: NETWORK, tab: Tab::Module, label: "Base", ctl: Ctl::Choice("network.units", &[("Bit", 1), ("Byte", 0)]) },
    Row { pane: NETWORK, tab: Tab::Module, label: "Public IP", ctl: Ctl::Toggle("network.publicip") },
    Row { pane: NETWORK, tab: Tab::Module, label: "Auto-refresh public IP address", ctl: Ctl::Choice("network.ip_refresh", &[("Never", 0), ("Every hour", 1), ("Every 12 hours", 12), ("Every 24 hours", 24)]) },
    Row { pane: NETWORK, tab: Tab::Module, label: "", ctl: Ctl::Section("") },
    Row { pane: NETWORK, tab: Tab::Module, label: "Internet check", ctl: Ctl::Toggle("network.check") },
    Row { pane: NETWORK, tab: Tab::Module, label: "Update interval", ctl: Ctl::Choice("network.check_interval", IV_STATS) },
    Row { pane: NETWORK, tab: Tab::Module, label: "", ctl: Ctl::Note("The active interface is detected automatically. macOS hides the Wi-Fi name unless Location access is granted. Internet check opens one TCP connection to 1.1.1.1 (no data sent) at its update interval, at most every network interval while the popover is open. Public IP asks ipinfo.io when the local address changes and at the auto-refresh interval. Per-app traffic uses macOS nettop only while the Network popover is open.") },
    Row { pane: NETWORK, tab: Tab::Popup, label: "Keyboard shortcut", ctl: Ctl::Shortcut("network.shortcut") },
    Row { pane: NETWORK, tab: Tab::Popup, label: "", ctl: Ctl::Section("") },
    Row { pane: NETWORK, tab: Tab::Popup, label: "Color of download", ctl: Ctl::Choice("network.color_download", COLORS) },
    Row { pane: NETWORK, tab: Tab::Popup, label: "Color of upload", ctl: Ctl::Choice("network.color_upload", COLORS) },
    Row { pane: NETWORK, tab: Tab::Popup, label: "", ctl: Ctl::Section("") },
    Row { pane: NETWORK, tab: Tab::Popup, label: "Reverse order", ctl: Ctl::Toggle("network.reverse") },
    Row { pane: NETWORK, tab: Tab::Popup, label: "", ctl: Ctl::Section("") },
    Row { pane: NETWORK, tab: Tab::Popup, label: "Chart history", ctl: Ctl::Choice("network.chart_history", HISTORY) },
    Row { pane: NETWORK, tab: Tab::Popup, label: "Main chart scaling", ctl: Ctl::Choice("network.chart_scale", SCALE) },
    Row { pane: NETWORK, tab: Tab::Popup, label: "Scale value", ctl: Ctl::Stepper("network.chart_fixed", "network.chart_fixed_unit") },
    Row { pane: NETWORK, tab: Tab::Popup, label: "", ctl: Ctl::Section("") },
    Row { pane: NETWORK, tab: Tab::Popup, label: "Public IP", ctl: Ctl::Toggle("network.publicip") },
    Row { pane: NETWORK, tab: Tab::Popup, label: "Show country code instead of emoji", ctl: Ctl::Toggle("network.countrycode") },
    Row { pane: DISK, tab: Tab::Module, label: "Update interval", ctl: Ctl::Choice("storage.interval", IV_SLOW) },
    Row { pane: DISK, tab: Tab::Module, label: "", ctl: Ctl::Section("") },
    Row { pane: DISK, tab: Tab::Module, label: "Number of top processes", ctl: Ctl::Choice("storage.top", TOP) },
    Row { pane: DISK, tab: Tab::Module, label: "", ctl: Ctl::Section("") },
    Row { pane: DISK, tab: Tab::Module, label: "Show removable disks", ctl: Ctl::Toggle("storage.removable") },
    Row { pane: DISK, tab: Tab::Module, label: "", ctl: Ctl::Section("SMART") },
    Row { pane: DISK, tab: Tab::Module, label: "SMART", ctl: Ctl::Toggle("storage.smart") },
    Row { pane: DISK, tab: Tab::Module, label: "Update interval", ctl: Ctl::Choice("storage.smart_interval", IV_STATS) },
    Row { pane: DISK, tab: Tab::Popup, label: "Keyboard shortcut", ctl: Ctl::Shortcut("storage.shortcut") },
    Row { pane: DISK, tab: Tab::Popup, label: "", ctl: Ctl::Section("") },
    Row { pane: DISK, tab: Tab::Popup, label: "Main color", ctl: Ctl::Choice("storage.color_main", COLORS) },
    Row { pane: DISK, tab: Tab::Popup, label: "Write color", ctl: Ctl::Choice("storage.color_write", COLORS) },
    Row { pane: DISK, tab: Tab::Popup, label: "Read color", ctl: Ctl::Choice("storage.color_read", COLORS) },
    Row { pane: DISK, tab: Tab::Popup, label: "", ctl: Ctl::Section("") },
    Row { pane: DISK, tab: Tab::Popup, label: "Chart history", ctl: Ctl::Choice("storage.chart_history", HISTORY) },
    Row { pane: DISK, tab: Tab::Popup, label: "Reverse order", ctl: Ctl::Toggle("storage.reverse") },
    Row { pane: BATTERY, tab: Tab::Module, label: "Update interval", ctl: Ctl::Choice("battery.interval", IV_SLOW) },
    Row { pane: BATTERY, tab: Tab::Module, label: "", ctl: Ctl::Section("") },
    Row { pane: BATTERY, tab: Tab::Module, label: "Time format", ctl: Ctl::Choice("battery.timeformat", &[("Short", 0), ("Long", 1)]) },
    Row { pane: BATTERY, tab: Tab::Popup, label: "Keyboard shortcut", ctl: Ctl::Shortcut("battery.shortcut") },
    Row { pane: SENSORS, tab: Tab::Module, label: "Menu bar shows", ctl: Ctl::Choice("sensors.source", &[("CPU average", 0), ("CPU hottest", 1), ("GPU", 2), ("Battery", 3), ("SSD", 4)]) },
    Row { pane: SENSORS, tab: Tab::Module, label: "Temperature unit", ctl: Ctl::Choice("sensors.unit", &[("Celsius", 0), ("Fahrenheit", 1)]) },
    Row { pane: SENSORS, tab: Tab::Module, label: "Update interval", ctl: Ctl::Choice("sensors.interval", IV_SLOW) },
    Row { pane: SENSORS, tab: Tab::Module, label: "Show fans", ctl: Ctl::FanNote },
    Row { pane: SENSORS, tab: Tab::Module, label: "", ctl: Ctl::Section("") },
    Row { pane: SENSORS, tab: Tab::Module, label: "Show unknown sensors", ctl: Ctl::Toggle("sensors.unknown") },
    Row { pane: SENSORS, tab: Tab::Module, label: "Stack widget", ctl: Ctl::Pick("sensors.list") },
    Row { pane: SENSORS, tab: Tab::Module, label: "", ctl: Ctl::Note("Only sensors this Mac actually reports are listed. Nothing is estimated.") },
    Row { pane: SENSORS, tab: Tab::Popup, label: "Keyboard shortcut", ctl: Ctl::Shortcut("sensors.shortcut") },
    Row { pane: SENSORS, tab: Tab::Popup, label: "", ctl: Ctl::Section("") },
    Row { pane: SENSORS, tab: Tab::Popup, label: "Fan value", ctl: Ctl::Choice("sensors.popup_fanvalue", &[("RPM", 0), ("Percentage", 1)]) },
    Row { pane: BLUETOOTH, tab: Tab::Module, label: "Update interval", ctl: Ctl::Choice("bluetooth.interval", IV_VSLOW) },
    Row { pane: BLUETOOTH, tab: Tab::Module, label: "Stack widget", ctl: Ctl::Pick("bluetooth.list") },
    Row { pane: BLUETOOTH, tab: Tab::Module, label: "", ctl: Ctl::Note("Off by default to save energy. macOS asks for Bluetooth permission the first time.") },
    Row { pane: CLOCK, tab: Tab::Module, label: "", ctl: Ctl::Clocks },
    Row { pane: CLOCK, tab: Tab::Module, label: "", ctl: Ctl::Note("Formats use Unicode date patterns (yyyy-MM-dd HH:mm:ss). The menu bar repaints only when the shown text changes: every second when a format shows seconds, else once a minute.") },
    Row { pane: CLOCK, tab: Tab::Popup, label: "Calendar", ctl: Ctl::Toggle("clock.calendar") },
    Row { pane: CLOCK, tab: Tab::Popup, label: "Show week numbers", ctl: Ctl::Toggle("clock.weeknumbers") },
    Row { pane: CLOCK, tab: Tab::Popup, label: "Clocks", ctl: Ctl::ClockPopup },
    Row { pane: APPEARANCE, tab: Tab::Module, label: "", ctl: Ctl::Note("Labels and colours are set per widget, as in Stats: open a module and its Widgets tab. Widgets in \"Monochrome accent\" adapt to light and dark menu bars automatically.") },
    Row { pane: PERFORMANCE, tab: Tab::Module, label: "History length", ctl: Ctl::Choice("perf.history", &[("60 samples", 60), ("120 samples", 120), ("300 samples", 300), ("600 samples", 600)]) },
    Row { pane: PERFORMANCE, tab: Tab::Module, label: "Saved history", ctl: Ctl::Choice("history.retention_days", &[("24 hours", 1), ("3 days", 3), ("7 days", 7)]) },
    Row { pane: PERFORMANCE, tab: Tab::Module, label: "", ctl: Ctl::Note("Metric history is sampled once a minute and kept on this Mac. Older samples are removed automatically.") },
    Row { pane: PERFORMANCE, tab: Tab::Module, label: "Menu bar refresh", ctl: Ctl::Choice("perf.adaptive", &[("Eco (lowest energy)", 2), ("Balanced", 1), ("Live (every sample)", 0)]) },
    Row { pane: PERFORMANCE, tab: Tab::Module, label: "Usage footer in popovers", ctl: Ctl::Toggle("perf.diag") },
    Row { pane: PERFORMANCE, tab: Tab::Module, label: "", ctl: Ctl::Note("Sampling always runs at the chosen intervals and popovers always update live. Each menu bar repaint costs macOS about 17 ms of CPU, so Eco repaints only on large changes (at least every 15 s), Balanced on visible changes (at least every 5 s), Live on every change.") },
    Row { pane: PERFORMANCE, tab: Tab::Module, label: "", ctl: Ctl::Diag },
    Row { pane: ABOUT, tab: Tab::Module, label: "", ctl: Ctl::About },
    Row { pane: ABOUT, tab: Tab::Module, label: "", ctl: Ctl::Section("Software Updates") },
    Row { pane: ABOUT, tab: Tab::Module, label: "Software update", ctl: Ctl::CheckForUpdates },
    Row { pane: ABOUT, tab: Tab::Module, label: "Check for updates automatically", ctl: Ctl::AutomaticUpdateChecks },
    Row { pane: ABOUT, tab: Tab::Module, label: "Install updates automatically", ctl: Ctl::AutomaticInstallation },
    // Notifications tab (Stats Modules/*/notifications.swift).
    Row { pane: CPU, tab: Tab::Notifications, label: "Total load", ctl: Ctl::Alert("cpu.n.total", PCT) },
    Row { pane: CPU, tab: Tab::Notifications, label: "System load", ctl: Ctl::Alert("cpu.n.system", PCT) },
    Row { pane: CPU, tab: Tab::Notifications, label: "User load", ctl: Ctl::Alert("cpu.n.user", PCT) },
    Row { pane: CPU, tab: Tab::Notifications, label: "", ctl: Ctl::Section("") },
    Row { pane: CPU, tab: Tab::Notifications, label: "Efficiency cores load", ctl: Ctl::Alert("cpu.n.ecores", PCT) },
    Row { pane: CPU, tab: Tab::Notifications, label: "Performance cores load", ctl: Ctl::Alert("cpu.n.pcores", PCT) },
    Row { pane: GPU, tab: Tab::Notifications, label: "Usage", ctl: Ctl::Alert("gpu.n.usage", PCT) },
    Row { pane: RAM, tab: Tab::Notifications, label: "Usage", ctl: Ctl::Alert("memory.n.usage", PCT) },
    Row { pane: RAM, tab: Tab::Notifications, label: "Free memory (less than)", ctl: Ctl::Alert("memory.n.free", PCT) },
    Row { pane: RAM, tab: Tab::Notifications, label: "", ctl: Ctl::Section("") },
    Row { pane: RAM, tab: Tab::Notifications, label: "Memory pressure", ctl: Ctl::Alert("memory.n.pressure", Val::Pick(&[("Warning", 2), ("Critical", 4)])) },
    Row { pane: RAM, tab: Tab::Notifications, label: "", ctl: Ctl::Section("") },
    Row {
        pane: RAM,
        tab: Tab::Notifications,
        label: "Swap size",
        ctl: Ctl::Alert("memory.n.swap", Val::Units(1024, "memory.n.swap.unit", &[("Bytes", 0), ("KB", 1), ("MB", 2), ("GB", 3), ("TB", 4)])),
    },
    Row { pane: DISK, tab: Tab::Notifications, label: "Usage", ctl: Ctl::Alert("storage.n.usage", PCT) },
    Row { pane: SENSORS, tab: Tab::Notifications, label: "", ctl: Ctl::Section("Temperature") },
    Row { pane: SENSORS, tab: Tab::Notifications, label: "", ctl: Ctl::Levels("sensors.notify") },
    Row { pane: NETWORK, tab: Tab::Notifications, label: "Status", ctl: Ctl::Alert("network.n.status", Val::Step(10, "")) },
    Row { pane: NETWORK, tab: Tab::Notifications, label: "Network interface", ctl: Ctl::Toggle("network.n.interface") },
    Row { pane: NETWORK, tab: Tab::Notifications, label: "Local IP", ctl: Ctl::Toggle("network.n.localip") },
    Row { pane: NETWORK, tab: Tab::Notifications, label: "Public IP", ctl: Ctl::Toggle("network.n.publicip") },
    Row { pane: NETWORK, tab: Tab::Notifications, label: "WiFi network", ctl: Ctl::Toggle("network.n.wifi") },
    Row { pane: BATTERY, tab: Tab::Notifications, label: "Low level notification", ctl: Ctl::Choice("battery.n.low", LEVELS) },
    Row { pane: BATTERY, tab: Tab::Notifications, label: "High level notification", ctl: Ctl::Choice("battery.n.high", LEVELS) },
    Row { pane: BLUETOOTH, tab: Tab::Notifications, label: "", ctl: Ctl::Levels("bluetooth.notify") },
];

fn ns(s: &str) -> Retained<NSString> {
    NSString::from_str(s)
}

// ---- Launch at login (SMAppService, macOS 13+) ----
fn in_bundle() -> bool {
    NSBundle::mainBundle().bundlePath().to_string().ends_with(".app")
}
fn sm_service() -> Option<Retained<AnyObject>> {
    let cls = AnyClass::get(c"SMAppService")?;
    unsafe { msg_send![cls, mainAppService] }
}
fn login_enabled() -> bool {
    sm_service().is_some_and(|s| {
        let st: NSInteger = unsafe { msg_send![&*s, status] };
        st == 1 || st == 2
    })
}
fn set_login(on: bool) -> Result<(), String> {
    let s = sm_service().ok_or("Launch at login needs macOS 13 or later")?;
    let r: Result<(), Retained<NSError>> =
        unsafe { if on { msg_send![&*s, registerAndReturnError: _] } else { msg_send![&*s, unregisterAndReturnError: _] } };
    r.map_err(|e| e.localizedDescription().to_string())
}

fn diag_text() -> String {
    let st = engine::state();
    let d = &st.diag;
    let mut s = format!(
        "Veyra CPU        {:.2} %\nVeyra memory     {}\nScheduler wake-ups  {}\nLow Power Mode      {}\nSampling            {}\n\n",
        d.app_cpu,
        format::bytes(d.app_mem),
        d.wakeups,
        if d.low_power { "On (intervals doubled)" } else { "Off" },
        if d.paused { "Paused" } else { "Running" },
    );
    s.push_str("Collector     State     Avg time   Samples\n");
    for (i, c) in COLLS.iter().enumerate() {
        s.push_str(&format!(
            "{:<13} {:<9} {:>7.0} µs  {:>7}\n",
            c.name(),
            if d.active[i] { "active" } else { "idle" },
            d.sample_us[i],
            d.samples[i]
        ));
    }
    s
}

fn about_text() -> String {
    let st = engine::state();
    let hw = &st.hw;
    format!(
        "Veyra {}\nA lightweight, native menu bar system monitor.\nNo telemetry or accounts. Software update preferences are below.\nVeyra is a Rust clone of Stats (github.com/exelban/stats) by Serhiy Mytrovtsiy (MIT). Widget designs follow Stats.\n\n\
         Mac            {}\nModel          {}\nChip           {}\nCores          {} ({} performance, {} efficiency)\nMemory         {}\nmacOS          {}\nBattery        {}\nFans           {}",
        env!("CARGO_PKG_VERSION"),
        hw.marketing.clone().unwrap_or_else(|| "—".into()),
        hw.model,
        hw.chip,
        hw.logical,
        hw.p_cores(),
        hw.e_cores(),
        format::gb(hw.memsize),
        hw.os,
        if hw.has_battery { "Yes" } else { "None" },
        if !st.sensors.available && st.sensors.fan_count == 0 { "Unknown until sensors are read".to_string() } else { st.sensors.fan_count.to_string() },
    )
}

pub struct SetIvars {
    window: RefCell<Option<Retained<NSWindow>>>,
    detail: RefCell<Option<Retained<NSView>>>,
    pane: Cell<usize>,
    /// (items, module on) the Sensors/Bluetooth list was built with.
    pick_sig: Cell<(usize, bool)>,
    live: RefCell<Option<Retained<NSTextField>>>,
    table: RefCell<Option<Retained<NSTableView>>>,
    /// Module panes open on the live overview (Stats); false = settings.
    overview: Cell<bool>,
    /// Selected tab of module panes in settings mode.
    tab: Cell<Tab>,
    /// Live module overview (the popover panel at pane width).
    panel: RefCell<Option<Retained<PanelView>>>,
    /// Sidebar footer Pause/Resume button.
    pause_btn: RefCell<Option<Retained<NSButton>>>,
}

define_class!(
    /// Rounded group background (Stats settings cards).
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "PBCard"]
    struct Card;

    impl Card {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _r: objc2_foundation::NSRect) {
            super::draw::fill_round(self.bounds(), 10.0, &NSColor::labelColor().colorWithAlphaComponent(0.05));
        }
    }
);

define_class!(
    /// Flipped scroll document so panes start at the top.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "PBFlip"]
    struct Flip;

    impl Flip {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

/// Small NSSwitch, as in Stats. macOS 26+ ignores controlSize on NSSwitch
/// (always 54x24), so the switch is drawn scaled down via its bounds.
pub(super) fn small_switch(mtm: MainThreadMarker, on: bool) -> Retained<NSSwitch> {
    const K: f64 = 0.72;
    let s = NSSwitch::new(mtm);
    s.setControlSize(NSControlSize::Small);
    s.setState(on as isize);
    let full = s.intrinsicContentSize();
    let (w, h) = ((full.width * K).round(), (full.height * K).round());
    s.setFrameSize(NSSize::new(w, h));
    s.setBoundsSize(full);
    s.widthAnchor().constraintEqualToConstant(w).setActive(true);
    s.heightAnchor().constraintEqualToConstant(h).setActive(true);
    s
}

fn view<T: objc2::Message + AsRef<NSView>>(v: &T) -> &NSView {
    v.as_ref()
}

/// Card holding `rows` (label left, control right), separated by hairlines.
pub(super) fn card(rows: &[Retained<NSView>], mtm: MainThreadMarker) -> Retained<NSView> {
    let c: Retained<Card> = unsafe { msg_send![Card::alloc(mtm), initWithFrame: super::draw::rect(0.0, 0.0, 100.0, 40.0)] };
    let stack = NSStackView::new(mtm);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    stack.setAlignment(NSLayoutAttribute::Leading);
    stack.setSpacing(0.0);
    stack.setTranslatesAutoresizingMaskIntoConstraints(false);
    for (i, r) in rows.iter().enumerate() {
        if i > 0 {
            let sep = objc2_app_kit::NSBox::new(mtm);
            sep.setBoxType(objc2_app_kit::NSBoxType::Separator);
            stack.addArrangedSubview(&sep);
            sep.widthAnchor().constraintEqualToAnchor(&stack.widthAnchor()).setActive(true);
        }
        stack.addArrangedSubview(r);
        r.widthAnchor().constraintEqualToAnchor(&stack.widthAnchor()).setActive(true);
    }
    c.addSubview(&stack);
    stack.topAnchor().constraintEqualToAnchor_constant(&c.topAnchor(), 4.0).setActive(true);
    stack.bottomAnchor().constraintEqualToAnchor_constant(&c.bottomAnchor(), -4.0).setActive(true);
    stack.leadingAnchor().constraintEqualToAnchor_constant(&c.leadingAnchor(), 14.0).setActive(true);
    stack.trailingAnchor().constraintEqualToAnchor_constant(&c.trailingAnchor(), -14.0).setActive(true);
    Retained::into_super(c)
}

/// One card row: label on the left, control flush right.
pub(super) fn line(label: &str, ctl: &NSView, mtm: MainThreadMarker) -> Retained<NSView> {
    let l = NSTextField::labelWithString(&ns(label), mtm);
    l.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
    let row = NSStackView::stackViewWithViews(&objc2_foundation::NSArray::from_slice(&[view(&*l), ctl]), mtm);
    row.setSpacing(12.0);
    row.setEdgeInsets(objc2_foundation::NSEdgeInsets { top: 8.0, left: 0.0, bottom: 8.0, right: 0.0 });
    row.heightAnchor().constraintGreaterThanOrEqualToConstant(38.0).setActive(true);
    Retained::into_super(row)
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "PBSettings"]
    #[ivars = SetIvars]
    pub struct Settings;

    unsafe impl NSObjectProtocol for Settings {}
    unsafe impl NSControlTextEditingDelegate for Settings {}

    unsafe impl NSTableViewDataSource for Settings {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn rows(&self, _t: &NSTableView) -> NSInteger {
            PANES.len() as NSInteger
        }
    }

    unsafe impl NSTableViewDelegate for Settings {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for(&self, _t: &NSTableView, _c: Option<&NSTableColumn>, row: NSInteger) -> Option<Retained<NSView>> {
            Some(self.sidebar_cell(row as usize))
        }

        #[unsafe(method(tableViewSelectionDidChange:))]
        fn selection_changed(&self, n: &NSNotification) {
            let Some(obj) = n.object() else { return };
            let t: &NSTableView = unsafe { &*(Retained::as_ptr(&obj) as *const NSTableView) };
            let r = t.selectedRow();
            if r >= 0 {
                self.show_pane(r as usize);
            }
        }
    }

    unsafe impl NSWindowDelegate for Settings {
        #[unsafe(method(windowWillClose:))]
        fn will_close(&self, _n: &NSNotification) {
            super::hotkey::cancel_record();
            engine::update(|c| {
                c.settings_open = false;
                c.viewing = None;
            });
        }
    }

    impl Settings {
        #[unsafe(method(toggle:))]
        fn toggle(&self, s: &NSSwitch) {
            let key = match ROWS.get(s.tag() as usize).map(|r| &r.ctl) {
                Some(Ctl::Toggle(k)) => *k,
                Some(Ctl::FanNote) => "sensors.fans",
                _ => return,
            };
            set_pref(key, (s.state() == 1) as i32, self.mtm());
            reload_if_dependent(key);
        }

        #[unsafe(method(choose:))]
        fn choose(&self, s: &NSPopUpButton) {
            if let Some(Row { ctl: Ctl::Choice(k, opts), .. }) = ROWS.get(s.tag() as usize) {
                if let Some((_, v)) = opts.get(s.indexOfSelectedItem().max(0) as usize) {
                    set_pref(k, *v, self.mtm());
                    reload_if_dependent(k);
                }
            }
        }

        #[unsafe(method(slide:))]
        fn slide(&self, s: &objc2_app_kit::NSSlider) {
            if let Some(Row { ctl: Ctl::Slider(k), .. }) = ROWS.get(s.tag() as usize) {
                set_pref(k, s.integerValue().clamp(1, 100) as i32, self.mtm());
                reload_pane_later(); // value label
            }
        }

        #[unsafe(method(step:))]
        fn step(&self, s: &objc2_app_kit::NSStepper) {
            if let Some(Row { ctl: Ctl::Stepper(k, _), .. }) = ROWS.get(s.tag() as usize) {
                set_pref(k, s.integerValue().clamp(1, 1023) as i32, self.mtm());
                reload_pane_later(); // value field
            }
        }

        #[unsafe(method(stepField:))]
        fn step_field(&self, f: &NSTextField) {
            if let Some(Row { ctl: Ctl::Stepper(k, _), .. }) = ROWS.get(f.tag() as usize) {
                if let Ok(v) = f.stringValue().to_string().trim().parse::<i32>() {
                    set_pref(k, v.clamp(1, 1023), self.mtm());
                }
                reload_pane_later();
            }
        }

        #[unsafe(method(stepUnit:))]
        fn step_unit(&self, s: &NSPopUpButton) {
            if let Some(Row { ctl: Ctl::Stepper(_, uk), .. }) = ROWS.get(s.tag() as usize) {
                if let Some((_, v)) = SIZE_UNITS.get(s.indexOfSelectedItem().max(0) as usize) {
                    set_pref(uk, *v, self.mtm());
                }
            }
        }

        #[unsafe(method(recordShortcut:))]
        fn record_shortcut(&self, b: &NSButton) {
            if let Some(Row { ctl: Ctl::Shortcut(k), .. }) = ROWS.get(b.tag() as usize) {
                super::hotkey::toggle_record(k, b);
            }
        }

        #[unsafe(method(togglePause:))]
        fn toggle_pause(&self, _s: Option<&AnyObject>) {
            let on = prefs::lock().on("general.pause");
            set_pref("general.pause", !on as i32, self.mtm());
        }

        #[unsafe(method(reportBug:))]
        fn report_bug(&self, _s: Option<&AnyObject>) {
            if let Some(url) = objc2_foundation::NSURL::URLWithString(&ns("https://github.com/h-yusuf/veyra/issues/new")) {
                objc2_app_kit::NSWorkspace::sharedWorkspace().openURL(&url);
            }
        }

        #[unsafe(method(pick:))]
        fn pick(&self, b: &NSButton) {
            let (Some(Row { ctl: Ctl::Pick(k), .. }), Some(id)) = (ROWS.get(b.tag() as usize), b.identifier()) else { return };
            let id = id.to_string();
            {
                let mut p = prefs::lock();
                let mut v = p.list(k);
                v.retain(|x| *x != id);
                if b.state() == 1 {
                    v.push(id);
                }
                p.set_list(k, v);
                p.save();
            }
            menubar::apply_prefs(self.mtm());
        }

        #[unsafe(method(alertToggle:))]
        fn alert_toggle(&self, s: &NSSwitch) {
            if let Some(Row { ctl: Ctl::Alert(k, _), .. }) = ROWS.get(s.tag() as usize) {
                set_pref(k, (s.state() == 1) as i32, self.mtm());
                reload_pane_later();
            }
        }

        #[unsafe(method(alertValue:))]
        fn alert_value(&self, s: &objc2_app_kit::NSControl) {
            if let Some(Row { ctl: Ctl::Alert(k, Val::Step(max, _) | Val::Units(max, ..)), .. }) = ROWS.get(s.tag() as usize) {
                set_pref(&format!("{k}.v"), (s.integerValue() as i32).clamp(1, *max), self.mtm());
                reload_pane_later();
            }
        }

        #[unsafe(method(alertPick:))]
        fn alert_pick(&self, s: &NSPopUpButton) {
            let (key, opts) = match ROWS.get(s.tag() as usize).map(|r| &r.ctl) {
                Some(Ctl::Alert(k, Val::Pick(opts))) => (format!("{k}.v"), *opts),
                Some(Ctl::Alert(_, Val::Units(_, uk, opts))) => (uk.to_string(), *opts),
                _ => return,
            };
            if let Some((_, v)) = opts.get(s.indexOfSelectedItem().max(0) as usize) {
                set_pref(&key, *v, self.mtm());
            }
        }

        #[unsafe(method(level:))]
        fn level(&self, b: &NSPopUpButton) {
            let (Some(Row { ctl: Ctl::Levels(k), .. }), Some(id)) = (ROWS.get(b.tag() as usize), b.identifier()) else { return };
            let (id, i) = (id.to_string(), b.indexOfSelectedItem().max(0) as usize);
            let v = if *k == "sensors.notify" { i.checked_sub(1).and_then(|i| TEMPS.get(i)).copied() } else { LEVELS.get(i).map(|l| l.1) };
            {
                let mut p = prefs::lock();
                let mut list = p.list(k);
                list.retain(|e| e.rsplit_once(':').is_none_or(|(x, _)| x != id));
                if let Some(v) = v.filter(|v| *v > 0) {
                    list.push(format!("{id}:{v}"));
                }
                p.set_list(k, list);
                p.save();
            }
            menubar::apply_prefs(self.mtm());
        }

        #[unsafe(method(loginToggle:))]
        fn login_toggle(&self, s: &NSSwitch) {
            if let Err(e) = set_login(s.state() == 1) {
                eprintln!("launch at login: {e}");
            }
            s.setState(login_enabled() as isize);
        }

        #[unsafe(method(resetAll:))]
        fn reset_all(&self, _s: Option<&AnyObject>) {
            {
                let mut p = prefs::lock();
                p.reset();
                p.save();
            }
            menubar::apply_prefs(self.mtm());
            self.show_pane(self.ivars().pane.get());
        }

        #[unsafe(method(quitApp:))]
        fn quit_app(&self, _s: Option<&AnyObject>) {
            NSApplication::sharedApplication(self.mtm()).terminate(None);
        }

        #[unsafe(method(toggleMode:))]
        fn toggle_mode(&self, _s: Option<&AnyObject>) {
            self.ivars().overview.set(!self.ivars().overview.get());
            self.show_pane(self.ivars().pane.get());
        }

        #[unsafe(method(switchTab:))]
        fn switch_tab(&self, s: &objc2_app_kit::NSSegmentedControl) {
            if let Some(t) = TABS.get(s.selectedSegment().max(0) as usize) {
                self.ivars().tab.set(t.0);
                reload_pane_later();
            }
        }

        #[unsafe(method(moduleSwitch:))]
        fn module_switch(&self, s: &NSSwitch) {
            if let Some(m) = pane_module(self.ivars().pane.get()) {
                set_pref(&format!("{}.show", m.key()), (s.state() == 1) as i32, self.mtm());
            }
        }

        #[unsafe(method(reloadPane:))]
        fn reload_pane(&self, _s: Option<&AnyObject>) {
            self.show_pane(self.ivars().pane.get());
        }
    }
);

fn set_pref(k: &str, v: i32, mtm: MainThreadMarker) {
    {
        let mut p = prefs::lock();
        p.set(k, v);
        p.save();
    }
    menubar::apply_prefs(mtm);
}

/// Rows another option shows or hides (Stats setRowVisibility), or lists it filters.
fn reload_if_dependent(k: &str) {
    if k.ends_with(".chart_scale") || k == "network.publicip" || k == "sensors.unknown" {
        reload_pane_later();
    }
}

/// Stats hides "Scale value" unless the scaling is "Fixed scale", and the
/// public IP refresh unless Public IP is on.
fn hidden(row: &Row, p: &prefs::Prefs) -> bool {
    match row.ctl {
        Ctl::Slider(k) | Ctl::Stepper(k, _) => p.get(&k.replace("chart_fixed", "chart_scale")) != super::panel::SCALE_FIXED,
        Ctl::Choice("network.ip_refresh", _) => !p.on("network.publicip"),
        Ctl::Choice("sensors.popup_fanvalue", _) => engine::state().sensors.fan_count == 0,
        _ => false,
    }
}

thread_local! {
    static SETTINGS: RefCell<Option<Retained<Settings>>> = const { RefCell::new(None) };
    /// Status item shown while paused (Stats shows its app icon), opens Settings.
    static PAUSE_ITEM: RefCell<Option<Retained<objc2_app_kit::NSStatusItem>>> = const { RefCell::new(None) };
}

fn pause_look(paused: bool) -> (&'static str, &'static str) {
    if paused { ("play.fill", "Resume Veyra") } else { ("pause.fill", "Pause Veyra") }
}

/// Called whenever preferences apply: global shortcuts and the paused state.
pub fn apply_extras(mtm: MainThreadMarker) {
    super::hotkey::sync();
    let paused = prefs::lock().on("general.pause");
    PAUSE_ITEM.with(|it| {
        let mut it = it.borrow_mut();
        if paused && it.is_none() {
            let item = objc2_app_kit::NSStatusBar::systemStatusBar().statusItemWithLength(unsafe { objc2_app_kit::NSSquareStatusItemLength });
            let target = menubar::UI.with(|u| u.borrow().as_ref().map(|u| u.target.clone()));
            if let (Some(b), Some(t)) = (item.button(mtm), target) {
                let img = NSApplication::sharedApplication(mtm).applicationIconImage();
                if let Some(img) = img {
                    let img = objc2_foundation::NSCopying::copy(&*img);
                    img.setSize(NSSize::new(18.0, 18.0));
                    b.setImage(Some(&img));
                }
                b.setToolTip(Some(&ns("Veyra is paused")));
                let t: &AnyObject = &t;
                unsafe {
                    b.setTarget(Some(t));
                    b.setAction(Some(sel!(openSettings:)));
                }
            }
            *it = Some(item);
        } else if !paused {
            if let Some(item) = it.take() {
                objc2_app_kit::NSStatusBar::systemStatusBar().removeStatusItem(&item);
            }
        }
    });
    SETTINGS.with(|s| {
        if let Some(b) = s.borrow().as_ref().and_then(|s| s.ivars().pause_btn.borrow().clone()) {
            let (sym, tip) = pause_look(paused);
            b.setImage(NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(sym), Some(&ns(tip))).as_deref());
            b.setToolTip(Some(&ns(tip)));
        }
    });
}

impl Settings {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(SetIvars {
            window: RefCell::new(None),
            detail: RefCell::new(None),
            pane: Cell::new(0),
            pick_sig: Cell::new((0, true)),
            live: RefCell::new(None),
            table: RefCell::new(None),
            overview: Cell::new(true),
            tab: Cell::new(Tab::Module),
            panel: RefCell::new(None),
            pause_btn: RefCell::new(None),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.build();
        this
    }

    fn build(&self) {
        let mtm = self.mtm();
        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable
            | NSWindowStyleMask::FullSizeContentView;
        let win = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                super::draw::rect(0.0, 0.0, 780.0, 600.0),
                style,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { win.setReleasedWhenClosed(false) };
        win.setTitle(&ns("Veyra Settings"));
        win.setTitlebarAppearsTransparent(true);
        win.setDelegate(Some(ProtocolObject::from_ref(self)));

        let table = NSTableView::new(mtm);
        let col = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns("pane"));
        table.addTableColumn(&col);
        table.setHeaderView(None);
        table.setStyle(NSTableViewStyle::SourceList);
        table.setRowHeight(28.0);
        unsafe {
            table.setDataSource(Some(ProtocolObject::from_ref(self)));
            table.setDelegate(Some(ProtocolObject::from_ref(self)));
        }
        let scroll = NSScrollView::new(mtm);
        scroll.setDocumentView(Some(&table));
        scroll.setDrawsBackground(false);
        scroll.setHasVerticalScroller(false);
        // Footer under the list (Stats Settings.swift makeButton): small icon buttons.
        let paused = prefs::lock().on("general.pause");
        let (pause_sym, pause_tip) = pause_look(paused);
        let footer = NSStackView::new(mtm);
        footer.setDistribution(objc2_app_kit::NSStackViewDistribution::FillEqually);
        footer.heightAnchor().constraintEqualToConstant(45.0).setActive(true);
        for (sym, tip, action) in
            [("ladybug", "Report a bug", sel!(reportBug:)), (pause_sym, pause_tip, sel!(togglePause:)), ("power", "Close application", sel!(quitApp:))]
        {
            let Some(img) = NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(sym), Some(&ns(tip))) else { continue };
            let b = unsafe { NSButton::buttonWithImage_target_action(&img, Some(self), Some(action), mtm) };
            b.setBordered(false);
            b.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
            b.setToolTip(Some(&ns(tip)));
            b.widthAnchor().constraintEqualToConstant(33.0).setActive(true);
            if action == sel!(togglePause:) {
                *self.ivars().pause_btn.borrow_mut() = Some(b.clone());
            }
            footer.addArrangedSubview(&b);
        }
        let side_stack = NSStackView::stackViewWithViews(&objc2_foundation::NSArray::from_slice(&[view(&*scroll), view(&*footer)]), mtm);
        side_stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        side_stack.setSpacing(0.0);
        side_stack.setDistribution(objc2_app_kit::NSStackViewDistribution::Fill);
        scroll.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Vertical);
        let side_vc = NSViewController::new(mtm);
        side_vc.setView(&side_stack);
        let side = NSSplitViewItem::sidebarWithViewController(&side_vc);
        side.setMinimumThickness(190.0);
        side.setMaximumThickness(230.0);
        side.setCanCollapse(false);

        let detail = NSView::new(mtm);
        let detail_vc = NSViewController::new(mtm);
        detail_vc.setView(&detail);
        let main = NSSplitViewItem::splitViewItemWithViewController(&detail_vc);

        let split = NSSplitViewController::new(mtm);
        split.addSplitViewItem(&side);
        split.addSplitViewItem(&main);
        win.setContentViewController(Some(&split));
        win.setContentSize(NSSize::new(780.0, 600.0));
        win.center();
        *self.ivars().window.borrow_mut() = Some(win);
        *self.ivars().detail.borrow_mut() = Some(detail);
        *self.ivars().table.borrow_mut() = Some(table.clone());
        table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(0), false);
        self.show_pane(0);
    }

    fn sidebar_cell(&self, row: usize) -> Retained<NSView> {
        let mtm = self.mtm();
        let (title, symbol) = PANES[row.min(PANES.len() - 1)];
        let cell = NSTableCellView::new(mtm);
        let label = NSTextField::labelWithString(&ns(title), mtm);
        let views: Vec<Retained<NSView>> = match NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(symbol), None) {
            Some(img) => {
                let iv = NSImageView::imageViewWithImage(&img, mtm);
                iv.setContentTintColor(Some(&NSColor::controlAccentColor()));
                iv.widthAnchor().constraintEqualToConstant(20.0).setActive(true);
                unsafe { cell.setImageView(Some(&iv)) };
                vec![Retained::into_super(Retained::into_super(iv)), Retained::into_super(Retained::into_super(label.clone()))]
            }
            None => vec![Retained::into_super(Retained::into_super(label.clone()))],
        };
        unsafe { cell.setTextField(Some(&label)) };
        let refs: Vec<&NSView> = views.iter().map(|v| &**v).collect();
        let stack = NSStackView::stackViewWithViews(&objc2_foundation::NSArray::from_slice(&refs), mtm);
        stack.setSpacing(8.0);
        stack.setTranslatesAutoresizingMaskIntoConstraints(false);
        cell.addSubview(&stack);
        stack.leadingAnchor().constraintEqualToAnchor_constant(&cell.leadingAnchor(), 6.0).setActive(true);
        stack.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()).setActive(true);
        Retained::into_super(cell)
    }

    fn control_for(&self, i: usize, row: &Row) -> Option<Retained<NSView>> {
        let mtm = self.mtm();
        let p = prefs::lock();
        let v: Retained<NSView> = match &row.ctl {
            Ctl::Pick(k) => {
                drop(p);
                return Some(self.pick_list(i, k));
            }
            Ctl::Toggle(k) => {
                let s = small_switch(mtm, p.on(k));
                s.setTag(i as isize);
                unsafe {
                    s.setTarget(Some(self));
                    s.setAction(Some(sel!(toggle:)));
                }
                Retained::into_super(Retained::into_super(s))
            }
            Ctl::Choice(k, opts) => {
                let b = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), super::draw::rect(0.0, 0.0, 200.0, 26.0), false);
                let cur = p.get(k);
                for (label, _) in opts.iter() {
                    b.addItemWithTitle(&ns(label));
                }
                let idx = opts.iter().position(|(_, v)| *v == cur).unwrap_or(0);
                b.selectItemAtIndex(idx as isize);
                b.setTag(i as isize);
                unsafe {
                    b.setTarget(Some(self));
                    b.setAction(Some(sel!(choose:)));
                }
                Retained::into_super(Retained::into_super(Retained::into_super(b)))
            }
            Ctl::Slider(k) => {
                let v = p.get(k).clamp(1, 100);
                let s = unsafe {
                    objc2_app_kit::NSSlider::sliderWithValue_minValue_maxValue_target_action(v as f64, 1.0, 100.0, Some(self), Some(sel!(slide:)), mtm)
                };
                s.setContinuous(false);
                s.setTag(i as isize);
                s.widthAnchor().constraintEqualToConstant(160.0).setActive(true);
                let l = NSTextField::labelWithString(&ns(&format!("{v} %")), mtm);
                let row = NSStackView::stackViewWithViews(&objc2_foundation::NSArray::from_slice(&[view(&*s), view(&*l)]), mtm);
                Retained::into_super(row)
            }
            Ctl::Stepper(k, uk) => {
                let v = p.get(k).clamp(1, 1023);
                let f = NSTextField::textFieldWithString(&ns(&v.to_string()), mtm);
                f.setTag(i as isize);
                f.setAlignment(objc2_app_kit::NSTextAlignment::Right);
                f.widthAnchor().constraintEqualToConstant(52.0).setActive(true);
                unsafe {
                    f.setTarget(Some(self));
                    f.setAction(Some(sel!(stepField:)));
                }
                let st = objc2_app_kit::NSStepper::new(mtm);
                st.setMinValue(1.0);
                st.setMaxValue(1023.0);
                st.setIntegerValue(v as isize);
                st.setTag(i as isize);
                unsafe {
                    st.setTarget(Some(self));
                    st.setAction(Some(sel!(step:)));
                }
                let u = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), super::draw::rect(0.0, 0.0, 80.0, 26.0), false);
                for (label, _) in SIZE_UNITS {
                    u.addItemWithTitle(&ns(label));
                }
                let cur = p.get(uk);
                u.selectItemAtIndex(SIZE_UNITS.iter().position(|(_, x)| *x == cur).unwrap_or(0) as isize);
                u.setTag(i as isize);
                unsafe {
                    u.setTarget(Some(self));
                    u.setAction(Some(sel!(stepUnit:)));
                }
                let row = NSStackView::stackViewWithViews(&objc2_foundation::NSArray::from_slice(&[view(&*f), view(&*st), view(&*u)]), mtm);
                row.setSpacing(4.0);
                Retained::into_super(row)
            }
            Ctl::Shortcut(k) => {
                drop(p);
                let b = super::hotkey::button(k, self, sel!(recordShortcut:), i as isize, mtm);
                Retained::into_super(Retained::into_super(b))
            }
            Ctl::LaunchAtLogin => {
                let s = small_switch(mtm, login_enabled());
                s.setEnabled(in_bundle());
                unsafe {
                    s.setTarget(Some(self));
                    s.setAction(Some(sel!(loginToggle:)));
                }
                if !in_bundle() {
                    s.setToolTip(Some(&ns("Available when Veyra runs from its .app bundle")));
                }
                Retained::into_super(Retained::into_super(s))
            }
            Ctl::Reset => {
                let b = unsafe { NSButton::buttonWithTitle_target_action(&ns("Reset to Defaults"), Some(self), Some(sel!(resetAll:)), mtm) };
                Retained::into_super(Retained::into_super(b))
            }
            Ctl::Quit => {
                let b = unsafe { NSButton::buttonWithTitle_target_action(&ns("Quit Veyra"), Some(self), Some(sel!(quitApp:)), mtm) };
                Retained::into_super(Retained::into_super(b))
            }
            Ctl::CheckForUpdates => {
                let target = super::updates::controller();
                let b = unsafe { NSButton::buttonWithTitle_target_action(&ns("Check for Updates…"), target.as_deref(), Some(sel!(checkForUpdates:)), mtm) };
                if let Some(updater) = super::updates::updater() {
                    unsafe { b.bind_toObject_withKeyPath_options(objc2_app_kit::NSEnabledBinding, &updater, &ns("canCheckForUpdates"), None) };
                } else {
                    b.setEnabled(false);
                    b.setToolTip(Some(&ns("Available in the packaged Veyra app.")));
                }
                Retained::into_super(Retained::into_super(b))
            }
            Ctl::AutomaticUpdateChecks | Ctl::AutomaticInstallation => {
                let install = matches!(row.ctl, Ctl::AutomaticInstallation);
                let key = if install { "automaticallyDownloadsUpdates" } else { "automaticallyChecksForUpdates" };
                let s = small_switch(mtm, false);
                if let Some(updater) = super::updates::updater() {
                    unsafe { s.bind_toObject_withKeyPath_options(objc2_app_kit::NSValueBinding, &updater, &ns(key), None) };
                    if install {
                        unsafe { s.bind_toObject_withKeyPath_options(objc2_app_kit::NSEnabledBinding, &updater, &ns("allowsAutomaticUpdates"), None) };
                    }
                } else {
                    s.setEnabled(false);
                }
                Retained::into_super(Retained::into_super(s))
            }
            Ctl::FanNote => {
                drop(p);
                let fans = engine::state().sensors.fan_count;
                if fans == 0 {
                    return None; // fanless Macs (e.g. MacBook Air) get no fan option at all
                }
                let s = small_switch(mtm, prefs::lock().on("sensors.fans"));
                s.setTag(i as isize);
                unsafe {
                    s.setTarget(Some(self));
                    s.setAction(Some(sel!(toggle:)));
                }
                Retained::into_super(Retained::into_super(s))
            }
            Ctl::Note(t) => {
                let l = NSTextField::wrappingLabelWithString(&ns(t), mtm);
                l.setTextColor(Some(&NSColor::secondaryLabelColor()));
                l.setFont(Some(&NSFont::systemFontOfSize(11.0)));
                l.setPreferredMaxLayoutWidth(500.0);
                Retained::into_super(Retained::into_super(l))
            }
            Ctl::Section(t) => {
                let l = NSTextField::labelWithString(&ns(t), mtm);
                l.setFont(Some(&NSFont::boldSystemFontOfSize(13.0)));
                Retained::into_super(Retained::into_super(l))
            }
            Ctl::Alert(k, val) => {
                drop(p);
                return self.alert(i, k, val);
            }
            Ctl::Levels(k) => {
                drop(p);
                return Some(self.levels(i, k));
            }
            // These read prefs themselves: release the lock first.
            Ctl::Clocks => {
                drop(p);
                super::clock_settings::editor(mtm)
            }
            Ctl::ClockPopup => {
                drop(p);
                super::clock_settings::popup_list(mtm)
            }
            Ctl::Diag | Ctl::About => {
                drop(p);
                let text = if matches!(row.ctl, Ctl::Diag) { diag_text() } else { about_text() };
                let l = NSTextField::wrappingLabelWithString(&ns(&text), mtm);
                l.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(11.0, 0.0)));
                l.setSelectable(true);
                l.setPreferredMaxLayoutWidth(500.0);
                if matches!(row.ctl, Ctl::Diag) {
                    *self.ivars().live.borrow_mut() = Some(l.clone());
                }
                Retained::into_super(Retained::into_super(l))
            }
        };
        Some(v)
    }

    /// Stats PreferencesSwitch + StepperInput / select: switch, then the value
    /// controls, disabled while off. None = not on this Mac (core types).
    fn alert(&self, i: usize, k: &str, val: &Val) -> Option<Retained<NSView>> {
        let mtm = self.mtm();
        {
            let st = engine::state();
            if (k == "cpu.n.ecores" && st.hw.e_cores() == 0) || (k == "cpu.n.pcores" && st.hw.perf.is_empty()) {
                return None;
            }
        }
        let p = prefs::lock();
        let (on, v) = (p.on(k), p.get(&format!("{k}.v")));
        let popup = |opts: &[(&str, i32)], cur: i32| {
            let b = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), super::draw::rect(0.0, 0.0, 90.0, 26.0), false);
            for (label, _) in opts {
                b.addItemWithTitle(&ns(label));
            }
            b.selectItemAtIndex(opts.iter().position(|o| o.1 == cur).unwrap_or(0) as isize);
            b.setTag(i as isize);
            b.setEnabled(on);
            unsafe {
                b.setTarget(Some(self));
                b.setAction(Some(sel!(alertPick:)));
            }
            Retained::into_super(Retained::into_super(Retained::into_super(b)))
        };
        let sw = small_switch(mtm, on);
        sw.setTag(i as isize);
        unsafe {
            sw.setTarget(Some(self));
            sw.setAction(Some(sel!(alertToggle:)));
        }
        let mut views: Vec<Retained<NSView>> = vec![Retained::into_super(Retained::into_super(sw))];
        match val {
            Val::Pick(opts) => views.push(popup(opts, v)),
            Val::Step(max, _) | Val::Units(max, ..) => {
                let field = NSTextField::textFieldWithString(&ns(&v.to_string()), mtm);
                field.setFont(Some(&NSFont::systemFontOfSize(12.0)));
                field.widthAnchor().constraintEqualToConstant(if matches!(val, Val::Units(..)) { 50.0 } else { 35.0 }).setActive(true);
                let step = objc2_app_kit::NSStepper::new(mtm);
                step.setMinValue(1.0);
                step.setMaxValue(*max as f64);
                step.setIncrement(1.0);
                step.setValueWraps(false);
                step.setIntegerValue(v as isize);
                for c in [&**field as &objc2_app_kit::NSControl, &**step] {
                    c.setTag(i as isize);
                    c.setEnabled(on);
                    unsafe {
                        c.setTarget(Some(self));
                        c.setAction(Some(sel!(alertValue:)));
                    }
                }
                views.push(Retained::into_super(Retained::into_super(field)));
                views.push(Retained::into_super(Retained::into_super(step)));
                match val {
                    Val::Units(_, uk, opts) => views.push(popup(opts, p.get(uk))),
                    Val::Step(_, unit) if !unit.is_empty() => {
                        let l = NSTextField::labelWithString(&ns(unit), mtm);
                        l.setEnabled(on);
                        views.push(Retained::into_super(Retained::into_super(l)));
                    }
                    _ => {}
                }
            }
        }
        let refs: Vec<&NSView> = views.iter().map(|v| &**v).collect();
        let row = NSStackView::stackViewWithViews(&objc2_foundation::NSArray::from_slice(&refs), mtm);
        row.setSpacing(4.0);
        row.setCustomSpacing_afterView(10.0, &views[0]);
        Some(Retained::into_super(row))
    }

    /// Stats Sensors / Bluetooth notifications: one threshold popup per
    /// reported sensor or device, in a card.
    fn levels(&self, i: usize, key: &str) -> Retained<NSView> {
        let mtm = self.mtm();
        let sensors = key == "sensors.notify";
        let (items, module_on) = pick_items(if sensors { "sensors.list" } else { "bluetooth.list" });
        self.ivars().pick_sig.set((items.len(), module_on));
        if items.is_empty() {
            let msg = if !module_on { "Turn the module on to list devices." } else if sensors { "Nothing reported yet." } else { "No Bluetooth devices are available" };
            let l = NSTextField::labelWithString(&ns(msg), mtm);
            l.setTextColor(Some(&NSColor::secondaryLabelColor()));
            return Retained::into_super(Retained::into_super(l));
        }
        let (set, f) = {
            let p = prefs::lock();
            (crate::notify::entries(&p.list(key)), p.get("sensors.unit") == 1)
        };
        let labels: Vec<String> = if sensors {
            std::iter::once("Disabled".to_string()).chain(TEMPS.iter().map(|t| format::temp(*t as f64, f))).collect()
        } else {
            LEVELS.iter().map(|l| l.0.to_string()).collect()
        };
        let rows: Vec<Retained<NSView>> = items
            .iter()
            .map(|(id, title)| {
                let cur = set.iter().find(|e| e.0 == *id).map_or(0, |e| e.1);
                let idx = if sensors { TEMPS.iter().position(|t| *t == cur).map_or(0, |p| p + 1) } else { LEVELS.iter().position(|l| l.1 == cur).unwrap_or(0) };
                let b = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), super::draw::rect(0.0, 0.0, 110.0, 26.0), false);
                for l in &labels {
                    b.addItemWithTitle(&ns(l));
                }
                b.selectItemAtIndex(idx as isize);
                b.setTag(i as isize);
                b.setIdentifier(Some(&ns(id)));
                unsafe {
                    b.setTarget(Some(self));
                    b.setAction(Some(sel!(level:)));
                }
                line(title, &b, mtm)
            })
            .collect();
        card(&rows, mtm)
    }

    /// Checkboxes for the sensors / devices the engine currently reports, in a
    /// scroll view (Apple Silicon reports dozens of temperature sensors).
    fn pick_list(&self, i: usize, key: &str) -> Retained<NSView> {
        let mtm = self.mtm();
        let (items, module_on) = pick_items(key);
        self.ivars().pick_sig.set((items.len(), module_on));
        if items.is_empty() {
            let msg = if module_on { "Nothing reported yet." } else { "Turn the module on to list devices." };
            let l = NSTextField::labelWithString(&ns(msg), mtm);
            l.setTextColor(Some(&NSColor::secondaryLabelColor()));
            return Retained::into_super(Retained::into_super(l));
        }
        let on = prefs::lock().list(key);
        let stack = NSStackView::new(mtm);
        stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        stack.setAlignment(NSLayoutAttribute::Leading);
        stack.setSpacing(4.0);
        for (id, title) in items {
            let b = unsafe { NSButton::checkboxWithTitle_target_action(&ns(&title), Some(self), Some(sel!(pick:)), mtm) };
            b.setState(on.contains(&id) as isize);
            b.setTag(i as isize);
            b.setIdentifier(Some(&ns(&id)));
            stack.addArrangedSubview(&b);
        }
        let size = stack.fittingSize();
        stack.setFrameSize(size);
        let scroll = NSScrollView::new(mtm);
        scroll.setDocumentView(Some(&stack));
        scroll.setDrawsBackground(false);
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.widthAnchor().constraintEqualToConstant(220.0).setActive(true);
        let visible = size.height.min(150.0);
        scroll.heightAnchor().constraintEqualToConstant(visible).setActive(true);
        // The stack isn't flipped: start scrolled to the top.
        scroll.contentView().scrollToPoint(objc2_foundation::NSPoint::new(0.0, size.height - visible));
        Retained::into_super(scroll)
    }

    fn show_pane(&self, idx: usize) {
        let mtm = self.mtm();
        super::hotkey::cancel_record(); // its button is rebuilt below
        self.ivars().pane.set(idx);
        *self.ivars().live.borrow_mut() = None;
        *self.ivars().panel.borrow_mut() = None;
        let Some(detail) = self.ivars().detail.borrow().clone() else { return };
        for v in detail.subviews().iter() {
            v.removeFromSuperview();
        }
        let module = pane_module(idx);
        let overview = module.is_some() && self.ivars().overview.get();
        engine::update(|c| c.viewing = if overview { module } else { None });
        menubar::schedule_clock();

        // Header: title, mode button and enable switch (Stats module header).
        let title = NSTextField::labelWithString(&ns(PANES[idx].0), mtm);
        title.setFont(Some(&NSFont::boldSystemFontOfSize(17.0)));
        title.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
        let mut head: Vec<Retained<NSView>> = vec![Retained::into_super(Retained::into_super(title))];
        if let Some(m) = module {
            let (sym, tip) = if overview { ("gearshape", "Settings") } else { ("chart.xyaxis.line", "Overview") };
            if let Some(img) = NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(sym), Some(&ns(tip))) {
                let b = unsafe { NSButton::buttonWithImage_target_action(&img, Some(self), Some(sel!(toggleMode:)), mtm) };
                b.setBordered(false);
                b.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
                b.setToolTip(Some(&ns(tip)));
                head.push(Retained::into_super(Retained::into_super(b)));
            }
            let on = prefs::lock().on(&format!("{}.show", m.key()));
            let sw = small_switch(mtm, on);
            sw.setToolTip(Some(&ns("Show in the menu bar")));
            unsafe {
                sw.setTarget(Some(self));
                sw.setAction(Some(sel!(moduleSwitch:)));
            }
            head.push(Retained::into_super(Retained::into_super(sw)));
        }
        let refs: Vec<&NSView> = head.iter().map(|v| &**v).collect();
        let header = NSStackView::stackViewWithViews(&objc2_foundation::NSArray::from_slice(&refs), mtm);
        header.setSpacing(12.0);
        header.setTranslatesAutoresizingMaskIntoConstraints(false);
        detail.addSubview(&header);
        header.topAnchor().constraintEqualToAnchor_constant(&detail.safeAreaLayoutGuide().topAnchor(), 8.0).setActive(true);
        header.leadingAnchor().constraintEqualToAnchor_constant(&detail.leadingAnchor(), 24.0).setActive(true);
        header.trailingAnchor().constraintEqualToAnchor_constant(&detail.trailingAnchor(), -24.0).setActive(true);

        if let (true, Some(m)) = (overview, module) {
            // Live overview: the popover panel at pane width, scrollable.
            let w = detail.frame().size.width.max(500.0) - 32.0;
            let pv = PanelView::new(mtm, self.as_ref(), false);
            pv.set_kind(m);
            pv.fit_width(w);
            let scroll = NSScrollView::new(mtm);
            scroll.setDocumentView(Some(&pv));
            scroll.setDrawsBackground(false);
            scroll.setHasVerticalScroller(true);
            scroll.setAutohidesScrollers(true);
            scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
            detail.addSubview(&scroll);
            scroll.topAnchor().constraintEqualToAnchor_constant(&header.bottomAnchor(), 8.0).setActive(true);
            scroll.bottomAnchor().constraintEqualToAnchor(&detail.bottomAnchor()).setActive(true);
            scroll.leadingAnchor().constraintEqualToAnchor_constant(&detail.leadingAnchor(), 16.0).setActive(true);
            scroll.trailingAnchor().constraintEqualToAnchor_constant(&detail.trailingAnchor(), -16.0).setActive(true);
            *self.ivars().panel.borrow_mut() = Some(pv);
            return;
        }

        let stack = NSStackView::new(mtm);
        stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        stack.setAlignment(NSLayoutAttribute::Leading);
        stack.setSpacing(12.0);
        stack.setTranslatesAutoresizingMaskIntoConstraints(false);
        let full = |v: &NSView| v.widthAnchor().constraintEqualToAnchor(&stack.widthAnchor()).setActive(true);
        if idx == DASHBOARD {
            self.dashboard(&stack);
        }
        // Consecutive labelled rows share one card; other rows stand alone.
        let mut group: Vec<Retained<NSView>> = vec![];
        let flush = |group: &mut Vec<Retained<NSView>>| {
            if !group.is_empty() {
                let c = card(group, mtm);
                stack.addArrangedSubview(&c);
                full(&c);
                group.clear();
            }
        };
        // Module panes (Stats): widget strip, tab switcher, then the tab's rows.
        let tab = self.ivars().tab.get();
        if let Some(m) = module {
            let c = card(&[super::picker::strip(m, mtm)], mtm);
            stack.addArrangedSubview(&c);
            full(&c);
            let labels: Vec<Retained<NSString>> = TABS.iter().map(|t| ns(t.1)).collect();
            let seg = unsafe {
                objc2_app_kit::NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
                    &objc2_foundation::NSArray::from_retained_slice(&labels),
                    objc2_app_kit::NSSegmentSwitchTracking::SelectOne,
                    Some(self),
                    Some(sel!(switchTab:)),
                    mtm,
                )
            };
            seg.setSegmentDistribution(objc2_app_kit::NSSegmentDistribution::FillEqually);
            seg.setSelectedSegment(TABS.iter().position(|t| t.0 == tab).unwrap_or(0) as isize);
            stack.addArrangedSubview(&seg);
            full(&seg);
        }
        let before = stack.arrangedSubviews().count();
        if let (Some(m), Tab::Widgets) = (module, tab) {
            for v in super::widget_settings::build(m, mtm) {
                stack.addArrangedSubview(&v);
                full(&v);
            }
        }
        let p = prefs::lock();
        let rows: Vec<(usize, &Row)> =
            ROWS.iter().enumerate().filter(|(_, r)| r.pane == idx && (module.is_none() || r.tab == tab) && !hidden(r, &p)).collect();
        drop(p);
        for (i, row) in rows {
            let Some(ctl) = self.control_for(i, row) else { continue };
            match row.ctl {
                _ if !row.label.is_empty() => group.push(line(row.label, &ctl, mtm)),
                Ctl::Section(t) => {
                    flush(&mut group);
                    if !t.is_empty() {
                        stack.addArrangedSubview(&ctl);
                    }
                }
                _ => {
                    flush(&mut group);
                    stack.addArrangedSubview(&ctl);
                }
            }
        }
        flush(&mut group);
        if module.is_some() && stack.arrangedSubviews().count() == before {
            let msg = TABS.iter().find(|t| t.0 == tab).map_or("", |t| t.2);
            let l = NSTextField::labelWithString(&ns(msg), mtm);
            l.setTextColor(Some(&NSColor::secondaryLabelColor()));
            stack.addArrangedSubview(&l);
        }
        if idx == SENSORS && tab == Tab::Module && engine::state().sensors.fan_count == 0 {
            let l = NSTextField::labelWithString(&ns("This Mac has no fans, so no fan options are shown."), mtm);
            l.setTextColor(Some(&NSColor::secondaryLabelColor()));
            l.setFont(Some(&NSFont::systemFontOfSize(11.0)));
            stack.addArrangedSubview(&l);
        }
        // Scrollable: General and Sensors are taller than the window.
        let doc: Retained<Flip> = unsafe { msg_send![Flip::alloc(mtm), init] };
        doc.setTranslatesAutoresizingMaskIntoConstraints(false);
        doc.addSubview(&stack);
        stack.topAnchor().constraintEqualToAnchor_constant(&doc.topAnchor(), 8.0).setActive(true);
        stack.bottomAnchor().constraintEqualToAnchor_constant(&doc.bottomAnchor(), -20.0).setActive(true);
        stack.leadingAnchor().constraintEqualToAnchor_constant(&doc.leadingAnchor(), 8.0).setActive(true);
        stack.trailingAnchor().constraintEqualToAnchor_constant(&doc.trailingAnchor(), -8.0).setActive(true);
        let scroll = NSScrollView::new(mtm);
        scroll.setDocumentView(Some(&doc));
        scroll.setDrawsBackground(false);
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
        detail.addSubview(&scroll);
        let clip = scroll.contentView();
        doc.topAnchor().constraintEqualToAnchor(&clip.topAnchor()).setActive(true);
        doc.leadingAnchor().constraintEqualToAnchor(&clip.leadingAnchor()).setActive(true);
        doc.widthAnchor().constraintEqualToAnchor(&clip.widthAnchor()).setActive(true);
        scroll.topAnchor().constraintEqualToAnchor_constant(&header.bottomAnchor(), 8.0).setActive(true);
        scroll.bottomAnchor().constraintEqualToAnchor(&detail.bottomAnchor()).setActive(true);
        scroll.leadingAnchor().constraintEqualToAnchor_constant(&detail.leadingAnchor(), 16.0).setActive(true);
        scroll.trailingAnchor().constraintEqualToAnchor_constant(&detail.trailingAnchor(), -16.0).setActive(true);
    }

    /// Stats Dashboard: this Mac's hardware at a glance.
    fn dashboard(&self, stack: &NSStackView) {
        let mtm = self.mtm();
        let st = engine::state();
        let hw = &st.hw;
        let top = NSStackView::new(mtm);
        top.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        top.setAlignment(NSLayoutAttribute::CenterX);
        top.setSpacing(6.0);
        stack.addArrangedSubview(&top);
        top.widthAnchor().constraintEqualToAnchor(&stack.widthAnchor()).setActive(true);
        let center = |v: &NSView| top.addArrangedSubview(v);
        if let Some(img) = NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns("laptopcomputer"), None) {
            let cfg = objc2_app_kit::NSImageSymbolConfiguration::configurationWithPointSize_weight(56.0, 0.0);
            let iv = NSImageView::imageViewWithImage(&img.imageWithSymbolConfiguration(&cfg).unwrap_or(img), mtm);
            iv.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
            center(&iv);
        }
        let name = NSTextField::labelWithString(&ns(hw.marketing.as_deref().unwrap_or(&hw.model)), mtm);
        name.setFont(Some(&NSFont::boldSystemFontOfSize(17.0)));
        center(&name);
        let os = NSTextField::labelWithString(&ns(&hw.os.replace("Version", "macOS")), mtm);
        os.setTextColor(Some(&NSColor::secondaryLabelColor()));
        center(&os);

        let value = |s: &str| {
            let l = NSTextField::wrappingLabelWithString(&ns(s), mtm);
            l.setAlignment(objc2_app_kit::NSTextAlignment::Right);
            l
        };
        let mk = |rows: &[(&str, String)]| {
            let lines: Vec<Retained<NSView>> = rows.iter().map(|(k, v)| line(k, &value(v), mtm)).collect();
            let c = card(&lines, mtm);
            stack.addArrangedSubview(&c);
            c.widthAnchor().constraintEqualToAnchor(&stack.widthAnchor()).setActive(true);
        };
        let gpu = if st.gpu.name.is_empty() { hw.chip.clone() } else { st.gpu.name.clone() };
        let gpu = match st.gpu.cores {
            Some(c) => format!("{gpu} ({c} cores)"),
            None => gpu,
        };
        let disk = crate::collect::storage::root_volume().map(|(n, t)| format!("{n} ({})", format::disk_size(t))).unwrap_or_else(|| "—".into());
        mk(&[
            (
                "Processor",
                format!("{}\n{} cores\n{} efficiency cores\n{} performance cores", hw.chip, hw.logical, hw.e_cores(), hw.p_cores()),
            ),
            ("Memory", format::gb(hw.memsize).replace(".0 GB", " GB")),
            ("Graphics", gpu),
            ("Disks", disk),
            ("Display", display_text(mtm)),
        ]);
        let serial = crate::ffi::first_service("IOPlatformExpertDevice").and_then(|e| {
            let s = crate::ffi::props(e).and_then(|p| crate::ffi::get_str(&p, "IOPlatformSerialNumber"));
            unsafe { crate::ffi::IOObjectRelease(e) };
            s
        });
        mk(&[("Model identifier", hw.model.clone()), ("Serial number", serial.unwrap_or_else(|| "—".into()))]);
        mk(&[("Uptime", uptime_text())]);
    }
}

/// Main display: name, pixel size and refresh rate.
fn display_text(mtm: MainThreadMarker) -> String {
    let Some(sc) = objc2_app_kit::NSScreen::mainScreen(mtm) else { return "—".into() };
    let f = sc.frame();
    let k = sc.backingScaleFactor();
    format!(
        "{}\n{:.0}x{:.0}, {}Hz",
        sc.localizedName(),
        f.size.width * k,
        f.size.height * k,
        sc.maximumFramesPerSecond()
    )
}

/// "2 days, 20 hours" since kern.boottime.
pub fn uptime_text() -> String {
    let mut tv: libc::timeval = unsafe { std::mem::zeroed() };
    let buf = unsafe { std::slice::from_raw_parts_mut(&mut tv as *mut _ as *mut u8, std::mem::size_of::<libc::timeval>()) };
    if crate::ffi::sysctl_raw("kern.boottime", buf).is_none() {
        return "—".into();
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let secs = (now - tv.tv_sec).max(0);
    let (d, h, m) = (secs / 86400, secs % 86400 / 3600, secs % 3600 / 60);
    let plural = |n: i64, u: &str| format!("{n} {u}{}", if n == 1 { "" } else { "s" });
    if d > 0 {
        format!("{}, {}", plural(d, "day"), plural(h, "hour"))
    } else if h == 0 {
        // DateComponentsFormatter (Stats) drops the leading zero unit.
        plural(m, "minute")
    } else {
        format!("{}, {}", plural(h, "hour"), plural(m, "minute"))
    }
}

/// What the Sensors / Bluetooth lists show now, and whether their module is on
/// (Bluetooth only samples when enabled).
fn pick_items(key: &str) -> (Vec<(String, String)>, bool) {
    let unknown = prefs::lock().on("sensors.unknown"); // before engine::state(): prefs, then state
    let st = engine::state();
    if key == "sensors.list" {
        (st.sensors.temps.iter().filter(|s| unknown || s.group != crate::collect::sensors::Group::Other).map(|s| (s.key.clone(), format!("{} {}", s.group.title(), s.key))).collect(), true)
    } else {
        (st.bt.devices.iter().map(|d| (d.name.clone(), d.name.clone())).collect(), prefs::lock().on("bluetooth.show"))
    }
}

pub fn open(mtm: MainThreadMarker) {
    let s = SETTINGS.with(|s| s.borrow_mut().get_or_insert_with(|| Settings::new(mtm)).clone());
    engine::update(|c| c.settings_open = true);
    s.show_pane(s.ivars().pane.get());
    let w = s.ivars().window.borrow().clone();
    if let Some(w) = w {
        #[allow(deprecated)]
        NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
        w.makeKeyAndOrderFront(None);
    }
    // show_pane ran before the window was visible: re-time the clock for the overview.
    menubar::schedule_clock();
}

/// Called from the refresh timer: keep the live diagnostics text current.
pub fn tick() {
    SETTINGS.with(|s| {
        let Some(s) = s.borrow().clone() else { return };
        let visible = s.ivars().window.borrow().as_ref().is_some_and(|w| w.isVisible());
        if visible {
            if let Some(pv) = s.ivars().panel.borrow().as_ref() {
                pv.fit_width(pv.frame().size.width);
            }
        }
        if visible && s.ivars().pane.get() == PERFORMANCE {
            if let Some(l) = s.ivars().live.borrow().as_ref() {
                l.setStringValue(&ns(&diag_text()));
            }
        }
        // The lists are built once: rebuild when the sensors/devices reported change.
        // Only while the list is on screen (settings mode, Module tab).
        if s.ivars().overview.get() || s.ivars().tab.get() != Tab::Module {
            return;
        }
        let key = match s.ivars().pane.get() {
            SENSORS => "sensors.list",
            BLUETOOTH => "bluetooth.list",
            _ => return,
        };
        let (items, on) = pick_items(key);
        if visible && (items.len(), on) != s.ivars().pick_sig.get() {
            reload_pane_later();
        }
    });
}

/// Rebuild the current pane on the next run loop pass (safe to call from a
/// control's own event handler).
pub fn reload_pane_later() {
    SETTINGS.with(|s| {
        if let Some(s) = s.borrow().as_ref() {
            let _: () = unsafe { msg_send![&**s, performSelector: sel!(reloadPane:), withObject: std::ptr::null::<AnyObject>(), afterDelay: 0.0f64] };
        }
    });
}

#[allow(dead_code)]
pub fn is_open() -> bool {
    SETTINGS.with(|s| s.borrow().as_ref().is_some_and(|s| s.ivars().window.borrow().as_ref().is_some_and(|w| w.isVisible())))
}

/// True while the visible window shows `m`'s live overview. Never panics while
/// the window is being created (the cell is then mutably borrowed).
pub fn showing(m: Module) -> bool {
    SETTINGS.with(|s| {
        let Ok(s) = s.try_borrow() else { return false };
        s.as_ref().is_some_and(|s| {
            s.ivars().overview.get()
                && pane_module(s.ivars().pane.get()) == Some(m)
                && s.ivars().window.borrow().as_ref().is_some_and(|w| w.isVisible())
        })
    })
}

/// `--settings-shots <dir>`: render every pane to PNG without showing the window.
pub fn render_panes(mtm: MainThreadMarker, dir: &std::path::Path) {
    let s = SETTINGS.with(|s| s.borrow_mut().get_or_insert_with(|| Settings::new(mtm)).clone());
    let Some(w) = s.ivars().window.borrow().clone() else { return };
    // Developer aid. The window is ordered in fully transparent (never key) so
    // controls draw; light appearance keeps text readable on the transparent capture.
    if let Some(a) = objc2_app_kit::NSAppearance::appearanceNamed(unsafe { objc2_app_kit::NSAppearanceNameAqua }) {
        objc2_app_kit::NSAppearanceCustomization::setAppearance(&*w, Some(&a));
    }
    w.setAlphaValue(0.0);
    w.orderFrontRegardless();
    // Module panes: overview plus one shot per settings tab.
    let shots = PANES.iter().enumerate().flat_map(|(i, (n, _))| {
        let mut v = vec![(i, n.to_string(), true, Tab::Module)];
        if pane_module(i).is_some() {
            v.extend(TABS.iter().map(|t| (i, format!("{n} {}", t.1), false, t.0)));
        }
        v
    });
    for (i, name, overview, tab) in shots {
        s.ivars().overview.set(overview);
        s.ivars().tab.set(tab);
        s.show_pane(i);
        if let Some(v) = w.contentView() {
            v.layoutSubtreeIfNeeded();
            w.displayIfNeeded();
            let file = dir.join(format!("settings-{:02}-{}.png", i, name.to_lowercase().replace(' ', "-")));
            if let Err(e) = super::checks::save_png(&v, &file) {
                eprintln!("{}: {e}", file.display());
            }
            if i == 0 && overview {
                if let Some(t) = s.ivars().table.borrow().as_ref() {
                    let _ = super::checks::save_png(t, &dir.join("sidebar.png"));
                }
            }
        }
    }
    s.ivars().overview.set(true);
    s.ivars().tab.set(Tab::Module);
    w.orderOut(None);
}
