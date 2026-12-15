//! `--screenshot` and `--self-test`: run the real app for a few seconds, then
//! capture a preview image or verify the core loop from the app's own state.

use super::draw::{self, fill_round, font, rect, stroke_round, text, W};
use super::menubar::{self, UI};
use super::{glyph, panel, panel::PanelView};
use crate::engine::{self, Module, MODULES};
use crate::prefs::{self, Prefs};
use crate::widgets::{self, Widget};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSBackingStoreType, NSBitmapImageFileType, NSColor, NSView, NSWindow, NSWindowStyleMask};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSTimer};
use std::path::PathBuf;
use std::ptr::NonNull;

const WAIT_SECS: f64 = 3.0;
const BAR_H: f64 = 30.0;
const ROW_H: f64 = 26.0;
/// Height of the catalog band: one row per module, below the menu bar strip.
fn band_h() -> f64 {
    MODULES.len() as f64 * ROW_H
}

fn after(secs: f64, f: impl Fn() + 'static) {
    let block = RcBlock::new(move |_t: NonNull<NSTimer>| f());
    unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(secs, false, &block) };
}

fn preview_modules(has_battery: bool) -> [Module; 6] {
    [Module::Cpu, Module::Memory, Module::Storage, Module::Network, if has_battery { Module::Battery } else { Module::Sensors }, Module::Clock]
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
                let img = glyph::image(g);
                let w = img.size().width;
                x -= w;
                img.drawInRect(rect(x, 4.0, w, glyph::H));
                x -= 14.0;
            }
            text("Veyra", 16.0, 7.0, &font(13.0, W::Semibold), &draw::label());
            // One row per module: its whole widget catalog (None = nothing to show on this Mac).
            for (i, m) in MODULES.iter().enumerate() {
                let y = BAR_H + i as f64 * ROW_H + 2.0;
                text(m.title(), 16.0, y + 4.0, &font(11.0, W::Semibold), &draw::label());
                let mut x = 100.0;
                for w in widgets::catalog(*m) {
                    let Some(g) = glyph::widget(*m, *w, &st, &p) else { continue };
                    let img = glyph::image(g);
                    let iw = img.size().width;
                    img.drawInRect(rect(x, y, iw, glyph::H));
                    x += iw + 18.0;
                }
            }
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
    let panels = mods.map(|m| {
        let view = PanelView::new(mtm, &target as &AnyObject, m == Module::Network);
        view.set_kind(m);
        let height = view.height();
        (view, height)
    });
    let max_h = panels.iter().map(|(_, height)| *height).fold(0.0, f64::max);
    let gap = 16.0;
    let w = gap + mods.len() as f64 * (panel::WIDTH + gap);
    let top = BAR_H + band_h();
    let h = top + gap + max_h + gap;
    let view: Retained<Preview> = unsafe { msg_send![Preview::alloc(mtm), initWithFrame: rect(0.0, 0.0, w, h)] };
    for (i, (pv, height)) in panels.iter().enumerate() {
        pv.setFrame(rect(gap + i as f64 * (panel::WIDTH + gap), top + gap, panel::WIDTH, *height));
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
            let button = UI.with(|u| u.borrow().as_ref().and_then(|u| u.slots[Module::Cpu.index()].first().and_then(|s| s.item.button(mtm))));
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

        // widgets: add / reorder / remove on CPU and watch the real menu bar item follow.
        {
            // Total width of the CPU module's visible items, and how many there are.
            let items = || {
                UI.with(|u| {
                    u.borrow().as_ref().map_or((0.0, 0), |u| {
                        let imgs: Vec<f64> = u.slots[Module::Cpu.index()]
                            .iter()
                            .filter(|s| s.item.isVisible())
                            .filter_map(|s| s.item.button(mtm).and_then(|b| b.image()).map(|i| i.size().width))
                            .collect();
                        (imgs.iter().sum::<f64>(), imgs.len())
                    })
                })
            };
            let width = || items().0;
            let shown = || UI.with(|u| u.borrow().as_ref().map(|u| u.shown[Module::Cpu.index()]).unwrap_or(false));
            let saved: Vec<(String, i32)> = widgets::catalog(Module::Cpu).iter().map(|w| (widgets::pref_key(Module::Cpu, *w), prefs::lock().get(&widgets::pref_key(Module::Cpu, *w)))).collect();
            let w0 = width();
            widgets::set_active(Module::Cpu, Widget::LineChart, true, &mut prefs::lock());
            menubar::apply_prefs(mtm);
            let (w1, separate) = items();
            // Stats "Merge widgets": one item holding both.
            prefs::lock().set("cpu.oneview", 1);
            menubar::apply_prefs(mtm);
            let (w_merged, merged) = items();
            prefs::lock().set("cpu.oneview", 0);
            menubar::apply_prefs(mtm);
            widgets::reorder(Module::Cpu, &[Widget::LineChart, Widget::Mini], &mut prefs::lock());
            let parsed = Prefs::parse(&prefs::lock().serialize());
            let mut order: Vec<(i32, Widget)> = widgets::catalog(Module::Cpu).iter().map(|w| (parsed.get(&widgets::pref_key(Module::Cpu, *w)).copied().unwrap_or(0), *w)).filter(|(n, _)| *n > 0).collect();
            order.sort_by_key(|(n, _)| *n);
            let order: Vec<Widget> = order.into_iter().map(|(_, w)| w).collect();
            for w in widgets::catalog(Module::Cpu) {
                widgets::set_active(Module::Cpu, *w, false, &mut prefs::lock());
            }
            menubar::apply_prefs(mtm);
            let hidden = !shown();
            for (k, v) in &saved {
                prefs::lock().set(k, *v);
            }
            menubar::apply_prefs(mtm);
            let restored = shown() && (width() - w0).abs() < 0.5;
            steps.push(Step {
                step: "widgets",
                passed: w0 > 4.0 && w1 > w0 && separate == 2 && merged == 1 && w_merged > w1 && order == [Widget::LineChart, Widget::Mini] && hidden && restored,
                detail: format!("CPU width {w0:.0} -> {w1:.0} in {separate} items after adding Line chart; merged: {merged} item, {w_merged:.0} wide; order after reorder {order:?}; all widgets off hides item: {hidden}; restored: {restored}"),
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
                            .filter(|m| u.slots[m.index()].iter().any(|s| s.item.button(mtm).and_then(|b| b.image()).is_some_and(|i| i.size().width > 4.0)))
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

        // clock: the menu bar Clock shows the local time the formatter gives now.
        {
            let now = crate::clock::now_unix();
            let p = prefs::lock();
            let local = crate::clock::list(&p)[0].clone();
            let text = match glyph::widget(Module::Clock, Widget::Sensors, &engine::state(), &p) {
                Some(glyph::Glyph::Stack { items: v, .. }) => v.first().map(|x| x.1.clone()).unwrap_or_default(),
                _ => String::new(),
            };
            let drawn = UI.with(|u| u.borrow().as_ref().and_then(|u| u.slots[Module::Clock.index()].first().and_then(|s| s.item.button(mtm))).and_then(|b| b.image()).is_some_and(|i| i.size().width > 4.0));
            let ok = drawn && (text == local.formatted(now) || text == local.formatted(now - 1.0));
            steps.push(Step { step: "clock", passed: ok, detail: format!("Clock item drawn: {drawn}; widget shows \"{text}\" ({})", local.format) });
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
