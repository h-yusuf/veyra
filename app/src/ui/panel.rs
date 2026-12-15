//! Popover content: one custom-drawn view per module. Drawing only happens
//! while the popover is visible; the same code measures the height.

use super::draw::{self, chart, fill_round, font, mono, rect, text, text_right, text_width, usage_level, Level, W};
use super::speed_test::SpeedTest;
use crate::collect::sensors::Group;
use crate::engine::{self, Module, State, MODULES};
use crate::format;
use crate::prefs::{self, Prefs};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSButton, NSColor, NSImage, NSView};
use objc2_foundation::{NSArray, NSRect, NSString};
use std::cell::Cell;
use std::rc::Rc;

pub const WIDTH: f64 = 300.0;
const PAD: f64 = 14.0;
const TOP: f64 = 14.0;
const TITLE_HEIGHT: f64 = 34.0;
const NETWORK_SUMMARY_HEIGHT: f64 = 100.0;

pub struct P {
    pub y: f64,
    pub draw: bool,
    /// Panel width: WIDTH in the popover, wider in the Settings overview.
    pub w: f64,
    speed_test: bool,
    speed_test_running: bool,
    text_color_override: Option<Retained<NSColor>>,
}

impl P {
    fn right(&self) -> f64 {
        self.w - PAD
    }
    fn inner(&self) -> f64 {
        self.w - 2.0 * PAD
    }
    fn gap(&mut self, h: f64) {
        self.y += h;
    }
    fn text_color(&self, fallback: impl FnOnce() -> Retained<NSColor>) -> Retained<NSColor> {
        self.text_color_override.clone().unwrap_or_else(fallback)
    }
    fn header(&mut self, title: &str, subtitle: &str) {
        if self.draw {
            text(title, PAD, self.y, &font(13.0, W::Semibold), &draw::label());
            if !subtitle.is_empty() {
                text(subtitle, PAD, self.y + 17.0, &font(11.0, W::Regular), &draw::secondary());
            }
        }
        self.y += if subtitle.is_empty() { 22.0 } else { 38.0 };
    }
    fn big(&mut self, value: &str, level: Level, caption: &str) {
        if self.draw {
            let w = text(value, PAD, self.y, &mono(26.0, W::Semibold), &draw::level_color(level));
            if !caption.is_empty() {
                text(caption, PAD + w + 8.0, self.y + 12.0, &font(11.0, W::Regular), &draw::secondary());
            }
        }
        self.y += 36.0;
    }
    fn chart(&mut self, series: &[(Vec<f32>, Retained<NSColor>)], slots: usize, h: f64) {
        if self.draw {
            let r = rect(PAD, self.y, self.inner(), h);
            fill_round(r, 6.0, &NSColor::labelColor().colorWithAlphaComponent(0.05));
            let inner = rect(r.origin.x + 2.0, r.origin.y + 3.0, r.size.width - 4.0, r.size.height - 5.0);
            let fill = series.len() == 1;
            for (v, c) in series {
                let f = fill.then(|| c.colorWithAlphaComponent(0.14));
                chart(inner, v, slots, c, f.as_deref(), 1.25);
            }
        }
        self.y += h + 10.0;
    }
    fn section(&mut self, title: &str) {
        self.y += 4.0;
        if self.draw {
            fill_round(rect(PAD, self.y, self.inner(), 0.5), 0.0, &NSColor::separatorColor());
            text(title, PAD, self.y + 7.0, &font(11.0, W::Semibold), &draw::secondary());
        }
        self.y += 25.0;
    }
    fn kv_color(&mut self, k: &str, v: &str, color: Retained<NSColor>) {
        if self.draw {
            text(k, PAD, self.y, &font(12.0, W::Regular), &self.text_color(draw::secondary));
            text_right(v, self.right(), self.y, &mono(12.0, W::Regular), &self.text_color(|| color));
        }
        self.y += 19.0;
    }
    fn kv(&mut self, k: &str, v: &str) {
        self.kv_color(k, v, draw::label());
    }
    fn kv_opt(&mut self, k: &str, v: Option<String>) {
        match v {
            Some(v) => self.kv(k, &v),
            None => self.kv_color(k, "Not available", draw::tertiary()),
        }
    }
    fn bar(&mut self, frac: f32, level: Level, h: f64) {
        self.bar_color(frac, &draw::level_fill(level), h);
    }
    fn bar_color(&mut self, frac: f32, color: &NSColor, h: f64) {
        if self.draw {
            let r = rect(PAD, self.y, self.inner(), h);
            fill_round(r, h / 2.0, &draw::track());
            let w = r.size.width * frac.clamp(0.0, 1.0) as f64;
            if w > 0.5 {
                fill_round(rect(PAD, self.y, w.max(h), h), h / 2.0, color);
            }
        }
        self.y += h + 8.0;
    }
    fn note(&mut self, s: &str) {
        if self.draw {
            text(s, PAD, self.y, &font(11.0, W::Regular), &self.text_color(draw::tertiary));
        }
        self.y += 17.0;
    }
}

/// Stats SColor.allColors (separator dropped); the value is the index.
pub const COLORS: &[(&str, i32)] = &[
    ("System accent", 0),
    ("Monochrome accent", 1),
    ("Clear", 2),
    ("White", 3),
    ("Black", 4),
    ("Gray", 5),
    ("Second gray", 6),
    ("Dark gray", 7),
    ("Light gray", 8),
    ("Red", 9),
    ("Second red", 10),
    ("Green", 11),
    ("Second green", 12),
    ("Blue", 13),
    ("Second blue", 14),
    ("Yellow", 15),
    ("Second yellow", 16),
    ("Orange", 17),
    ("Second orange", 18),
    ("Purple", 19),
    ("Second purple", 20),
    ("Brown", 21),
    ("Second brown", 22),
    ("Cyan", 23),
    ("Magenta", 24),
    ("Pink", 25),
    ("Teal", 26),
    ("Indigo", 27),
];

/// Colour of a COLORS index (the NSColor Stats maps each SColor to).
pub fn scolor(i: i32) -> Retained<NSColor> {
    match i {
        1 => NSColor::textColor(),
        2 => NSColor::clearColor(),
        3 => NSColor::whiteColor(),
        4 => NSColor::blackColor(),
        5 => NSColor::grayColor(),
        6 => NSColor::systemGrayColor(),
        7 => NSColor::darkGrayColor(),
        8 => NSColor::lightGrayColor(),
        9 => NSColor::redColor(),
        10 => NSColor::systemRedColor(),
        11 => NSColor::greenColor(),
        12 => NSColor::systemGreenColor(),
        13 => NSColor::blueColor(),
        14 => NSColor::systemBlueColor(),
        15 => NSColor::yellowColor(),
        16 => NSColor::systemYellowColor(),
        17 => NSColor::orangeColor(),
        18 => NSColor::systemOrangeColor(),
        19 => NSColor::purpleColor(),
        20 => NSColor::systemPurpleColor(),
        21 => NSColor::brownColor(),
        22 => NSColor::systemBrownColor(),
        23 => NSColor::cyanColor(),
        24 => NSColor::magentaColor(),
        25 => NSColor::systemPinkColor(),
        26 => NSColor::systemTealColor(),
        27 => NSColor::systemIndigoColor(),
        _ => NSColor::controlAccentColor(),
    }
}

fn pc(p: &Prefs, key: &str) -> Retained<NSColor> {
    scolor(p.get(key))
}

/// Chart points of a module's popup ("Chart history").
fn hist_n(p: &Prefs, m: &str) -> usize {
    p.get(&format!("{m}.chart_history")).max(10) as usize
}

pub const SCALE_NONE: i32 = 0;
pub const SCALE_FIXED: i32 = 5;

/// Stats "Main chart scaling" (Kit/plugins/Charts.swift scaleValue): values ->
/// 0..1 heights. `limit` is the fixed scale, `zero` the log baseline.
pub fn scale_values(v: &[f32], scale: i32, limit: f64, zero: f64) -> Vec<f32> {
    let max = v.iter().fold(0.0f64, |a, b| a.max(*b as f64));
    let f = |x: f64| -> f64 {
        match scale {
            2 => x.max(0.0).sqrt(),
            3 => x.cbrt(),
            4 if x > 0.0 => (x / zero).ln(),
            SCALE_FIXED => x.min(limit),
            _ => x,
        }
    };
    let top = match scale {
        SCALE_FIXED => limit,
        _ if max > 0.0 => f(max),
        _ => 1.0,
    };
    let top = if top > 0.0 { top } else { 1.0 };
    v.iter()
        .map(|&x| {
            let x = x as f64;
            let y = match scale {
                SCALE_NONE if x > 1.0 && max > 0.0 => x / max,
                SCALE_NONE => x,
                _ => f(x).max(0.0) / top,
            };
            y.clamp(0.0, 1.0) as f32
        })
        .collect()
}

fn slots(p: &Prefs) -> usize {
    p.get("perf.history").max(10) as usize
}

impl P {
    /// Section divider with a centred title: ──── Title ────
    fn csection(&mut self, title: &str) {
        self.y += 6.0;
        if self.draw {
            let f = font(11.0, W::Regular);
            let w = text_width(title, &f) + 16.0;
            let mid = self.w / 2.0;
            let line = (self.inner() - w) / 2.0;
            fill_round(rect(PAD, self.y + 7.0, line, 0.5), 0.0, &NSColor::separatorColor());
            fill_round(rect(mid + w / 2.0, self.y + 7.0, line, 0.5), 0.0, &NSColor::separatorColor());
            draw::text_center(title, mid, self.y, &f, &self.text_color(draw::tertiary));
        }
        self.y += 24.0;
    }
}

impl P {
    /// Centred popup title, as in Stats.
    fn title(&mut self, t: &str) {
        // The Settings overview has its own header.
        if self.w > WIDTH {
            return;
        }
        if self.draw {
            draw::text_center(t, self.w / 2.0, self.y, &font(13.0, W::Semibold), &self.text_color(draw::label));
        }
        self.gap(TITLE_HEIGHT);
    }
    /// Stats popup dashboard: ring with the percentage inside on the left,
    /// icon + value + caption rows on the right.
    fn dashboard(&mut self, frac: f64, segs: &[(f64, Retained<NSColor>)], rest: &NSColor, rows: &[(&str, String, &str)]) {
        let h = 112.0;
        if self.draw {
            let (cx, cy) = (PAD + 58.0, self.y + h / 2.0);
            draw::ring(cx, cy, 46.0, 10.0, segs, rest);
            draw::text_center(&format::pct(frac as f32), cx, cy - 12.0, &font(19.0, W::Medium), &draw::label());
            let x = PAD + 142.0;
            let step = h / rows.len().max(1) as f64;
            for (i, (sym, value, caption)) in rows.iter().enumerate() {
                let y = self.y + i as f64 * step + (step - 28.0) / 2.0;
                draw::symbol(sym, rect(x, y + 6.0, 15.0, 15.0), &draw::secondary());
                text(value, x + 25.0, y, &font(13.0, W::Semibold), &draw::label());
                text(caption, x + 25.0, y + 16.0, &font(9.5, W::Regular), &draw::secondary());
            }
        }
        self.y += h + 6.0;
    }
    /// Stats ColumnChartView: one bar per core, coloured per core.
    fn columns(&mut self, bars: &[(f32, Retained<NSColor>)]) {
        let h = 42.0;
        if self.draw && !bars.is_empty() {
            let gap = 2.0;
            let n = bars.len() as f64;
            let bw = (self.inner() - gap * (n - 1.0)) / n;
            for (i, (v, c)) in bars.iter().enumerate() {
                let x = PAD + i as f64 * (bw + gap);
                fill_round(rect(x, self.y, bw, h), 1.5, &draw::track());
                let bh = h * v.clamp(0.0, 1.0) as f64;
                if bh > 0.5 {
                    fill_round(rect(x, self.y + h - bh, bw, bh), 1.5, c);
                }
            }
        }
        self.y += h + 8.0;
    }
    /// Stats PopupValuesBlocks: value over caption, side by side.
    fn blocks(&mut self, items: &[(String, &str)]) {
        if self.draw {
            let w = self.inner() / items.len().max(1) as f64;
            for (i, (v, caption)) in items.iter().enumerate() {
                let cx = PAD + w * (i as f64 + 0.5);
                draw::text_center(v, cx, self.y, &font(13.0, W::Semibold), &draw::label());
                draw::text_center(caption, cx, self.y + 17.0, &font(9.5, W::Regular), &draw::secondary());
            }
        }
        self.y += 36.0;
    }
    /// Filled history chart (Stats "Usage history").
    fn area(&mut self, values: &[f32], color: &NSColor, slots: usize, h: f64) {
        if self.draw {
            chart(rect(PAD, self.y, self.inner(), h), values, slots, color, Some(&color.colorWithAlphaComponent(0.75)), 1.0);
        }
        self.y += h + 6.0;
    }
    /// Stats popup row: "Title:" left, value right; optional colour square first.
    fn row(&mut self, swatch: Option<&NSColor>, k: &str, v: &str, color: &NSColor) {
        if self.draw {
            let x = match swatch {
                Some(c) => {
                    fill_round(rect(PAD, self.y + 3.0, 11.0, 11.0), 2.5, c);
                    PAD + 18.0
                }
                None => PAD,
            };
            text(&format!("{k}:"), x, self.y, &font(12.5, W::Regular), &draw::label());
            text_right(v, self.right(), self.y, &font(12.5, W::Semibold), color);
        }
        self.y += 21.0;
    }
}

/// Shorten `s` with "…" until it fits `max` points.
fn fit(s: &str, f: &objc2_app_kit::NSFont, max: f64) -> String {
    let mut name = s.to_string();
    while text_width(&name, f) > max && name.chars().count() > 4 {
        let mut base = name.trim_end_matches('…').to_string();
        base.pop();
        name = format!("{}…", base.trim_end());
    }
    name
}

/// Column header of a process table: text, or a colour square (read / write).
enum Head<'a> {
    Text(&'a str),
    Swatch(Retained<NSColor>),
}

/// Stats "Top processes": app icon, name, value columns right-aligned (72 pt each).
fn proc_table(pp: &mut P, heads: &[Head], rows: &[(&str, Option<&str>, Vec<String>)]) {
    pp.csection("Top processes");
    let right = pp.right();
    let col = |i: usize| right - 72.0 * (heads.len() - 1 - i) as f64;
    if pp.draw {
        let f = font(11.0, W::Regular);
        text("Process", PAD + 22.0, pp.y, &f, &draw::tertiary());
        for (i, h) in heads.iter().enumerate() {
            match h {
                Head::Text(t) => text_right(t, col(i), pp.y, &f, &draw::tertiary()),
                Head::Swatch(c) => fill_round(rect(col(i) - 11.0, pp.y + 2.0, 11.0, 11.0), 3.0, c),
            }
        }
    }
    pp.gap(20.0);
    if rows.is_empty() {
        pp.note("Measuring…");
    }
    let f = font(12.0, W::Regular);
    let name_max = col(0) - 76.0 - PAD - 22.0;
    for (name, path, vals) in rows {
        if pp.draw {
            if let Some(path) = path {
                draw::image_in(&proc_icon(path), rect(PAD, pp.y, 15.0, 15.0));
            }
            text(&fit(name, &f, name_max), PAD + 22.0, pp.y, &f, &draw::label());
            for (i, v) in vals.iter().enumerate() {
                text_right(v, col(i), pp.y, &mono(11.5, W::Regular), &draw::label());
            }
        }
        pp.gap(20.0);
    }
}

/// "12.3 KB/s" -> ("12.3", "KB/s")
fn split_unit(s: &str) -> (String, String) {
    match s.rsplit_once(' ') {
        Some((v, u)) => (v.to_string(), u.to_string()),
        None => (s.to_string(), String::new()),
    }
}

thread_local! {
    static ICONS: std::cell::RefCell<std::collections::HashMap<String, Retained<NSImage>>> = Default::default();
}

/// App bundle icon for an executable path (or the generic executable icon).
fn proc_icon(path: &str) -> Retained<NSImage> {
    let key = match path.find(".app/") {
        Some(i) => path[..i + 4].to_string(),
        None => path.to_string(),
    };
    ICONS.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 64 {
            c.clear();
        }
        c.entry(key.clone()).or_insert_with(|| objc2_app_kit::NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(&key))).clone()
    })
}

/// Stats NetworkChartView: `top` series above the axis, `bottom` below, each
/// scaled to its own peak or as "Main chart scaling" says (`limit` for Fixed);
/// `reverse` swaps the halves ("Reverse order").
#[allow(clippy::too_many_arguments)]
fn mirrored(pp: &mut P, top: (&[f32], &NSColor), bottom: (&[f32], &NSColor), reverse: bool, slots: usize, bits: bool, scale: i32, limit: f64) {
    let (top, bottom) = if reverse { (bottom, top) } else { (top, bottom) };
    let h = 96.0;
    if pp.draw {
        let r = rect(PAD, pp.y, pp.inner(), h);
        let mid = r.origin.y + h / 2.0;
        let up_max = top.0.iter().fold(0.0f32, |a, b| a.max(*b));
        let down_max = bottom.0.iter().fold(0.0f32, |a, b| a.max(*b));
        for (v, sign, color) in [(top.0, -1.0, top.1), (bottom.0, 1.0, bottom.1)] {
            if v.len() < 2 {
                continue;
            }
            let n = slots.max(v.len()).max(2);
            let dx = r.size.width / (n - 1) as f64;
            let x0 = r.origin.x + r.size.width - dx * (v.len() - 1) as f64;
            let path = objc2_app_kit::NSBezierPath::bezierPath();
            path.moveToPoint(objc2_foundation::NSPoint::new(x0, mid));
            for (i, f) in scale_values(v, scale, limit, 256.0).iter().enumerate() {
                path.lineToPoint(objc2_foundation::NSPoint::new(x0 + dx * i as f64, mid + sign * *f as f64 * (h / 2.0 - 2.0)));
            }
            path.lineToPoint(objc2_foundation::NSPoint::new(r.origin.x + r.size.width, mid));
            path.closePath();
            color.colorWithAlphaComponent(0.55).setFill();
            path.fill();
            color.setStroke();
            path.setLineWidth(1.0);
            path.stroke();
        }
        fill_round(rect(PAD, mid - 0.5, pp.inner(), 1.0), 0.0, bottom.1);
        let f = font(10.0, W::Regular);
        let color = pp.text_color(draw::secondary);
        text(&format::rate(up_max as f64, bits), PAD, r.origin.y, &f, &color);
        text(&format::rate(down_max as f64, bits), PAD, r.origin.y + h - 13.0, &f, &color);
    }
    pp.y += h + 4.0;
}

fn network(pp: &mut P, st: &State, p: &Prefs, bits: bool) {
    let n = &st.net;
    let c = &st.conn;
    let (up_c, down_c) = (pc(p, "network.color_upload"), pc(p, "network.color_download"));
    let ink = pp.text_color(NSColor::textColor);
    pp.title("Network");

    // Speeds (left) and internet status (right).
    if pp.draw && !pp.speed_test_running {
        for (i, (rate, label, sym, color)) in [
            (n.tx_rate, "Upload", "arrow.up", up_c.clone()),
            (n.rx_rate, "Download", "arrow.down", down_c.clone()),
        ]
        .into_iter()
        .enumerate()
        {
            let y = pp.y + i as f64 * 50.0;
            fill_round(rect(PAD, y + 2.0, 30.0, 30.0), 7.0, &color.colorWithAlphaComponent(0.18));
            draw::symbol(sym, rect(PAD + 8.0, y + 10.0, 14.0, 14.0), &color);
            let (v, u) = split_unit(&format::rate(rate, bits));
            let w = text(&v, PAD + 40.0, y - 4.0, &mono(22.0, W::Semibold), &ink);
            text(&u, PAD + 42.0 + w, y + 6.0, &font(11.0, W::Semibold), &ink);
            text(label, PAD + 40.0, y + 22.0, &font(11.0, W::Regular), &ink);
        }
        let x = PAD + 152.0;
        let fmt_ms = |v: Option<f64>| v.map(|v| format!("{v:.2} ms")).unwrap_or_else(|| "—".into());
        let check_connection = p.on("network.check");
        let status = if !check_connection {
            "Check off"
        } else if !c.probed {
            "Checking…"
        } else if c.online {
            "Online"
        } else {
            "Offline"
        };
        let status_icon_color = if check_connection && c.probed && !c.online { NSColor::systemRedColor() } else { draw::secondary() };
        for (i, (sym, value, caption, icon_color)) in [
            ("globe", status.to_string(), "Internet connection", status_icon_color),
            ("timer", fmt_ms(c.latency_ms), "Latency", draw::secondary()),
            ("waveform.path.ecg", fmt_ms(c.jitter_ms), "Jitter", draw::secondary()),
        ]
        .into_iter()
        .enumerate()
        {
            let y = pp.y - 4.0 + i as f64 * 34.0;
            draw::symbol(sym, rect(x, y + 5.0, 16.0, 16.0), &icon_color);
            text(&value, x + 24.0, y, &font(12.5, W::Semibold), &ink);
            text(caption, x + 24.0, y + 16.0, &font(9.5, W::Regular), &ink);
        }
    }
    pp.gap(NETWORK_SUMMARY_HEIGHT);
    if pp.speed_test {
        pp.gap(SpeedTest::HEIGHT);
    }

    pp.csection("Usage history");
    let n_slots = hist_n(p, "network");
    let (tx, rx) = (st.h.net_tx.tail(n_slots), st.h.net_rx.tail(n_slots));
    // Stats SizeUnit.toBytes: decimal units.
    let limit = p.get("network.chart_fixed").max(1) as f64 * 1000f64.powi(p.get("network.chart_fixed_unit").clamp(0, 4));
    mirrored(pp, (&tx, &up_c), (&rx, &down_c), p.on("network.reverse"), n_slots, bits, p.get("network.chart_scale"), limit);

    if p.on("network.check") {
        pp.csection("Connectivity history");
        let (cols, rows, gap) = (30usize, 3usize, 2.0);
        let cell = (pp.inner() - gap * (cols - 1) as f64) / cols as f64;
        if pp.draw {
            let hist: Vec<bool> = c.history.iter().copied().collect();
            for i in 0..cols * rows {
                let x = PAD + (i % cols) as f64 * (cell + gap);
                let y = pp.y + (i / cols) as f64 * (cell + gap);
                let color = match hist.get(i) {
                    Some(true) => NSColor::systemGreenColor(),
                    Some(false) => NSColor::systemRedColor(),
                    None => draw::track(),
                };
                fill_round(rect(x, y, cell, cell), 1.5, &color);
            }
        }
        pp.gap(rows as f64 * (cell + gap) + 4.0);
    }

    pp.csection("Details");
    for (label, v, color) in [("Total upload", n.tx_total, up_c.clone()), ("Total download", n.rx_total, down_c.clone())] {
        if pp.draw {
            fill_round(rect(PAD, pp.y + 3.0, 10.0, 10.0), 2.5, &color);
            text(label, PAD + 16.0, pp.y, &font(12.0, W::Regular), &ink);
            text_right(&format::bytes(v), pp.right(), pp.y, &mono(12.0, W::Semibold), &ink);
        }
        pp.gap(20.0);
    }

    pp.csection("Interface");
    match &n.wifi {
        Some(w) => {
            let name = w.ssid.clone().unwrap_or_else(|| format!("{} · ch {}", w.band_ghz, w.channel));
            pp.kv("Network", &format!("{name} ({})", w.rssi));
        }
        None => pp.kv_opt("Network", (!n.kind.is_empty()).then(|| n.kind.to_string())),
    }
    pp.kv_opt("Interface", n.iface.as_ref().map(|i| if n.kind.is_empty() { i.clone() } else { format!("{} ({i})", n.kind) }));
    pp.kv("Status", if n.link_up { "Up" } else { "Down" });
    pp.kv_opt("Physical address", n.mac.clone());
    if n.active.len() > 1 {
        pp.kv("Active interfaces", &n.active.join(", "));
    }

    pp.csection("Address");
    pp.kv_opt("Local IP", n.ip.clone());
    if !p.on("network.publicip") {
        pp.kv("Public IP", "Off in Settings");
    } else {
        match &c.public_ip {
            Some(ip) => pp.kv(
                "Public IP",
                &match &c.country {
                    Some(cc) if p.on("network.countrycode") => format!("{ip} ({cc})"),
                    Some(cc) => format!("{ip} {}", crate::collect::netextra::flag(cc)),
                    None => ip.clone(),
                },
            ),
            None => pp.kv("Public IP", if c.online { "Checking…" } else { "Not available" }),
        }
    }

    let top = p.get("network.top").max(0) as usize;
    if top > 0 {
        pp.csection("Top processes");
        let (c1, c2) = (pp.right() - 72.0, pp.right());
        if pp.draw {
            text("Process", PAD + 22.0, pp.y, &font(11.0, W::Regular), &ink);
            fill_round(rect(c1 - 11.0, pp.y + 2.0, 11.0, 11.0), 3.0, &down_c);
            fill_round(rect(c2 - 11.0, pp.y + 2.0, 11.0, 11.0), 3.0, &up_c);
        }
        pp.gap(20.0);
        if st.netprocs.is_empty() {
            pp.note(if pp.draw { "Measuring…" } else { "" });
        }
        let f = font(12.0, W::Regular);
        for pr in st.netprocs.iter().take(top) {
            if pp.draw {
                if let Some(path) = &pr.path {
                    draw::image_in(&proc_icon(path), rect(PAD, pp.y, 15.0, 15.0));
                }
                let mut name = pr.name.clone();
                while text_width(&name, &f) > c1 - 70.0 - PAD - 22.0 && name.chars().count() > 4 {
                    let mut base = name.trim_end_matches('…').to_string();
                    base.pop();
                    name = format!("{}…", base.trim_end());
                }
                text(&name, PAD + 22.0, pp.y, &f, &ink);
                text_right(&format::rate(pr.rx_rate, bits), c1, pp.y, &mono(11.5, W::Regular), &ink);
                text_right(&format::rate(pr.tx_rate, bits), c2, pp.y, &mono(11.5, W::Regular), &ink);
            }
            pp.gap(20.0);
        }
    }
}

/// `s` centred horizontally on `cx` and vertically in the band `top..top + h`.
fn text_mid(s: &str, cx: f64, top: f64, h: f64, f: &objc2_app_kit::NSFont, color: &NSColor) {
    draw::text_center(s, cx, top + (h - (f.ascender() - f.descender())) / 2.0, f, color);
}

/// Stats Clock popup: month calendar (optional week numbers), then one card per
/// clock shown in the popup (Modules/Clock/popup.swift).
fn clock_popup(pp: &mut P, p: &Prefs) {
    use crate::clock;
    pp.title("Clock");
    if p.on("clock.calendar") {
        // Stats CalendarView: month title row, weekday header, 6 weeks; today in a red disc.
        let weeks_col = p.on("clock.weeknumbers");
        let (y, m, d) = clock::today();
        let grid = clock::month_grid(y, m, clock::first_weekday());
        let off = weeks_col as usize;
        let cw = pp.inner() / (7 + off) as f64;
        let ch = 30.0;
        let cx = |i: usize| PAD + (i + off) as f64 * cw + cw / 2.0;
        if pp.draw {
            let f = font(16.0, W::Semibold);
            text(&format!("{} {y}", clock::month_name(m)), PAD, pp.y + (ch - (f.ascender() - f.descender())) / 2.0, &f, &draw::label());
        }
        pp.gap(ch + 6.0);
        let border = |pp: &P| {
            if pp.draw && weeks_col {
                fill_round(rect(PAD + cw - 0.5, pp.y, 0.5, ch), 0.0, &NSColor::separatorColor());
            }
        };
        if pp.draw {
            let f = font(10.0, W::Regular);
            for (i, s) in clock::weekday_symbols().iter().enumerate() {
                text_mid(s, cx(i), pp.y, ch, &f, &draw::secondary());
            }
        }
        border(pp);
        pp.gap(ch);
        for week in &grid {
            if pp.draw {
                if weeks_col {
                    let (wy, wm, wd) = week[0];
                    text_mid(&clock::week_of_year(wy, wm, wd).to_string(), PAD + cw / 2.0, pp.y, ch, &font(10.0, W::Medium), &draw::secondary());
                }
                for (i, &(dy, dm, dd)) in week.iter().enumerate() {
                    let today = (dy, dm, dd) == (y, m, d);
                    let color = if today {
                        let r = cw.min(ch) * 0.4;
                        fill_round(rect(cx(i) - r, pp.y + ch / 2.0 + 0.5 - r, 2.0 * r, 2.0 * r), r, &NSColor::systemRedColor());
                        NSColor::whiteColor()
                    } else if dm != m {
                        draw::tertiary()
                    } else {
                        draw::label()
                    };
                    text_mid(&dd.to_string(), cx(i), pp.y, ch, &font(12.0, if today { W::Semibold } else { W::Regular }), &color);
                }
            }
            border(pp);
            pp.gap(ch);
        }
        pp.gap(8.0);
    }
    let list: Vec<_> = clock::list(p).into_iter().filter(|c| c.popup).collect();
    if list.is_empty() {
        return;
    }
    pp.csection("Clocks");
    let now = clock::now_unix();
    let local = clock::zone_offset("local", now);
    for c in &list {
        // Stats ClockView: 50 pt card, 8 pt insets, 34 pt analog face, name over
        // time on the left, GMT offset over weekday (and day difference) on the right.
        if pp.draw {
            let (top, right) = (pp.y, pp.right());
            fill_round(rect(PAD, top, pp.inner(), 50.0), 6.0, &NSColor::labelColor().colorWithAlphaComponent(0.05));
            let offset = clock::zone_offset(&c.tz, now);
            let (cxf, cyf, r) = (PAD + 8.0 + 17.0, top + 25.0, 17.0);
            let face = objc2_app_kit::NSBezierPath::bezierPathWithOvalInRect(rect(cxf - r + 0.5, cyf - r + 0.5, 2.0 * r - 1.0, 2.0 * r - 1.0));
            NSColor::controlBackgroundColor().setFill();
            face.fill();
            draw::tertiary().setStroke();
            face.setLineWidth(1.0);
            face.stroke();
            let (h, mi, s) = clock::hms(now, offset);
            let hand = |deg: f64, len: f64, width: f64, color: Retained<NSColor>| {
                let a = deg.to_radians();
                let path = objc2_app_kit::NSBezierPath::bezierPath();
                path.moveToPoint(objc2_foundation::NSPoint::new(cxf, cyf));
                path.lineToPoint(objc2_foundation::NSPoint::new(cxf + len * a.sin(), cyf - len * a.cos()));
                path.setLineWidth(width);
                path.setLineCapStyle(objc2_app_kit::NSLineCapStyle::Round);
                color.setStroke();
                path.stroke();
            };
            hand(h as f64 * 30.0 + mi as f64 * 0.5, r - 4.0, 2.0, NSColor::labelColor());
            hand(mi as f64 * 6.0, r - 2.0, 2.0, NSColor::secondaryLabelColor());
            hand(s as f64 * 6.0, r - 1.0, 1.0, NSColor::systemRedColor());
            fill_round(rect(cxf - 1.5, cyf - 1.5, 3.0, 3.0), 1.5, &NSColor::controlBackgroundColor());

            let small = font(11.0, W::Medium);
            let tz = clock::gmt_label(offset);
            let date = (c.tz != "local").then(|| {
                let diff = clock::day_diff(now, offset, local);
                let day = clock::format_at("EEE", &c.tz, "gregorian", now);
                if diff == 0 { day } else { format!("{day} · {diff:+}") }
            });
            let right_w = text_width(&tz, &small).max(date.as_deref().map_or(0.0, |s| text_width(s, &font(11.0, W::Regular))));
            let x = PAD + 8.0 + 34.0 + 8.0;
            let max = right - 8.0 - right_w - 8.0 - x;
            let row = |i: f64| top + 8.0 + i * 18.0;
            text(&fit(&c.name, &small, max), x, row(0.0), &small, &draw::tertiary());
            let tf = font(13.0, W::Regular);
            text(&fit(&c.formatted(now), &tf, max), x, row(1.0) - 1.0, &tf, &draw::label());
            text_right(&tz, right - 8.0, row(0.0), &small, &draw::tertiary());
            if let Some(dt) = date {
                text_right(&dt, right - 8.0, row(1.0), &font(11.0, W::Regular), &draw::tertiary());
            }
        }
        pp.gap(58.0);
    }
}

fn content(pp: &mut P, m: Module, st: &State, p: &Prefs) {
    let fahrenheit = p.get("sensors.unit") == 1;
    let bits = p.get("network.units") == 1;
    let t = |c: f64| format::temp(c, fahrenheit);
    match m {
        Module::Cpu => {
            // Stats Modules/CPU/popup.swift: dashboard, usage history + per-core
            // columns, details, average load, top processes.
            let c = &st.cpu;
            let (sys_c, user_c, idle_c) = (pc(p, "cpu.color_system"), pc(p, "cpu.color_user"), pc(p, "cpu.color_idle"));
            let (e_c, p_c) = (pc(p, "cpu.color_ecores"), pc(p, "cpu.color_pcores"));
            pp.title("CPU");
            pp.dashboard(
                c.total as f64,
                &[(c.system as f64, sys_c.clone()), (c.user as f64, user_c.clone())],
                &idle_c,
                &[
                    ("thermometer.variable", st.cpu_temp().map(t).unwrap_or_else(|| "n/a".into()), "Temperature"),
                    ("waveform.path.ecg", "n/a".into(), "Frequency"),
                    ("clock", super::settings::uptime_text(), "Uptime"),
                ],
            );
            pp.csection("Usage history");
            let n = hist_n(p, "cpu");
            let v = scale_values(&st.h.cpu.tail(n), p.get("cpu.chart_scale"), p.get("cpu.chart_fixed").clamp(1, 100) as f64 / 100.0, 0.01);
            pp.area(&v, &pc(p, "cpu.chart_color"), n, 70.0);
            let typed = st.hw.perf.len() == c.cores.len() && !st.hw.perf.is_empty();
            let bars: Vec<_> = c
                .cores
                .iter()
                .enumerate()
                .map(|(i, v)| (*v, if !typed { NSColor::systemBlueColor() } else if st.hw.perf[i] { p_c.clone() } else { e_c.clone() }))
                .collect();
            pp.columns(&bars);
            pp.csection("Details");
            pp.row(Some(&sys_c), "System", &format::pct(c.system), &draw::label());
            pp.row(Some(&user_c), "User", &format::pct(c.user), &draw::label());
            pp.row(Some(&idle_c.colorWithAlphaComponent(0.5)), "Idle", &format::pct(1.0 - c.total), &draw::label());
            if let (true, Some(a)) = (typed && st.hw.e_cores() > 0, c.e_avg) {
                pp.row(Some(&e_c), "Efficiency cores", &format::pct(a), &draw::label());
            }
            if let (true, Some(a)) = (typed && st.hw.p_cores() > 0, c.p_avg) {
                pp.row(Some(&p_c), "Performance cores", &format::pct(a), &draw::label());
            }
            pp.csection("Average load");
            pp.blocks(&[
                (format!("{:.2}", c.load[0]), "1 minute"),
                (format!("{:.2}", c.load[1]), "5 minutes"),
                (format!("{:.2}", c.load[2]), "15 minutes"),
            ]);
            let n = p.get("cpu.top").max(0) as usize;
            if n > 0 {
                let rows: Vec<_> = st.procs.top_cpu.iter().take(n).map(|x| (x.name.as_str(), x.path.as_deref(), vec![format!("{:.1}%", x.cpu)])).collect();
                proc_table(pp, &[Head::Text("Usage")], &rows);
            }
        }
        Module::Gpu => {
            let g = &st.gpu;
            pp.header("GPU", &g.name);
            if !g.available {
                pp.note("No GPU statistics exposed by this Mac.");
                return;
            }
            pp.big(&format::pct(g.util), usage_level(g.util), "Device utilization");
            pp.chart(&[(st.h.gpu.tail(slots(p)), draw::level_color(usage_level(g.util)))], slots(p), 54.0);
            pp.section("Details");
            pp.kv_opt("Renderer", g.renderer.map(format::pct));
            pp.kv_opt("Tiler", g.tiler.map(format::pct));
            pp.kv_opt("Memory in use", g.mem_used.map(format::bytes));
            pp.kv_opt("Cores", g.cores.map(|c| c.to_string()));
            pp.kv_opt("Temperature", st.sensors.avg(Group::Gpu).map(t));
            pp.kv_opt("Frequency", None);
            pp.kv_opt("Power", None);
        }
        Module::Memory => {
            // Stats Modules/RAM/popup.swift: dashboard, usage history, details, top processes.
            let mm = &st.mem;
            let tot = mm.total.max(1) as f64;
            let (app_c, wired_c, comp_c, free_c) =
                (pc(p, "memory.color_app"), pc(p, "memory.color_wired"), pc(p, "memory.color_compressed"), pc(p, "memory.color_free"));
            let segs = [
                (mm.app as f64 / tot, app_c.clone()),
                (mm.wired as f64 / tot, wired_c.clone()),
                (mm.compressed as f64 / tot, comp_c.clone()),
            ];
            pp.title("RAM");
            pp.dashboard(
                mm.used as f64 / tot,
                &segs,
                &free_c,
                &[
                    ("memorychip", format::mem_size(mm.used), "Usage"),
                    ("waveform.path.ecg", format::pct(mm.pressure), "Memory pressure"),
                    ("clock", format::mem_size(mm.swap_used), "SWAP"),
                ],
            );
            pp.csection("Usage history");
            let n = hist_n(p, "memory");
            let v = scale_values(&st.h.mem.tail(n), p.get("memory.chart_scale"), p.get("memory.chart_fixed").clamp(1, 100) as f64 / 100.0, 0.01);
            pp.area(&v, &pc(p, "memory.chart_color"), n, 70.0);
            pp.csection("Details");
            pp.row(None, "Used", &format::mem_size(mm.used), &draw::label());
            if pp.draw {
                draw::seg_bar(rect(PAD, pp.y, pp.inner(), 10.0), &segs, &free_c.colorWithAlphaComponent(0.5));
            }
            pp.gap(18.0);
            pp.row(Some(&app_c), "App", &format::mem_size(mm.app), &draw::label());
            pp.row(Some(&wired_c), "Wired", &format::mem_size(mm.wired), &draw::label());
            pp.row(Some(&comp_c), "Compressed", &format::mem_size(mm.compressed), &draw::label());
            pp.row(Some(&free_c.colorWithAlphaComponent(0.5)), "Free", &format::mem_size(mm.free), &draw::label());
            let (lvl, name) = match mm.pressure_level {
                4 => (Level::Critical, "Critical"),
                2 => (Level::Elevated, "Warning"),
                _ => (Level::Normal, "Normal"),
            };
            pp.row(None, "Memory pressure", name, &draw::level_color(lvl));
            let n = p.get("memory.top").max(0) as usize;
            if n > 0 {
                let rows: Vec<_> = st.procs.top_mem.iter().take(n).map(|x| (x.name.as_str(), x.path.as_deref(), vec![format::mem_size(x.mem)])).collect();
                proc_table(pp, &[Head::Text("Usage")], &rows);
            }
        }
        Module::Network => network(pp, st, p, bits),
        Module::Clock => clock_popup(pp, p),
        Module::Storage => {
            // Stats Modules/Disk/popup.swift: dashboard, usage history, details, top processes.
            let d = &st.disk;
            pp.title("Disk");
            let Some(v) = d.volumes.first() else {
                pp.note("No volumes found.");
                return;
            };
            let used = v.total.saturating_sub(v.available);
            let frac = used as f64 / v.total.max(1) as f64;
            let (main_c, read_c, write_c) = (pc(p, "storage.color_main"), pc(p, "storage.color_read"), pc(p, "storage.color_write"));
            pp.dashboard(
                frac,
                &[(frac, main_c.clone())],
                &NSColor::systemGrayColor(),
                &[
                    ("circle", format::disk_size(v.available), "Free"),
                    ("circle.fill", format::disk_size(used), "Used"),
                    ("arrow.up", format::rate(d.write_rate, false), "Write"),
                    ("arrow.down", format::rate(d.read_rate, false), "Read"),
                ],
            );
            pp.csection("Usage history");
            let n_slots = hist_n(p, "storage");
            let (w, r) = (st.h.disk_w.tail(n_slots), st.h.disk_r.tail(n_slots));
            mirrored(pp, (&w, &write_c), (&r, &read_c), p.on("storage.reverse"), n_slots, false, SCALE_NONE, 1.0);
            pp.csection("Details");
            let na = |pp: &mut P, k: &str, v: Option<String>| match v {
                Some(v) => pp.row(None, k, &v, &draw::label()),
                None => pp.row(None, k, "Unavailable", &draw::tertiary()),
            };
            na(pp, "Total read", Some(format::mem_size(d.read_total)));
            na(pp, "Total written", Some(format::mem_size(d.write_total)));
            let temp = d.smart.map(|s| s.temperature as f64).or_else(|| st.sensors.avg(Group::Storage));
            na(pp, "Temperature", temp.map(t));
            na(pp, "Health", d.smart.map(|s| format!("{}%", s.life)));
            let others: Vec<_> = d.volumes[1..].iter().filter(|v| !v.removable || p.on("storage.removable")).collect();
            if !others.is_empty() {
                pp.csection("Disks");
                for v in others {
                    let used = v.total.saturating_sub(v.available);
                    let f = used as f32 / v.total.max(1) as f32;
                    if pp.draw {
                        text(&v.name, PAD, pp.y, &font(12.0, W::Medium), &draw::label());
                        let kind = match (v.internal, v.removable) {
                            (true, _) => "Internal",
                            (false, true) => "External · removable",
                            (false, false) => "External",
                        };
                        let tag = format!("{kind}{}", if v.format.is_empty() { String::new() } else { format!(" · {}", v.format) });
                        text_right(&tag, pp.right(), pp.y + 1.0, &font(10.5, W::Regular), &draw::secondary());
                    }
                    pp.gap(18.0);
                    pp.bar_color(f, &main_c, 6.0);
                    pp.y -= 2.0;
                    pp.note(&format!("{} free of {}", format::disk_size(v.available), format::disk_size(v.total)));
                    pp.gap(4.0);
                }
            }
            let n = p.get("storage.top").max(0) as usize;
            if n > 0 {
                let rows: Vec<_> = st
                    .procs
                    .top_disk
                    .iter()
                    .take(n)
                    .map(|x| (x.name.as_str(), x.path.as_deref(), vec![format::rate(x.read, false), format::rate(x.write, false)]))
                    .collect();
                proc_table(pp, &[Head::Swatch(read_c.clone()), Head::Swatch(write_c.clone())], &rows);
            }
        }
        Module::Battery => {
            let b = &st.bat;
            if !st.hw.has_battery || !b.present {
                pp.header("Battery", "");
                pp.note("This Mac has no internal battery.");
                return;
            }
            let state = if b.charging {
                "Charging"
            } else if b.full {
                "Fully charged"
            } else if b.external {
                "Plugged in, not charging"
            } else {
                "On battery"
            };
            pp.header("Battery", state);
            let lvl = if !b.external && b.percent <= 10.0 { Level::Critical } else if !b.external && b.percent <= 20.0 { Level::Elevated } else { Level::Normal };
            let fmt = if p.get("battery.timeformat") == 1 { format::minutes_long } else { format::minutes };
            let remaining = b.minutes.map(|m| format!("{} {}", fmt(m), if b.charging { "until full" } else { "remaining" }));
            pp.big(&format!("{:.0}%", b.percent), lvl, remaining.as_deref().unwrap_or(""));
            pp.bar((b.percent / 100.0) as f32, lvl, 6.0);
            pp.section("Power");
            pp.kv_opt(
                if b.power_w.unwrap_or(0.0) >= 0.0 { "Charging power" } else { "Discharge power" },
                b.power_w.map(|w| format!("{:.1} W", w.abs())),
            );
            pp.kv_opt("Voltage", b.voltage.map(|v| format!("{v:.2} V")));
            pp.kv_opt("Current", b.amperage_ma.map(|a| format!("{:.0} mA", a)));
            if b.external {
                pp.kv_opt("Power adapter", match (&b.adapter_name, b.adapter_watts) {
                    (Some(n), _) => Some(n.clone()),
                    (None, Some(w)) => Some(format!("{w} W")),
                    _ => None,
                });
            }
            pp.section("Health");
            pp.kv_opt("Maximum capacity", b.health.map(|h| format!("{h:.0}%")));
            pp.kv_color(
                "Condition",
                match b.health {
                    Some(h) if h >= 80.0 => "Normal",
                    Some(_) => "Reduced capacity",
                    None => "Not available",
                },
                if b.health.is_some_and(|h| h < 80.0) { NSColor::systemOrangeColor() } else { draw::label() },
            );
            pp.kv_opt("Cycle count", b.cycles.map(|c| c.to_string()));
            pp.kv_opt("Design capacity", b.design_mah.map(|c| format!("{c} mAh")));
            pp.kv_opt("Temperature", st.battery_temp().map(t));
        }
        Module::Sensors => {
            let s = &st.sensors;
            pp.header("Sensors", st.hw.marketing.as_deref().unwrap_or(&st.hw.model));
            if !s.available {
                pp.note(if st.seq == 0 { "Reading sensors…" } else { "No readable sensors on this Mac." });
                return;
            }
            pp.section("Temperature");
            for g in [Group::Cpu, Group::Gpu, Group::Battery, Group::Storage] {
                if let (Some(a), Some(mx)) = (s.avg(g), s.max(g)) {
                    pp.kv_color(&format!("{} (avg · max)", g.title()), &format!("{} · {}", t(a), t(mx)), draw::level_color(draw::temp_level(mx)));
                }
            }
            if !s.power.is_empty() {
                pp.section("Power");
                for (l, v) in &s.power {
                    pp.kv(l, &format!("{v:.2} W"));
                }
            }
            if !s.voltage.is_empty() || !s.current.is_empty() {
                pp.section("Voltage · current");
                for (l, v) in &s.voltage {
                    pp.kv(l, &format!("{v:.2} V"));
                }
                for (l, v) in &s.current {
                    pp.kv(l, &format!("{v:.2} A"));
                }
            }
            if s.fan_count > 0 && p.on("sensors.fans") {
                pp.section("Fans");
                for f in &s.fans {
                    let range = match (f.min, f.max) {
                        (Some(a), Some(b)) if b > 0.0 => format!("  ({:.0}–{:.0})", a, b),
                        _ => String::new(),
                    };
                    // Stats Fan.percentage: value / max speed.
                    let v = match f.max {
                        Some(mx) if p.get("sensors.popup_fanvalue") == 1 && mx > 1.0 => format!("{:.0}%", (100.0 * f.rpm / mx).floor()),
                        _ => format!("{:.0} rpm{range}", f.rpm),
                    };
                    pp.kv(&format!("Fan {}", f.id + 1), &v);
                }
            }
            // Stats "Show unknown sensors" (off by default).
            let unknown = p.on("sensors.unknown");
            let others: Vec<_> = s.temps.iter().filter(|x| unknown && x.group == Group::Other).collect();
            pp.section(&format!("All sensors · {}", s.temps.iter().filter(|x| unknown || x.group != Group::Other).count()));
            let mut shown = s.temps.iter().filter(|x| x.group != Group::Other).take(8).collect::<Vec<_>>();
            shown.extend(others.iter().take(4));
            for x in shown {
                pp.kv_color(&format!("{} {}", x.group.title(), x.key), &t(x.value), draw::secondary());
            }
        }
        Module::Bluetooth => {
            let b = &st.bt;
            pp.header("Bluetooth", "");
            if !b.sampled {
                pp.note("Looking for devices…");
                return;
            }
            if !b.available {
                pp.note("Bluetooth is not available.");
                return;
            }
            let connected: Vec<_> = b.devices.iter().filter(|d| d.connected).collect();
            pp.section(&format!("Connected · {}", connected.len()));
            if connected.is_empty() {
                pp.note("No connected devices.");
            }
            for d in connected {
                pp.kv_opt(&d.name, d.battery.map(|b| format!("{b}%")).or(Some("Connected".into())));
            }
            let other = b.devices.iter().filter(|d| !d.connected).count();
            if other > 0 {
                pp.note(&format!("{other} paired device{} not connected", if other == 1 { "" } else { "s" }));
            }
        }
    }
    let _ = MODULES;
}

fn footer(pp: &mut P, st: &State, p: &Prefs) {
    if !p.on("perf.diag") {
        return;
    }
    pp.gap(4.0);
    let s = format!("Veyra · {:.1}% CPU · {} memory", st.diag.app_cpu, format::bytes(st.diag.app_mem));
    pp.note(&s);
}

/// Lay out (and optionally draw) a popover panel; returns its height.
pub fn paint(m: Module, draw: bool) -> f64 {
    paint_w(m, draw, WIDTH, None)
}

fn paint_w(m: Module, draw: bool, w: f64, speed_test: Option<&SpeedTest>) -> f64 {
    let p = prefs::lock();
    let st = engine::state();
    let text_color_override = (draw && m == Module::Network).then(NSColor::textColor);
    let mut pp = P { y: TOP, draw, w, speed_test: speed_test.is_some(), speed_test_running: speed_test.is_some_and(SpeedTest::is_running), text_color_override };
    content(&mut pp, m, &st, &p);
    footer(&mut pp, &st, &p);
    pp.y + 8.0
}

pub struct PanelIvars {
    kind: Cell<usize>,
    width: Cell<f64>,
    speed_test: Option<Rc<SpeedTest>>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "PBPanelView"]
    #[ivars = PanelIvars]
    pub struct PanelView;

    impl PanelView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _r: NSRect) {
            let kind = self.kind();
            let speed_test = self.ivars().speed_test.as_deref();
            if kind == Module::Network && speed_test.is_some() {
                let appearances = NSArray::from_slice(unsafe { &[NSAppearanceNameDarkAqua, NSAppearanceNameAqua] });
                let appearance = NSAppearance::currentDrawingAppearance().bestMatchFromAppearancesWithNames(&appearances);
                let dark = appearance.as_deref() == Some(unsafe { NSAppearanceNameDarkAqua });
                let tint = if dark { NSColor::blackColor().colorWithAlphaComponent(0.58) } else { NSColor::whiteColor().colorWithAlphaComponent(0.68) };
                fill_round(self.bounds(), 16.0, &tint);
            }
            paint_w(kind, true, self.ivars().width.get(), speed_test);
        }
    }
);

impl PanelView {
    pub fn new(mtm: MainThreadMarker, target: &AnyObject, buttons: bool) -> Retained<Self> {
        let speed_test = buttons.then(|| {
            let frame = rect(PAD, TOP + TITLE_HEIGHT, WIDTH - 2.0 * PAD, NETWORK_SUMMARY_HEIGHT + SpeedTest::HEIGHT);
            SpeedTest::new(mtm, target, frame)
        });
        let this = Self::alloc(mtm).set_ivars(PanelIvars { kind: Cell::new(0), width: Cell::new(WIDTH), speed_test });
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, WIDTH, 300.0)] };
        if buttons {
            let add = |symbol: &str, tip: &str, action: Sel, x: f64| {
                let Some(img) = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(symbol), Some(&NSString::from_str(tip))) else { return };
                let b = unsafe { NSButton::buttonWithImage_target_action(&img, Some(target), Some(action), mtm) };
                b.setBordered(false);
                b.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
                b.setToolTip(Some(&NSString::from_str(tip)));
                b.setFrame(rect(x, 12.0, 20.0, 20.0));
                this.addSubview(&b);
            };
            add("gearshape", "Settings…", sel!(openSettings:), WIDTH - PAD - 46.0);
            add("power", "Quit Veyra", sel!(quitApp:), WIDTH - PAD - 20.0);
        }
        if let Some(test) = &this.ivars().speed_test {
            this.addSubview(test.view());
            test.view().setHidden(this.kind() != Module::Network);
        }
        this
    }
    pub fn kind(&self) -> Module {
        MODULES[self.ivars().kind.get()]
    }
    pub fn set_kind(&self, m: Module) {
        self.ivars().kind.set(m.index());
        if let Some(test) = &self.ivars().speed_test {
            test.view().setHidden(m != Module::Network);
        }
    }
    pub fn toggle_speed_test(&self) {
        if let Some(test) = &self.ivars().speed_test {
            test.toggle();
        }
    }
    pub fn stop_speed_test(&self) {
        if let Some(test) = &self.ivars().speed_test {
            test.stop();
        }
    }
    pub fn height(&self) -> f64 {
        paint_w(self.kind(), false, self.ivars().width.get(), self.ivars().speed_test.as_deref())
    }
    /// Draw at `w` points wide and resize to the content height.
    pub fn fit_width(&self, w: f64) {
        self.ivars().width.set(w);
        self.setFrameSize(objc2_foundation::NSSize::new(w, self.height()));
        self.setNeedsDisplay(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn close(a: &[f32], b: &[f32]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4)
    }
    #[test]
    fn chart_scaling_matches_stats() {
        // None: fractions as-is; values above 1 (rates) are divided by the peak.
        assert!(close(&scale_values(&[0.2, 0.5], SCALE_NONE, 1.0, 0.01), &[0.2, 0.5]));
        assert!(close(&scale_values(&[100.0, 400.0], SCALE_NONE, 1.0, 256.0), &[0.25, 1.0]));
        // Linear: relative to the peak.
        assert!(close(&scale_values(&[0.2, 0.4], 1, 1.0, 0.01), &[0.5, 1.0]));
        // Square: sqrt(v) / sqrt(max).
        assert!(close(&scale_values(&[0.04, 0.16], 2, 1.0, 0.01), &[0.5, 1.0]));
        // Cube.
        assert!(close(&scale_values(&[1.0, 8.0], 3, 1.0, 0.01), &[0.5, 1.0]));
        // Logarithmic: ln(v/zero) / ln(max/zero), clamped at 0.
        assert!(close(&scale_values(&[0.1, 1.0, 0.001], 4, 1.0, 0.01), &[0.5, 1.0, 0.0]));
        // Fixed: capped at the limit.
        assert!(close(&scale_values(&[0.25, 0.9], SCALE_FIXED, 0.5, 0.01), &[0.5, 1.0]));
        // All zero never divides by zero.
        assert!(close(&scale_values(&[0.0, 0.0], 1, 1.0, 0.01), &[0.0, 0.0]));
    }
}
