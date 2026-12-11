//! Menu bar widgets. Ports of Stats' Kit/Widgets/*.swift drawing, each honouring
//! its Widgets-tab options (`widgets::options`). A module's active widgets render
//! into one image (merged) or one image each. Images whose ink is all
//! "Monochrome accent" are templates, so macOS tints them for light/dark menu
//! bars; anything coloured renders against the menu bar's own appearance.

use super::draw::{self, fill_round, mono, rect, text, text_width, W};
use crate::engine::{Module, State};
use crate::format;
use crate::prefs::Prefs;
use crate::widgets::{self, Widget, A_CENTER, A_RIGHT, C_ACCENT, C_CLUSTER, C_MONO, C_PRESSURE, C_UTIL};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2::AnyThread;
use objc2_app_kit::{NSAppearance, NSBezierPath, NSColor, NSColorSpace, NSCompositingOperation, NSFont, NSGradient, NSGraphicsContext, NSImage};
use objc2_foundation::{NSCopying, NSPoint, NSRect, NSSize};

pub const H: f64 = 22.0;
/// Stats `Constants.Widget.spacing`.
const SPACING: f64 = 2.0;
/// Stats chart hairline at 2x (1 / backingScaleFactor) and its half.
const LW: f64 = 0.5;
const OFF: f64 = LW / 2.0;
/// Stats widget frame: 22 pt minus 2 pt margins top and bottom.
const FRAME_H: f64 = H - 4.0;
const TOP: f64 = 2.0;
const BOTTOM: f64 = H - 2.0;
const ICON_PT: f64 = 14.0;
/// Pie / Tachometer: square of the frame height.
const DISC: f64 = FRAME_H;
/// Stats Memory: 8 pt "F:"/"U:" column, then a 50 pt right-aligned value column.
const MEM_LETTER: f64 = 8.0;
const MEM_W: f64 = 50.0;
/// Stats vertical chart label: 6 pt letters + spacing (Pie / Tachometer: 8 pt).
const LETTER_W: f64 = 6.0;

/// Colour of one widget part, as Stats' `SColor` resolves it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Paint {
    /// "Monochrome accent": text colour (template ink).
    Mono,
    Accent,
    /// Fixed colour, index into `widgets::COLORS`.
    Named(i32),
    /// "Based on utilization" (Stats zones 0.6 / 0.8; reversed for battery levels).
    Usage(f32, bool),
    /// "Based on pressure": kernel pressure level 1 / 2 / 4.
    Pressure(i32),
    /// Stats `MonochromeColor` grays (0..255).
    Gray(u8),
}

impl Paint {
    /// Resolve a colour option for a value in 0..1.
    pub fn pick(idx: i32, frac: f32, reversed: bool, pressure: i32) -> Paint {
        match idx {
            C_UTIL => Paint::Usage(frac, reversed),
            C_PRESSURE => Paint::Pressure(pressure),
            C_CLUSTER | C_ACCENT => Paint::Accent,
            C_MONO => Paint::Mono,
            i => Paint::Named(i),
        }
    }
    fn mono(self) -> bool {
        self == Paint::Mono
    }
    fn color(self, ink: &Ink) -> Retained<NSColor> {
        match self {
            Paint::Mono => ink.base.clone(),
            Paint::Accent => NSColor::controlAccentColor(),
            Paint::Named(i) => named(i),
            Paint::Usage(v, rev) => {
                let v = if rev { 1.0 - v } else { v };
                if v <= 0.6 {
                    NSColor::systemBlueColor()
                } else if v <= 0.8 {
                    NSColor::orangeColor()
                } else {
                    NSColor::redColor()
                }
            }
            Paint::Pressure(l) => match l {
                4 => NSColor::systemRedColor(),
                2 => NSColor::systemOrangeColor(),
                _ => NSColor::systemGreenColor(),
            },
            Paint::Gray(g) => NSColor::colorWithSRGBRed_green_blue_alpha(g as f64 / 255.0, g as f64 / 255.0, g as f64 / 255.0, 1.0),
        }
    }
}

/// Stats `SColor` fixed colours.
fn named(i: i32) -> Retained<NSColor> {
    match widgets::COLORS.get(i as usize).map_or("", |c| c.0) {
        "clear" => NSColor::clearColor(),
        "white" => NSColor::whiteColor(),
        "black" => NSColor::blackColor(),
        "gray" => NSColor::grayColor(),
        "secondGray" => NSColor::systemGrayColor(),
        "darkGray" => NSColor::darkGrayColor(),
        "lightGray" => NSColor::lightGrayColor(),
        "red" => NSColor::redColor(),
        "secondRed" => NSColor::systemRedColor(),
        "green" => NSColor::greenColor(),
        "secondGreen" => NSColor::systemGreenColor(),
        "blue" => NSColor::blueColor(),
        "secondBlue" => NSColor::systemBlueColor(),
        "yellow" => NSColor::yellowColor(),
        "secondYellow" => NSColor::systemYellowColor(),
        "orange" => NSColor::orangeColor(),
        "secondOrange" => NSColor::systemOrangeColor(),
        "purple" => NSColor::purpleColor(),
        "secondPurple" => NSColor::systemPurpleColor(),
        "brown" => NSColor::brownColor(),
        "secondBrown" => NSColor::systemBrownColor(),
        "cyan" => NSColor::cyanColor(),
        "magenta" => NSColor::magentaColor(),
        "pink" => NSColor::systemPinkColor(),
        "teal" => NSColor::systemTealColor(),
        "indigo" => NSColor::systemIndigoColor(),
        _ => NSColor::controlAccentColor(),
    }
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
    /// Monochrome ink: black for template images, labelColor otherwise.
    pub base: Retained<NSColor>,
}

impl Ink {
    fn dim(&self, a: f64) -> Retained<NSColor> {
        self.base.colorWithAlphaComponent(a)
    }
}

/// Stats Line chart.
#[derive(Clone, Debug)]
pub struct Line {
    pub label: Option<&'static str>,
    /// Latest samples, 0..1, oldest first (at most `count`).
    pub values: Vec<f32>,
    pub value: Option<String>,
    pub paint: Paint,
    pub value_paint: bool,
    pub boxed: bool,
    pub frame: bool,
    pub gradient: bool,
    pub count: usize,
    pub scale: i32,
}

/// Stats Bar chart: one bar per value.
#[derive(Clone, Debug)]
pub struct Bars {
    pub label: Option<&'static str>,
    pub bars: Vec<(f32, Paint)>,
    pub boxed: bool,
    pub frame: bool,
}

/// Stats Speed: up/down rates with a pictogram.
#[derive(Clone, Debug)]
pub struct Speed {
    pub input: String,
    pub output: String,
    pub in_active: bool,
    pub out_active: bool,
    /// Stats config `Symbols` (Input, Output): D/U or R/W.
    pub sym: (&'static str, &'static str),
    pub display: i32,
    pub two_rows: bool,
    pub icon: i32,
    pub icon_color: i32,
    pub icon_align: i32,
    pub value: bool,
    pub value_color: i32,
    pub value_align: i32,
    pub units: bool,
    pub monochrome: bool,
    pub in_color: i32,
    pub out_color: i32,
}

/// Stats Network chart: raw rates (bytes/s), oldest first.
#[derive(Clone, Debug)]
pub struct NetChart {
    pub label: Option<&'static str>,
    pub up: Vec<f32>,
    pub down: Vec<f32>,
    pub boxed: bool,
    pub frame: bool,
    pub reverse: bool,
    pub down_paint: Paint,
    pub up_paint: Paint,
    pub gradient: bool,
    pub count: usize,
    pub scale: i32,
}

/// Stats Battery widget.
#[derive(Clone, Debug)]
pub struct Battery {
    /// 0..1.
    pub pct: f64,
    pub time: String,
    pub charging: bool,
    pub ac: bool,
    pub additional: i32,
    pub hide_full: bool,
    pub color: bool,
    pub xl: bool,
    pub charger_inside: bool,
}

#[derive(Clone, Debug)]
pub enum Glyph {
    /// Stats Mini: small label on top, value below. Empty label = Stats' label-off layout.
    Mini { label: &'static str, value: String, paint: Paint, align: i32 },
    Line(Box<Line>),
    Bars(Box<Bars>),
    Speed(Box<Speed>),
    Battery(Box<Battery>),
    /// Network State: 8 pt dot, always in real colour.
    Dot { online: bool },
    /// Vertical module letters.
    Label(&'static str),
    /// SF Symbol name.
    Icon(&'static str),
    Row(Vec<Glyph>),
    /// Stats PieChart: filled disc, segments clockwise from 12 o'clock.
    Pie { label: Option<&'static str>, segs: Vec<(f32, Seg)>, gray: bool },
    /// Stats Tachometer: filled half disc, segments left to right over the top.
    Tachometer { label: Option<&'static str>, segs: Vec<(f32, Seg)>, gray: bool },
    /// Stats Memory: free and used rows.
    Memory { free: String, used: String, symbols: bool, reversed: bool, free_paint: Paint, used_paint: Paint },
    NetChart(Box<NetChart>),
    /// Stats Battery details: `mode` 0 percentage, 1 time, 2 both, 3 time first.
    BatteryDetails { pct: String, time: Option<String>, mode: i32 },
    /// Stats Stack: (id, value); mode 0 automatic, 1 one row, 2 two rows.
    Stack { items: Vec<(String, String)>, mode: i32, mono_font: bool, align: i32, fixed: bool },
    /// Stats Text widget: the expanded format string.
    Text(String),
}

fn label_font() -> Retained<NSFont> {
    draw::font(7.0, W::Semibold)
}

/// Draw `s` with its baseline at `baseline` (flipped), as Stats' `draw(with:)` does.
fn text_baseline(s: &str, x: f64, baseline: f64, font: &NSFont, color: &NSColor) {
    text(s, x, baseline - font.ascender(), font, color);
}

/// `s` aligned in a box `w` wide (Stats paragraph alignment).
fn text_aligned(s: &str, x: f64, w: f64, align: i32, baseline: f64, font: &NSFont, color: &NSColor) {
    let tw = text_width(s, font);
    let x = match align {
        A_CENTER => x + (w - tw) / 2.0,
        A_RIGHT => x + w - tw,
        _ => x,
    };
    text_baseline(s, x, baseline, font, color);
}

/// Label widget: vertical stacked module letters.
fn vlabel_width(s: &str) -> f64 {
    s.chars().map(|c| text_width(&c.to_string(), &label_font())).fold(0.0, f64::max) + 2.0
}
fn draw_vlabel(s: &str, x: f64, ink: &Ink) {
    let n = s.chars().count() as f64;
    let lh = 7.0;
    let y0 = (H - n * lh) / 2.0 - 0.5;
    for (i, c) in s.chars().enumerate() {
        draw::text_center(&c.to_string(), x + vlabel_width(s) / 2.0 - 1.0, y0 + i as f64 * lh, &label_font(), &ink.dim(0.75));
    }
}

/// Stats chart label (`NSLabelCharts`): first three letters, 7 pt, one per third of the frame.
fn chart_label(s: &str, x: f64, w: f64, ink: &Ink) {
    let f = draw::font(7.0, W::Regular);
    for (i, c) in s.chars().take(3).enumerate() {
        let c = c.to_string();
        text_baseline(&c, x + (w - text_width(&c, &f)) / 2.0, BOTTOM - 12.0 + i as f64 * 6.0, &f, &ink.base);
    }
}
fn chart_label_w(l: Option<&str>, letter: f64) -> f64 {
    l.map_or(0.0, |_| letter + SPACING)
}

/// Stats Mini fonts: 7 pt light label, 12 pt value (14 pt when the label is off).
fn mini_fonts(label: &str) -> (Retained<NSFont>, Retained<NSFont>) {
    (draw::font(7.0, W::Light), mono(if label.is_empty() { 14.0 } else { 12.0 }, W::Regular))
}

/// Stats Stack column width: two 10 pt light rows (min 20 pt), or one 13 pt value; +2 pt.
fn stack_fonts(mono_font: bool) -> (Retained<NSFont>, Retained<NSFont>) {
    if mono_font {
        (draw::mono(13.0, W::Regular), draw::mono(10.0, W::Light))
    } else {
        (draw::font(13.0, W::Regular), draw::font(10.0, W::Light))
    }
}

/// Stack columns: (values in the column, width).
fn stack_cols<'a>(items: &'a [(String, String)], mode: i32, mono_font: bool, fixed: bool) -> Vec<(Vec<&'a str>, f64)> {
    let (one, two) = stack_fonts(mono_font);
    let vals: Vec<&str> = items.iter().map(|(_, v)| v.as_str()).collect();
    let chunks: Vec<Vec<&str>> = if mode == 1 { vals.chunks(1).map(|c| c.to_vec()).collect() } else { vals.chunks(2).map(|c| c.to_vec()).collect() };
    chunks
        .into_iter()
        .map(|c| {
            let w = if c.len() == 1 && mode != 2 {
                if fixed { 45.0 } else { text_width(c[0], &one).ceil() + 2.0 }
            } else if fixed {
                32.0
            } else {
                c.iter().map(|s| text_width(s, &two)).fold(20.0, f64::max).ceil() + 2.0
            };
            (c, w)
        })
        .collect()
}

/// Pie / Tachometer: track over `sweep` degrees from `start`, then each segment in order
/// (total capped at 100 %). `gray` = Stats "Monochrome accent" (grayscaled segments).
fn draw_segments(segs: &[(f32, Seg)], cx: f64, cy: f64, start: f64, sweep: f64, gray: bool) {
    let r = DISC / 2.0;
    draw::wedge(cx, cy, r, start, start + sweep, &NSColor::lightGrayColor().colorWithAlphaComponent(0.5));
    let mut done = 0.0;
    for (v, s) in segs {
        let next = (done + v.clamp(0.0, 1.0) as f64).min(1.0);
        let mut c = s.color();
        if gray {
            c = c.colorUsingColorSpace(&NSColorSpace::genericGamma22GrayColorSpace()).unwrap_or(c);
        }
        draw::wedge(cx, cy, r, start + sweep * done, start + sweep * next, &c);
        done = next;
    }
}

/// Run `f` with a compositing operation (Stats' blend modes): DestinationOut punches
/// the drawing out of what is below, as Stats' inverted "monochrome on box" does.
fn composite(op: NSCompositingOperation, f: impl FnOnce()) {
    let Some(ctx) = NSGraphicsContext::currentContext() else { return f() };
    ctx.saveGraphicsState();
    ctx.setCompositingOperation(op);
    f();
    ctx.restoreGraphicsState();
}

/// Stats `scaleValue` as a fraction of the height. `zero` is the log scale's floor.
fn scale_value(scale: i32, v: f64, max: f64, zero: f64) -> f64 {
    let f = |x: f64| match scale {
        2 => x.sqrt(),
        3 => x.cbrt(),
        4 => (x / zero).ln(),
        _ => x,
    };
    if scale == 0 {
        return if v > 1.0 && max > 0.0 { v / max } else { v }.clamp(0.0, 1.0);
    }
    let v = if v > 0.0 { f(v) } else { v }.max(0.0);
    let m = if max > 0.0 { f(max) } else { max };
    let m = if m <= 0.0 { 1.0 } else { m };
    (v / m).clamp(0.0, 1.0)
}

/// Stats chart widths per number of reads.
fn line_w(count: usize) -> f64 {
    match count {
        30 => 24.0,
        90 => 42.0,
        120 => 52.0,
        _ => 32.0,
    }
}
fn netchart_w(count: usize) -> f64 {
    match count {
        30 => 22.0,
        90 => 40.0,
        120 => 50.0,
        _ => 30.0,
    }
}
fn bars_w(n: usize) -> f64 {
    match n {
        0 | 1 => 10.0 + OFF * 2.0,
        2 => 22.0,
        3..=4 => 30.0,
        5..=8 => 40.0,
        9..=12 => 50.0,
        13..=16 => 76.0,
        17..=32 => 84.0,
        _ => 118.0,
    }
}

/// Rounded chart box (Stats: 2 pt radius, filled for Box, hairline for Box or Frame).
fn box_path(r: NSRect) -> Retained<NSBezierPath> {
    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(r, 2.0, 2.0)
}
fn stroke_box(r: NSRect, ink: &Ink) {
    let p = box_path(r);
    ink.base.setStroke();
    p.setLineWidth(LW);
    p.stroke();
}

/// Stats `addArrow` for a vertical arrow (flipped): shaft and two head lines at `end`.
fn arrow(x: f64, y0: f64, y1: f64, len: f64, color: &NSColor) {
    let a = std::f64::consts::PI / 5.0;
    let dir = if y1 > y0 { 1.0 } else { -1.0 };
    let p = NSBezierPath::bezierPath();
    p.moveToPoint(NSPoint::new(x, y0));
    p.lineToPoint(NSPoint::new(x, y1));
    p.lineToPoint(NSPoint::new(x + len * a.sin(), y1 - dir * len * a.cos()));
    p.moveToPoint(NSPoint::new(x, y1));
    p.lineToPoint(NSPoint::new(x - len * a.sin(), y1 - dir * len * a.cos()));
    color.setStroke();
    p.setLineWidth(1.0);
    p.stroke();
}

impl Speed {
    /// Stats `inputColor` / `outputColor` for a pictogram/value colour state
    /// (0 none, 1 default, 2 transparent when idle, 3 constant). None = clear.
    fn paint(&self, state: i32, input: bool) -> Option<Paint> {
        if state == 0 {
            return Some(Paint::Mono);
        }
        let active = if input { self.in_active } else { self.out_active };
        if !active {
            match state {
                2 => return None,
                1 => return Some(Paint::Mono),
                _ => {}
            }
        }
        Some(if self.monochrome {
            Paint::Gray(if input { 113 } else { 145 })
        } else {
            Paint::pick(if input { self.in_color } else { self.out_color }, 0.0, false, 0)
        })
    }
    fn color(&self, state: i32, input: bool, ink: &Ink) -> Retained<NSColor> {
        self.paint(state, input).map_or_else(NSColor::clearColor, |p| p.color(ink))
    }
    fn mono(&self) -> bool {
        let ok = |s: i32| [true, false].iter().all(|&i| self.paint(s, i) == Some(Paint::Mono));
        (self.icon == 0 || ok(self.icon_color)) && (!self.value || ok(self.value_color))
    }
    fn text(&self, input: bool) -> &str {
        let s = if input { &self.input } else { &self.output };
        if self.units { s } else { s.split(' ').next().unwrap_or(s) }
    }
    /// One-row item order: first, then optionally second (true = input).
    fn order(&self) -> Vec<bool> {
        match self.display {
            1 => vec![true, false],
            2 => vec![true],
            3 => vec![false],
            _ => vec![false, true],
        }
    }
    fn row_item_w(&self) -> f64 {
        let icon = match self.icon {
            1 => 8.0,
            2 => 4.0,
            3 => 10.0,
            _ => 0.0,
        };
        let gap = if self.value && self.icon != 0 { 2.0 } else { 0.0 };
        icon + gap + if self.value { if self.units { 58.0 } else { 32.0 } } else { 0.0 }
    }
    fn width(&self) -> f64 {
        if self.two_rows {
            let icon = if self.icon == 0 { 0.0 } else { 7.0 };
            icon + if self.value { if self.units { 48.0 } else { 30.0 } } else { 0.0 }
        } else {
            let n = self.order().len() as f64;
            n * self.row_item_w() + (n - 1.0) * SPACING * 3.0
        }
    }
    fn draw(&self, x: f64, ink: &Ink) {
        if self.two_rows {
            self.draw_two(x, ink)
        } else {
            let mut cx = x;
            for (k, input) in self.order().into_iter().enumerate() {
                if k > 0 {
                    cx += SPACING * 3.0;
                }
                cx = self.draw_item(cx, input, ink);
            }
        }
    }
    fn draw_icon_one(&self, x: f64, input: bool, ink: &Ink) -> f64 {
        let c = self.color(self.icon_color, input, ink);
        let sym = if input { self.sym.0 } else { self.sym.1 };
        match self.icon {
            1 => {
                c.setFill();
                NSBezierPath::bezierPathWithOvalInRect(rect(x, TOP + (FRAME_H - 8.0) / 2.0, 8.0, 8.0)).fill();
                8.0
            }
            2 => {
                let size = FRAME_H * 0.8;
                let (top, bottom) = (TOP + (FRAME_H - size) / 2.0, TOP + (FRAME_H + size) / 2.0);
                // Download / read points down, upload / write up.
                let down = matches!(sym, "D" | "R");
                let (a, b) = if down { (top, bottom) } else { (bottom, top) };
                arrow(x + 4.5, a, b, 4.0, &c);
                4.0
            }
            3 => {
                text_baseline(sym, x, BOTTOM - 5.0, &draw::font(12.0, W::Regular), &c);
                10.0
            }
            _ => 0.0,
        }
    }
    fn draw_item(&self, x: f64, input: bool, ink: &Ink) -> f64 {
        let mut x = x;
        if self.icon_align != A_RIGHT {
            x += self.draw_icon_one(x, input, ink);
            x += if self.value && self.icon != 0 { 2.0 } else { 0.0 };
        }
        if self.value {
            let w = if self.units { 58.0 } else { 32.0 };
            let c = self.color(self.value_color, input, ink);
            text_aligned(self.text(input), x, w, self.value_align, BOTTOM - 5.0, &draw::font(11.0, W::Regular), &c);
            x += w;
        }
        if self.icon_align == A_RIGHT {
            x += if self.value && self.icon != 0 { 2.0 } else { 0.0 };
            x += self.draw_icon_one(x, input, ink);
        }
        x
    }
    fn draw_two(&self, x0: f64, ink: &Ink) {
        let io = self.display == 1;
        // Stats rows: baselines 10 (top) and 1 (bottom) pt up in the frame.
        let (in_base, out_base) = if io { (BOTTOM - 10.0, BOTTOM - 1.0) } else { (BOTTOM - 1.0, BOTTOM - 10.0) };
        let mut width = if self.icon == 0 { 0.0 } else { 7.0 };
        let vx = if self.icon == 0 || self.icon_align == A_RIGHT { 0.0 } else { 7.0 };
        if self.value {
            let w = if self.units { 48.0 } else { 30.0 };
            let f = draw::font(9.0, W::Light);
            text_aligned(self.text(true), x0 + vx, w, self.value_align, in_base, &f, &self.color(self.value_color, true, ink));
            text_aligned(self.text(false), x0 + vx, w, self.value_align, out_base, &f, &self.color(self.value_color, false, ink));
            width += w;
        }
        let (ic, oc) = (self.color(self.icon_color, true, ink), self.color(self.icon_color, false, ink));
        let left = self.icon_align != A_RIGHT;
        match self.icon {
            1 => {
                let x = if left { x0 } else { x0 + width - 6.0 };
                // Stats: 6 pt dots, y 10.5 (top) and 1.3 (bottom) in the frame.
                let (top, bottom) = (BOTTOM - 10.5 - 6.0, BOTTOM - 1.3 - 6.0);
                let (iy, oy) = if io { (top, bottom) } else { (bottom, top) };
                for (y, c) in [(iy, &ic), (oy, &oc)] {
                    c.setFill();
                    NSBezierPath::bezierPathWithOvalInRect(rect(x, y, 6.0, 6.0)).fill();
                }
            }
            2 => {
                let x = x0 + 4.5 + if left { 0.0 } else { width - 7.0 };
                let half = FRAME_H / 2.0;
                let fy = |y: f64| BOTTOM - y;
                if io {
                    arrow(x, fy(FRAME_H), fy(half + SPACING / 2.0 + 1.0), 4.0, &ic);
                    arrow(x, fy(0.0), fy(half - SPACING / 2.0 - 1.0), 4.0, &oc);
                } else {
                    arrow(x, fy(half - SPACING / 2.0), fy(1.0), 4.0, &ic);
                    arrow(x, fy(half + SPACING / 2.0), fy(FRAME_H - 1.0), 4.0, &oc);
                }
            }
            3 => {
                let x = if left { x0 } else { x0 + width - 6.0 };
                let f = draw::font(9.0, W::Regular);
                text_baseline(self.sym.0, x, in_base, &f, &ic);
                text_baseline(self.sym.1, x, out_base, &f, &oc);
            }
            _ => {}
        }
    }
}

impl Battery {
    fn size(&self) -> (f64, f64) {
        if self.xl { (26.0, 14.0) } else { (22.0, 12.0) }
    }
    fn pct_text(&self) -> String {
        format!("{:.0}%", (self.pct * 100.0).round())
    }
    /// Additional text: (rows, font size). Empty = none.
    fn additional(&self) -> Vec<String> {
        if self.hide_full && self.pct >= 1.0 {
            return vec![];
        }
        match self.additional {
            2 => vec![self.pct_text()],
            3 => vec![self.time.clone()],
            4 => vec![self.pct_text(), self.time.clone()],
            5 => vec![self.time.clone(), self.pct_text()],
            _ => vec![],
        }
    }
    fn add_w(&self) -> f64 {
        match self.additional()[..] {
            [ref a] => text_width(a, &draw::font(12.0, W::Regular)).ceil(),
            [ref a, ref b] => {
                let f = draw::font(9.0, W::Regular);
                text_width(a, &f).max(text_width(b, &f)).ceil()
            }
            _ => 0.0,
        }
    }
    /// Stats `batteryColor`: red under 20 % always; orange / green only when colorized.
    fn fill(&self) -> Paint {
        match self.pct {
            p if p < 0.2 => Paint::Named(13),
            p if p <= 0.4 && self.color => Paint::Named(21),
            p if p < 1.0 && self.color => Paint::Named(15),
            _ => Paint::Mono,
        }
    }
    fn width(&self) -> f64 {
        let mut w = 0.0;
        let mut x = 0.0;
        let a = self.add_w();
        if a > 0.0 {
            w += a;
            x += a + SPACING;
        }
        if self.ac && !self.charger_inside {
            if x != 0.0 {
                w += SPACING;
                x += SPACING;
            }
            w += 6.0;
            x += 6.0 + SPACING;
        }
        w += self.size().0 + 2.0;
        if x != 0.0 {
            w += SPACING;
        }
        w + 2.0
    }
    fn draw(&self, x0: f64, ink: &Ink) {
        let mut x = x0;
        let rows = self.additional();
        let a = self.add_w();
        match &rows[..] {
            [r] => text_baseline(r, x, BOTTOM - (H - 13.0) / 2.0, &draw::font(12.0, W::Regular), &ink.base),
            [t, b] => {
                let f = draw::font(9.0, W::Regular);
                text_aligned(t, x, a, A_CENTER, BOTTOM - 10.0, &f, &ink.base);
                text_aligned(b, x, a, A_CENTER, BOTTOM - 1.0, &f, &ink.base);
            }
            _ => {}
        }
        if a > 0.0 {
            x += a + SPACING;
        }
        if self.ac && !self.charger_inside {
            if x != x0 {
                x += SPACING;
            }
            ac_icon(x + 3.0, H / 2.0, self.charging, ink);
            x += 6.0 + SPACING;
        }
        if x != x0 {
            x += SPACING;
        }
        let (bw, bh) = self.size();
        let body = rect(x + 1.5, TOP + (FRAME_H - bh) / 2.0 + OFF, bw - 1.0, bh - 1.0);
        let radius = if self.xl { 3.0 } else { 2.0 };
        let frame = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(body, radius, radius);
        ink.dim(0.5).setStroke();
        frame.setLineWidth(1.0);
        frame.stroke();
        // Terminal: 2x4 pt, right corners rounded.
        let tip = rect(body.origin.x + body.size.width + 1.0, body.origin.y + body.size.height / 2.0 - 2.0, 2.0, 4.0);
        ink.dim(0.5).setFill();
        let p = NSBezierPath::bezierPath();
        p.appendBezierPathWithRoundedRect_xRadius_yRadius(tip, 1.0, 1.0);
        p.appendBezierPathWithRect(rect(tip.origin.x, tip.origin.y, 1.0, 4.0));
        p.fill();
        let max_w = bw - 4.0;
        let inner_h = bh - 4.0;
        let inner = rect(body.origin.x + 1.5, body.origin.y + 1.5, (max_w * self.pct).max(1.0), inner_h);
        let r = if self.xl { 2.0 } else { 1.0 };
        let inside_pct = self.additional == 1 && (!self.ac || !self.charger_inside);
        if inside_pct {
            let under = if self.color { self.fill().color(ink) } else { ink.base.clone() };
            fill_round(rect(inner.origin.x, inner.origin.y, max_w, inner_h), r, &under.colorWithAlphaComponent(0.5));
        }
        fill_round(inner, r, &self.fill().color(ink));
        if inside_pct {
            let f = draw::font(if self.xl { 9.0 } else { 8.0 }, W::Bold);
            let s = format!("{:.0}", (self.pct * 100.0).round());
            composite(NSCompositingOperation::DestinationOut, || {
                text_aligned(&s, inner.origin.x, max_w, A_CENTER, BOTTOM - (H - (f.pointSize() + 2.0)) / 2.0, &f, &NSColor::blackColor());
            });
        }
        if self.ac && self.charger_inside {
            ac_icon(body.origin.x + body.size.width / 2.0, body.origin.y + body.size.height / 2.0, self.charging, ink);
        }
    }
}

/// Stats `drawACIcon`: bolt (charging) or plug, filled, with a 1 pt outline punched out.
fn ac_icon(cx: f64, cy: f64, charging: bool, ink: &Ink) {
    // Stats points are y-up around the centre; mirrored here for the flipped context.
    let pts: Vec<(f64, f64)> = if charging {
        let (hw, hh) = (4.5, 9.0);
        vec![(-3.0, -hh), (hw, 1.5), (1.0, 1.5), (3.0, hh), (-hw, -1.5), (-1.0, -1.5)]
    } else {
        let (min, max) = (-7.0, 7.0);
        vec![
            (-1.5, min + 0.5), (1.5, min + 0.5), (1.5, -2.5), (4.0, 0.5), (4.0, 4.25), (2.75, 4.25), (2.75, max - 0.25), (0.25, max - 0.25),
            (0.25, 4.25), (-0.25, 4.25), (-0.25, max - 0.25), (-2.75, max - 0.25), (-2.75, 4.25), (-4.0, 4.25), (-4.0, 0.5), (-1.5, -2.5),
        ]
    };
    let p = NSBezierPath::bezierPath();
    for (i, (dx, dy)) in pts.iter().enumerate() {
        let pt = NSPoint::new(cx + dx, cy - dy);
        if i == 0 { p.moveToPoint(pt) } else { p.lineToPoint(pt) }
    }
    p.closePath();
    ink.base.setFill();
    p.fill();
    composite(NSCompositingOperation::DestinationOut, || {
        NSColor::blackColor().setStroke();
        p.setLineWidth(1.0);
        p.stroke();
    });
}

impl Glyph {
    pub fn width(&self) -> f64 {
        match self {
            Glyph::Mini { label, value, .. } => {
                let (lf, vf) = mini_fonts(label);
                let base: f64 = if label.is_empty() { 36.0 } else { 31.0 };
                base.max(text_width(value, &vf).ceil()).max(text_width(label, &lf).ceil())
            }
            Glyph::Line(l) => chart_label_w(l.label, LETTER_W) + line_w(l.count),
            Glyph::Bars(b) => chart_label_w(b.label, LETTER_W) + bars_w(b.bars.len()),
            Glyph::Speed(s) => s.width(),
            Glyph::Battery(b) => b.width(),
            Glyph::Dot { .. } => 8.0,
            Glyph::Label(s) => vlabel_width(s),
            Glyph::Icon(name) => draw::symbol_size(name, ICON_PT).map_or(16.0, |s| s.width.ceil()),
            Glyph::Row(v) => v.iter().map(|g| g.width()).sum::<f64>() + SPACING * (v.len().saturating_sub(1)) as f64,
            Glyph::Pie { label, .. } | Glyph::Tachometer { label, .. } => chart_label_w(*label, 8.0) + DISC,
            Glyph::Memory { symbols, .. } => (if *symbols { MEM_LETTER + 2.0 * SPACING } else { 0.0 }) + MEM_W,
            Glyph::NetChart(c) => chart_label_w(c.label, LETTER_W) + netchart_w(c.count),
            Glyph::BatteryDetails { pct, time, mode } => match (mode, time) {
                (2 | 3, Some(t)) => {
                    let f = draw::font(9.0, W::Regular);
                    text_width(pct, &f).max(text_width(t, &f)).ceil()
                }
                (1, t) => text_width(t.as_deref().unwrap_or("n/a"), &draw::font(12.0, W::Regular)).ceil(),
                _ => text_width(pct, &draw::font(12.0, W::Regular)).ceil(),
            },
            Glyph::Stack { items, mode, mono_font, fixed, .. } => {
                let cols = stack_cols(items, *mode, *mono_font, *fixed);
                let gap = if cols.len() > 1 { SPACING } else { 0.0 };
                2.0 * SPACING + cols.iter().map(|(_, w)| w + gap).sum::<f64>()
            }
            // Stats rounds the text width (+ margins) up to the nearest ten.
            Glyph::Text(s) => (text_width(s, &draw::font(12.0, W::Regular)) / 10.0).ceil() * 10.0,
        }
    }

    /// All ink is the monochrome text colour: the image can be a template.
    fn mono(&self) -> bool {
        match self {
            Glyph::Mini { paint, .. } => paint.mono(),
            Glyph::Line(l) => l.paint.mono(),
            Glyph::Bars(b) => b.bars.iter().all(|(_, p)| p.mono()),
            Glyph::Speed(s) => s.mono(),
            Glyph::Battery(b) => b.fill().mono(),
            Glyph::Dot { .. } | Glyph::Pie { .. } | Glyph::Tachometer { .. } => false,
            Glyph::Memory { free_paint, used_paint, .. } => free_paint.mono() && used_paint.mono(),
            Glyph::NetChart(c) => c.down_paint.mono() && c.up_paint.mono(),
            Glyph::Row(v) => v.iter().all(|g| g.mono()),
            _ => true,
        }
    }

    pub fn draw(&self, x: f64, ink: &Ink) {
        match self {
            Glyph::Mini { label, value, paint, align } => {
                // Port of Stats Mini.swift; its baselines (y = 12 label, 1 value,
                // or (22-14)/2 when the label is off) sit in an 18 pt frame 2 pt up.
                let (lf, vf) = mini_fonts(label);
                let w = self.width();
                if label.is_empty() {
                    text_aligned(value, x, w, A_CENTER, BOTTOM - (H - 14.0) / 2.0, &vf, &paint.color(ink));
                } else {
                    text_aligned(label, x, w, *align, BOTTOM - 12.0, &lf, &ink.base);
                    text_aligned(value, x, w, *align, BOTTOM - 1.0, &vf, &paint.color(ink));
                }
            }
            Glyph::Line(l) => {
                let mut x = x;
                if let Some(s) = l.label {
                    chart_label(s, x, LETTER_W, ink);
                    x += LETTER_W + SPACING;
                }
                let w = line_w(l.count);
                let color = l.paint.color(ink);
                let (mut top, mut h) = (TOP, FRAME_H);
                if let Some(v) = &l.value {
                    // Stats: 8 pt value right-aligned in the top 7 pt; the box shrinks to 9 pt.
                    let c = if l.value_paint { color.clone() } else { ink.base.clone() };
                    text_aligned(v, x + 2.0, w - 2.0, A_RIGHT, BOTTOM - (FRAME_H - 7.0), &draw::font(8.0, W::Regular), &c);
                    top = BOTTOM - 9.0;
                    h = 9.0;
                }
                let r = rect(x + OFF, top + OFF, w - 2.0 * OFF, h - 2.0 * OFF);
                if l.boxed {
                    ink.base.setFill();
                    box_path(r).fill();
                }
                // Chart area inside the box, newest sample at the right edge.
                let cr = rect(r.origin.x + OFF + LW, r.origin.y + OFF, r.size.width - 2.0 * OFF - LW, r.size.height - OFF);
                let n = l.count.max(2);
                let max = l.values.iter().cloned().fold(0.0, f32::max) as f64;
                let dx = cr.size.width / (n - 1) as f64;
                let start = n.saturating_sub(l.values.len());
                let base_y = cr.origin.y + cr.size.height;
                let pts: Vec<NSPoint> = l
                    .values
                    .iter()
                    .rev()
                    .take(n)
                    .rev()
                    .enumerate()
                    .map(|(i, v)| NSPoint::new(cr.origin.x + (start + i) as f64 * dx, base_y - scale_value(l.scale, *v as f64, max, 0.01) * cr.size.height))
                    .collect();
                let paint_chart = || {
                    if pts.len() < 2 {
                        return;
                    }
                    let path = NSBezierPath::bezierPath();
                    path.moveToPoint(pts[0]);
                    pts[1..].iter().for_each(|p| path.lineToPoint(*p));
                    color.setStroke();
                    path.setLineWidth(OFF);
                    path.stroke();
                    let area = path.copy();
                    area.lineToPoint(NSPoint::new(pts[pts.len() - 1].x, base_y));
                    area.lineToPoint(NSPoint::new(pts[0].x, base_y));
                    area.closePath();
                    // Stats: gradient 50 % (bottom) -> 100 % (top); flat colour without it.
                    match (l.gradient, NSGradient::initWithStartingColor_endingColor(NSGradient::alloc(), &color.colorWithAlphaComponent(1.0), &color.colorWithAlphaComponent(0.5))) {
                        (true, Some(g)) => g.drawInBezierPath_angle(&area, 90.0),
                        _ => {
                            color.setFill();
                            area.fill();
                        }
                    }
                };
                // Monochrome on a box: Stats inverts (chart in the background colour).
                if l.boxed && l.paint.mono() {
                    composite(NSCompositingOperation::DestinationOut, paint_chart);
                } else {
                    paint_chart();
                }
                if l.boxed || l.frame {
                    stroke_box(r, ink);
                }
            }
            Glyph::Bars(b) => {
                let mut x = x;
                if let Some(s) = b.label {
                    chart_label(s, x, LETTER_W, ink);
                    x += LETTER_W + SPACING;
                }
                let w = bars_w(b.bars.len());
                let r = rect(x + OFF, TOP + OFF, w - 2.0 * OFF, FRAME_H - 2.0 * OFF);
                if b.boxed {
                    ink.base.setFill();
                    box_path(r).fill();
                }
                let n = b.bars.len().max(1) as f64;
                let gap = if b.bars.len() > 1 { 0.5 } else { 0.0 };
                let pw = r.size.width / n - gap;
                let mut bx = r.origin.x;
                for (v, p) in &b.bars {
                    let h = r.size.height * v.clamp(0.0, 1.0) as f64;
                    let bar = rect(bx, r.origin.y + r.size.height - h, pw, h);
                    let fill = || {
                        p.color(ink).setFill();
                        NSBezierPath::fillRect(bar);
                    };
                    if b.boxed && p.mono() {
                        composite(NSCompositingOperation::DestinationOut, fill);
                    } else {
                        fill();
                    }
                    bx += pw + 0.5;
                }
                if b.boxed || b.frame {
                    stroke_box(r, ink);
                }
            }
            Glyph::Speed(s) => s.draw(x, ink),
            Glyph::Battery(b) => b.draw(x, ink),
            Glyph::Dot { online } => {
                // Stats Dot.swift: 8 pt circle, vertically centred.
                let c = if *online { NSColor::systemGreenColor() } else { NSColor::systemRedColor() };
                c.setFill();
                NSBezierPath::bezierPathWithOvalInRect(rect(x, (H - 8.0) / 2.0, 8.0, 8.0)).fill();
            }
            Glyph::Label(s) => draw_vlabel(s, x, ink),
            Glyph::Icon(name) => {
                let s = draw::symbol_size(name, ICON_PT).unwrap_or(NSSize::new(16.0, 16.0));
                draw::symbol(name, rect(x, (H - s.height) / 2.0, self.width(), s.height), &ink.base);
            }
            // Stats ChartViews: an 18 pt square 2 pt down; the unused part is lightGray at 50 %.
            Glyph::Pie { label, segs, gray } => {
                let lx = chart_label_w(*label, 8.0);
                if let Some(s) = label {
                    chart_label(s, x, 8.0, ink);
                }
                draw_segments(segs, x + lx + DISC / 2.0, H / 2.0, -90.0, 360.0, *gray)
            }
            // Stats shifts the tachometer's centre 4 pt below the frame's middle.
            Glyph::Tachometer { label, segs, gray } => {
                let lx = chart_label_w(*label, 8.0);
                if let Some(s) = label {
                    chart_label(s, x, 8.0, ink);
                }
                draw_segments(segs, x + lx + DISC / 2.0, H / 2.0 + 4.0, 180.0, 180.0, *gray)
            }
            Glyph::Memory { free, used, symbols, reversed, free_paint, used_paint } => {
                // Stats rows: baselines 10 and 1 pt up in the 18 pt frame; 9 pt light, right-aligned.
                let f = draw::font(9.0, W::Light);
                let right = x + self.width();
                let (fb, ub) = if *reversed { (BOTTOM - 1.0, BOTTOM - 10.0) } else { (BOTTOM - 10.0, BOTTOM - 1.0) };
                for (letter, value, baseline, p) in [("F:", free, fb, free_paint), ("U:", used, ub, used_paint)] {
                    if *symbols {
                        text_aligned(letter, x, MEM_LETTER, A_RIGHT, baseline, &f, &ink.base);
                    }
                    text_aligned(value, right - MEM_W, MEM_W, A_RIGHT, baseline, &f, &p.color(ink));
                }
            }
            Glyph::NetChart(c) => {
                let mut x = x;
                if let Some(s) = c.label {
                    chart_label(s, x, LETTER_W, ink);
                    x += LETTER_W + SPACING;
                }
                let w = netchart_w(c.count);
                let r = rect(x + OFF, TOP + OFF, w - 2.0 * OFF, FRAME_H - 2.0 * OFF);
                if c.boxed {
                    ink.base.setFill();
                    box_path(r).fill();
                }
                let cr = rect(r.origin.x + OFF + LW, r.origin.y + OFF, r.size.width - 2.0 * OFF - LW, r.size.height - OFF);
                let zero = cr.origin.y + cr.size.height / 2.0;
                let half = cr.size.height / 2.0;
                let n = c.count.max(2);
                let dx = (cr.size.width + LW * 3.0) / n as f64;
                let x_of = |i: usize| i as f64 * dx + cr.origin.x - LW;
                // Stats: upload above the zero line in its colour, download below; reversed swaps them.
                let (top, bottom, top_p, bottom_p) =
                    if c.reverse { (&c.down, &c.up, c.down_paint, c.up_paint) } else { (&c.up, &c.down, c.up_paint, c.down_paint) };
                for (vals, sign, p) in [(top, -1.0, top_p), (bottom, 1.0, bottom_p)] {
                    let max = vals.iter().cloned().fold(0.0, f32::max) as f64;
                    let max = if max == 0.0 { 1.0 } else { max };
                    let pad = n.saturating_sub(vals.len());
                    let skip = vals.len().saturating_sub(n);
                    let color = p.color(ink);
                    let line = NSBezierPath::bezierPath();
                    for i in 0..n {
                        let v = if i < pad { 0.0 } else { vals[skip + i - pad] as f64 };
                        let pt = NSPoint::new(x_of(i), zero + sign * scale_value(c.scale, v, max, 256.0) * half);
                        if i == 0 { line.moveToPoint(pt) } else { line.lineToPoint(pt) }
                    }
                    color.setStroke();
                    line.setLineWidth(LW);
                    line.stroke();
                    let area = line.copy();
                    area.lineToPoint(NSPoint::new(x_of(n - 1), zero));
                    area.lineToPoint(NSPoint::new(x_of(0), zero));
                    area.closePath();
                    // 50 % at the zero line -> 100 % outwards. Angle 90 runs top -> bottom here.
                    let (near, far) = (color.colorWithAlphaComponent(0.5), color.colorWithAlphaComponent(1.0));
                    let (a, b) = if sign < 0.0 { (&far, &near) } else { (&near, &far) };
                    match (c.gradient, NSGradient::initWithStartingColor_endingColor(NSGradient::alloc(), a, b)) {
                        (true, Some(g)) => g.drawInBezierPath_angle(&area, 90.0),
                        _ => {
                            color.setFill();
                            area.fill();
                        }
                    }
                }
                if c.boxed || c.frame {
                    stroke_box(r, ink);
                }
            }
            Glyph::BatteryDetails { pct, time, mode } => {
                let one = |s: &str| text_baseline(s, x, BOTTOM - (H - 12.0) / 2.0, &draw::font(12.0, W::Regular), &ink.base);
                match (mode, time) {
                    (2 | 3, Some(t)) => {
                        let f = draw::font(9.0, W::Regular);
                        let w = self.width();
                        let (a, b) = if *mode == 2 { (pct.as_str(), t.as_str()) } else { (t.as_str(), pct.as_str()) };
                        text_aligned(a, x, w, A_CENTER, BOTTOM - 10.0, &f, &ink.base);
                        text_aligned(b, x, w, A_CENTER, BOTTOM - 1.0, &f, &ink.base);
                    }
                    (1, t) => one(t.as_deref().unwrap_or("n/a")),
                    _ => one(pct),
                }
            }
            Glyph::Stack { items, mode, mono_font, align, fixed } => {
                // Stats Stack: 2 pt in, columns of one or two rows, 2 pt between and out.
                let (one, two) = stack_fonts(*mono_font);
                let cols = stack_cols(items, *mode, *mono_font, *fixed);
                let gap = if cols.len() > 1 { SPACING } else { 0.0 };
                let mut cx = x + SPACING;
                for (col, w) in &cols {
                    match col[..] {
                        [a] if *mode != 2 => text_aligned(a, cx, *w, *align, BOTTOM - (H - 13.0) / 2.0, &one, &ink.base),
                        [a] => text_aligned(a, cx, *w, *align, BOTTOM - 10.0, &two, &ink.base),
                        [a, b] => {
                            text_aligned(a, cx, *w, *align, BOTTOM - 10.0, &two, &ink.base);
                            text_aligned(b, cx, *w, *align, BOTTOM - 1.0, &two, &ink.base);
                        }
                        _ => {}
                    }
                    cx += w + gap;
                }
            }
            Glyph::Text(s) => {
                let f = draw::font(12.0, W::Regular);
                text_aligned(s, x, self.width(), A_CENTER, BOTTOM - (H - 12.0 - 1.0) / 2.0, &f, &ink.base);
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

/// Monochrome glyphs are templates (black ink); anything coloured is drawn with
/// labelColor ink resolved against the current appearance.
fn ink(g: &Glyph) -> (Ink, bool) {
    let template = g.mono();
    (Ink { base: if template { NSColor::blackColor() } else { NSColor::labelColor() } }, template)
}

/// Preview image (screenshots, tests): never a template, monochrome ink is labelColor
/// so it reads on the preview's own background.
pub fn image(g: Glyph) -> Retained<NSImage> {
    let w = g.width().ceil().max(4.0);
    let block = RcBlock::new(move |_r: NSRect| -> Bool {
        g.draw(0.0, &Ink { base: NSColor::labelColor() });
        Bool::YES
    });
    NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(w, H), true, &block)
}

/// Render once into a bitmap-backed image (template when monochrome). Semantic
/// colours resolve against the menu bar's own appearance.
pub fn bitmap(g: &Glyph, appearance: &NSAppearance) -> Retained<NSImage> {
    let w = g.width().ceil().max(4.0);
    let img = NSImage::initWithSize(NSImage::alloc(), NSSize::new(w, H));
    let template = ink(g).1;
    let (target, g) = (img.clone(), g.clone());
    let paint = RcBlock::new(move || {
        #[allow(deprecated)]
        target.lockFocusFlipped(true);
        g.draw(0.0, &ink(&g).0);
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
        Module::Storage | Module::Gpu => vec![(usage(m, st, p)?, Seg::Blue)],
        _ => return None,
    })
}

/// A module's main fraction (0..1). None = no data / not applicable.
fn usage(m: Module, st: &State, p: &Prefs) -> Option<f32> {
    match m {
        Module::Cpu => Some(st.cpu.total),
        Module::Gpu => (st.gpu.available || st.seq == 0).then_some(st.gpu.util),
        Module::Memory => Some(if st.mem.total > 0 { st.mem.used as f32 / st.mem.total as f32 } else { 0.0 }),
        Module::Storage => {
            let v = root_volume(st)?;
            Some(1.0 - v.available as f32 / v.total.max(1) as f32)
        }
        Module::Battery => st.hw.has_battery.then_some((st.bat.percent / 100.0) as f32),
        Module::Sensors => sensor(st, p).1.map(|c| (c / 100.0) as f32),
        _ => None,
    }
}

/// Stats `printSecondsToHoursMinutesSeconds(short: true)` of a minute count.
fn hours_minutes(m: Option<i64>) -> String {
    match m {
        Some(m) if m > 0 => format::minutes(m),
        _ => "n/a".into(),
    }
}

/// Text widget placeholders, as each Stats module replaces them. Placeholders
/// Veyra has no reading for become "-" (never a made-up value); unknown ones stay as typed.
fn text_value(m: Module, name: &str, sub: &str, st: &State, p: &Prefs) -> Option<String> {
    let dash = || "-".to_string();
    let opt = |v: Option<String>| Some(v.unwrap_or_else(dash));
    let pct = |f: f64| format!("{:.0}%", (f * 100.0).max(0.0));
    let mem = format::mem_size;
    match (m, name) {
        (Module::Gpu, "usage") => Some(pct(st.gpu.util as f64)),
        (Module::Gpu, "render") => opt(st.gpu.renderer.map(|v| pct(v as f64))),
        (Module::Gpu, "tiler") => opt(st.gpu.tiler.map(|v| pct(v as f64))),
        (Module::Gpu, "memory") => opt(st.gpu.mem_used.map(mem)),
        (Module::Gpu, "ane" | "fps") => Some(dash()),
        (Module::Memory, "mem") => Some(match sub {
            "total" => mem(st.mem.total),
            "used" => mem(st.mem.used),
            "free" => mem(st.mem.free),
            "wired" => mem(st.mem.wired),
            "compressed" => mem(st.mem.compressed),
            "app" => mem(st.mem.app),
            "cache" => mem(st.mem.cached),
            "active" | "inactive" | "swapins" | "swapouts" => dash(),
            _ => return None,
        }),
        (Module::Memory, "swap") => Some(match sub {
            "total" => mem(st.mem.swap_total),
            "used" => mem(st.mem.swap_used),
            "free" => mem(st.mem.swap_total.saturating_sub(st.mem.swap_used)),
            _ => return None,
        }),
        (Module::Memory, "pressure") => Some(match sub {
            "level" => st.mem.pressure_level.to_string(),
            "value" => match st.mem.pressure_level {
                4 => "critical",
                2 => "warning",
                _ => "normal",
            }
            .into(),
            "percentage" => pct(st.mem.pressure as f64),
            _ => return None,
        }),
        (Module::Storage, "capacity" | "percentage") => {
            let v = root_volume(st)?;
            let used = v.total.saturating_sub(v.available);
            Some(match (name, sub) {
                ("capacity", "total") => format::disk_size(v.total),
                ("capacity", "used") => format::disk_size(used),
                ("capacity", "free") => format::disk_size(v.available),
                ("percentage", "used") => format!("{}%", used * 100 / v.total.max(1)),
                ("percentage", "free") => format!("{}%", v.available * 100 / v.total.max(1)),
                _ => return None,
            })
        }
        (Module::Network, "addr") => {
            let public = st.conn.public_ip.clone();
            let v4 = |s: &Option<String>| s.clone().filter(|s| !s.contains(':'));
            let v6 = |s: &Option<String>| s.clone().filter(|s| s.contains(':'));
            match sub {
                "public" => opt(public),
                "publicV4" => opt(v4(&public)),
                "publicV6" => opt(v6(&public)),
                "private" => opt(st.net.ip.clone()),
                "privateV4" => opt(v4(&st.net.ip)),
                "privateV6" => opt(v6(&st.net.ip)),
                "countryCode" => opt(st.conn.country.clone()),
                "flag" => opt(st.conn.country.as_deref().filter(|c| c.len() == 2 && c.is_ascii()).map(|c| {
                    c.to_ascii_uppercase().chars().filter_map(|ch| char::from_u32(0x1F1E6 + (ch as u32 - 'A' as u32))).collect()
                })),
                _ => None,
            }
        }
        (Module::Network, "interface") => match sub {
            "displayName" => opt((!st.net.kind.is_empty()).then(|| st.net.kind.to_string())),
            "BSDName" => opt(st.net.iface.clone()),
            "address" => opt(st.net.mac.clone()),
            "transmitRate" => Some(dash()),
            _ => None,
        },
        (Module::Network, "wifi") => {
            let w = st.net.wifi.as_ref();
            match sub {
                "ssid" => opt(w.and_then(|w| w.ssid.clone())),
                "RSSI" => opt(w.map(|w| w.rssi.to_string())),
                "channel" | "channelNumber" => opt(w.map(|w| w.channel.to_string())),
                "channelBand" => opt(w.map(|w| format!("{} GHz", w.band_ghz))),
                "bssid" | "noise" | "standard" | "mode" | "security" | "channelWidth" => Some(dash()),
                _ => None,
            }
        }
        (Module::Network, "status") => Some(if online(st, p) { "Online" } else { "Offline" }.into()),
        (Module::Network, "upload" | "download") => {
            let up = name == "upload";
            Some(match sub {
                "total" => format::bytes(if up { st.net.tx_total } else { st.net.rx_total }),
                _ => format::rate_short(if up { st.net.tx_rate } else { st.net.rx_rate }, p.get("network.units") == 1),
            })
        }
        (Module::Network, "type") => opt((!st.net.kind.is_empty()).then(|| st.net.kind.to_string())),
        (Module::Network, "icmp") => match sub {
            "status" => Some(if st.conn.online { "Online" } else { "Offline" }.into()),
            "latency" => opt(st.conn.latency_ms.map(|l| format!("{l:.0} ms"))),
            _ => None,
        },
        (Module::Battery, "battery") => {
            let b = &st.bat;
            Some(match sub {
                "level" => format!("{:.0}%", b.percent),
                "power" => b.power_w.map_or_else(dash, |w| format!("{:.2} W", w.abs())),
                "current" => b.amperage_ma.map_or_else(dash, |a| format!("{a:.0} mA")),
                "voltage" => b.voltage.map_or_else(dash, |v| format!("{v:.2} V")),
                "temperature" => b.temp_c.map_or_else(|| "Unavailable".into(), |t| format::temp_short(t, p.get("sensors.unit") == 1)),
                "health" => b.health.map_or_else(dash, |h| format!("{h:.0}%")),
                "cycles" => b.cycles.map_or_else(dash, |c| c.to_string()),
                "source" => if b.external { "AC Power" } else { "Battery Power" }.into(),
                "status" => if !b.external {
                    "On battery"
                } else if b.full {
                    "Fully charged"
                } else if b.charging {
                    "Charging"
                } else {
                    "Plugged in"
                }
                .into(),
                "state" => dash(),
                _ => return None,
            })
        }
        (Module::Battery, "capacity") => Some(match sub {
            "current" => st.bat.current_mah.map_or_else(dash, |v| format!("{v} mAh")),
            "max" => st.bat.max_mah.map_or_else(dash, |v| format!("{v} mAh")),
            "designed" => st.bat.design_mah.map_or_else(dash, |v| format!("{v} mAh")),
            _ => return None,
        }),
        (Module::Battery, "adapter") => Some(match sub {
            "rating" => st.bat.adapter_watts.map_or_else(dash, |w| format!("{w} W")),
            "power" | "voltage" | "current" => dash(),
            _ => return None,
        }),
        (Module::Battery, "time") => Some(match sub {
            "remaining" if st.bat.full => "Fully charged".into(),
            "remaining" => hours_minutes(st.bat.minutes),
            "empty" => hours_minutes(st.bat.minutes.filter(|_| !st.bat.external)),
            "charge" => hours_minutes(st.bat.minutes.filter(|_| st.bat.charging)),
            _ => return None,
        }),
        _ => None,
    }
}

/// One widget's glyph from the latest metrics. None = nothing to show
/// (no data, not offered by this module, or not implemented yet).
pub fn widget(m: Module, w: Widget, st: &State, p: &Prefs) -> Option<Glyph> {
    let o = |k: &str| widgets::opt(m, w, k, p);
    let on = |k: &str| o(k) != 0;
    let lab = |k: &str| on(k).then_some(short(m));
    let pressure = st.mem.pressure_level;
    Some(match w {
        Widget::Label => Glyph::Label(short(m)),
        Widget::Icon => Glyph::Icon(symbol(m)),
        Widget::State if m == Module::Network => Glyph::Dot { online: online(st, p) },
        Widget::Mini => {
            let (label, value) = match m {
                Module::Cpu | Module::Gpu | Module::Storage => (short(m), usage(m, st, p).map(format::pct)),
                Module::Memory => (
                    "RAM",
                    Some(match p.get("memory.value") {
                        1 => format!("{:.1}G", st.mem.used as f64 / 1_073_741_824.0),
                        2 => format::pct(st.mem.pressure),
                        _ => format::pct(usage(m, st, p)?),
                    }),
                ),
                Module::Battery if st.hw.has_battery => ("BAT", Some(format!("{:.0}%", st.bat.percent))),
                Module::Sensors => {
                    let (label, c) = sensor(st, p);
                    (label, c.map(|c| format::temp_short(c, p.get("sensors.unit") == 1)))
                }
                _ => return None,
            };
            let frac = usage(m, st, p).unwrap_or(0.0);
            Glyph::Mini {
                label: if on("label") { label } else { "" },
                value: value.unwrap_or_else(|| "—".into()),
                paint: Paint::pick(o("color"), frac, m == Module::Battery, pressure),
                align: o("alignment"),
            }
        }
        Widget::LineChart => {
            let hist = match m {
                Module::Cpu => &st.h.cpu,
                Module::Gpu => &st.h.gpu,
                Module::Memory => &st.h.mem,
                _ => return None,
            };
            let frac = usage(m, st, p)?;
            let count = o("historyCount").clamp(2, 600) as usize;
            Glyph::Line(Box::new(Line {
                label: lab("label"),
                values: hist.tail(count),
                value: on("value").then(|| format::pct(frac)),
                paint: Paint::pick(o("color"), frac, false, pressure),
                value_paint: on("valueColor"),
                boxed: on("box"),
                frame: on("frame"),
                gradient: on("gradientFill"),
                count,
                scale: o("scale"),
            }))
        }
        Widget::BarChart => {
            let color = o("color");
            // CPU "Show usage per core" (Module tab); "Based on cluster" colours E / P cores.
            let bars: Vec<(f32, Paint)> = if m == Module::Cpu && p.on("cpu.percore") && !st.cpu.cores.is_empty() {
                st.cpu
                    .cores
                    .iter()
                    .enumerate()
                    .map(|(i, &v)| {
                        let paint = if color == C_CLUSTER {
                            Paint::Named(if st.hw.perf.get(i).copied().unwrap_or(true) { 30 } else { 29 })
                        } else {
                            Paint::pick(color, v, false, pressure)
                        };
                        (v, paint)
                    })
                    .collect()
            } else {
                let f = usage(m, st, p)?;
                vec![(f, Paint::pick(color, f, m == Module::Battery, pressure))]
            };
            Glyph::Bars(Box::new(Bars { label: lab("label"), bars, boxed: on("box"), frame: on("frame") }))
        }
        Widget::Speed if matches!(m, Module::Network | Module::Storage) => {
            let (down, up, bits, sym) = match m {
                Module::Network => (st.net.rx_rate, st.net.tx_rate, p.get("network.units") == 1, ("D", "U")),
                _ => (st.disk.read_rate, st.disk.write_rate, false, ("R", "W")),
            };
            let display = o("displayValue");
            Glyph::Speed(Box::new(Speed {
                input: format::rate_short(down, bits),
                output: format::rate_short(up, bits),
                in_active: down >= 1024.0,
                out_active: up >= 1024.0,
                sym,
                display,
                // A single value always uses one row (Stats `changeDisplayValue`).
                two_rows: o("mode") == 2 && display < 2,
                icon: o("icon"),
                icon_color: o("iconColor"),
                icon_align: o("iconAlignment"),
                value: on("value"),
                value_color: o("valueColor"),
                value_align: o("valueAlignment"),
                units: on("units"),
                monochrome: on("monochrome"),
                in_color: o("downloadColor"),
                out_color: o("uploadColor"),
            }))
        }
        Widget::Battery if m == Module::Battery && st.hw.has_battery => {
            let b = &st.bat;
            Glyph::Battery(Box::new(Battery {
                pct: (b.percent / 100.0).clamp(0.0, 1.0),
                time: hours_minutes(b.minutes),
                charging: b.charging,
                ac: b.external,
                additional: o("additional"),
                hide_full: on("hideAdditionalWhenFull"),
                color: on("color"),
                xl: on("xlSize"),
                charger_inside: on("chargerInside"),
            }))
        }
        Widget::PieChart => Glyph::Pie { label: lab("label"), segs: segments(m, st, p)?, gray: on("monochrome") },
        Widget::Tachometer => Glyph::Tachometer { label: lab("label"), segs: segments(m, st, p)?, gray: on("monochrome") },
        Widget::Memory => {
            let (free, used) = match m {
                Module::Memory if st.mem.total > 0 => (format::mem_size(st.mem.free), format::mem_size(st.mem.used)),
                Module::Storage => {
                    let v = root_volume(st)?;
                    (format::disk_size(v.available), format::disk_size(v.total.saturating_sub(v.available)))
                }
                _ => return None,
            };
            let f = usage(m, st, p).unwrap_or(0.0);
            let c = o("color");
            Glyph::Memory {
                free,
                used,
                symbols: on("symbols"),
                reversed: on("orderReversed"),
                free_paint: Paint::pick(c, 1.0 - f, false, pressure),
                used_paint: Paint::pick(c, f, false, pressure),
            }
        }
        Widget::NetworkChart => {
            let count = o("historyCount").clamp(2, 600) as usize;
            let (down, up) = match m {
                Module::Network => (&st.h.net_rx, &st.h.net_tx),
                Module::Storage => (&st.h.disk_r, &st.h.disk_w),
                _ => return None,
            };
            Glyph::NetChart(Box::new(NetChart {
                label: lab("label"),
                up: up.tail(count),
                down: down.tail(count),
                boxed: on("box"),
                frame: on("frame"),
                reverse: on("reverseOrder"),
                down_paint: Paint::pick(o("downloadColor"), 0.0, false, 0),
                up_paint: Paint::pick(o("uploadColor"), 0.0, false, 0),
                gradient: on("gradientFill"),
                count,
                scale: o("scale"),
            }))
        }
        Widget::BatteryDetails if m == Module::Battery && st.hw.has_battery => Glyph::BatteryDetails {
            pct: format!("{:.0}%", st.bat.percent),
            time: st.bat.minutes.filter(|m| *m > 0).map(|m| hours_minutes(Some(m))),
            mode: o("mode"),
        },
        Widget::Sensors => {
            let items = stack(m, st, p);
            if items.is_empty() {
                return None;
            }
            Glyph::Stack { items, mode: o("mode"), mono_font: on("monospacedFont"), align: o("alignment"), fixed: on("size") }
        }
        Widget::Text if widgets::catalog(m).contains(&Widget::Text) => {
            let s = widgets::expand(&p.string(&widgets::text_key(m)), |n, sub| text_value(m, n, sub, st, p));
            // Stats: an empty value has zero width.
            if s.trim().is_empty() {
                return None;
            }
            Glyph::Text(s)
        }
        _ => return None,
    })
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

/// The module's active widgets, in menu bar order, as one row (merged item).
/// None when no active widget has anything to show (the item is hidden).
pub fn build(m: Module, st: &State, p: &Prefs) -> Option<Glyph> {
    let v: Vec<Glyph> = widgets::active(m, p).into_iter().filter_map(|w| widget(m, w, st, p)).collect();
    (!v.is_empty()).then_some(Glyph::Row(v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::{opt_key, reorder, Widget};

    #[test]
    fn row_follows_active_order() {
        let mut p = Prefs::in_memory();
        reorder(Module::Cpu, &[Widget::LineChart, Widget::Mini], &mut p);
        let Some(Glyph::Row(v)) = build(Module::Cpu, &State::default(), &p) else { panic!("not a row") };
        assert!(matches!(v[..], [Glyph::Line(_), Glyph::Mini { .. }]), "{v:?}");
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
    fn mini_options() {
        let mut p = Prefs::in_memory();
        let st = sample();
        assert!(matches!(widget(Module::Cpu, Widget::Mini, &st, &p), Some(Glyph::Mini { label: "CPU", paint: Paint::Mono, align: 0, .. })));
        // Stats' Battery Mini has its label off by default.
        assert!(matches!(widget(Module::Battery, Widget::Mini, &st, &p), Some(Glyph::Mini { label: "", .. })));
        p.set(&opt_key(Module::Cpu, Widget::Mini, "label"), 0);
        p.set(&opt_key(Module::Cpu, Widget::Mini, "color"), widgets::C_UTIL);
        p.set(&opt_key(Module::Cpu, Widget::Mini, "alignment"), widgets::A_RIGHT);
        let g = widget(Module::Cpu, Widget::Mini, &st, &p).unwrap();
        assert!(matches!(g, Glyph::Mini { label: "", paint: Paint::Usage(_, false), align: 2, .. }), "{g:?}");
        assert!(!g.mono());
    }

    #[test]
    fn default_menu_bar_is_template() {
        // Defaults: CPU/RAM Mini and Battery stay monochrome templates; Network Speed
        // turns coloured only while there is traffic (Stats "default color" dots).
        let (p, mut st) = (Prefs::in_memory(), sample());
        for m in [Module::Cpu, Module::Memory, Module::Battery, Module::Network] {
            assert!(build(m, &st, &p).unwrap().mono(), "{m:?}");
        }
        st.net.rx_rate = 50_000.0;
        assert!(!build(Module::Network, &st, &p).unwrap().mono());
    }

    #[test]
    fn line_chart_options() {
        let mut p = Prefs::in_memory();
        let mut st = sample();
        st.h.cpu = crate::history::Ring::new(120);
        for _ in 0..200 {
            st.h.cpu.push(0.5);
        }
        let Some(Glyph::Line(l)) = widget(Module::Cpu, Widget::LineChart, &st, &p) else { panic!() };
        assert!(l.boxed && !l.frame && l.label.is_none() && l.value.is_none() && l.paint == Paint::Accent);
        assert_eq!(l.values.len(), 60.min(st.h.cpu.len()));
        let w60 = Glyph::Line(l).width();
        p.set(&opt_key(Module::Cpu, Widget::LineChart, "historyCount"), 120);
        p.set(&opt_key(Module::Cpu, Widget::LineChart, "label"), 1);
        let g = widget(Module::Cpu, Widget::LineChart, &st, &p).unwrap();
        assert_eq!(w60, 32.0);
        assert_eq!(g.width(), 52.0 + LETTER_W + SPACING);
    }

    #[test]
    fn scaling_matches_stats() {
        assert_eq!(scale_value(0, 0.5, 0.8, 0.01), 0.5);
        assert_eq!(scale_value(1, 0.4, 0.8, 0.01), 0.5);
        assert!((scale_value(2, 0.25, 1.0, 0.01) - 0.5).abs() < 1e-9);
        assert_eq!(scale_value(1, 0.0, 0.0, 0.01), 0.0);
        assert!(scale_value(4, 2560.0, 25600.0, 256.0) > 0.0);
    }

    #[test]
    fn bar_chart_per_core_and_cluster() {
        let mut p = Prefs::in_memory();
        let mut st = sample();
        st.cpu.cores = vec![0.1, 0.9];
        st.hw.perf = vec![false, true];
        p.set("cpu.percore", 1);
        p.set(&opt_key(Module::Cpu, Widget::BarChart, "color"), widgets::C_CLUSTER);
        let Some(Glyph::Bars(b)) = widget(Module::Cpu, Widget::BarChart, &st, &p) else { panic!() };
        assert_eq!(b.bars.iter().map(|(_, p)| *p).collect::<Vec<_>>(), [Paint::Named(29), Paint::Named(30)]);
    }

    #[test]
    fn speed_defaults_and_single_value() {
        let mut p = Prefs::in_memory();
        let Some(Glyph::Speed(s)) = widget(Module::Network, Widget::Speed, &sample(), &p) else { panic!() };
        assert!(s.two_rows && s.icon == 1 && s.value && s.units);
        assert_eq!(s.width(), 55.0);
        p.set(&opt_key(Module::Network, Widget::Speed, "displayValue"), 2);
        let Some(Glyph::Speed(s)) = widget(Module::Network, Widget::Speed, &sample(), &p) else { panic!() };
        assert!(!s.two_rows);
        let Some(Glyph::Speed(d)) = widget(Module::Storage, Widget::Speed, &sample(), &Prefs::in_memory()) else { panic!() };
        assert_eq!((d.icon, d.sym), (3, ("R", "W")));
    }

    #[test]
    fn text_widget_expands_and_hides_empty() {
        let mut p = Prefs::in_memory();
        let st = sample();
        let Some(Glyph::Text(t)) = widget(Module::Memory, Widget::Text, &st, &p) else { panic!() };
        assert_eq!(t, "9 GB/16 GB (normal)");
        p.set_string(&widgets::text_key(Module::Gpu), "$usage $fps $nope");
        let Some(Glyph::Text(t)) = widget(Module::Gpu, Widget::Text, &st, &p) else { panic!() };
        assert_eq!(t, "50% - $nope");
        p.set_string(&widgets::text_key(Module::Gpu), "");
        assert!(widget(Module::Gpu, Widget::Text, &st, &p).is_none());
        assert!(widget(Module::Cpu, Widget::Text, &st, &p).is_none());
    }

    #[test]
    fn battery_options() {
        let mut p = Prefs::in_memory();
        let mut st = sample();
        let base = widget(Module::Battery, Widget::Battery, &st, &p).unwrap().width();
        p.set(&opt_key(Module::Battery, Widget::Battery, "additional"), 2);
        let with_pct = widget(Module::Battery, Widget::Battery, &st, &p).unwrap().width();
        assert!(with_pct > base + 10.0, "{base} {with_pct}");
        st.bat.percent = 100.0;
        assert_eq!(widget(Module::Battery, Widget::Battery, &st, &p).unwrap().width(), base, "hidden when full");
        st.bat.percent = 10.0;
        assert!(!widget(Module::Battery, Widget::Battery, &st, &p).unwrap().mono(), "red under 20 %");
    }

    #[test]
    fn stack_skips_missing_ids() {
        let mut p = Prefs::in_memory();
        p.set_list("sensors.list", vec!["Tp01".into(), "GONE".into()]);
        let Some(Glyph::Stack { items, .. }) = widget(Module::Sensors, Widget::Sensors, &sample(), &p) else { panic!("not a stack") };
        assert_eq!(items, [("Tp01".to_string(), "48°".to_string())]);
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
        let Some(Glyph::Stack { items, .. }) = widget(Module::Bluetooth, Widget::Sensors, &st, &p) else { panic!("not a stack") };
        assert_eq!(items, [("Mouse".to_string(), "80%".to_string())]);
    }

    #[test]
    fn pie_and_tachometer_use_stats_segments() {
        let (st, p) = (sample(), Prefs::in_memory());
        let Some(Glyph::Pie { segs: cpu, .. }) = widget(Module::Cpu, Widget::PieChart, &st, &p) else { panic!() };
        assert_eq!(cpu, [(0.1, Seg::Red), (0.2, Seg::Blue)]);
        let Some(Glyph::Tachometer { segs: ram, .. }) = widget(Module::Memory, Widget::Tachometer, &st, &p) else { panic!() };
        assert_eq!(ram.iter().map(|s| s.1).collect::<Vec<_>>(), [Seg::Blue, Seg::Orange, Seg::Pink]);
        let Some(Glyph::Tachometer { segs: gpu, .. }) = widget(Module::Gpu, Widget::Tachometer, &st, &p) else { panic!() };
        assert_eq!(gpu, [(0.5, Seg::Blue)]);
        let Some(Glyph::Pie { segs: disk, .. }) = widget(Module::Storage, Widget::PieChart, &st, &p) else { panic!() };
        assert_eq!(disk.len(), 1);
    }

    /// Every catalog widget, with every option at a non-default value too, draws.
    #[test]
    fn every_catalog_widget_draws() {
        let mut p = Prefs::in_memory();
        p.set_list("sensors.list", vec!["Tp01".into()]);
        p.set_list("bluetooth.list", vec!["Mouse".into()]);
        let mut st = sample();
        st.bat.external = true;
        st.bat.minutes = Some(95);
        for pass in 0..2 {
            for m in crate::engine::MODULES {
                for &w in widgets::catalog(m) {
                    if pass == 1 {
                        for o in widgets::options(m, w) {
                            let v = match o.kind {
                                widgets::Kind::Switch => 1 - o.default,
                                widgets::Kind::Choice(c) => c.iter().rev().find(|(t, _)| !t.is_empty()).unwrap().1,
                                widgets::Kind::Color { .. } => widgets::C_UTIL,
                                _ => continue,
                            };
                            p.set(&opt_key(m, w, o.key), v);
                        }
                    }
                    let g = widget(m, w, &st, &p).unwrap_or_else(|| panic!("{m:?} {w:?} is None"));
                    assert!(g.width() > 0.0, "{m:?} {w:?} zero width");
                    // TIFFRepresentation runs the drawing handler.
                    assert!(image(g).TIFFRepresentation().is_some(), "{m:?} {w:?} pass {pass}");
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
        let Some(Glyph::Stack { items: v, .. }) = widget(Module::Clock, Widget::Sensors, &State::default(), &p) else { panic!("not a stack") };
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
