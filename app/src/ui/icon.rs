//! Original app icon, drawn with AppKit and exported as an .iconset
//! (`veyra --write-iconset <dir>`; the bundle script turns it into .icns).

use objc2::AnyThread;
use objc2_app_kit::{NSBezierPath, NSBitmapImageFileType, NSBitmapImageRep, NSColor, NSGradient, NSGraphicsContext, NSLineCapStyle, NSLineJoinStyle};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};
use std::path::Path;

fn r(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

/// Draw the icon into a `s`×`s` square (unflipped coordinates).
fn draw(s: f64) {
    let k = s / 1024.0;
    // Apple's icon grid: 824pt body centred in 1024, continuous-corner radius ≈ 185.
    let body = r(100.0 * k, 100.0 * k, 824.0 * k, 824.0 * k);
    let path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(body, 185.0 * k, 185.0 * k);
    let top = NSColor::colorWithSRGBRed_green_blue_alpha(0.19, 0.21, 0.25, 1.0);
    let bottom = NSColor::colorWithSRGBRed_green_blue_alpha(0.09, 0.10, 0.12, 1.0);
    if let Some(g) = NSGradient::initWithStartingColor_endingColor(NSGradient::alloc(), &top, &bottom) {
        g.drawInBezierPath_angle(&path, -90.0);
    }
    // Hairline rim.
    NSColor::colorWithWhite_alpha(1.0, 0.10).setStroke();
    path.setLineWidth(4.0 * k);
    path.stroke();

    // Three utilisation bars (left) and a pulse line (right).
    let bars = [(0.42, 0.33), (0.62, 0.33), (0.82, 0.33)];
    for (i, (h, _)) in bars.iter().enumerate() {
        let x = (230.0 + i as f64 * 92.0) * k;
        let track = r(x, 260.0 * k, 60.0 * k, 500.0 * k);
        NSColor::colorWithWhite_alpha(1.0, 0.10).setFill();
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(track, 30.0 * k, 30.0 * k).fill();
        let fill = r(x, 260.0 * k, 60.0 * k, 500.0 * k * h);
        NSColor::colorWithWhite_alpha(1.0, 0.92).setFill();
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(fill, 30.0 * k, 30.0 * k).fill();
    }
    let pts = [(520.0, 470.0), (590.0, 470.0), (630.0, 640.0), (690.0, 330.0), (740.0, 540.0), (800.0, 540.0)];
    let line = NSBezierPath::bezierPath();
    for (i, (x, y)) in pts.iter().enumerate() {
        let p = NSPoint::new(x * k, y * k);
        if i == 0 { line.moveToPoint(p) } else { line.lineToPoint(p) }
    }
    NSColor::colorWithWhite_alpha(1.0, 0.92).setStroke();
    line.setLineWidth(46.0 * k);
    line.setLineCapStyle(NSLineCapStyle::Round);
    line.setLineJoinStyle(NSLineJoinStyle::Round);
    line.stroke();
}

fn render(px: usize, out: &Path) {
    let rep = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            px as isize,
            px as isize,
            8,
            4,
            true,
            false,
            &NSString::from_str("NSCalibratedRGBColorSpace"),
            0,
            0,
        )
    }
    .expect("bitmap");
    let Some(ctx) = NSGraphicsContext::graphicsContextWithBitmapImageRep(&rep) else { return };
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&ctx));
    draw(px as f64);
    ctx.flushGraphics();
    NSGraphicsContext::restoreGraphicsState_class();
    if let Some(data) = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) } {
        let _ = std::fs::write(out, data.to_vec());
    }
}

pub fn write_iconset(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    for base in [16usize, 32, 128, 256, 512] {
        render(base, &dir.join(format!("icon_{base}x{base}.png")));
        render(base * 2, &dir.join(format!("icon_{base}x{base}@2x.png")));
    }
}
