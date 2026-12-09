//! Settings window: native sidebar (NSSplitViewController + source-list table)
//! and one pane per section built from a declarative row table.

use super::menubar;
use crate::engine::{self, Module, COLLS};
use crate::format;
use crate::prefs;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, ProtocolObject};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSButton, NSColor, NSControlTextEditingDelegate, NSFont, NSImage, NSImageView,
    NSLayoutAttribute, NSPopUpButton, NSScrollView, NSSplitViewController, NSSplitViewItem, NSStackView, NSSwitch,
    NSTableCellView, NSTableColumn, NSTableView, NSTableViewDataSource, NSTableViewDelegate, NSTableViewStyle,
    NSTextField, NSUserInterfaceItemIdentification, NSUserInterfaceLayoutOrientation, NSView, NSViewController, NSWindow, NSWindowDelegate,
    NSWindowStyleMask,
};
use objc2_foundation::{NSBundle, NSError, NSIndexSet, NSInteger, NSNotification, NSObject, NSObjectProtocol, NSSize, NSString};
use std::cell::{Cell, RefCell};

#[link(name = "ServiceManagement", kind = "framework")]
extern "C" {}

pub const PANES: [(&str, &str); 13] = [
    ("General", "gearshape"),
    ("Menu Bar", "menubar.rectangle"),
    ("CPU", "cpu"),
    ("GPU", "square.stack.3d.up"),
    ("Memory", "memorychip"),
    ("Network", "network"),
    ("Storage", "internaldrive"),
    ("Battery", "battery.75percent"),
    ("Sensors", "thermometer.medium"),
    ("Bluetooth", "antenna.radiowaves.left.and.right"),
    ("Appearance", "paintbrush"),
    ("Performance", "gauge.with.dots.needle.33percent"),
    ("About", "info.circle"),
];
const PERFORMANCE: usize = 11;
const SENSORS: usize = 8;
const BLUETOOTH: usize = 9;

pub enum Ctl {
    /// Stats-style widget strip (picker.rs).
    Widgets(Module),
    Toggle(&'static str),
    Choice(&'static str, &'static [(&'static str, i32)]),
    LaunchAtLogin,
    Reset,
    Quit,
    Note(&'static str),
    /// One checkbox per sensor / device for a string-list pref.
    Pick(&'static str),
    FanNote,
    Diag,
    About,
}

pub struct Row {
    pub pane: usize,
    pub label: &'static str,
    pub ctl: Ctl,
}

const IV_FAST: &[(&str, i32)] = &[("0.5 s", 500), ("1 s", 1000), ("2 s", 2000), ("3 s", 3000), ("5 s", 5000), ("10 s", 10000)];
const IV_SLOW: &[(&str, i32)] = &[("1 s", 1000), ("2 s", 2000), ("5 s", 5000), ("10 s", 10000), ("30 s", 30000), ("1 min", 60000)];
const IV_VSLOW: &[(&str, i32)] = &[("10 s", 10000), ("30 s", 30000), ("1 min", 60000), ("2 min", 120000), ("5 min", 300000)];
const TOP: &[(&str, i32)] = &[("Off", 0), ("3", 3), ("5", 5), ("8", 8)];

pub const ROWS: &[Row] = &[
    Row { pane: 0, label: "Launch at login", ctl: Ctl::LaunchAtLogin },
    Row { pane: 0, label: "Show icon in Dock", ctl: Ctl::Toggle("general.dock") },
    Row { pane: 0, label: "Slow down in Low Power Mode", ctl: Ctl::Toggle("general.lowpower") },
    Row { pane: 0, label: "Settings", ctl: Ctl::Reset },
    Row { pane: 0, label: "Veyra", ctl: Ctl::Quit },
    Row { pane: 1, label: "CPU", ctl: Ctl::Toggle("cpu.show") },
    Row { pane: 1, label: "GPU", ctl: Ctl::Toggle("gpu.show") },
    Row { pane: 1, label: "Memory", ctl: Ctl::Toggle("memory.show") },
    Row { pane: 1, label: "Network", ctl: Ctl::Toggle("network.show") },
    Row { pane: 1, label: "Storage", ctl: Ctl::Toggle("storage.show") },
    Row { pane: 1, label: "Temperature", ctl: Ctl::Toggle("sensors.show") },
    Row { pane: 1, label: "Battery", ctl: Ctl::Toggle("battery.show") },
    Row { pane: 1, label: "Bluetooth", ctl: Ctl::Toggle("bluetooth.show") },
    Row { pane: 1, label: "", ctl: Ctl::Note("Hidden modules stop sampling. Hold ⌘ and drag items in the menu bar to reorder them.") },
    Row { pane: 2, label: "", ctl: Ctl::Widgets(Module::Cpu) },
    Row { pane: 2, label: "Per-core bars", ctl: Ctl::Toggle("cpu.percore") },
    Row { pane: 2, label: "Update interval", ctl: Ctl::Choice("cpu.interval", IV_FAST) },
    Row { pane: 2, label: "Top processes", ctl: Ctl::Choice("cpu.top", TOP) },
    Row { pane: 2, label: "", ctl: Ctl::Note("Frequency is not exposed by public macOS interfaces on Apple Silicon and is shown as not available.") },
    Row { pane: 3, label: "", ctl: Ctl::Widgets(Module::Gpu) },
    Row { pane: 3, label: "Update interval", ctl: Ctl::Choice("gpu.interval", IV_FAST) },
    Row { pane: 4, label: "", ctl: Ctl::Widgets(Module::Memory) },
    Row { pane: 4, label: "Value", ctl: Ctl::Choice("memory.value", &[("Used %", 0), ("Used GB", 1), ("Pressure %", 2)]) },
    Row { pane: 4, label: "Update interval", ctl: Ctl::Choice("memory.interval", IV_FAST) },
    Row { pane: 4, label: "Top processes", ctl: Ctl::Choice("memory.top", TOP) },
    Row { pane: 5, label: "", ctl: Ctl::Widgets(Module::Network) },
    Row { pane: 5, label: "Units", ctl: Ctl::Choice("network.units", &[("Bytes (MB/s)", 0), ("Bits (Mb/s)", 1)]) },
    Row { pane: 5, label: "Update interval", ctl: Ctl::Choice("network.interval", IV_FAST) },
    Row { pane: 5, label: "Top processes", ctl: Ctl::Choice("network.top", TOP) },
    Row { pane: 5, label: "Internet check", ctl: Ctl::Toggle("network.check") },
    Row { pane: 5, label: "Show public IP", ctl: Ctl::Toggle("network.publicip") },
    Row { pane: 5, label: "", ctl: Ctl::Note("The active interface is detected automatically. macOS hides the Wi-Fi name unless Location access is granted. Internet check opens one TCP connection to 1.1.1.1 (no data sent) every 5 s, every second while the popover is open. Public IP asks ipinfo.io every 10 minutes. Per-app traffic uses macOS nettop only while the Network popover is open.") },
    Row { pane: 6, label: "", ctl: Ctl::Widgets(Module::Storage) },
    Row { pane: 6, label: "Update interval", ctl: Ctl::Choice("storage.interval", IV_SLOW) },
    Row { pane: 6, label: "Top processes", ctl: Ctl::Choice("storage.top", TOP) },
    Row { pane: 7, label: "", ctl: Ctl::Widgets(Module::Battery) },
    Row { pane: 7, label: "Update interval", ctl: Ctl::Choice("battery.interval", IV_SLOW) },
    Row { pane: 8, label: "", ctl: Ctl::Widgets(Module::Sensors) },
    Row { pane: 8, label: "Menu bar shows", ctl: Ctl::Choice("sensors.source", &[("CPU average", 0), ("CPU hottest", 1), ("GPU", 2), ("Battery", 3), ("SSD", 4)]) },
    Row { pane: 8, label: "Temperature unit", ctl: Ctl::Choice("sensors.unit", &[("Celsius", 0), ("Fahrenheit", 1)]) },
    Row { pane: 8, label: "Update interval", ctl: Ctl::Choice("sensors.interval", IV_SLOW) },
    Row { pane: 8, label: "Show fans", ctl: Ctl::FanNote },
    Row { pane: 8, label: "Stack widget", ctl: Ctl::Pick("sensors.list") },
    Row { pane: 8, label: "", ctl: Ctl::Note("Only sensors this Mac actually reports are listed. Nothing is estimated.") },
    Row { pane: 9, label: "", ctl: Ctl::Widgets(Module::Bluetooth) },
    Row { pane: 9, label: "Enable Bluetooth module", ctl: Ctl::Toggle("bluetooth.show") },
    Row { pane: 9, label: "Update interval", ctl: Ctl::Choice("bluetooth.interval", IV_VSLOW) },
    Row { pane: 9, label: "Stack widget", ctl: Ctl::Pick("bluetooth.list") },
    Row { pane: 9, label: "", ctl: Ctl::Note("Off by default to save energy. macOS asks for Bluetooth permission the first time.") },
    Row { pane: 10, label: "Colored usage levels", ctl: Ctl::Toggle("appearance.color") },
    Row { pane: 10, label: "Show labels", ctl: Ctl::Toggle("appearance.labels") },
    Row { pane: 10, label: "", ctl: Ctl::Note("Monochrome icons adapt to light and dark menu bars automatically. Colour mode tints elevated and critical levels, and the Pie, Tachometer and Network chart segments.") },
    Row { pane: 11, label: "History length", ctl: Ctl::Choice("perf.history", &[("60 samples", 60), ("120 samples", 120), ("300 samples", 300), ("600 samples", 600)]) },
    Row { pane: 11, label: "Menu bar refresh", ctl: Ctl::Choice("perf.adaptive", &[("Eco (lowest energy)", 2), ("Balanced", 1), ("Live (every sample)", 0)]) },
    Row { pane: 11, label: "", ctl: Ctl::Note("Sampling always runs at the chosen intervals and popovers always update live. Each menu bar repaint costs macOS about 17 ms of CPU, so Eco repaints only on large changes (at least every 15 s), Balanced on visible changes (at least every 5 s), Live on every change.") },
    Row { pane: 11, label: "Usage footer in popovers", ctl: Ctl::Toggle("perf.diag") },
    Row { pane: 11, label: "", ctl: Ctl::Diag },
    Row { pane: 12, label: "", ctl: Ctl::About },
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
        if d.paused { "Paused (sleep)" } else { "Running" },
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
        "Veyra {}\nA lightweight, native menu bar system monitor.\nNo telemetry, no accounts. Network use: optional internet check and opt-in public IP only.\nVeyra is a Rust clone of Stats (github.com/exelban/stats) by Serhiy Mytrovtsiy (MIT). Widget designs follow Stats.\n\n\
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
            engine::update(|c| c.settings_open = false);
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
        }

        #[unsafe(method(choose:))]
        fn choose(&self, s: &NSPopUpButton) {
            if let Some(Row { ctl: Ctl::Choice(k, opts), .. }) = ROWS.get(s.tag() as usize) {
                if let Some((_, v)) = opts.get(s.indexOfSelectedItem().max(0) as usize) {
                    set_pref(k, *v, self.mtm());
                }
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

thread_local! {
    static SETTINGS: RefCell<Option<Retained<Settings>>> = const { RefCell::new(None) };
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
                super::draw::rect(0.0, 0.0, 720.0, 540.0),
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
        let side_vc = NSViewController::new(mtm);
        side_vc.setView(&scroll);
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
        win.setContentSize(NSSize::new(720.0, 540.0));
        win.setContentMinSize(NSSize::new(640.0, 480.0));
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
            Ctl::Widgets(m) => {
                drop(p);
                super::picker::strip(*m, mtm)
            }
            Ctl::Pick(k) => {
                drop(p);
                return Some(self.pick_list(i, k));
            }
            Ctl::Toggle(k) => {
                let s = NSSwitch::new(mtm);
                s.setState(p.on(k) as isize);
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
            Ctl::LaunchAtLogin => {
                let s = NSSwitch::new(mtm);
                s.setState(login_enabled() as isize);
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
            Ctl::FanNote => {
                drop(p);
                let fans = engine::state().sensors.fan_count;
                if fans == 0 {
                    return None; // fanless Macs (e.g. MacBook Air) get no fan option at all
                }
                let s = NSSwitch::new(mtm);
                s.setState(prefs::lock().on("sensors.fans") as isize);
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
                l.widthAnchor().constraintEqualToConstant(440.0).setActive(true);
                Retained::into_super(Retained::into_super(l))
            }
            Ctl::Diag | Ctl::About => {
                drop(p);
                let text = if matches!(row.ctl, Ctl::Diag) { diag_text() } else { about_text() };
                let l = NSTextField::wrappingLabelWithString(&ns(&text), mtm);
                l.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(11.0, 0.0)));
                l.setSelectable(true);
                l.widthAnchor().constraintEqualToConstant(460.0).setActive(true);
                if matches!(row.ctl, Ctl::Diag) {
                    *self.ivars().live.borrow_mut() = Some(l.clone());
                }
                Retained::into_super(Retained::into_super(l))
            }
        };
        Some(v)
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
        self.ivars().pane.set(idx);
        *self.ivars().live.borrow_mut() = None;
        let Some(detail) = self.ivars().detail.borrow().clone() else { return };
        for v in detail.subviews().iter() {
            v.removeFromSuperview();
        }
        let stack = NSStackView::new(mtm);
        stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        stack.setAlignment(NSLayoutAttribute::Leading);
        stack.setSpacing(14.0);
        let title = NSTextField::labelWithString(&ns(PANES[idx].0), mtm);
        title.setFont(Some(&NSFont::boldSystemFontOfSize(20.0)));
        stack.addArrangedSubview(&title);
        for (i, row) in ROWS.iter().enumerate().filter(|(_, r)| r.pane == idx) {
            let Some(ctl) = self.control_for(i, row) else { continue };
            if row.label.is_empty() {
                stack.addArrangedSubview(&ctl);
            } else {
                let label = NSTextField::labelWithString(&ns(row.label), mtm);
                label.widthAnchor().constraintEqualToConstant(220.0).setActive(true);
                let line = NSStackView::stackViewWithViews(
                    &objc2_foundation::NSArray::from_slice(&[label.as_ref() as &NSView, &*ctl]),
                    mtm,
                );
                line.setSpacing(12.0);
                stack.addArrangedSubview(&line);
            }
        }
        if idx == 8 && engine::state().sensors.fan_count == 0 {
            let l = NSTextField::labelWithString(&ns("This Mac has no fans, so no fan options are shown."), mtm);
            l.setTextColor(Some(&NSColor::secondaryLabelColor()));
            l.setFont(Some(&NSFont::systemFontOfSize(11.0)));
            stack.addArrangedSubview(&l);
        }
        stack.setTranslatesAutoresizingMaskIntoConstraints(false);
        detail.addSubview(&stack);
        stack.topAnchor().constraintEqualToAnchor_constant(&detail.safeAreaLayoutGuide().topAnchor(), 18.0).setActive(true);
        stack.leadingAnchor().constraintEqualToAnchor_constant(&detail.leadingAnchor(), 32.0).setActive(true);
        stack.trailingAnchor().constraintLessThanOrEqualToAnchor_constant(&detail.trailingAnchor(), -24.0).setActive(true);
    }
}

/// What the Sensors / Bluetooth lists show now, and whether their module is on
/// (Bluetooth only samples when enabled).
fn pick_items(key: &str) -> (Vec<(String, String)>, bool) {
    let st = engine::state();
    if key == "sensors.list" {
        (st.sensors.temps.iter().map(|s| (s.key.clone(), format!("{} {}", s.group.title(), s.key))).collect(), true)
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
}

/// Called from the refresh timer: keep the live diagnostics text current.
pub fn tick() {
    SETTINGS.with(|s| {
        let Some(s) = s.borrow().clone() else { return };
        let visible = s.ivars().window.borrow().as_ref().is_some_and(|w| w.isVisible());
        if visible && s.ivars().pane.get() == PERFORMANCE {
            if let Some(l) = s.ivars().live.borrow().as_ref() {
                l.setStringValue(&ns(&diag_text()));
            }
        }
        // The lists are built once: rebuild when the sensors/devices reported change.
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
    for (i, (name, _)) in PANES.iter().enumerate() {
        s.show_pane(i);
        if let Some(v) = w.contentView() {
            v.layoutSubtreeIfNeeded();
            w.displayIfNeeded();
            let file = dir.join(format!("settings-{:02}-{}.png", i, name.to_lowercase().replace(' ', "-")));
            if let Err(e) = super::checks::save_png(&v, &file) {
                eprintln!("{}: {e}", file.display());
            }
            if i == 0 {
                if let Some(t) = s.ivars().table.borrow().as_ref() {
                    let _ = super::checks::save_png(t, &dir.join("sidebar.png"));
                }
            }
        }
    }
    w.orderOut(None);
}
