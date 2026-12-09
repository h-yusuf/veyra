//! Menu bar widgets. Each module renders to a small NSImage, drawn lazily by
//! AppKit. In monochrome mode the image is a template so macOS tints it for
//! light/dark menu bars; colour mode uses semantic colours for usage levels.

use super::draw::{self, chart, fill_round, mono, rect, stroke_round, text, text_width, usage_level, Level, W};
use crate::engine::{Module, State};
use crate::format;
use crate::prefs::Prefs;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2::AnyThread;
use objc2_app_kit::{NSAppearance, NSBezierPath, NSColor, NSImage};
use objc2_foundation::{NSPoint, NSRect, NSSize};

pub const H: f64 = 22.0;
const CHART_W: f64 = 34.0;
const CHART_SLOTS: usize = 24;

#[derive(Clone, Debug)]
pub enum Glyph {
    Text { label: Option<&'static str>, value: String, level: Level, min_w: f64 },
    Chart { label: Option<&'static str>, series: Vec<Vec<f32>>, level: Level },
    BarV { label: Option<&'static str>, frac: f32, level: Level },
    BarH { label: Option<&'static str>, frac: f32, level: Level },
    Cores(Vec<f32>),
    Net { up: String, down: String, min_w: f64 },
    Battery { pct: f64, charging: bool, level: Level },
    Row(Vec<Glyph>),
}

pub struct Ink {
    pub color: bool,
    /// Monochrome ink: black for template images, labelColor for live views.
    pub base: Retained<NSColor>,
}

impl Ink {
    fn main(&self, l: Level) -> Retained<NSColor> {
        if self.color { draw::level_color(l) } else { self.base.clone() }
    }
    fn fill(&self, l: Level) -> Retained<NSColor> {
        if self.color { draw::level_fill(l) } else { self.base.clone() }
    }
    fn dim(&self, a: f64) -> Retained<NSColor> {
        if self.color { NSColor::labelColor().colorWithAlphaComponent(a) } else { self.base.colorWithAlphaComponent(a) }
    }
}

fn label_font() -> Retained<objc2_app_kit::NSFont> {
    draw::font(7.0, W::Semibold)
}

/// Vertical stacked label ("C/P/U") to the left of charts and bars.
fn vlabel_width(l: Option<&str>) -> f64 {
    l.map(|s| s.chars().map(|c| text_width(&c.to_string(), &label_font())).fold(0.0, f64::max) + 2.0).unwrap_or(0.0)
}
fn draw_vlabel(l: Option<&str>, x: f64, ink: &Ink) {
    let Some(s) = l else { return };
    let n = s.chars().count() as f64;
    let lh = 7.0;
    let y0 = (H - n * lh) / 2.0 - 0.5;
    for (i, c) in s.chars().enumerate() {
        draw::text_center(&c.to_string(), x + vlabel_width(l) / 2.0 - 1.0, y0 + i as f64 * lh, &label_font(), &ink.dim(0.75));
    }
}

impl Glyph {
    pub fn width(&self) -> f64 {
        match self {
            Glyph::Text { label, value, min_w, .. } => {
                let vw = if label.is_some() { text_width(value, &mono(10.0, W::Medium)) } else { text_width(value, &mono(12.0, W::Medium)) };
                let lw = label.map(|l| text_width(l, &label_font())).unwrap_or(0.0);
                vw.max(lw).max(*min_w).ceil() + 2.0
            }
            Glyph::Chart { label, .. } => vlabel_width(*label) + CHART_W,
            Glyph::BarV { label, .. } => vlabel_width(*label) + 7.0,
            Glyph::BarH { label, .. } => {
                let lw = label.map(|l| text_width(l, &label_font())).unwrap_or(0.0);
                lw.max(32.0)
            }
            Glyph::Cores(c) => c.len() as f64 * 4.0 - 1.0,
            Glyph::Net { up, down, min_w } => {
                let f = mono(9.0, W::Medium);
                text_width(up, &f).max(text_width(down, &f)).max(*min_w).ceil() + 9.0
            }
            Glyph::Battery { .. } => 27.0,
            Glyph::Row(v) => v.iter().map(|g| g.width()).sum::<f64>() + 3.0 * (v.len().saturating_sub(1)) as f64,
        }
    }

    pub fn draw(&self, x: f64, ink: &Ink) {
        match self {
            Glyph::Text { label, value, level, .. } => {
                if let Some(l) = label {
                    text(l, x + 1.0, 1.5, &label_font(), &ink.dim(0.75));
                    text(value, x + 1.0, 8.5, &mono(10.0, W::Medium), &ink.main(*level));
                } else {
                    text(value, x + 1.0, 3.0, &mono(12.0, W::Medium), &ink.main(*level));
                }
            }
            Glyph::Chart { label, series, level } => {
                draw_vlabel(*label, x, ink);
                let r = rect(x + vlabel_width(*label), 3.0, CHART_W, 16.0);
                stroke_round(r, 2.5, 0.75, &ink.dim(0.45));
                let inner = rect(r.origin.x + 1.5, r.origin.y + 1.5, r.size.width - 3.0, r.size.height - 3.0);
                for (i, s) in series.iter().enumerate() {
                    let line = if ink.color && series.len() > 1 {
                        if i == 0 { draw::down_color() } else { draw::up_color() }
                    } else if i == 0 {
                        ink.main(*level)
                    } else {
                        ink.dim(0.55)
                    };
                    let fill = (series.len() == 1).then(|| line.colorWithAlphaComponent(0.3));
                    chart(inner, s, CHART_SLOTS, &line, fill.as_deref(), 1.0);
                }
            }
            Glyph::BarV { label, frac, level } => {
                draw_vlabel(*label, x, ink);
                let r = rect(x + vlabel_width(*label), 3.0, 6.0, 16.0);
                stroke_round(r, 1.5, 0.75, &ink.dim(0.45));
                let h = (r.size.height - 2.0) * frac.clamp(0.0, 1.0) as f64;
                if h > 0.0 {
                    fill_round(rect(r.origin.x + 1.0, r.origin.y + r.size.height - 1.0 - h, 4.0, h), 1.0, &ink.fill(*level));
                }
            }
            Glyph::BarH { label, frac, level } => {
                let w = self.width();
                if let Some(l) = label {
                    text(l, x, 1.5, &label_font(), &ink.dim(0.75));
                }
                let r = rect(x, 11.0, w, 6.0);
                stroke_round(r, 2.0, 0.75, &ink.dim(0.45));
                let fw = (w - 2.0) * frac.clamp(0.0, 1.0) as f64;
                if fw > 0.0 {
                    fill_round(rect(x + 1.0, 12.0, fw, 4.0), 1.5, &ink.fill(*level));
                }
            }
            Glyph::Cores(c) => {
                for (i, v) in c.iter().enumerate() {
                    let bx = x + i as f64 * 4.0;
                    fill_round(rect(bx, 3.0, 3.0, 16.0), 1.0, &ink.dim(0.18));
                    let h = 16.0 * v.clamp(0.0, 1.0) as f64;
                    if h > 0.5 {
                        fill_round(rect(bx, 19.0 - h, 3.0, h), 1.0, &ink.fill(usage_level(*v)));
                    }
                }
            }
            Glyph::Net { up, down, .. } => {
                let f = mono(9.0, W::Medium);
                let arrows = draw::font(8.0, W::Bold);
                let upc = if ink.color { draw::up_color() } else { ink.dim(1.0) };
                let dnc = if ink.color { draw::down_color() } else { ink.dim(1.0) };
                text("↑", x, 0.5, &arrows, &upc);
                text("↓", x, 10.5, &arrows, &dnc);
                text(up, x + 8.0, 0.0, &f, &ink.main(Level::Normal));
                text(down, x + 8.0, 10.0, &f, &ink.main(Level::Normal));
            }
            Glyph::Battery { pct, charging, level } => {
                let body = rect(x + 0.5, 5.5, 23.0, 11.0);
                stroke_round(body, 3.0, 1.0, &ink.dim(0.55));
                fill_round(rect(x + 24.5, 9.0, 2.0, 4.0), 1.0, &ink.dim(0.55));
                let w = 19.0 * (pct / 100.0).clamp(0.0, 1.0);
                if w > 0.0 {
                    // Monochrome: dim the fill while charging so the bolt stays readable.
                    let f = if *charging && !ink.color { ink.dim(0.4) } else { ink.fill(*level) };
                    fill_round(rect(x + 2.5, 7.5, w, 7.0), 1.5, &f);
                }
                if *charging {
                    // Lightning bolt cut-out drawn over the fill.
                    let p = NSBezierPath::bezierPath();
                    let (cx, cy) = (x + 12.0, 11.0);
                    for (i, (dx, dy)) in [(1.5, -6.0), (-3.5, 1.0), (-0.3, 1.0), (-1.5, 6.0), (3.5, -1.0), (0.3, -1.0)].iter().enumerate() {
                        let pt = NSPoint::new(cx + dx, cy + dy);
                        if i == 0 { p.moveToPoint(pt) } else { p.lineToPoint(pt) }
                    }
                    p.closePath();
                    let bolt = if ink.color { NSColor::labelColor() } else { ink.base.clone() };
                    bolt.setFill();
                    p.fill();
                    if ink.color {
                        NSColor::windowBackgroundColor().setStroke();
                        p.setLineWidth(0.8);
                        p.stroke();
                    }
                }
            }
            Glyph::Row(v) => {
                let mut cx = x;
                for g in v {
                    g.draw(cx, ink);
                    cx += g.width() + 3.0;
                }
            }
        }
    }
}

pub fn image(g: Glyph, color: bool) -> Retained<NSImage> {
    let w = g.width().ceil().max(4.0);
    let block = RcBlock::new(move |_r: NSRect| -> Bool {
        g.draw(0.0, &Ink { color, base: NSColor::blackColor() });
        Bool::YES
    });
    let img = NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(w, H), true, &block);
    img.setTemplate(!color);
    img
}

/// Render once into a bitmap-backed image (template when monochrome). Colour
/// mode resolves semantic colours against the menu bar's own appearance.
pub fn bitmap(g: &Glyph, color: bool, appearance: &NSAppearance) -> Retained<NSImage> {
    let w = g.width().ceil().max(4.0);
    let img = NSImage::initWithSize(NSImage::alloc(), NSSize::new(w, H));
    let (target, g) = (img.clone(), g.clone());
    let paint = RcBlock::new(move || {
        #[allow(deprecated)]
        target.lockFocusFlipped(true);
        g.draw(0.0, &Ink { color, base: NSColor::blackColor() });
        #[allow(deprecated)]
        target.unlockFocus();
    });
    appearance.performAsCurrentDrawingAppearance(&paint);
    img.setTemplate(!color);
    img
}

fn norm(v: &[f32], max: f32) -> Vec<f32> {
    let m = max.max(1e-6);
    v.iter().map(|x| x / m).collect()
}

/// Adaptive menu bar updates: the value a module's widget is judged by, and
/// how much it must move before the widget is repainted early.
/// Every repaint costs macOS ~10-15 ms for the menu bar snapshot, so tiny
/// fluctuations wait for the next periodic refresh (MAX_AGE) instead.
pub fn significance(m: Module, st: &State) -> (f64, f64) {
    match m {
        Module::Cpu => (st.cpu.total as f64 * 100.0, 5.0),
        Module::Gpu => (st.gpu.util as f64 * 100.0, 5.0),
        Module::Memory => (st.mem.used as f64 / st.mem.total.max(1) as f64 * 100.0, 1.0),
        // Network/disk: offset log scale. Above ~100 KB/s a ~40 % change counts;
        // below 64 KB/s background chatter has to move by tens of KB/s.
        Module::Network => (((st.net.rx_rate + st.net.tx_rate) / 1024.0 + 64.0).log2(), 0.5),
        Module::Storage => (((st.disk.read_rate + st.disk.write_rate) / 1024.0 + 64.0).log2(), 0.5),
        Module::Sensors => (st.cpu_temp().unwrap_or(0.0), 2.0),
        Module::Battery => (st.bat.percent + if st.bat.charging { 1000.0 } else { 0.0 }, 0.5),
        Module::Bluetooth => (st.bt.devices.iter().filter(|d| d.connected).count() as f64, 0.5),
    }
}

/// Build the glyph for a module from the latest metrics. None = nothing to show
/// (e.g. battery module on a desktop Mac).
pub fn build(m: Module, st: &State, p: &Prefs) -> Option<Glyph> {
    let labels = p.on("appearance.labels");
    let lab = |s: &'static str| labels.then_some(s);
    // Temperature and Bluetooth have a single style.
    let style = if matches!(m, Module::Sensors | Module::Bluetooth) { 0 } else { p.get(&format!("{}.style", m.key())) };
    let fahrenheit = p.get("sensors.unit") == 1;
    let bits = p.get("network.units") == 1;
    let percent_glyph = |label: &'static str, frac: f32, hist: Vec<f32>, value: String, lvl: Level, style: i32| -> Glyph {
        let text = Glyph::Text { label: lab(label), value, level: lvl, min_w: text_width("100%", &mono(if labels { 10.0 } else { 12.0 }, W::Medium)) };
        match style {
            1 => Glyph::Chart { label: lab(label), series: vec![hist], level: lvl },
            2 => Glyph::Row(vec![Glyph::Chart { label: lab(label), series: vec![hist], level: lvl }, Glyph::Text { label: None, value: format::pct(frac), level: lvl, min_w: 0.0 }]),
            3 => Glyph::BarV { label: lab(label), frac, level: lvl },
            4 => Glyph::BarH { label: lab(label), frac, level: lvl },
            _ => text,
        }
    };
    Some(match m {
        Module::Cpu => {
            let f = st.cpu.total;
            if style == 5 && !st.cpu.cores.is_empty() {
                Glyph::Cores(st.cpu.cores.clone())
            } else {
                percent_glyph("CPU", f, st.h.cpu.tail(CHART_SLOTS), format::pct(f), usage_level(f), style)
            }
        }
        Module::Gpu => {
            if !st.gpu.available && st.seq > 0 {
                Glyph::Text { label: lab("GPU"), value: "—".into(), level: Level::Normal, min_w: 0.0 }
            } else {
                let f = st.gpu.util;
                percent_glyph("GPU", f, st.h.gpu.tail(CHART_SLOTS), format::pct(f), usage_level(f), style)
            }
        }
        Module::Memory => {
            let mem = &st.mem;
            let f = if mem.total > 0 { mem.used as f32 / mem.total as f32 } else { 0.0 };
            let lvl = match mem.pressure_level {
                4 => Level::Critical,
                2 => Level::Elevated,
                _ => Level::Normal,
            };
            let value = match p.get("memory.value") {
                1 => format!("{:.1}G", mem.used as f64 / 1_073_741_824.0),
                2 => format::pct(mem.pressure),
                _ => format::pct(f),
            };
            percent_glyph("RAM", f, st.h.mem.tail(CHART_SLOTS), value, lvl, style)
        }
        Module::Network => {
            let n = &st.net;
            let min_w = text_width("999 KB/s", &mono(9.0, W::Medium));
            let up = format::rate_short(n.tx_rate, bits);
            let down = format::rate_short(n.rx_rate, bits);
            let rx = st.h.net_rx.tail(CHART_SLOTS);
            let tx = st.h.net_tx.tail(CHART_SLOTS);
            let max = rx.iter().chain(tx.iter()).fold(1024.0f32, |a, b| a.max(*b));
            let chartg = Glyph::Chart { label: lab("NET"), series: vec![norm(&rx, max), norm(&tx, max)], level: Level::Normal };
            match style {
                1 => chartg,
                2 => Glyph::Text { label: lab("↓ NET"), value: down, level: Level::Normal, min_w },
                3 => Glyph::Row(vec![chartg, Glyph::Net { up, down, min_w }]),
                _ => Glyph::Net { up, down, min_w },
            }
        }
        Module::Storage => {
            let v = st.disk.volumes.iter().find(|v| v.root).or(st.disk.volumes.first());
            let f = v.map(|v| 1.0 - v.available as f32 / v.total.max(1) as f32).unwrap_or(0.0);
            let lvl = usage_level(f);
            match style {
                1 => Glyph::BarV { label: lab("SSD"), frac: f, level: lvl },
                2 => Glyph::Net {
                    up: format!("W {}", format::rate_short(st.disk.write_rate, false)),
                    down: format!("R {}", format::rate_short(st.disk.read_rate, false)),
                    min_w: text_width("W 999 KB/s", &mono(9.0, W::Medium)),
                },
                3 => Glyph::Text { label: lab("FREE"), value: v.map(|v| format::bytes(v.available)).unwrap_or("—".into()), level: lvl, min_w: 0.0 },
                _ => Glyph::Text { label: lab("SSD"), value: format::pct(f), level: lvl, min_w: 0.0 },
            }
        }
        Module::Sensors => {
            let s = &st.sensors;
            use crate::collect::sensors::Group;
            let (label, v) = match p.get("sensors.source") {
                1 => ("CPU°", s.max(Group::Cpu)),
                2 => ("GPU°", s.avg(Group::Gpu)),
                3 => ("BAT°", st.battery_temp()),
                4 => ("SSD°", s.avg(Group::Storage)),
                _ => ("TEMP", s.avg(Group::Cpu)),
            };
            match v {
                Some(c) => Glyph::Text { label: lab(label), value: format::temp_short(c, fahrenheit), level: draw::temp_level(c), min_w: 0.0 },
                None => Glyph::Text { label: lab(label), value: "—".into(), level: Level::Normal, min_w: 0.0 },
            }
        }
        Module::Battery => {
            let b = &st.bat;
            if !st.hw.has_battery {
                return None;
            }
            let lvl = if b.charging || b.external {
                Level::Normal
            } else if b.percent <= 10.0 {
                Level::Critical
            } else if b.percent <= 20.0 {
                Level::Elevated
            } else {
                Level::Normal
            };
            let icon = Glyph::Battery { pct: b.percent, charging: b.charging, level: lvl };
            let pct = Glyph::Text { label: None, value: format!("{:.0}%", b.percent), level: lvl, min_w: 0.0 };
            match style {
                1 => icon,
                2 => pct,
                3 => Glyph::Row(vec![
                    Glyph::Text { label: None, value: b.minutes.map(format::minutes).unwrap_or_else(|| format!("{:.0}%", b.percent)), level: lvl, min_w: 0.0 },
                    icon,
                ]),
                _ => Glyph::Row(vec![pct, icon]),
            }
        }
        Module::Bluetooth => {
            let connected = st.bt.devices.iter().filter(|d| d.connected).count();
            let low = st.bt.devices.iter().filter(|d| d.connected).filter_map(|d| d.battery).min();
            let value = match low {
                Some(b) => format!("{connected}·{b}%"),
                None => connected.to_string(),
            };
            Glyph::Text { label: lab("BT"), value, level: if low.is_some_and(|b| b <= 15) { Level::Elevated } else { Level::Normal }, min_w: 0.0 }
        }
    })
}
