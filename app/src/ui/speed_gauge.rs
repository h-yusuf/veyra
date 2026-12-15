//! The Network popover's live speedometer.

use super::draw::{fill_round, font, mono, rect, text, text_center, W};
use objc2::rc::Retained;
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSAccessibility, NSBezierPath, NSColor, NSLineCapStyle, NSView};
use objc2_foundation::{NSPoint, NSRect, NSString};
use std::cell::Cell;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Direction {
    Download,
    Upload,
}

impl Direction {
    fn label(self) -> &'static str {
        match self {
            Self::Download => "Download",
            Self::Upload => "Upload",
        }
    }

    fn color(self) -> Retained<NSColor> {
        match self {
            Self::Download => NSColor::systemBlueColor(),
            Self::Upload => NSColor::systemRedColor(),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Reading {
    pub direction: Direction,
    pub mbps: f64,
}

const SPEED_SCALES: [f64; 10] = [10.0, 25.0, 50.0, 100.0, 250.0, 500.0, 1_000.0, 2_500.0, 5_000.0, 10_000.0];

pub(super) struct GaugeIvars {
    reading: Cell<Option<Reading>>,
    ceiling: Cell<f64>,
    displayed_mbps: Cell<f64>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "PBSpeedGauge"]
    #[ivars = GaugeIvars]
    pub(super) struct SpeedGauge;

    impl SpeedGauge {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let ink = NSColor::textColor();
            let center = NSPoint::new(75.0, 63.0);
            let radius = 47.0;
            let s = self.ivars();
            let display = s.displayed_mbps.get();
            let needle = (display / s.ceiling.get()).clamp(0.0, 1.0);
            arc(center, radius, 1.0, &ink.colorWithAlphaComponent(0.23));

            let reading = s.reading.get();
            if let Some(reading) = reading {
                arc(center, radius, needle, &reading.direction.color());
            }
            let ticks = NSBezierPath::bezierPath();
            for i in 0..=6 {
                let fraction = i as f64 / 6.0;
                ticks.moveToPoint(point(center, radius - 7.0, fraction));
                ticks.lineToPoint(point(center, radius - 11.0, fraction));
            }
            ink.colorWithAlphaComponent(0.7).setStroke();
            ticks.stroke();

            let pointer = NSBezierPath::bezierPath();
            pointer.moveToPoint(center);
            pointer.lineToPoint(point(center, radius - 14.0, needle));
            pointer.setLineWidth(2.0);
            pointer.setLineCapStyle(NSLineCapStyle::Round);
            ink.setStroke();
            pointer.stroke();
            fill_round(rect(center.x - 3.0, center.y - 3.0, 6.0, 6.0), 3.0, &ink);

            let small = font(10.0, W::Medium);
            text_center("0", center.x - 50.0, 84.0, &small, &ink);
            text_center(&format!("{:.0}", s.ceiling.get()), center.x + 50.0, 84.0, &small, &ink);
            let (phase, value) = reading.map_or(("Connecting…", "—".into()), |r| {
                let precision = usize::from(display < 1_000.0);
                (r.direction.label(), format!("{:.*}", precision, display))
            });
            text(phase, 151.0, 15.0, &font(12.0, W::Semibold), &ink);
            text(&value, 151.0, 32.0, &mono(29.0, W::Semibold), &ink);
            text("Mbps", 151.0, 70.0, &font(11.0, W::Regular), &ink);
        }
    }
);

impl SpeedGauge {
    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(GaugeIvars { reading: Cell::new(None), ceiling: Cell::new(100.0), displayed_mbps: Cell::new(0.0) });
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        this.setAccessibilityElement(true);
        this.setHidden(true);
        this
    }

    pub fn reset(&self) {
        self.ivars().reading.set(None);
        self.ivars().ceiling.set(100.0);
        self.ivars().displayed_mbps.set(0.0);
        self.setAccessibilityLabel(Some(&NSString::from_str("Speed test connecting")));
        self.setNeedsDisplay(true);
    }

    pub fn update(&self, reading: Reading) {
        let s = self.ivars();
        let previous = s.reading.replace(Some(reading));
        let changed_direction = previous.is_none_or(|last| last.direction != reading.direction);
        if changed_direction {
            s.displayed_mbps.set(reading.mbps);
        }
        if changed_direction || reading.mbps > s.ceiling.get() {
            s.ceiling.set(SPEED_SCALES.into_iter().find(|&scale| scale >= reading.mbps).unwrap_or_else(|| reading.mbps.ceil()));
        }
        self.setAccessibilityLabel(Some(&NSString::from_str(&format!("{} {:.1} megabits per second", reading.direction.label(), reading.mbps))));
        self.setNeedsDisplay(true);
    }

    pub fn animate(&self) {
        let s = self.ivars();
        let Some(reading) = s.reading.get() else { return };
        let old = s.displayed_mbps.get();
        let delta = reading.mbps - old;
        if delta.abs() > 0.0 {
            s.displayed_mbps.set(if delta.abs() < 0.05 { reading.mbps } else { old + delta * 0.3 });
            self.setNeedsDisplay(true);
        }
    }
}

fn point(center: NSPoint, radius: f64, fraction: f64) -> NSPoint {
    let angle = (150.0 + 240.0 * fraction).to_radians();
    NSPoint::new(center.x + radius * angle.cos(), center.y + radius * angle.sin())
}

fn arc(center: NSPoint, radius: f64, fraction: f64, color: &NSColor) {
    if fraction <= 0.0 {
        return;
    }
    let path = NSBezierPath::bezierPath();
    path.moveToPoint(point(center, radius, 0.0));
    let steps = (fraction * 48.0).ceil() as usize;
    for i in 1..=steps {
        path.lineToPoint(point(center, radius, fraction * i as f64 / steps as f64));
    }
    path.setLineWidth(3.5);
    path.setLineCapStyle(NSLineCapStyle::Round);
    color.setStroke();
    path.stroke();
}
