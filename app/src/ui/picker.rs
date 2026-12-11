//! Settings widget strip: a port of Stats' `WidgetSelectorView` / `WidgetPreview`
//! (Kit/module/window.swift). Active tiles, a 1 px separator, then inactive
//! tiles. Click toggles, drag reorders, dropping across the separator toggles.

use super::draw::{fill_round, rect, stroke_round};
use super::glyph::{self, Glyph};
use super::menubar;
use crate::engine::{self, Module};
use crate::prefs::{self, Prefs};
use crate::widgets::{self, Widget};
use block2::StackBlock;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2::{define_class, msg_send, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSBezierPath, NSColor, NSCompositingOperation, NSCursor, NSEvent, NSEventMask, NSEventTrackingRunLoopMode,
    NSEventType, NSGraphicsContext, NSImage, NSTrackingArea, NSWindow, NSTrackingAreaOptions, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
    NSVisualEffectState, NSVisualEffectView,
};
use objc2_foundation::{NSInteger, NSPoint, NSRect, NSSize, NSString};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr::NonNull;

/// Stats `Constants.Settings.margin`, `Constants.Widget.height`, `Constants.Widget.spacing`.
const MARGIN: f64 = 10.0;
const TILE_H: f64 = 22.0;
const PAD: f64 = 2.0;
const H: f64 = TILE_H + MARGIN * 2.0;
const MIN_W: f64 = 440.0;

enum Slot {
    Tile { w: Widget, rgb: Retained<NSImage> },
    Sep,
}

pub struct Ivars {
    module: Module,
    slots: RefCell<Vec<Slot>>,
    hover: Cell<Option<usize>>,
    /// While dragging: the dragged slot and the floating copy's x.
    drag: Cell<Option<(usize, f64)>>,
}

/// Slot frames: `MARGIN` insets and spacing, tiles `image + 2 * PAD` wide,
/// separator 1 pt wide and 18 pt shorter than the strip.
fn frames(slots: &[Slot]) -> Vec<NSRect> {
    let mut x = MARGIN;
    slots
        .iter()
        .map(|s| {
            let r = match s {
                Slot::Sep => rect(x, 9.0, 1.0, H - 18.0),
                Slot::Tile { rgb, .. } => rect(x, MARGIN, rgb.size().width + PAD * 2.0, TILE_H),
            };
            x += r.size.width + MARGIN;
            r
        })
        .collect()
}

fn sep_index(slots: &[Slot]) -> usize {
    slots.iter().position(|s| matches!(s, Slot::Sep)).unwrap_or(0)
}

/// Live glyph; sample data when the live snapshot has nothing to show, so every
/// catalog widget always has a tile (Stack with nothing ticked and an empty Text
/// widget get Stats' preview values).
pub(super) fn preview(m: Module, w: Widget, st: &engine::State, p: &Prefs) -> Glyph {
    glyph::widget(m, w, st, p).or_else(|| glyph::widget(m, w, &glyph::sample(), p)).unwrap_or_else(|| match w {
        Widget::Text => Glyph::Text("Text".into()),
        _ => Glyph::Stack {
            items: vec![(String::new(), if m == Module::Bluetooth { "80%" } else { "48°" }.into())],
            mode: 0,
            mono_font: false,
            align: 0,
            fixed: false,
        },
    })
}

fn draw_image(img: &NSImage, r: NSRect, alpha: f64) {
    unsafe { img.drawInRect_fromRect_operation_fraction_respectFlipped_hints(r, NSRect::ZERO, NSCompositingOperation::SourceOver, alpha, true, None) };
}

/// Grayscale what is already drawn in `r` (Stats' `grayscaleImage`): a gray fill
/// with the Saturation blend keeps each pixel's luminosity and drops its colour.
fn desaturate(r: NSRect) {
    let Some(ctx) = NSGraphicsContext::currentContext() else { return };
    ctx.saveGraphicsState();
    ctx.setCompositingOperation(NSCompositingOperation::Saturation);
    NSColor::grayColor().setFill();
    NSBezierPath::fillRect(r);
    ctx.restoreGraphicsState();
}

/// White tile, 2 pt radius, 1 px rgb(221,221,221) border.
fn tile_box(r: NSRect) {
    fill_round(r, 2.0, &NSColor::whiteColor());
    stroke_round(r, 2.0, 1.0, &NSColor::colorWithSRGBRed_green_blue_alpha(221.0 / 255.0, 221.0 / 255.0, 221.0 / 255.0, 1.0));
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "PBWidgetStrip"]
    #[ivars = Ivars]
    pub struct Strip;

    impl Strip {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _r: NSRect) {
            let slots = self.ivars().slots.borrow();
            let f = frames(&slots);
            let sep = sep_index(&slots);
            let dark = self.effectiveAppearance().name().to_string().contains("Dark");
            let (hover, drag) = (self.ivars().hover.get(), self.ivars().drag.get());
            for (i, (s, r)) in slots.iter().zip(&f).enumerate() {
                match s {
                    Slot::Sep => fill_round(*r, 0.0, &NSColor::separatorColor().colorWithAlphaComponent(if dark { 0.35 } else { 0.15 })),
                    Slot::Tile { rgb, .. } => {
                        tile_box(*r);
                        if drag.is_some_and(|(d, _)| d == i) {
                            continue; // Stats hides the picked-up tile's image; the copy floats above
                        }
                        let img_r = rect(r.origin.x + PAD, r.origin.y, r.size.width - PAD * 2.0, TILE_H);
                        match (i < sep, hover == Some(i)) {
                            (true, _) => draw_image(rgb, img_r, 1.0),
                            (false, true) => draw_image(rgb, img_r, 0.9),
                            (false, false) => {
                                draw_image(rgb, img_r, 0.8);
                                desaturate(img_r);
                            }
                        }
                    }
                }
            }
            // Floating copy at 0.9 scale (Stats' CATransform3DMakeScale(0.9, 0.9, 1)).
            if let Some((i, x)) = drag {
                if let (Some(Slot::Tile { rgb, .. }), Some(r)) = (slots.get(i), f.get(i)) {
                    let (w, h) = (r.size.width * 0.9, TILE_H * 0.9);
                    let c = rect(x + (r.size.width - w) / 2.0, MARGIN + (TILE_H - h) / 2.0, w, h);
                    tile_box(c);
                    draw_image(rgb, rect(c.origin.x + PAD * 0.9, c.origin.y, w - PAD * 1.8, h), 1.0);
                }
            }
        }

        #[unsafe(method(resetCursorRects))]
        fn reset_cursor_rects(&self) {
            let slots = self.ivars().slots.borrow();
            for (s, r) in slots.iter().zip(frames(&slots)) {
                if matches!(s, Slot::Tile { .. }) {
                    self.addCursorRect_cursor(r, &NSCursor::pointingHandCursor());
                }
            }
        }

        #[unsafe(method_id(view:stringForToolTip:point:userData:))]
        fn tooltip(&self, _v: &NSView, _tag: NSInteger, _p: NSPoint, data: *mut c_void) -> Retained<NSString> {
            let name = match self.ivars().slots.borrow().get(data as usize) {
                Some(Slot::Tile { w, .. }) => w.name(),
                _ => "",
            };
            NSString::from_str(name)
        }

        /// The view owns its own tooltip rects; drop them when it leaves the
        /// window so the owner reference can't keep it alive.
        #[unsafe(method(viewWillMoveToWindow:))]
        fn will_move_to_window(&self, w: Option<&NSWindow>) {
            if w.is_none() {
                self.removeAllToolTips();
            }
            let _: () = unsafe { msg_send![super(self), viewWillMoveToWindow: w] };
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, e: &NSEvent) {
            self.set_hover(self.hit(self.convertPoint_fromView(e.locationInWindow(), None)));
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _e: &NSEvent) {
            self.set_hover(None);
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, e: &NSEvent) {
            let p0 = self.convertPoint_fromView(e.locationInWindow(), None);
            let (Some(start), Some(win)) = (self.hit(p0), self.window()) else { return };
            let origin = frames(&self.ivars().slots.borrow())[start];
            let (cur, moved) = (Cell::new(start), Cell::new(false));
            let handler = StackBlock::new(|ev: *mut NSEvent, stop: NonNull<Bool>| match unsafe { ev.as_ref() } {
                Some(ev) if ev.r#type() == NSEventType::LeftMouseDragged => {
                    let dx = self.convertPoint_fromView(ev.locationInWindow(), None).x - p0.x;
                    moved.set(moved.get() || dx.abs() > 1.0);
                    cur.set(self.drag_to(cur.get(), origin.origin.x + origin.size.width / 2.0 + dx));
                    self.ivars().drag.set(Some((cur.get(), origin.origin.x + dx)));
                    self.setNeedsDisplay(true);
                }
                _ => unsafe { *stop.as_ptr() = Bool::YES },
            });
            win.trackEventsMatchingMask_timeout_mode_handler(
                NSEventMask::LeftMouseDragged | NSEventMask::LeftMouseUp,
                1e6,
                unsafe { NSEventTrackingRunLoopMode },
                &handler,
            );
            self.ivars().drag.set(None);
            if !moved.get() {
                // Click: the tile moves to the separator, i.e. becomes the last
                // active tile or the first inactive one (Stats mouseUp).
                let mut slots = self.ivars().slots.borrow_mut();
                let sep = sep_index(&slots);
                let t = slots.remove(start);
                slots.insert(sep, t);
            }
            self.commit();
        }
    }
);

impl Strip {
    fn hit(&self, p: NSPoint) -> Option<usize> {
        let slots = self.ivars().slots.borrow();
        frames(&slots).iter().zip(slots.iter()).position(|(r, s)| {
            matches!(s, Slot::Tile { .. })
                && (r.origin.x..r.origin.x + r.size.width).contains(&p.x)
                && (r.origin.y..r.origin.y + r.size.height).contains(&p.y)
        })
    }

    fn set_hover(&self, h: Option<usize>) {
        if self.ivars().hover.replace(h) != h {
            self.setNeedsDisplay(true);
        }
    }

    /// Stats' drag: sort every slot by centre, the dragged one at `center`;
    /// move it to its new place. Returns its index.
    fn drag_to(&self, cur: usize, center: f64) -> usize {
        let mut slots = self.ivars().slots.borrow_mut();
        let f = frames(&slots);
        let next = f.iter().enumerate().filter(|(j, r)| *j != cur && r.origin.x + r.size.width / 2.0 < center).count();
        if next != cur {
            let s = slots.remove(cur);
            slots.insert(next, s);
        }
        next
    }

    /// Save the strip's order (tiles left of the separator = active), update the
    /// menu bar, rebuild the tiles from prefs.
    fn commit(&self) {
        let m = self.ivars().module;
        let order: Vec<Widget> = self
            .ivars()
            .slots
            .borrow()
            .iter()
            .map_while(|s| match s {
                Slot::Tile { w, .. } => Some(*w),
                Slot::Sep => None,
            })
            .collect();
        let show = format!("{}.show", m.key());
        let (changed, switched_on) = {
            let mut p = prefs::lock();
            let before = p.on(&show);
            let changed = apply_order(m, &order, &mut p);
            if changed {
                p.save();
            }
            (changed, !before && p.on(&show))
        };
        if changed {
            menubar::apply_prefs(self.mtm());
        }
        if switched_on {
            // The pane's module switch and device list are stale now. Rebuilding
            // the pane frees this strip, so it waits until this event is done.
            super::settings::reload_pane_later();
        }
        self.load();
    }

    fn load(&self) {
        let m = self.ivars().module;
        let aqua = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameAqua }).expect("Aqua appearance");
        let slots = {
            let (p, st) = (prefs::lock(), engine::state());
            // Tiles are white in both modes, so previews render against Aqua.
            let tile = |w: Widget| {
                let g = preview(m, w, &st, &p);
                Slot::Tile { w, rgb: glyph::bitmap(&g, &aqua) }
            };
            let on = widgets::active(m, &p);
            let mut v: Vec<Slot> = on.iter().map(|&w| tile(w)).collect();
            v.push(Slot::Sep);
            v.extend(widgets::catalog(m).iter().filter(|w| !on.contains(w)).map(|&w| tile(w)));
            v
        };
        let f = frames(&slots);
        *self.ivars().slots.borrow_mut() = slots;
        self.ivars().hover.set(None);
        self.removeAllToolTips();
        let slots = self.ivars().slots.borrow();
        for (i, r) in f.iter().enumerate().filter(|(i, _)| matches!(slots[*i], Slot::Tile { .. })) {
            unsafe { self.addToolTipRect_owner_userData(*r, self, i as *mut c_void) };
        }
        if let Some(w) = self.window() {
            w.invalidateCursorRectsForView(self);
        }
        self.setNeedsDisplay(true);
    }

    fn content_width(&self) -> f64 {
        frames(&self.ivars().slots.borrow()).last().map_or(0.0, |r| r.origin.x + r.size.width + MARGIN)
    }
}

/// Make `order` the module's active widget list. Widgets newly switched on go
/// through `set_active`, which also switches the module on. Returns whether anything changed.
fn apply_order(m: Module, order: &[Widget], p: &mut Prefs) -> bool {
    let was = widgets::active(m, p);
    if order == was {
        return false;
    }
    for &w in order.iter().filter(|w| !was.contains(w)) {
        widgets::set_active(m, w, true, p);
    }
    widgets::reorder(m, order, p);
    true
}

/// One module's widget strip on a rounded 5 pt background, as the first row of its Settings pane.
pub fn strip(m: Module, mtm: MainThreadMarker) -> Retained<NSView> {
    let s = Strip::alloc(mtm).set_ivars(Ivars { module: m, slots: RefCell::new(vec![]), hover: Cell::new(None), drag: Cell::new(None) });
    let s: Retained<Strip> = unsafe { msg_send![super(s), initWithFrame: rect(0.0, 0.0, MIN_W, H)] };
    s.load();
    let w = s.content_width().max(MIN_W);
    s.setFrameSize(NSSize::new(w, H));
    let opts = NSTrackingAreaOptions::MouseEnteredAndExited
        | NSTrackingAreaOptions::MouseMoved
        | NSTrackingAreaOptions::ActiveAlways
        | NSTrackingAreaOptions::InVisibleRect;
    let area = unsafe { NSTrackingArea::initWithRect_options_owner_userInfo(NSTrackingArea::alloc(), NSRect::ZERO, opts, Some(&s), None) };
    s.addTrackingArea(&area);

    let bg = NSVisualEffectView::new(mtm);
    bg.setBlendingMode(NSVisualEffectBlendingMode::WithinWindow);
    bg.setMaterial(NSVisualEffectMaterial::ContentBackground);
    bg.setState(NSVisualEffectState::Active);
    bg.setWantsLayer(true);
    if let Some(layer) = bg.layer() {
        let _: () = unsafe { msg_send![&*layer, setCornerRadius: 5.0f64] };
    }
    bg.addSubview(&s);
    bg.widthAnchor().constraintEqualToConstant(w).setActive(true);
    bg.heightAnchor().constraintEqualToConstant(H).setActive(true);
    Retained::into_super(bg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::Widget::*;

    #[test]
    fn drop_into_disabled_module_switches_it_on() {
        let mut p = Prefs::in_memory();
        p.set("gpu.show", 0);
        assert!(apply_order(Module::Gpu, &[LineChart, Mini], &mut p));
        assert_eq!(widgets::active(Module::Gpu, &p), [LineChart, Mini]);
        assert!(p.on("gpu.show"));
    }

    #[test]
    fn all_off_keeps_module_enabled() {
        let mut p = Prefs::in_memory();
        assert!(apply_order(Module::Cpu, &[], &mut p));
        assert!(widgets::active(Module::Cpu, &p).is_empty());
        assert!(p.on("cpu.show"));
        assert!(!apply_order(Module::Cpu, &[], &mut p));
    }
}
