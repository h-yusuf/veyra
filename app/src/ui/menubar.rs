//! Native menu bar integration: one NSStatusItem per module, a single shared
//! transient NSPopover, a coalesced refresh timer and sleep/wake observers.

use super::{glyph, panel, panel::PanelView};
use crate::engine::{self, Control, Module, MODULES, NMOD};
use crate::prefs::{self, Prefs};
use crate::widgets::{self, Widget};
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
                Mode::Normal => super::updates::start(self.mtm()),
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

        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _n: &NSNotification) {
            UI.with(|u| {
                if let Some(ui) = u.borrow().as_ref() {
                    ui.panel.stop_speed_test();
                }
            });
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
                toggle_popover(*m, Some(sender));
            }
        }

        #[unsafe(method(runSpeedTest:))]
        fn run_speed_test(&self, _sender: &NSButton) {
            UI.with(|u| {
                if let Some(ui) = u.borrow().as_ref() {
                    ui.panel.toggle_speed_test();
                }
            });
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

/// One status item: a whole module (merged, or a single widget) or one of its
/// widgets (Stats' default, `oneView` off).
pub struct Slot {
    pub item: Retained<NSStatusItem>,
    /// None = the module's active widgets as one row.
    pub widget: Option<Widget>,
    key: String,
    /// Appearance name the image was last drawn for.
    last_app: String,
}

pub struct Ui {
    /// Per module, its status items left to right.
    pub slots: Vec<Vec<Slot>>,
    /// Every status item made so far, by autosave name. Items are hidden, never
    /// removed, so macOS keeps their ⌘-drag positions.
    pool: Vec<(String, Retained<NSStatusItem>)>,
    pub shown: [bool; NMOD],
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
    let stopped = p.on("general.pause");
    for m in MODULES {
        // No active widget → hidden, so it stops sampling too (the pref stays on).
        // Paused (Stats): every module is disabled.
        show[m.index()] = p.on(&format!("{}.show", m.key())) && !widgets::active(m, p).is_empty() && !stopped;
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
        // Popup "Chart history" can ask for more points than "History length".
        history: ["perf.history", "cpu.chart_history", "memory.chart_history", "network.chart_history", "storage.chart_history"]
            .iter()
            .map(|k| p.get(k))
            .max()
            .unwrap_or(120)
            .clamp(10, 3600) as usize,
        paused: false,
        stopped,
        top_ms: MODULES.map(|m| match m {
            Module::Cpu | Module::Memory => p.get(&format!("{}.top_interval", m.key())).max(0) as u32,
            _ => 0,
        }),
        combined: p.on("memory.combined"),
        smart: p.on("storage.smart"),
        smart_ms: p.get("storage.smart_interval").max(1000) as u32,
        check_ms: p.get("network.check_interval").max(1000) as u32,
        ip_refresh_h: p.get("network.ip_refresh").max(0) as u32,
        lowpower_reduce: p.on("general.lowpower"),
        fast,
        gen: 0,
    }
}

/// A module's status items: one when merged or with a single widget, else one per
/// active widget. The first keeps the module's own autosave name (`veyra.cpu`), so
/// its menu bar position survives switching between the two modes.
fn layout(m: Module, p: &Prefs) -> Vec<Option<Widget>> {
    let active = widgets::active(m, p);
    if widgets::merged(m, p) || active.len() <= 1 {
        vec![None]
    } else {
        active.into_iter().map(Some).collect()
    }
}

fn autosave(m: Module, i: usize, w: Option<Widget>) -> String {
    match (i, w) {
        (0, _) | (_, None) => format!("veyra.{}", m.key()),
        (_, Some(w)) => format!("veyra.{}.{}", m.key(), w.key()),
    }
}

/// The status item with this autosave name, made on first use.
fn pooled(pool: &mut Vec<(String, Retained<NSStatusItem>)>, name: &str, m: Module, target: &AppDelegate) -> Retained<NSStatusItem> {
    if let Some((_, it)) = pool.iter().find(|(n, _)| n == name) {
        return it.clone();
    }
    let mtm = target.mtm();
    let it = NSStatusBar::systemStatusBar().statusItemWithLength(unsafe { NSVariableStatusItemLength });
    it.setAutosaveName(Some(&NSString::from_str(name)));
    if let Some(b) = it.button(mtm) {
        unsafe {
            b.setTarget(Some(target));
            b.setAction(Some(sel!(statusClicked:)));
        }
        b.setTag(m.index() as isize);
        b.setToolTip(Some(&NSString::from_str(m.title())));
    }
    pool.push((name.to_string(), it.clone()));
    it
}

fn setup(target: &AppDelegate) {
    let mtm = target.mtm();
    // New status items appear to the left of older ones; create in reverse so
    // the default order reads CPU, GPU, RAM, … from left to right.
    let mut pool = vec![];
    {
        let p = prefs::lock();
        for m in MODULES.iter().rev() {
            for (i, w) in layout(*m, &p).into_iter().enumerate().rev() {
                pooled(&mut pool, &autosave(*m, i, w), *m, target);
            }
        }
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
            slots: (0..MODULES.len()).map(|_| vec![]).collect(),
            pool,
            shown: [false; NMOD],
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
    let (ctl, dock, has_widgets, layouts) = {
        let p = prefs::lock();
        // No active widget → hide the item, module stays enabled.
        (control_from(&p, fast), p.on("general.dock"), MODULES.map(|m| !widgets::active(m, &p).is_empty()), MODULES.map(|m| layout(m, &p)))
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
        let target = u.target.clone();
        for m in MODULES {
            let i = m.index();
            let vis = ctl.show[i] && has_widgets[i] && (m != Module::Battery || has_battery);
            let want = &layouts[i];
            if u.slots[i].iter().map(|s| s.widget).ne(want.iter().copied()) {
                u.slots[i] = want
                    .iter()
                    .enumerate()
                    .map(|(k, w)| Slot { item: pooled(&mut u.pool, &autosave(m, k, *w), m, &target), widget: *w, key: String::new(), last_app: String::new() })
                    .collect();
            }
            u.shown[i] = vis;
            for s in &mut u.slots[i] {
                if s.item.isVisible() != vis {
                    s.item.setVisible(vis);
                }
                s.key.clear();
            }
            u.last_val[i] = f64::NAN;
        }
        // Items no module uses now (widgets merged or switched off) stay hidden.
        for (_, it) in &u.pool {
            let used = u.slots.iter().flatten().any(|s| Retained::as_ptr(&s.item) == Retained::as_ptr(it));
            if !used && it.isVisible() {
                it.setVisible(false);
            }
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
    super::settings::apply_extras(mtm);
    refresh(true);
    schedule_clock();
}

pub fn refresh(force: bool) {
    let mut resize = None;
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
        let adaptive = policy(p.get("perf.adaptive"));
        for m in MODULES {
            let i = m.index();
            if !u.shown[i] {
                continue;
            }
            // Never gate an item that is hidden (data returned) or drawn for another appearance (light/dark flip).
            let app = |s: &Slot| s.item.button(mtm).map(|b| b.effectiveAppearance().name().to_string()).unwrap_or_default();
            let settled = u.slots[i].iter().all(|s| s.item.isVisible() && app(s) == s.last_app);
            if let (Some((scale, max_age)), false, true) = (adaptive, force, settled) {
                let (v, threshold) = glyph::significance(m, &st, &p);
                let fresh = u.last_draw[i].elapsed() < max_age;
                if fresh && (v - u.last_val[i]).abs() < threshold * scale {
                    continue;
                }
            }
            for s in &mut u.slots[i] {
                // Active widgets can have nothing to draw (no data yet / any more):
                // hide the item instead of leaving a stale image.
                let g = match s.widget {
                    None => glyph::build(m, &st, &p),
                    Some(w) => glyph::widget(m, w, &st, &p),
                };
                if s.item.isVisible() != g.is_some() {
                    s.item.setVisible(g.is_some());
                    s.key.clear();
                }
                let (Some(g), Some(b)) = (g, s.item.button(mtm)) else { continue };
                let appearance = b.effectiveAppearance();
                // Appearance in the key: non-template images (colours, State dot) must re-render on light/dark flips.
                let key = format!("{}{g:?}", appearance.name());
                if key == s.key {
                    continue;
                }
                // Pre-rendered bitmap: the menu bar's snapshots only composite pixels.
                let img = glyph::bitmap(&g, &appearance);
                b.setImage(Some(&img));
                // Width changes relayout the whole menu bar: grow at once,
                // shrink only when noticeably narrower.
                // Stats: widgets + 2 pt spacing on each side.
                let w = img.size().width + 4.0;
                let cur = s.item.length();
                if w > cur || w < cur - 6.0 {
                    s.item.setLength(w);
                }
                s.key = key;
                s.last_app = appearance.name().to_string();
                u.last_val[i] = glyph::significance(m, &st, &p).0;
                u.last_draw[i] = Instant::now();
                if std::env::var_os("VEYRA_DIAG").is_some() {
                    eprintln!("repaint {}", m.key());
                }
            }
        }
        if u.popover.isShown() {
            u.panel.setNeedsDisplay(true);
            resize = Some((u.popover.clone(), u.panel.clone()));
        }
    });
    if let Some((pop, panel)) = resize {
        let h = panel.height();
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

/// Open (or close) the module's popover under `anchor`, the clicked status item
/// button (default: the module's first item).
pub fn toggle_popover(m: Module, anchor: Option<&NSButton>) {
    let Some((pop, panel, first, mtm)) = UI.with(|u| {
        u.borrow().as_ref().map(|u| (u.popover.clone(), u.panel.clone(), u.slots[m.index()].first().map(|s| s.item.clone()), u.target.mtm()))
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
    pop.setContentSize(NSSize::new(panel::WIDTH, panel.height()));
    panel.setNeedsDisplay(true);
    let button = anchor.map(objc2::Message::retain).or_else(|| first.and_then(|i| i.button(mtm)).map(Retained::into_super));
    if let Some(b) = button {
        #[allow(deprecated)]
        NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
        pop.showRelativeToRect_ofView_preferredEdge(b.bounds(), &b, NSRectEdge::MaxY);
    }
    if m == Module::Clock {
        schedule_clock();
    }
}
