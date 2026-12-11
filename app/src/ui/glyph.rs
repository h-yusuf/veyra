//! Menu bar widgets. Each module renders its active widgets (see `widgets`)
//! side by side into one small NSImage. In monochrome mode the image is a
//! template so macOS tints it for light/dark menu bars; colour mode uses
//! semantic colours for usage levels.

use super::draw::{self, chart, fill_round, mono, rect, stroke_round, text, text_width, usage_level, Level, W};
use crate::engine::{Module, State};
use crate::format;
use crate::prefs::Prefs;
use crate::widgets::{self, Widget};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2::AnyThread;
use objc2_app_kit::{NSAppearance, NSBezierPath, NSColor, NSFont, NSGradient, NSImage};
use objc2_foundation::{NSCopying, NSPoint, NSRect, NSSize};

pub const H: f64 = 22.0;
const CHART_W: f64 = 34.0;
const CHART_SLOTS: usize = 24;
/// Stats `Constants.Widget.spacing`.
const SPACING: f64 = 2.0;

#[derive(Clone, Debug)]
pub enum Glyph {
    /// Stats Mini: small label on top, value below. Empty label = Stats' label-off layout.
    Mini { label: &'static str, value: String, level: Level },
    Chart { label: Option<&'static str>, series: Vec<Vec<f32>>, level: Level },
    BarV { label: Option<&'static str>, frac: f32, level: Level },
    Cores(Vec<f32>),
    Net { up: String, down: String, min_w: f64 },
    Battery { pct: f64, charging: bool, level: Level },
    /// Network State: 8 pt dot, always in real colour.
    Dot { online: bool },
    /// Vertical module letters.
    Label(&'static str),
    /// SF Symbol name.
    Icon(&'static str),
    Row(Vec<Glyph>),
    /// Stats PieChart: filled disc, segments clockwise from 12 o'clock.
    Pie(Vec<(f32, Seg)>),
    /// Stats Tachometer: filled half disc, segments left to right over the top.
    Tachometer(Vec<(f32, Seg)>),
    /// Stats Memory: "F:" free on top, "U:" used below.
    Memory { top: String, bottom: String },
    /// Stats NetworkChart: 0..1 per sample (scaled to the window max); tx above, rx below.
    NetChart { rx: Vec<f32>, tx: Vec<f32> },
    /// Stats Battery details. Default mode is percentage only; `time` adds Stats' second row.
    BatteryDetails { pct: f64, time: Option<String> },
    /// Stats Stack: (id, value), two rows per column.
    Stack(Vec<(String, String)>),
}

/// Pie / Tachometer segment colour (Stats module defaults).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    Red,
    Blue,
    Orange,
    Pink,
}

impl Seg {
    fn color(self) -> Retained<NSColor> {
        match self {
            Seg::Red => NSColor::systemRedColor(),
            Seg::Blue => NSColor::systemBlueColor(),
            Seg::Orange => NSColor::systemOrangeColor(),
            Seg::Pink => NSColor::systemPinkColor(),
        }
    }
}

pub struct Ink {
    pub color: bool,
    /// Monochrome ink: black for template images, labelColor otherwise.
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
    /// The i-th Pie / Tachometer segment: Stats colour, or base ink at graded alpha.
    fn seg(&self, i: usize, s: Seg) -> Retained<NSColor> {
        if self.color { s.color() } else { self.base.colorWithAlphaComponent([1.0, 0.6, 0.35][i.min(2)]) }
    }
    /// Unused part of Pie / Tachometer: Stats' lightGray at 50 %.
    fn track(&self) -> Retained<NSColor> {
        if self.color { NSColor::lightGrayColor().colorWithAlphaComponent(0.5) } else { self.dim(0.3) }
    }
}

fn label_font() -> Retained<NSFont> {
    draw::font(7.0, W::Semibold)
}

/// Draw `s` with its baseline at `baseline` (flipped), as Stats' `draw(with:)` does.
fn text_baseline(s: &str, x: f64, baseline: f64, font: &NSFont, color: &NSColor) {
    text(s, x, baseline - font.ascender(), font, color);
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

/// Stats Mini fonts: 7 pt light label, 12 pt value (14 pt when the label is off).
fn mini_fonts(label: &str) -> (Retained<NSFont>, Retained<NSFont>) {
    (draw::font(7.0, W::Light), mono(if label.is_empty() { 14.0 } else { 12.0 }, W::Regular))
}

const ICON_PT: f64 = 14.0;
/// Stats widget frame: 22 pt minus 2 pt margins top and bottom.
const FRAME_H: f64 = H - 4.0;
/// Pie / Tachometer: square of the frame height.
const DISC: f64 = FRAME_H;
/// Stats Memory: 8 pt "F:"/"U:" column, then a 50 pt right-aligned value column.
const MEM_LETTER: f64 = 8.0;
const MEM_W: f64 = 50.0;
/// Stats NetworkChart at its default 60-sample history: 30 pt wide.
const NET_W: f64 = 30.0;
const NET_SLOTS: usize = 60;

/// Stats Stack column: two 10 pt light rows (min 20 pt), or one 13 pt value when alone; +2 pt.
fn stack_col_w(c: &[(String, String)]) -> f64 {
    match c {
        [(_, a), (_, b)] => {
            let f = draw::font(10.0, W::Light);
            text_width(a, &f).max(text_width(b, &f)).max(20.0).ceil() + 2.0
        }
        [(_, a)] => text_width(a, &draw::font(13.0, W::Regular)).ceil() + 2.0,
        _ => 0.0,
    }
}

/// Pie / Tachometer: track over `sweep` degrees from `start`, then each segment in order
/// (total capped at 100 %).
fn draw_segments(segs: &[(f32, Seg)], cx: f64, cy: f64, start: f64, sweep: f64, ink: &Ink) {
    let r = DISC / 2.0;
    draw::wedge(cx, cy, r, start, start + sweep, &ink.track());
    let mut done = 0.0;
    for (i, (v, s)) in segs.iter().enumerate() {
        let next = (done + v.clamp(0.0, 1.0) as f64).min(1.0);
        draw::wedge(cx, cy, r, start + sweep * done, start + sweep * next, &ink.seg(i, *s));
        done = next;
    }
}

/// Right-align `s` against `right` with its baseline at `baseline`.
fn text_baseline_right(s: &str, right: f64, baseline: f64, font: &NSFont, color: &NSColor) {
    text_baseline(s, right - text_width(s, font), baseline, font, color);
}

impl Glyph {
    pub fn width(&self) -> f64 {
        match self {
            Glyph::Mini { label, value, .. } => {
                let (lf, vf) = mini_fonts(label);
                let base: f64 = if label.is_empty() { 36.0 } else { 31.0 };
                base.max(text_width(value, &vf).ceil()).max(text_width(label, &lf).ceil())
            }
            Glyph::Chart { label, .. } => vlabel_width(*label) + CHART_W,
            Glyph::BarV { label, .. } => vlabel_width(*label) + 7.0,
            Glyph::Cores(c) => c.len() as f64 * 4.0 - 1.0,
            Glyph::Net { up, down, min_w } => {
                let f = mono(9.0, W::Medium);
                text_width(up, &f).max(text_width(down, &f)).max(*min_w).ceil() + 9.0
            }
            Glyph::Battery { .. } => 27.0,
            Glyph::Dot { .. } => 8.0,
            Glyph::Label(s) => vlabel_width(Some(s)),
            Glyph::Icon(name) => draw::symbol_size(name, ICON_PT).map_or(16.0, |s| s.width.ceil()),
            Glyph::Row(v) => v.iter().map(|g| g.width()).sum::<f64>() + SPACING * (v.len().saturating_sub(1)) as f64,
            Glyph::Pie(_) | Glyph::Tachometer(_) => DISC,
            Glyph::Memory { .. } => MEM_LETTER + 2.0 * SPACING + MEM_W,
            Glyph::NetChart { .. } => NET_W,
            Glyph::BatteryDetails { pct, time } => match time {
                None => text_width(&format!("{pct:.0}%"), &draw::font(12.0, W::Regular)).ceil(),
                Some(t) => {
                    let f = draw::font(9.0, W::Regular);
                    text_width(&format!("{pct:.0}%"), &f).max(text_width(t, &f)).ceil()
                }
            },
            Glyph::Stack(v) => {
                let gap = if v.len() > 2 { SPACING } else { 0.0 };
                2.0 * SPACING + v.chunks(2).map(|c| stack_col_w(c) + gap).sum::<f64>()
            }
        }
    }

    fn has_dot(&self) -> bool {
        match self {
            Glyph::Dot { .. } => true,
            Glyph::Row(v) => v.iter().any(|g| g.has_dot()),
            _ => false,
        }
    }

    pub fn draw(&self, x: f64, ink: &Ink) {
        match self {
            Glyph::Mini { label, value, level } => {
                // Port of Stats Mini.swift; its baselines (y = 12 label, 1 value,
                // or (22-14)/2 when the label is off) sit in an 18 pt frame 2 pt up.
                let (lf, vf) = mini_fonts(label);
                if label.is_empty() {
                    let w = self.width();
                    let vw = text_width(value, &vf);
                    text_baseline(value, x + (w - vw) / 2.0, H - 2.0 - (H - 14.0) / 2.0, &vf, &ink.main(*level));
                } else {
                    text_baseline(label, x, H - 2.0 - 12.0, &lf, &ink.dim(1.0));
                    text_baseline(value, x, H - 2.0 - 1.0, &vf, &ink.main(*level));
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
            Glyph::Dot { online } => {
                // Stats Dot.swift: 8 pt circle, vertically centred.
                let c = if *online { NSColor::systemGreenColor() } else { NSColor::systemRedColor() };
                c.setFill();
                NSBezierPath::bezierPathWithOvalInRect(rect(x, (H - 8.0) / 2.0, 8.0, 8.0)).fill();
            }
            Glyph::Label(s) => draw_vlabel(Some(s), x, ink),
            Glyph::Icon(name) => {
                let s = draw::symbol_size(name, ICON_PT).unwrap_or(NSSize::new(16.0, 16.0));
                draw::symbol(name, rect(x, (H - s.height) / 2.0, self.width(), s.height), &ink.dim(1.0));
            }
            // Stats ChartViews: an 18 pt square 2 pt down; the unused part is lightGray at 50 %.
            Glyph::Pie(segs) => draw_segments(segs, x + DISC / 2.0, H / 2.0, -90.0, 360.0, ink),
            // Stats shifts the tachometer's centre 4 pt below the frame's middle.
            Glyph::Tachometer(segs) => draw_segments(segs, x + DISC / 2.0, H / 2.0 + 4.0, 180.0, 180.0, ink),
            Glyph::Memory { top, bottom } => {
                // Stats rows: baselines 10 and 1 pt up in the 18 pt frame; 9 pt light, right-aligned.
                let f = draw::font(9.0, W::Light);
                let c = ink.dim(1.0);
                let right = x + MEM_LETTER + 2.0 * SPACING + MEM_W;
                for (letter, value, baseline) in [("F:", top, H - 2.0 - 10.0), ("U:", bottom, H - 2.0 - 1.0)] {
                    text_baseline_right(letter, x + MEM_LETTER, baseline, &f, &c);
                    text_baseline_right(value, right, baseline, &f, &c);
                }
            }
            Glyph::NetChart { rx, tx } => {
                // Stats geometry at 2x: 0.5 pt hairline, 0.5 pt per sample, zero line mid-frame,
                // upload up in red, download down in blue, gradient fill 50 % -> 100 % outwards.
                let (zero, half) = (H / 2.0, (FRAME_H - 0.5) / 2.0);
                let x_of = |i: usize| x + 0.25 + i as f64 * 0.5;
                for (vals, sign) in [(tx, -1.0), (rx, 1.0)] {
                    let color = match (ink.color, sign < 0.0) {
                        (true, true) => draw::up_color(),
                        (true, false) => draw::down_color(),
                        _ => ink.dim(1.0),
                    };
                    let (pad, skip) = (NET_SLOTS.saturating_sub(vals.len()), vals.len().saturating_sub(NET_SLOTS));
                    let line = NSBezierPath::bezierPath();
                    for i in 0..NET_SLOTS {
                        let v = if i < pad { 0.0 } else { vals[skip + i - pad].clamp(0.0, 1.0) as f64 };
                        let pt = NSPoint::new(x_of(i), zero + sign * v * half);
                        if i == 0 { line.moveToPoint(pt) } else { line.lineToPoint(pt) }
                    }
                    color.setStroke();
                    line.setLineWidth(0.5);
                    line.stroke();
                    let area = line.copy();
                    area.lineToPoint(NSPoint::new(x_of(NET_SLOTS - 1), zero));
                    area.lineToPoint(NSPoint::new(x_of(0), zero));
                    area.closePath();
                    // Angle 90 runs top -> bottom in this flipped context.
                    let (near, far) = (color.colorWithAlphaComponent(0.5), color);
                    let (a, b) = if sign < 0.0 { (&far, &near) } else { (&near, &far) };
                    if let Some(g) = NSGradient::initWithStartingColor_endingColor(NSGradient::alloc(), a, b) {
                        g.drawInBezierPath_angle(&area, 90.0);
                    }
                }
            }
            Glyph::BatteryDetails { pct, time } => {
                let c = ink.dim(1.0);
                let p = format!("{pct:.0}%");
                match time {
                    // Stats one row: 12 pt, baseline centred for a 12 pt line.
                    None => text_baseline(&p, x, H - 2.0 - (H - 12.0) / 2.0, &draw::font(12.0, W::Regular), &c),
                    Some(t) => {
                        let f = draw::font(9.0, W::Regular);
                        let w = self.width();
                        text_baseline(&p, x + (w - text_width(&p, &f)) / 2.0, H - 2.0 - 10.0, &f, &c);
                        text_baseline(t, x + (w - text_width(t, &f)) / 2.0, H - 2.0 - 1.0, &f, &c);
                    }
                }
            }
            Glyph::Stack(v) => {
                // Stats Stack, auto mode, left aligned: 2 pt in, columns of two rows, 2 pt out.
                let c = ink.dim(1.0);
                let gap = if v.len() > 2 { SPACING } else { 0.0 };
                let mut cx = x + SPACING;
                for col in v.chunks(2) {
                    match col {
                        [(_, a), (_, b)] => {
                            let f = draw::font(10.0, W::Light);
                            text_baseline(a, cx, H - 2.0 - 10.0, &f, &c);
                            text_baseline(b, cx, H - 2.0 - 1.0, &f, &c);
                        }
                        [(_, a)] => text_baseline(a, cx, H - 2.0 - (H - 13.0) / 2.0, &draw::font(13.0, W::Regular), &c),
                        _ => {}
                    }
                    cx += stack_col_w(col) + gap;
                }
            }
            Glyph::Row(v) => {
                let mut cx = x;
                for g in v {
                    g.draw(cx, ink);
                    cx += g.width() + SPACING;
                }
            }
        }
    }
}

/// A row with the State dot can't be a template (one tint for everything), so
/// it renders with labelColor ink resolved against the current appearance.
fn ink(g: &Glyph, color: bool) -> (Ink, bool) {
    let template = !color && !g.has_dot();
    (Ink { color, base: if template { NSColor::blackColor() } else { NSColor::labelColor() } }, template)
}

pub fn image(g: Glyph, color: bool) -> Retained<NSImage> {
    let w = g.width().ceil().max(4.0);
    let template = ink(&g, color).1;
    let block = RcBlock::new(move |_r: NSRect| -> Bool {
        g.draw(0.0, &ink(&g, color).0);
        Bool::YES
    });
    let img = NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(w, H), true, &block);
    img.setTemplate(template);
    img
}

/// Render once into a bitmap-backed image (template when monochrome without a
/// State dot). Semantic colours resolve against the menu bar's own appearance.
pub fn bitmap(g: &Glyph, color: bool, appearance: &NSAppearance) -> Retained<NSImage> {
    let w = g.width().ceil().max(4.0);
    let img = NSImage::initWithSize(NSImage::alloc(), NSSize::new(w, H));
    let template = ink(g, color).1;
    let (target, g) = (img.clone(), g.clone());
    let paint = RcBlock::new(move || {
        #[allow(deprecated)]
        target.lockFocusFlipped(true);
        g.draw(0.0, &ink(&g, color).0);
        #[allow(deprecated)]
        target.unlockFocus();
    });
    appearance.performAsCurrentDrawingAppearance(&paint);
    img.setTemplate(template);
    img
}

/// State dot colour: the internet check once it has answered, else the interface link.
fn online(st: &State, p: &Prefs) -> bool {
    if p.on("network.check") && st.conn.probed { st.conn.online } else { st.net.link_up }
}

/// Adaptive menu bar updates: the value a module's widget is judged by, and
/// how much it must move before the widget is repainted early.
/// Every repaint costs macOS ~10-15 ms for the menu bar snapshot, so tiny
/// fluctuations wait for the next periodic refresh (MAX_AGE) instead.
pub fn significance(m: Module, st: &State, p: &Prefs) -> (f64, f64) {
    match m {
        Module::Cpu => (st.cpu.total as f64 * 100.0, 5.0),
        Module::Gpu => (st.gpu.util as f64 * 100.0, 5.0),
        Module::Memory => (st.mem.used as f64 / st.mem.total.max(1) as f64 * 100.0, 1.0),
        // Network/disk: offset log scale. Above ~100 KB/s a ~40 % change counts;
        // below 64 KB/s background chatter has to move by tens of KB/s.
        // Offline adds 1000 so the State dot turning red/green repaints at once.
        Module::Network => (((st.net.rx_rate + st.net.tx_rate) / 1024.0 + 64.0).log2() + if online(st, p) { 0.0 } else { 1000.0 }, 0.5),
        Module::Storage => (((st.disk.read_rate + st.disk.write_rate) / 1024.0 + 64.0).log2(), 0.5),
        Module::Sensors => (st.cpu_temp().unwrap_or(0.0), 2.0),
        Module::Battery => (st.bat.percent + if st.bat.charging { 1000.0 } else { 0.0 }, 0.5),
        Module::Bluetooth => (st.bt.devices.iter().filter(|d| d.connected).count() as f64, 0.5),
        // Never gated: the item repaints only when its text changes (glyph key).
        Module::Clock => (0.0, 0.0),
    }
}

/// Stats Label widget text: config Title or the module name's first 3 letters.
fn short(m: Module) -> &'static str {
    match m {
        Module::Cpu => "CPU",
        Module::Gpu => "GPU",
        Module::Memory => "RAM",
        Module::Storage => "SSD",
        Module::Network => "NET",
        Module::Battery => "BAT",
        Module::Sensors => "SEN",
        Module::Bluetooth => "BLE",
        Module::Clock => "CLK",
    }
}

/// Icon widget SF Symbol (Stats config.plist `Symbol`).
fn symbol(m: Module) -> &'static str {
    match m {
        Module::Cpu => "cpu.fill",
        Module::Gpu => "tv",
        Module::Memory => "memorychip",
        Module::Storage => "opticaldiscdrive",
        Module::Network => "network",
        Module::Battery => "battery.100",
        Module::Sensors => "fanblades.fill",
        Module::Bluetooth => "point.3.filled.connected.trianglepath.dotted",
        Module::Clock => "clock.fill",
    }
}

/// Selected temperature for Sensors (`sensors.source`): (label, °C).
fn sensor(st: &State, p: &Prefs) -> (&'static str, Option<f64>) {
    use crate::collect::sensors::Group;
    let s = &st.sensors;
    match p.get("sensors.source") {
        1 => ("CPU°", s.max(Group::Cpu)),
        2 => ("GPU°", s.avg(Group::Gpu)),
        3 => ("BAT°", st.battery_temp()),
        4 => ("SSD°", s.avg(Group::Storage)),
        _ => ("TEMP", s.avg(Group::Cpu)),
    }
}

fn root_volume(st: &State) -> Option<&crate::collect::storage::Volume> {
    st.disk.volumes.iter().find(|v| v.root).or(st.disk.volumes.first())
}

/// Stack (id, value) pairs for the ids in `<module>.list`, in list order.
/// Ids that no longer exist (sensor gone, device unpaired or without battery) are skipped.
fn stack(m: Module, st: &State, p: &Prefs) -> Vec<(String, String)> {
    if m == Module::Clock {
        // Stats Clock callback: every enabled clock, (name, formatted now).
        let now = crate::clock::now_unix();
        return crate::clock::list(p).iter().filter(|c| c.enabled).map(|c| (c.name.clone(), c.formatted(now))).collect();
    }
    let f = p.get("sensors.unit") == 1;
    let value = |id: &str| match m {
        Module::Sensors => st.sensors.temps.iter().find(|s| s.key == id).map(|s| format::temp_short(s.value, f)),
        Module::Bluetooth => st.bt.devices.iter().find(|d| d.name == id).and_then(|d| d.battery).map(|b| format!("{b}%")),
        _ => None,
    };
    let key = if m == Module::Sensors { "sensors.list" } else { "bluetooth.list" };
    p.list(key).into_iter().filter_map(|id| value(&id).map(|v| (id, v))).collect()
}

/// Pie / Tachometer segments as Stats sets them: CPU system + user, RAM app + wired +
/// compressed, Disk used, GPU utilisation.
fn segments(m: Module, st: &State, p: &Prefs) -> Option<Vec<(f32, Seg)>> {
    Some(match m {
        Module::Cpu => vec![(st.cpu.system, Seg::Red), (st.cpu.user, Seg::Blue)],
        Module::Memory if st.mem.total > 0 => {
            let t = st.mem.total as f32;
            vec![(st.mem.app as f32 / t, Seg::Blue), (st.mem.wired as f32 / t, Seg::Orange), (st.mem.compressed as f32 / t, Seg::Pink)]
        }
        Module::Storage | Module::Gpu => vec![(usage(m, st, p)?.0, Seg::Blue)],
        _ => return None,
    })
}

/// A module's main fraction (0..1) and level. None = no data / not applicable.
fn usage(m: Module, st: &State, p: &Prefs) -> Option<(f32, Level)> {
    match m {
        Module::Cpu => Some((st.cpu.total, usage_level(st.cpu.total))),
        Module::Gpu => (st.gpu.available || st.seq == 0).then(|| (st.gpu.util, usage_level(st.gpu.util))),
        Module::Memory => {
            let mem = &st.mem;
            let f = if mem.total > 0 { mem.used as f32 / mem.total as f32 } else { 0.0 };
            let lvl = match mem.pressure_level {
                4 => Level::Critical,
                2 => Level::Elevated,
                _ => Level::Normal,
            };
            Some((f, lvl))
        }
        Module::Storage => {
            let v = root_volume(st)?;
            let f = 1.0 - v.available as f32 / v.total.max(1) as f32;
            Some((f, usage_level(f)))
        }
        Module::Battery => {
            let b = &st.bat;
            let lvl = if b.charging || b.external {
                Level::Normal
            } else if b.percent <= 10.0 {
                Level::Critical
            } else if b.percent <= 20.0 {
                Level::Elevated
            } else {
                Level::Normal
            };
            st.hw.has_battery.then_some(((b.percent / 100.0) as f32, lvl))
        }
        Module::Sensors => sensor(st, p).1.map(|c| ((c / 100.0) as f32, draw::temp_level(c))),
        Module::Network | Module::Bluetooth | Module::Clock => None,
    }
}

/// One widget's glyph from the latest metrics. None = nothing to show
/// (no data, not offered by this module, or not implemented yet).
pub fn widget(m: Module, w: Widget, st: &State, p: &Prefs) -> Option<Glyph> {
    let lab = |s: &'static str| p.on("appearance.labels").then_some(s);
    Some(match w {
        Widget::Label => Glyph::Label(short(m)),
        Widget::Icon => Glyph::Icon(symbol(m)),
        Widget::State if m == Module::Network => Glyph::Dot { online: online(st, p) },
        Widget::Mini => {
            let (label, value) = match m {
                Module::Cpu | Module::Gpu | Module::Storage => (short(m), usage(m, st, p).map(|(f, _)| format::pct(f))),
                Module::Memory => (
                    "RAM",
                    Some(match p.get("memory.value") {
                        1 => format!("{:.1}G", st.mem.used as f64 / 1_073_741_824.0),
                        2 => format::pct(st.mem.pressure),
                        _ => format::pct(usage(m, st, p)?.0),
                    }),
                ),
                // Stats' Battery Mini has its label off.
                Module::Battery if st.hw.has_battery => ("", Some(format!("{:.0}%", st.bat.percent))),
                Module::Sensors => {
                    let (label, c) = sensor(st, p);
                    (label, c.map(|c| format::temp_short(c, p.get("sensors.unit") == 1)))
                }
                _ => return None,
            };
            let level = usage(m, st, p).map_or(Level::Normal, |u| u.1);
            let label = if p.on("appearance.labels") { label } else { "" };
            Glyph::Mini { label, value: value.unwrap_or_else(|| "—".into()), level }
        }
        Widget::LineChart => {
            let hist = match m {
                Module::Cpu => &st.h.cpu,
                Module::Gpu => &st.h.gpu,
                Module::Memory => &st.h.mem,
                _ => return None,
            };
            Glyph::Chart { label: lab(short(m)), series: vec![hist.tail(CHART_SLOTS)], level: usage(m, st, p)?.1 }
        }
        Widget::BarChart if m == Module::Cpu && p.on("cpu.percore") && !st.cpu.cores.is_empty() => Glyph::Cores(st.cpu.cores.clone()),
        Widget::BarChart => {
            let (frac, level) = usage(m, st, p)?;
            Glyph::BarV { label: lab(short(m)), frac, level }
        }
        Widget::Speed if m == Module::Network => {
            let bits = p.get("network.units") == 1;
            Glyph::Net {
                up: format::rate_short(st.net.tx_rate, bits),
                down: format::rate_short(st.net.rx_rate, bits),
                min_w: text_width("999 KB/s", &mono(9.0, W::Medium)),
            }
        }
        Widget::Speed if m == Module::Storage => Glyph::Net {
            up: format!("W {}", format::rate_short(st.disk.write_rate, false)),
            down: format!("R {}", format::rate_short(st.disk.read_rate, false)),
            min_w: text_width("W 999 KB/s", &mono(9.0, W::Medium)),
        },
        Widget::Battery if m == Module::Battery => {
            let (_, level) = usage(m, st, p)?;
            Glyph::Battery { pct: st.bat.percent, charging: st.bat.charging, level }
        }
        Widget::PieChart => Glyph::Pie(segments(m, st, p)?),
        Widget::Tachometer => Glyph::Tachometer(segments(m, st, p)?),
        Widget::Memory => {
            let (free, used) = match m {
                Module::Memory if st.mem.total > 0 => (format::mem_size(st.mem.free), format::mem_size(st.mem.used)),
                Module::Storage => {
                    let v = root_volume(st)?;
                    (format::disk_size(v.available), format::disk_size(v.total.saturating_sub(v.available)))
                }
                _ => return None,
            };
            Glyph::Memory { top: free, bottom: used }
        }
        Widget::NetworkChart => {
            let (rx, tx) = match m {
                Module::Network => (&st.h.net_rx, &st.h.net_tx),
                Module::Storage => (&st.h.disk_r, &st.h.disk_w),
                _ => return None,
            };
            Glyph::NetChart { rx: scaled(rx.tail(NET_SLOTS)), tx: scaled(tx.tail(NET_SLOTS)) }
        }
        Widget::BatteryDetails if m == Module::Battery && st.hw.has_battery => Glyph::BatteryDetails { pct: st.bat.percent, time: None },
        Widget::Sensors => {
            let v = stack(m, st, p);
            if v.is_empty() {
                return None;
            }
            Glyph::Stack(v)
        }
        _ => return None,
    })
}

/// Stats NetworkChart linear scale: each sample over the window's max (0 max = flat).
fn scaled(mut v: Vec<f32>) -> Vec<f32> {
    let max = v.iter().cloned().fold(0.0, f32::max);
    if max > 0.0 {
        v.iter_mut().for_each(|x| *x /= max);
    }
    v
}

/// A State with every module's metrics present (tests, Settings strip previews).
pub fn sample() -> State {
    use crate::collect::{bluetooth::BtDevice, sensors::{Group, Sensor}, storage::Volume};
    let mut st = State::default();
    st.cpu.total = 0.3;
    st.cpu.system = 0.1;
    st.cpu.user = 0.2;
    st.gpu.available = true;
    st.gpu.util = 0.5;
    st.mem.total = 16 << 30;
    st.mem.used = 9 << 30;
    st.mem.free = 7 << 30;
    st.mem.app = 5 << 30;
    st.mem.wired = 3 << 30;
    st.mem.compressed = 1 << 30;
    st.disk.volumes = vec![Volume { total: 500_000_000_000, available: 200_000_000_000, root: true, ..Default::default() }];
    st.hw.has_battery = true;
    st.bat.percent = 72.0;
    st.sensors.temps = vec![Sensor { key: "Tp01".into(), group: Group::Cpu, value: 48.0 }];
    st.bt.devices = vec![BtDevice { name: "Mouse".into(), connected: true, battery: Some(80) }];
    st.h.net_rx = crate::history::Ring::new(120);
    st.h.net_tx = crate::history::Ring::new(120);
    for i in 0..10 {
        st.h.net_rx.push(i as f32 * 1000.0);
        st.h.net_tx.push(500.0);
    }
    st
}

/// The module's active widgets, in menu bar order, as one row.
/// None when no active widget has anything to show (the item is hidden).
pub fn build(m: Module, st: &State, p: &Prefs) -> Option<Glyph> {
    let v: Vec<Glyph> = widgets::active(m, p).into_iter().filter_map(|w| widget(m, w, st, p)).collect();
    (!v.is_empty()).then_some(Glyph::Row(v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::{reorder, Widget};

    #[test]
    fn row_follows_active_order() {
        let mut p = Prefs::in_memory();
        reorder(Module::Cpu, &[Widget::LineChart, Widget::Mini], &mut p);
        let Some(Glyph::Row(v)) = build(Module::Cpu, &State::default(), &p) else { panic!("not a row") };
        assert!(matches!(v[..], [Glyph::Chart { .. }, Glyph::Mini { .. }]), "{v:?}");
    }

    #[test]
    fn empty_active_is_none() {
        let mut p = Prefs::in_memory();
        reorder(Module::Cpu, &[], &mut p);
        assert!(build(Module::Cpu, &State::default(), &p).is_none());
    }

    #[test]
    fn state_dot_follows_check() {
        let mut p = Prefs::in_memory();
        let mut st = State::default();
        p.set("network.check", 1);
        st.conn.online = false;
        st.net.link_up = true;
        // Before the first probe answers, the dot follows the link.
        assert!(matches!(widget(Module::Network, Widget::State, &st, &p), Some(Glyph::Dot { online: true })));
        st.conn.probed = true;
        assert!(matches!(widget(Module::Network, Widget::State, &st, &p), Some(Glyph::Dot { online: false })));
        p.set("network.check", 0);
        assert!(matches!(widget(Module::Network, Widget::State, &st, &p), Some(Glyph::Dot { online: true })));
    }

    #[test]
    fn mini_label_follows_setting() {
        let mut p = Prefs::in_memory();
        let st = sample();
        p.set("appearance.labels", 1);
        assert!(matches!(widget(Module::Cpu, Widget::Mini, &st, &p), Some(Glyph::Mini { label: "CPU", .. })));
        p.set("appearance.labels", 0);
        assert!(matches!(widget(Module::Cpu, Widget::Mini, &st, &p), Some(Glyph::Mini { label: "", .. })));
    }

    #[test]
    fn dot_row_is_not_template() {
        let row = Glyph::Row(vec![Glyph::Dot { online: true }]);
        assert!(!ink(&row, false).1);
    }

    #[test]
    fn stack_skips_missing_ids() {
        let mut p = Prefs::in_memory();
        p.set_list("sensors.list", vec!["Tp01".into(), "GONE".into()]);
        let Some(Glyph::Stack(v)) = widget(Module::Sensors, Widget::Sensors, &sample(), &p) else { panic!("not a stack") };
        assert_eq!(v, [("Tp01".to_string(), "48°".to_string())]);
    }

    #[test]
    fn stack_all_gone_is_none() {
        let mut p = Prefs::in_memory();
        p.set_list("sensors.list", vec!["GONE".into(), "ALSO_GONE".into()]);
        assert!(widget(Module::Sensors, Widget::Sensors, &sample(), &p).is_none());
    }

    #[test]
    fn stack_skips_device_without_battery() {
        use crate::collect::bluetooth::BtDevice;
        let mut st = sample();
        st.bt.devices.push(BtDevice { name: "Keyboard".into(), connected: true, battery: None });
        let mut p = Prefs::in_memory();
        p.set_list("bluetooth.list", vec!["Keyboard".into(), "Mouse".into()]);
        let Some(Glyph::Stack(v)) = widget(Module::Bluetooth, Widget::Sensors, &st, &p) else { panic!("not a stack") };
        assert_eq!(v, [("Mouse".to_string(), "80%".to_string())]);
    }

    #[test]
    fn pie_and_tachometer_use_stats_segments() {
        let (st, p) = (sample(), Prefs::in_memory());
        let Some(Glyph::Pie(cpu)) = widget(Module::Cpu, Widget::PieChart, &st, &p) else { panic!() };
        assert_eq!(cpu, [(0.1, Seg::Red), (0.2, Seg::Blue)]);
        let Some(Glyph::Tachometer(ram)) = widget(Module::Memory, Widget::Tachometer, &st, &p) else { panic!() };
        assert_eq!(ram.iter().map(|s| s.1).collect::<Vec<_>>(), [Seg::Blue, Seg::Orange, Seg::Pink]);
        let Some(Glyph::Tachometer(gpu)) = widget(Module::Gpu, Widget::Tachometer, &st, &p) else { panic!() };
        assert_eq!(gpu, [(0.5, Seg::Blue)]);
        let Some(Glyph::Pie(disk)) = widget(Module::Storage, Widget::PieChart, &st, &p) else { panic!() };
        assert_eq!(disk.len(), 1);
    }

    #[test]
    fn every_catalog_widget_draws() {
        let mut p = Prefs::in_memory();
        p.set_list("sensors.list", vec!["Tp01".into()]);
        p.set_list("bluetooth.list", vec!["Mouse".into()]);
        let st = sample();
        for m in crate::engine::MODULES {
            for &w in widgets::catalog(m) {
                let g = widget(m, w, &st, &p).unwrap_or_else(|| panic!("{m:?} {w:?} is None"));
                for color in [true, false] {
                    // TIFFRepresentation runs the drawing handler.
                    assert!(image(g.clone(), color).TIFFRepresentation().is_some(), "{m:?} {w:?} color={color}");
                }
            }
        }
    }

    #[test]
    fn clock_stack_shows_enabled_clocks() {
        use crate::clock::{self, Clock};
        let mut p = Prefs::in_memory();
        let utc = Clock { name: "UTC".into(), tz: "0".into(), format: "HH:mm".into(), ..Clock::local() };
        let off = Clock { name: "Off".into(), enabled: false, ..utc.clone() };
        clock::set_list(&mut p, &[utc, off]);
        let Some(Glyph::Stack(v)) = widget(Module::Clock, Widget::Sensors, &State::default(), &p) else { panic!("not a stack") };
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].0, "UTC");
        assert_eq!(v[0].1.len(), 5, "{v:?}");
        assert!(matches!(widget(Module::Clock, Widget::Label, &State::default(), &p), Some(Glyph::Label("CLK"))));
    }

    #[test]
    fn stack_empty_is_none() {
        let p = Prefs::in_memory();
        assert!(widget(Module::Bluetooth, Widget::Sensors, &sample(), &p).is_none());
    }

    #[test]
    fn every_catalog_widget_renders() {
        let mut p = Prefs::in_memory();
        p.set_list("sensors.list", vec!["Tp01".into()]);
        p.set_list("bluetooth.list", vec!["Mouse".into()]);
        let st = sample();
        for m in crate::engine::MODULES {
            for &w in widgets::catalog(m) {
                let g = widget(m, w, &st, &p).unwrap_or_else(|| panic!("{m:?} {w:?} is None"));
                assert!(g.width() > 0.0, "{m:?} {w:?} zero width");
            }
        }
    }

    #[test]
    fn significance_jumps_on_offline() {
        let p = Prefs::in_memory();
        let mut st = State::default();
        st.conn.probed = true;
        st.conn.online = true;
        let on = significance(Module::Network, &st, &p).0;
        st.conn.online = false;
        let off = significance(Module::Network, &st, &p).0;
        assert!((off - on).abs() >= 1000.0, "{on} {off}");
    }
}
