//! `--screenshot` and `--self-test`: run the real app for a few seconds, then
//! capture a preview image or verify the core loop from the app's own state.

use super::draw::{self, fill_round, font, rect, stroke_round, text, W};
use super::menubar::{self, UI};
use super::{glyph, panel, panel::PanelView};
use crate::engine::{self, Module, MODULES};
use crate::prefs::{self, Prefs};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSBackingStoreType, NSBitmapImageFileType, NSColor, NSView, NSWindow, NSWindowStyleMask};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSTimer};
use std::path::PathBuf;
use std::ptr::NonNull;

const WAIT_SECS: f64 = 3.0;

fn after(secs: f64, f: impl Fn() + 'static) {
    let block = RcBlock::new(move |_t: NonNull<NSTimer>| f());
    unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(secs, false, &block) };
}

fn preview_modules(has_battery: bool) -> [Module; 4] {
    [Module::Cpu, Module::Memory, Module::Network, if has_battery { Module::Battery } else { Module::Sensors }]
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "PBPreview"]
    struct Preview;

    impl Preview {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _r: NSRect) {
            let b = self.bounds();
            NSColor::windowBackgroundColor().setFill();
            objc2_app_kit::NSBezierPath::fillRect(b);
            // Menu bar strip with every module's widget (colour mode so it reads on any background).
            fill_round(rect(0.0, 0.0, b.size.width, 30.0), 0.0, &NSColor::controlBackgroundColor());
            fill_round(rect(0.0, 30.0, b.size.width, 0.5), 0.0, &NSColor::separatorColor());
            let p = prefs::lock();
            let st = engine::state();
            let mut x = b.size.width - 16.0;
            for m in MODULES.iter().rev() {
                if !p.on(&format!("{}.show", m.key())) {
                    continue;
                }
                let Some(g) = glyph::build(*m, &st, &p) else { continue };
                let img = glyph::image(g, true);
                let w = img.size().width;
                x -= w;
                img.drawInRect(rect(x, 4.0, w, glyph::H));
                x -= 14.0;
            }
            text("Veyra", 16.0, 7.0, &font(13.0, W::Semibold), &draw::label());
            drop(st);
            drop(p);
            // Popover cards behind each panel.
            for v in self.subviews().iter() {
                let f = v.frame();
                let card = rect(f.origin.x, f.origin.y, f.size.width, f.size.height);
                fill_round(card, 12.0, &NSColor::controlBackgroundColor());
                stroke_round(card, 12.0, 1.0, &NSColor::separatorColor());
            }
        }
    }
);

fn compose(mtm: MainThreadMarker) -> (Retained<NSWindow>, Retained<NSView>) {
    let has_battery = engine::state().hw.has_battery;
    let target = UI.with(|u| u.borrow().as_ref().map(|u| u.target.clone())).expect("ui");
    let mods = preview_modules(has_battery);
    let heights: Vec<f64> = mods.iter().map(|m| panel::paint(*m, false)).collect();
    let max_h = heights.iter().cloned().fold(0.0, f64::max);
    let gap = 16.0;
    let w = gap + mods.len() as f64 * (panel::WIDTH + gap);
    let h = 30.0 + gap + max_h + gap;
    let view: Retained<Preview> = unsafe { msg_send![Preview::alloc(mtm), initWithFrame: rect(0.0, 0.0, w, h)] };
    for (i, m) in mods.iter().enumerate() {
        let pv = PanelView::new(mtm, &target as &AnyObject, false);
        pv.set_kind(*m);
        pv.setFrame(rect(gap + i as f64 * (panel::WIDTH + gap), 30.0 + gap, panel::WIDTH, heights[i]));
        view.addSubview(&pv);
    }
    let win = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(w, h)),
            NSWindowStyleMask::Borderless,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    unsafe { win.setReleasedWhenClosed(false) };
    win.setContentView(Some(&view));
    (win, Retained::into_super(view))
}

pub fn save_png(view: &NSView, path: &std::path::Path) -> Result<(), String> {
    let b = view.bounds();
    let rep = view.bitmapImageRepForCachingDisplayInRect(b).ok_or("no bitmap")?;
    view.cacheDisplayInRect_toBitmapImageRep(b, &rep);
    let data = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }.ok_or("png encode failed")?;
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(path, data.to_vec()).map_err(|e| e.to_string())
}

pub fn screenshot(mtm: MainThreadMarker, path: PathBuf) {
    // The window is never ordered on screen, so the check cannot steal focus;
    // views still render through cacheDisplayInRect.
    after(WAIT_SECS, move || {
        let (_win, view) = compose(mtm);
        match save_png(&view, &path) {
            Ok(()) => {
                println!("saved {}", path.display());
                std::process::exit(0)
            }
            Err(e) => {
                eprintln!("screenshot failed: {e}");
                std::process::exit(1)
            }
        }
    });
}

struct Step {
    step: &'static str,
    passed: bool,
    detail: String,
}

fn json_escape(s: &str) -> String {
    s.chars()
        .flat_map(|c| match c {
            '"' => "\\\"".chars().collect::<Vec<_>>(),
            '\\' => "\\\\".chars().collect(),
            '\n' => "\\n".chars().collect(),
            c if (c as u32) < 0x20 => format!("\\u{:04x}", c as u32).chars().collect(),
            c => vec![c],
        })
        .collect()
}

fn write_report(path: &std::path::Path, steps: &[Step]) {
    let body: Vec<String> = steps
        .iter()
        .map(|s| format!("    {{\"step\": \"{}\", \"passed\": {}, \"detail\": \"{}\"}}", s.step, s.passed, json_escape(&s.detail)))
        .collect();
    let json = format!("{{\"version\": 1, \"steps\": [\n{}\n]}}\n", body.join(",\n"));
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, json);
}

pub fn self_test(mtm: MainThreadMarker, path: PathBuf) {
    after(WAIT_SECS, move || {
        let mut steps = Vec::new();

        // move: the collectors advance real metrics over time.
        {
            let st = engine::state();
            let n = st.h.cpu.len();
            let ok = n >= 3 && st.mem.total > 0 && st.cpu.cores.len() == st.hw.logical.max(1);
            steps.push(Step {
                step: "move",
                passed: ok,
                detail: format!(
                    "CPU sampled {n} times (now {:.0}% across {} cores), memory {} of {} used, network {} received on {}",
                    st.cpu.total * 100.0,
                    st.cpu.cores.len(),
                    crate::format::gb(st.mem.used),
                    crate::format::gb(st.mem.total),
                    crate::format::bytes(st.net.rx_total),
                    st.net.iface.clone().unwrap_or_else(|| "no interface".into())
                ),
            });
        }

        // act: click the CPU menu bar item, toggle a module, persist preferences.
        {
            let button = UI.with(|u| u.borrow().as_ref().and_then(|u| u.items[Module::Cpu.index()].button(mtm)));
            if let Some(b) = &button {
                unsafe { b.performClick(None) };
            }
            let (shown, kind) = UI.with(|u| u.borrow().as_ref().map(|u| (u.popover.isShown(), u.panel.kind())).unwrap_or((false, Module::Gpu)));
            let before = UI.with(|u| u.borrow().as_ref().map(|u| u.shown[Module::Storage.index()]).unwrap_or(true));
            prefs::lock().set("storage.show", (!before) as i32);
            menubar::apply_prefs(mtm);
            let after_toggle = UI.with(|u| u.borrow().as_ref().map(|u| u.shown[Module::Storage.index()]).unwrap_or(before));
            prefs::lock().set("storage.show", before as i32);
            menubar::apply_prefs(mtm);
            let text = prefs::lock().serialize();
            let parsed = Prefs::parse(&text);
            let persisted = parsed.get("cpu.interval").is_some() && parsed.len() == prefs::DEFAULTS.len();
            menubar::close_popover();
            steps.push(Step {
                step: "act",
                passed: shown && kind == Module::Cpu && after_toggle != before && persisted,
                detail: format!(
                    "clicked CPU item: popover {} ({:?}); Storage module visibility {} -> {}; preferences round-trip {} keys",
                    if shown { "opened" } else { "did not open" },
                    kind,
                    before,
                    after_toggle,
                    parsed.len()
                ),
            });
        }

        // hud: every visible module draws a menu bar widget; popovers lay out.
        {
            let drawn: Vec<String> = UI.with(|u| {
                u.borrow()
                    .as_ref()
                    .map(|u| {
                        MODULES
                            .iter()
                            .filter(|m| u.shown[m.index()])
                            .filter(|m| u.items[m.index()].button(mtm).and_then(|b| b.image()).is_some_and(|i| i.size().width > 4.0))
                            .map(|m| m.title().to_string())
                            .collect()
                    })
                    .unwrap_or_default()
            });
            let expected = UI.with(|u| u.borrow().as_ref().map(|u| u.shown.iter().filter(|s| **s).count()).unwrap_or(0));
            let heights: Vec<f64> = [Module::Cpu, Module::Memory, Module::Network].iter().map(|m| panel::paint(*m, false)).collect();
            steps.push(Step {
                step: "hud",
                passed: expected > 0 && drawn.len() == expected && heights.iter().all(|h| *h > 150.0),
                detail: format!("menu bar widgets drawn: {}; popover heights {:?}", drawn.join(", "), heights.iter().map(|h| *h as i32).collect::<Vec<_>>()),
            });
        }

        // sensors: either real readings or correctly reported as unsupported (never invented).
        {
            let st = engine::state();
            let s = &st.sensors;
            steps.push(Step {
                step: "sensors",
                passed: s.temps.iter().all(|t| (5.0..=125.0).contains(&t.value)),
                detail: format!("{} temperature sensors, {} power readings, {} fans (supported: {})", s.temps.len(), s.power.len(), s.fan_count, s.available),
            });
        }

        // metrics: raw values for scripts/validate.sh to compare with macOS tools.
        {
            let st = engine::state();
            let m = &st.mem;
            let root = st.disk.volumes.iter().find(|v| v.root);
            let b = &st.bat;
            let ok = m.total == st.hw.memsize && m.used <= m.total && root.is_some_and(|r| r.available <= r.total);
            steps.push(Step {
                step: "metrics",
                passed: ok,
                detail: format!(
                    "mem_total={} mem_used={} mem_app={} mem_wired={} mem_compressed={} mem_cached={} swap_used={} \
                     net_iface={} net_rx_total={} net_tx_total={} root_total={} root_available={} volumes={} \
                     bat_percent={:.0} bat_cycles={} bat_health={} load1={:.2} cpu_total={:.1}",
                    m.total, m.used, m.app, m.wired, m.compressed, m.cached, m.swap_used,
                    st.net.iface.clone().unwrap_or_default(), st.net.rx_total, st.net.tx_total,
                    root.map(|r| r.total).unwrap_or(0), root.map(|r| r.available).unwrap_or(0),
                    st.disk.volumes.iter().map(|v| format!("{}:{}", v.name.replace(' ', "_"), if v.internal { "internal" } else { "external" })).collect::<Vec<_>>().join(","),
                    b.percent, b.cycles.map(|c| c.to_string()).unwrap_or("-".into()), b.health.map(|h| format!("{h:.0}")).unwrap_or("-".into()),
                    st.cpu.load[0], st.cpu.total * 100.0,
                ),
            });
        }

        // performance: the app's own footprint.
        {
            let st = engine::state();
            steps.push(Step {
                step: "footprint",
                passed: st.diag.app_mem > 0 && st.diag.app_mem < 80 * 1024 * 1024,
                detail: format!("own memory {} (fast test sampling at 4 Hz)", crate::format::bytes(st.diag.app_mem)),
            });
        }

        write_report(&path, &steps);
        let ok = steps.iter().all(|s| s.passed);
        println!("self-test {} -> {}", if ok { "passed" } else { "FAILED" }, path.display());
        std::process::exit(if ok { 0 } else { 1 });
    });
}
