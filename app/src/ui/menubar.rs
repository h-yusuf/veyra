//! Native menu bar integration: one NSStatusItem per module, a single shared
//! transient NSPopover, a coalesced refresh timer and sleep/wake observers.

use super::{glyph, panel, panel::PanelView};
use crate::engine::{self, Control, Module, MODULES, NMOD};
use crate::prefs::{self, Prefs};
use crate::widgets;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{define_class, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAppearanceCustomization, NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSButton, NSPopover, NSPopoverBehavior,
    NSPopoverDelegate, NSStatusBar, NSStatusItem, NSVariableStatusItemLength, NSViewController, NSWorkspace,
    NSWorkspaceDidWakeNotification, NSWorkspaceScreensDidSleepNotification, NSWorkspaceScreensDidWakeNotification,
    NSWorkspaceWillSleepNotification,
};
use objc2_foundation::{NSNotification, NSObject, NSObjectProtocol, NSRectEdge, NSSize, NSString, NSTimer};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::ptr::NonNull;
use std::time::{Duration, Instant};

/// Menu bar refresh policy ("perf.adaptive"): 0 Live, 1 Balanced, 2 Eco.
/// Each repaint costs macOS ~17 ms (status item snapshot), so the policy decides
/// how far a value must move, and how stale it may get, before a repaint.
fn policy(mode: i32) -> Option<(f64, Duration)> {
    match mode {
        0 => None,
        1 => Some((1.0, Duration::from_secs(5))),
        _ => Some((2.0, Duration::from_secs(15))),
    }
}

#[derive(Clone, Debug)]
pub enum Mode {
    Normal,
    Screenshot(PathBuf),
    SelfTest(PathBuf),
    SettingsShots(PathBuf),
}

pub struct AppIvars {
    pub mode: Mode,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "PBAppDelegate"]
    #[ivars = AppIvars]
    pub struct AppDelegate;

    unsafe impl NSObjectProtocol for AppDelegate {}

    unsafe impl NSApplicationDelegate for AppDelegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _n: &NSNotification) {
            setup(self);
            match self.ivars().mode.clone() {
                Mode::Normal => {}
                Mode::Screenshot(p) => super::checks::screenshot(self.mtm(), p),
                Mode::SelfTest(p) => super::checks::self_test(self.mtm(), p),
                Mode::SettingsShots(dir) => {
                    let mtm = self.mtm();
                    let block = RcBlock::new(move |_t: NonNull<NSTimer>| {
                        super::settings::render_panes(mtm, &dir);
                        std::process::exit(0);
                    });
                    unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(2.5, false, &block) };
                }
            }
        }

        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn reopen(&self, _app: &NSApplication, _visible: bool) -> bool {
            // Opening the app again from Finder/Launchpad shows Settings.
            super::settings::open(self.mtm());
            true
        }
    }

    unsafe impl NSPopoverDelegate for AppDelegate {
        #[unsafe(method(popoverDidClose:))]
        fn popover_did_close(&self, _n: &NSNotification) {
            engine::update(|c| c.popover = None);
        }
    }

    impl AppDelegate {
        #[unsafe(method(statusClicked:))]
        fn status_clicked(&self, sender: &NSButton) {
            if let Some(m) = MODULES.get(sender.tag() as usize) {
                toggle_popover(*m);
            }
        }

        #[unsafe(method(openSettings:))]
        fn open_settings(&self, _sender: Option<&AnyObject>) {
            close_popover();
            super::settings::open(self.mtm());
        }

        #[unsafe(method(quitApp:))]
        fn quit_app(&self, _sender: Option<&AnyObject>) {
            NSApplication::sharedApplication(self.mtm()).terminate(None);
        }
    }
);

impl AppDelegate {
    pub fn new(mtm: MainThreadMarker, mode: Mode) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(AppIvars { mode });
        unsafe { objc2::msg_send![super(this), init] }
    }
}

pub struct Ui {
    pub items: Vec<Retained<NSStatusItem>>,
    pub shown: [bool; NMOD],
    keys: Vec<String>,
    /// Appearance name each item's image was last drawn for.
    last_app: Vec<String>,
    pub popover: Retained<NSPopover>,
    pub panel: Retained<PanelView>,
    pub target: Retained<AppDelegate>,
    timer: Option<Retained<NSTimer>>,
    last_seq: u64,
    last_val: [f64; NMOD],
    last_draw: [Instant; NMOD],
}

thread_local! {
    pub static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
    static FAST: Cell<bool> = const { Cell::new(false) };
    /// Clock: one-shot timer for the next second or minute boundary.
    static CLOCK_TIMER: RefCell<Option<Retained<NSTimer>>> = const { RefCell::new(None) };
    /// Set by the clock timer so `refresh` runs although no new sample arrived.
    static CLOCK_DUE: Cell<bool> = const { Cell::new(false) };
}

/// Clock module: wake exactly when the shown time can change, and only while a
/// clock is on screen (menu bar item, Clock popover, Clock overview in Settings).
/// Per second only when a menu bar format shows seconds or the popup is open,
/// else once a minute; the item repaints only when its text changed.
pub fn schedule_clock() {
    if let Some(t) = CLOCK_TIMER.with(|t| t.borrow_mut().take()) {
        t.invalidate();
    }
    let (item, popup) = UI.with(|u| {
        u.borrow().as_ref().map_or((false, false), |u| (u.shown[Module::Clock.index()], u.popover.isShown() && u.panel.kind() == Module::Clock))
    });
    let popup = popup || super::settings::showing(Module::Clock);
    if !item && !popup {
        return;
    }
    let seconds = popup || crate::clock::list(&prefs::lock()).iter().any(|c| c.enabled && crate::clock::has_seconds(&c.format));
    // A few ms past the boundary so the formatter already shows the new value.
    let delay = crate::clock::until_next(crate::clock::now_unix(), seconds) + 0.005;
    let block = RcBlock::new(|_t: NonNull<NSTimer>| {
        CLOCK_DUE.with(|c| c.set(true));
        refresh(false);
        schedule_clock();
    });
    let t = unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(delay, false, &block) };
    t.setTolerance(0.05);
    CLOCK_TIMER.with(|c| *c.borrow_mut() = Some(t));
}

pub fn set_fast(f: bool) {
    FAST.with(|c| c.set(f));
}

/// Engine control derived from preferences (popover/sleep state is kept).
pub fn control_from(p: &Prefs, fast: bool) -> Control {
    let mut show = [false; NMOD];
    let mut intervals_ms = [1000; NMOD];
    for m in MODULES {
        // No active widget → hidden, so it stops sampling too (the pref stays on).
        show[m.index()] = p.on(&format!("{}.show", m.key())) && !widgets::active(m, p).is_empty();
        intervals_ms[m.index()] = p.get(&format!("{}.interval", m.key())).max(250) as u32;
    }
    Control {
        show,
        intervals_ms,
        popover: None,
        viewing: None,
        settings_open: false,
        top_n: p.get("cpu.top").max(p.get("memory.top")).max(p.get("storage.top")).max(0) as usize,
        net_top: p.get("network.top").max(0) as usize,
        net_check: p.on("network.check"),
        public_ip: p.on("network.publicip"),
        history: p.get("perf.history").clamp(10, 3600) as usize,
        paused: false,
        lowpower_reduce: p.on("general.lowpower"),
        fast,
        gen: 0,
    }
}

fn setup(target: &AppDelegate) {
    let mtm = target.mtm();
    let bar = NSStatusBar::systemStatusBar();
    // New status items appear to the left of older ones; create in reverse so
    // the default order reads CPU, GPU, RAM, … from left to right.
    let mut items: Vec<Option<Retained<NSStatusItem>>> = vec![None; NMOD];
    for m in MODULES.iter().rev() {
        let it = bar.statusItemWithLength(unsafe { NSVariableStatusItemLength });
        it.setAutosaveName(Some(&NSString::from_str(&format!("veyra.{}", m.key()))));
        if let Some(b) = it.button(mtm) {
            unsafe {
                b.setTarget(Some(target));
                b.setAction(Some(sel!(statusClicked:)));
            }
            b.setTag(m.index() as isize);
            b.setToolTip(Some(&NSString::from_str(m.title())));
        }
        items[m.index()] = Some(it);
    }
    let popover = NSPopover::new(mtm);
    popover.setBehavior(NSPopoverBehavior::Transient);
    popover.setDelegate(Some(ProtocolObject::from_ref(target)));
    let panel = PanelView::new(mtm, target, true);
    let vc = NSViewController::new(mtm);
    vc.setView(&panel);
    popover.setContentViewController(Some(&vc));
    let target: Retained<AppDelegate> = unsafe { Retained::retain(target as *const _ as *mut AppDelegate).unwrap() };
    UI.with(|u| {
        *u.borrow_mut() = Some(Ui {
            items: items.into_iter().map(|i| i.unwrap()).collect(),
            shown: [false; NMOD],
            keys: vec![String::new(); NMOD],
            last_app: vec![String::new(); NMOD],
            popover,
            panel,
            target,
            timer: None,
            last_seq: u64::MAX,
            last_val: [f64::NAN; NMOD],
            last_draw: [Instant::now(); NMOD],
        })
    });
    apply_prefs(mtm);
    observe_sleep();
}

fn observe_sleep() {
    let nc = NSWorkspace::sharedWorkspace().notificationCenter();
    let pause = RcBlock::new(|_n: NonNull<NSNotification>| engine::update(|c| c.paused = true));
    let resume = RcBlock::new(|_n: NonNull<NSNotification>| engine::update(|c| c.paused = false));
    unsafe {
        for (name, block) in [
            (NSWorkspaceWillSleepNotification, &pause),
            (NSWorkspaceScreensDidSleepNotification, &pause),
            (NSWorkspaceDidWakeNotification, &resume),
            (NSWorkspaceScreensDidWakeNotification, &resume),
        ] {
            let token = nc.addObserverForName_object_queue_usingBlock(Some(name), None, None, block);
            std::mem::forget(token); // observers live for the whole app lifetime
        }
    }
}

/// Re-read preferences and apply them everywhere (engine, menu bar, timer).
pub fn apply_prefs(mtm: MainThreadMarker) {
    let fast = FAST.with(|c| c.get());
    let (ctl, dock, has_widgets) = {
        let p = prefs::lock();
        // No active widget → hide the item, module stays enabled.
        (control_from(&p, fast), p.on("general.dock"), MODULES.map(|m| !widgets::active(m, &p).is_empty()))
    };
    let has_battery = engine::state().hw.has_battery;
    engine::update(|c| {
        let keep = (c.popover, c.settings_open, c.paused, c.viewing);
        *c = Control { popover: keep.0, settings_open: keep.1, paused: keep.2, viewing: keep.3, gen: c.gen, ..ctl.clone() };
    });
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(if dock { NSApplicationActivationPolicy::Regular } else { NSApplicationActivationPolicy::Accessory });
    UI.with(|u| {
        let mut u = u.borrow_mut();
        let Some(u) = u.as_mut() else { return };
        for m in MODULES {
            let i = m.index();
            let vis = ctl.show[i] && has_widgets[i] && (m != Module::Battery || has_battery);
            if u.shown[i] != vis {
                u.items[i].setVisible(vis);
                u.shown[i] = vis;
            }
            u.keys[i].clear();
            u.last_val[i] = f64::NAN;
        }
        u.last_seq = u64::MAX;
        // One coalesced timer at the fastest visible interval; AppKit may shift
        // it by the tolerance to batch wake-ups with other timers.
        // Clock has its own boundary timer (schedule_clock).
        let min_ms =
            MODULES.iter().filter(|m| u.shown[m.index()] && **m != Module::Clock).map(|m| ctl.intervals_ms[m.index()]).min().unwrap_or(2000);
        let secs = if fast { 0.25 } else { (min_ms as f64 / 1000.0).clamp(0.5, 5.0) };
        if let Some(t) = u.timer.take() {
            t.invalidate();
        }
        let block = RcBlock::new(|_t: NonNull<NSTimer>| refresh(false));
        let t = unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(secs, true, &block) };
        t.setTolerance(secs * 0.2);
        u.timer = Some(t);
    });
    refresh(true);
    schedule_clock();
}

pub fn refresh(force: bool) {
    let mut resize: Option<(Retained<NSPopover>, Module)> = None;
    UI.with(|u| {
        let mut u = u.borrow_mut();
        let Some(u) = u.as_mut() else { return };
        let mtm = u.target.mtm();
        let seq = engine::state().seq;
        let clock_due = CLOCK_DUE.with(|c| c.replace(false));
        if !force && seq == u.last_seq && !clock_due {
            return;
        }
        u.last_seq = seq;
        let p = prefs::lock();
        let st = engine::state();
        let color = p.on("appearance.color");
        let adaptive = policy(p.get("perf.adaptive"));
        for m in MODULES {
            let i = m.index();
            if !u.shown[i] {
                continue;
            }
            // Never gate an item that is hidden (data returned) or drawn for another appearance (light/dark flip).
            let app = u.items[i].button(mtm).map(|b| b.effectiveAppearance().name().to_string()).unwrap_or_default();
            let settled = u.items[i].isVisible() && app == u.last_app[i];
            if let (Some((scale, max_age)), false, true) = (adaptive, force, settled) {
                let (v, threshold) = glyph::significance(m, &st, &p);
                let fresh = u.last_draw[i].elapsed() < max_age;
                if fresh && (v - u.last_val[i]).abs() < threshold * scale {
                    continue;
                }
            }
            // Active widgets can have nothing to draw (no data yet / any more):
            // hide the item instead of leaving a stale image.
            let g = glyph::build(m, &st, &p);
            if u.items[i].isVisible() != g.is_some() {
                u.items[i].setVisible(g.is_some());
                u.keys[i].clear();
            }
            let (Some(g), Some(b)) = (g, u.items[i].button(mtm)) else { continue };
            let appearance = b.effectiveAppearance();
            // Appearance in the key: non-template images (colour mode, State dot) must re-render on light/dark flips.
            let key = format!("{color}{}{g:?}", appearance.name());
            if key != u.keys[i] {
                // Pre-rendered bitmap: the menu bar's snapshots only composite pixels.
                let img = glyph::bitmap(&g, color, &appearance);
                b.setImage(Some(&img));
                // Width changes relayout the whole menu bar: grow at once,
                // shrink only when noticeably narrower.
                // Stats: widgets + 2 pt spacing on each side.
                let w = img.size().width + 4.0;
                let cur = u.items[i].length();
                if w > cur || w < cur - 6.0 {
                    u.items[i].setLength(w);
                }
                u.keys[i] = key;
                u.last_app[i] = app;
                u.last_val[i] = glyph::significance(m, &st, &p).0;
                u.last_draw[i] = Instant::now();
                if std::env::var_os("VEYRA_DIAG").is_some() {
                    eprintln!("repaint {}", m.key());
                }
            }
        }
        if u.popover.isShown() {
            u.panel.setNeedsDisplay(true);
            resize = Some((u.popover.clone(), u.panel.kind()));
        }
    });
    if let Some((pop, kind)) = resize {
        let h = panel::paint(kind, false);
        if (pop.contentSize().height - h).abs() > 1.0 {
            pop.setContentSize(NSSize::new(panel::WIDTH, h));
        }
    }
    super::settings::tick();
}

pub fn close_popover() {
    UI.with(|u| {
        if let Some(u) = u.borrow().as_ref() {
            if u.popover.isShown() {
                u.popover.close();
            }
        }
    });
}

pub fn toggle_popover(m: Module) {
    let Some((pop, panel, item, mtm)) = UI.with(|u| {
        u.borrow().as_ref().map(|u| (u.popover.clone(), u.panel.clone(), u.items[m.index()].clone(), u.target.mtm()))
    }) else {
        return;
    };
    if pop.isShown() {
        let same = panel.kind() == m;
        pop.close();
        if same {
            return;
        }
    }
    panel.set_kind(m);
    engine::update(|c| c.popover = Some(m));
    pop.setContentSize(NSSize::new(panel::WIDTH, panel::paint(m, false)));
    panel.setNeedsDisplay(true);
    if let Some(b) = item.button(mtm) {
        #[allow(deprecated)]
        NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
        pop.showRelativeToRect_ofView_preferredEdge(b.bounds(), &b, NSRectEdge::MaxY);
    }
    if m == Module::Clock {
        schedule_clock();
    }
}
