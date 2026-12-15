//! Drawing primitives shared by menu bar glyphs and popover panels.
//! All coordinates are flipped (origin top-left).

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSBezierPath, NSColor, NSFont, NSFontAttributeName, NSFontWeightBold, NSFontWeightLight, NSFontWeightMedium, NSFontWeightRegular,
    NSFontWeightSemibold, NSForegroundColorAttributeName, NSStringDrawing,
};
use objc2_foundation::{NSAttributedStringKey, NSCopying, NSDictionary, NSPoint, NSRect, NSSize, NSString};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Normal,
    Elevated,
    Critical,
}

pub fn usage_level(f: f32) -> Level {
    if f >= 0.85 {
        Level::Critical
    } else if f >= 0.60 {
        Level::Elevated
    } else {
        Level::Normal
    }
}

pub fn temp_level(c: f64) -> Level {
    if c >= 90.0 {
        Level::Critical
    } else if c >= 70.0 {
        Level::Elevated
    } else {
        Level::Normal
    }
}

#[derive(Clone, Copy)]
pub enum W {
    Light,
    Regular,
    Medium,
    Semibold,
    Bold,
}

pub fn font(size: f64, w: W) -> Retained<NSFont> {
    NSFont::systemFontOfSize_weight(size, weight(w))
}

pub fn mono(size: f64, w: W) -> Retained<NSFont> {
    NSFont::monospacedDigitSystemFontOfSize_weight(size, weight(w))
}

fn weight(w: W) -> f64 {
    unsafe {
        match w {
            W::Light => NSFontWeightLight,
            W::Regular => NSFontWeightRegular,
            W::Medium => NSFontWeightMedium,
            W::Semibold => NSFontWeightSemibold,
            W::Bold => NSFontWeightBold,
        }
    }
}

fn attrs(font: &NSFont, color: &NSColor) -> Retained<NSDictionary<NSAttributedStringKey, AnyObject>> {
    let keys: [&NSAttributedStringKey; 2] = unsafe { [NSFontAttributeName, NSForegroundColorAttributeName] };
    let vals: [&AnyObject; 2] = [font.as_ref(), color.as_ref()];
    NSDictionary::from_slices(&keys, &vals)
}

pub fn text_width(s: &str, font: &NSFont) -> f64 {
    let d = attrs(font, &NSColor::blackColor());
    unsafe { NSString::from_str(s).sizeWithAttributes(Some(&d)) }.width
}

/// Draw text with its top-left at (x, y).
pub fn text(s: &str, x: f64, y: f64, font: &NSFont, color: &NSColor) -> f64 {
    let d = attrs(font, color);
    let ns = NSString::from_str(s);
    unsafe {
        let w = ns.sizeWithAttributes(Some(&d)).width;
        ns.drawAtPoint_withAttributes(NSPoint::new(x, y), Some(&d));
        w
    }
}

pub fn text_right(s: &str, right: f64, y: f64, font: &NSFont, color: &NSColor) {
    let w = text_width(s, font);
    text(s, right - w, y, font, color);
}

pub fn text_center(s: &str, cx: f64, y: f64, font: &NSFont, color: &NSColor) {
    let w = text_width(s, font);
    text(s, cx - w / 2.0, y, font, color);
}

pub fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

pub fn fill_round(r: NSRect, radius: f64, color: &NSColor) {
    color.setFill();
    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(r, radius, radius).fill();
}

pub fn stroke_round(r: NSRect, radius: f64, width: f64, color: &NSColor) {
    color.setStroke();
    let inset = rect(r.origin.x + width / 2.0, r.origin.y + width / 2.0, r.size.width - width, r.size.height - width);
    let p = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(inset, radius, radius);
    p.setLineWidth(width);
    p.stroke();
}

/// Filled pie slice. Degrees in flipped coordinates: -90 = top, increasing = clockwise on screen.
pub fn wedge(cx: f64, cy: f64, r: f64, from: f64, to: f64, color: &NSColor) {
    if to - from <= 0.0 {
        return;
    }
    let p = NSBezierPath::bezierPath();
    p.moveToPoint(NSPoint::new(cx, cy));
    p.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle_clockwise(NSPoint::new(cx, cy), r, from, to, false);
    p.closePath();
    color.setFill();
    p.fill();
}

/// Stats `PieChartView` ring: segments (fractions of the whole) clockwise from
/// the top, the rest of the circle in `rest`.
pub fn ring(cx: f64, cy: f64, r: f64, width: f64, segs: &[(f64, Retained<NSColor>)], rest: &NSColor) {
    let arc = |from: f64, to: f64, c: &NSColor| {
        let p = NSBezierPath::bezierPath();
        p.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle_clockwise(NSPoint::new(cx, cy), r, from, to, false);
        p.setLineWidth(width);
        c.setStroke();
        p.stroke();
    };
    arc(-90.0, 270.0, rest);
    let mut a = -90.0;
    for (f, c) in segs {
        let to = (a + 360.0 * f.clamp(0.0, 1.0)).min(270.0);
        if to > a {
            arc(a, to, c);
        }
        a = to;
    }
}

/// Horizontal stacked bar: segments left to right over `rest`, rounded ends.
pub fn seg_bar(r: NSRect, segs: &[(f64, Retained<NSColor>)], rest: &NSColor) {
    use objc2_app_kit::NSGraphicsContext;
    NSGraphicsContext::saveGraphicsState_class();
    let radius = r.size.height / 2.0;
    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(r, radius, radius).addClip();
    rest.setFill();
    NSBezierPath::fillRect(r);
    let mut x = r.origin.x;
    for (f, c) in segs {
        let w = r.size.width * f.clamp(0.0, 1.0);
        c.setFill();
        NSBezierPath::fillRect(rect(x, r.origin.y, w, r.size.height));
        x += w;
    }
    NSGraphicsContext::restoreGraphicsState_class();
}

/// Line chart of values in 0..1 filling `r`; newest sample at the right edge.
/// `slots` fixes the horizontal resolution so the chart scrolls instead of stretching.
pub fn chart(r: NSRect, values: &[f32], slots: usize, line: &NSColor, fill: Option<&NSColor>, width: f64) {
    if values.len() < 2 {
        return;
    }
    let slots = slots.max(values.len()).max(2);
    let dx = r.size.width / (slots - 1) as f64;
    let x0 = r.origin.x + r.size.width - dx * (values.len() - 1) as f64;
    let y_of = |v: f32| r.origin.y + r.size.height - (v.clamp(0.0, 1.0) as f64) * (r.size.height - width) - width / 2.0;
    let path = NSBezierPath::bezierPath();
    for (i, v) in values.iter().enumerate() {
        let p = NSPoint::new(x0 + dx * i as f64, y_of(*v));
        if i == 0 {
            path.moveToPoint(p);
        } else {
            path.lineToPoint(p);
        }
    }
    if let Some(f) = fill {
        let area = path.copy();
        area.lineToPoint(NSPoint::new(r.origin.x + r.size.width, r.origin.y + r.size.height));
        area.lineToPoint(NSPoint::new(x0, r.origin.y + r.size.height));
        area.closePath();
        f.setFill();
        area.fill();
    }
    line.setStroke();
    path.setLineWidth(width);
    path.setLineJoinStyle(objc2_app_kit::NSLineJoinStyle::Round);
    path.stroke();
}

thread_local! {
    static INK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `f` with every neutral text color drawn as full-contrast `textColor`
/// (white in Dark Mode, black in Light Mode), as popover panels use on glass.
pub fn with_ink<R>(on: bool, f: impl FnOnce() -> R) -> R {
    let old = INK.replace(on);
    let r = f();
    INK.set(old);
    r
}
fn neutral(color: fn() -> Retained<NSColor>) -> Retained<NSColor> {
    if INK.get() { NSColor::textColor() } else { color() }
}
pub fn label() -> Retained<NSColor> {
    neutral(NSColor::labelColor)
}
pub fn secondary() -> Retained<NSColor> {
    neutral(NSColor::secondaryLabelColor)
}
pub fn tertiary() -> Retained<NSColor> {
    neutral(NSColor::tertiaryLabelColor)
}
pub fn track() -> Retained<NSColor> {
    NSColor::quaternaryLabelColor()
}
pub fn level_color(l: Level) -> Retained<NSColor> {
    match l {
        Level::Normal => NSColor::labelColor(),
        Level::Elevated => NSColor::systemOrangeColor(),
        Level::Critical => NSColor::systemRedColor(),
    }
}
/// Bar/fill colour: normal usage is a calm green, then orange, then red.
pub fn level_fill(l: Level) -> Retained<NSColor> {
    match l {
        Level::Normal => NSColor::systemGreenColor(),
        Level::Elevated => NSColor::systemOrangeColor(),
        Level::Critical => NSColor::systemRedColor(),
    }
}

/// Draw an image aspect-fit and centred in `r` (flipped view coordinates).
pub fn image_in(img: &objc2_app_kit::NSImage, r: NSRect) {
    let s = img.size();
    if s.width <= 0.0 || s.height <= 0.0 {
        return;
    }
    let k = (r.size.width / s.width).min(r.size.height / s.height);
    let (w, h) = (s.width * k, s.height * k);
    let dst = rect(r.origin.x + (r.size.width - w) / 2.0, r.origin.y + (r.size.height - h) / 2.0, w, h);
    unsafe {
        img.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
            dst,
            NSRect::ZERO,
            objc2_app_kit::NSCompositingOperation::SourceOver,
            1.0,
            true,
            None,
        )
    };
}

/// SF Symbol in one colour, aspect-fit in `r`.
pub fn symbol(name: &str, r: NSRect, color: &NSColor) {
    use objc2_app_kit::{NSImage, NSImageSymbolConfiguration};
    let Some(img) = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), None) else { return };
    let cfg = NSImageSymbolConfiguration::configurationWithPointSize_weight(r.size.height, unsafe { NSFontWeightRegular })
        .configurationByApplyingConfiguration(&NSImageSymbolConfiguration::configurationWithPaletteColors(&objc2_foundation::NSArray::from_slice(&[color])));
    if let Some(img) = img.imageWithSymbolConfiguration(&cfg) {
        image_in(&img, r);
    }
}

/// Size of an SF Symbol rendered at `pt` points (None if the symbol is missing).
pub fn symbol_size(name: &str, pt: f64) -> Option<NSSize> {
    use objc2_app_kit::{NSImage, NSImageSymbolConfiguration};
    let img = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), None)?;
    let cfg = NSImageSymbolConfiguration::configurationWithPointSize_weight(pt, unsafe { NSFontWeightRegular });
    img.imageWithSymbolConfiguration(&cfg).map(|i| i.size())
}
