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
use objc2_app_kit::{NSAppearance, NSBezierPath, NSColor, NSFont, NSImage};
use objc2_foundation::{NSPoint, NSRect, NSSize};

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
            let v = st.disk.volumes.iter().find(|v| v.root).or(st.disk.volumes.first())?;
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
        Module::Network | Module::Bluetooth => None,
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
        // Task 4: PieChart, Tachometer, Memory, NetworkChart, BatteryDetails, Sensors (Stack).
        _ => return None,
    })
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
