//! Widgets tab of a module's settings (Stats `loadWidgetSettings`): "Merge widgets"
//! when more than one widget is active, then one section per active widget
//! (except Label) with its preview, its name and its own options.

use super::settings::{card, line, small_switch};
use super::{glyph, menubar, picker};
use crate::engine::{self, Module};
use crate::prefs;
use crate::widgets::{self, Kind, Widget};
use objc2::rc::Retained;
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAppearance, NSAppearanceNameAqua, NSColor, NSFont, NSImageView, NSLayoutAttribute, NSMenuItem, NSPopUpButton, NSStackView, NSSwitch,
    NSTextField, NSUserInterfaceItemIdentification, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSString};
use std::cell::RefCell;

define_class!(
    /// Action target of the Widgets tab controls; each control's identifier is its pref key.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "PBWidgetOptions"]
    struct Target;

    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        #[unsafe(method(toggle:))]
        fn toggle(&self, s: &NSSwitch) {
            if let Some(k) = s.identifier() {
                set(&k.to_string(), (s.state() == 1) as i32, self.mtm());
            }
        }

        #[unsafe(method(choose:))]
        fn choose(&self, b: &NSPopUpButton) {
            if let (Some(k), Some(item)) = (b.identifier(), b.selectedItem()) {
                set(&k.to_string(), item.tag() as i32, self.mtm());
            }
        }

        #[unsafe(method(text:))]
        fn text(&self, f: &NSTextField) {
            let Some(k) = f.identifier() else { return };
            {
                let mut p = prefs::lock();
                p.set_string(&k.to_string(), &f.stringValue().to_string());
                p.save();
            }
            menubar::apply_prefs(self.mtm());
        }
    }
);

thread_local! {
    static TARGET: RefCell<Option<Retained<Target>>> = const { RefCell::new(None) };
}

fn target(mtm: MainThreadMarker) -> Retained<Target> {
    TARGET.with(|t| t.borrow_mut().get_or_insert_with(|| unsafe { msg_send![Target::alloc(mtm), init] }).clone())
}

/// Opaque CGColorRef, typed so objc2's debug encoding check accepts `-CGColor`.
#[repr(C)]
struct CGColor {
    _p: [u8; 0],
}
unsafe impl objc2::encode::RefEncode for CGColor {
    const ENCODING_REF: objc2::encode::Encoding = objc2::encode::Encoding::Pointer(&objc2::encode::Encoding::Struct("CGColor", &[]));
}

fn ns(s: &str) -> Retained<NSString> {
    NSString::from_str(s)
}

/// Save one option, with Stats' side effects, then redraw the menu bar and this tab.
fn set(key: &str, v: i32, mtm: MainThreadMarker) {
    {
        let mut p = prefs::lock();
        p.set(key, v);
        // Box and Frame exclude each other (Stats toggleBox / toggleFrame).
        for (a, b) in [(".box", ".frame"), (".frame", ".box")] {
            if let Some(stem) = key.strip_suffix(a) {
                p.set(&format!("{stem}{b}"), 0);
            }
        }
        // A single Speed value only fits one row (Stats changeDisplayValue).
        if let (Some(stem), true) = (key.strip_suffix(".displayValue"), v >= 2) {
            p.set(&format!("{stem}.mode"), 1);
        }
        p.save();
    }
    menubar::apply_prefs(mtm);
    // Previews and linked controls change; rebuild after this event.
    super::settings::reload_pane_later();
}

fn switch(key: &str, on: bool, mtm: MainThreadMarker) -> Retained<NSView> {
    let s = small_switch(mtm, on);
    s.setIdentifier(Some(&ns(key)));
    unsafe {
        s.setTarget(Some(&target(mtm)));
        s.setAction(Some(sel!(toggle:)));
    }
    Retained::into_super(Retained::into_super(s))
}

/// Popup of (title, value); empty titles are separators.
fn popup(key: &str, items: &[(&str, i32)], cur: i32, mtm: MainThreadMarker) -> Retained<NSView> {
    let b = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), super::draw::rect(0.0, 0.0, 200.0, 26.0), false);
    let menu = b.menu().expect("popup menu");
    for (title, v) in items {
        if title.is_empty() {
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            continue;
        }
        let it = NSMenuItem::new(mtm);
        it.setTitle(&ns(title));
        it.setTag(*v as isize);
        menu.addItem(&it);
        if *v == cur {
            b.selectItem(Some(&it));
        }
    }
    b.setIdentifier(Some(&ns(key)));
    unsafe {
        b.setTarget(Some(&target(mtm)));
        b.setAction(Some(sel!(choose:)));
    }
    Retained::into_super(Retained::into_super(Retained::into_super(b)))
}

/// Stats `colorSelectView`: the module's colours, separators after the "based on"
/// and accent groups.
fn colors(from: i32, skip: &[i32]) -> Vec<(&'static str, i32)> {
    let mut v = vec![];
    for (i, (_, title)) in widgets::COLORS.iter().enumerate().skip(from.max(0) as usize) {
        let i = i as i32;
        if (i == widgets::C_ACCENT && i > from) || i == widgets::C_MONO + 1 {
            v.push(("", -1));
        }
        if !skip.contains(&i) {
            v.push((*title, i));
        }
    }
    v
}

fn text_field(key: &str, value: &str, mtm: MainThreadMarker) -> Retained<NSView> {
    let f = NSTextField::textFieldWithString(&ns(value), mtm);
    f.setPlaceholderString(Some(&ns("This will be visible in the text widget")));
    f.setIdentifier(Some(&ns(key)));
    f.widthAnchor().constraintEqualToConstant(260.0).setActive(true);
    unsafe {
        f.setTarget(Some(&target(mtm)));
        f.setAction(Some(sel!(text:)));
    }
    // Save on Return and when focus leaves the field.
    if let Some(c) = f.cell() {
        c.setSendsActionOnEndEditing(true);
    }
    Retained::into_super(Retained::into_super(f))
}

/// Stats `WidgetSettings.header`: the preview on a white 2 pt-radius tile, the name below, centred.
fn header(m: Module, w: Widget, mtm: MainThreadMarker) -> Retained<NSView> {
    let aqua = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameAqua }).expect("Aqua appearance");
    let img = {
        let (p, st) = (prefs::lock(), engine::state());
        glyph::bitmap(&picker::preview(m, w, &st, &p), &aqua)
    };
    // The tile is white in both modes: show the Aqua rendering as is, not tinted.
    img.setTemplate(false);
    let iv = NSImageView::imageViewWithImage(&img, mtm);
    let tile = NSStackView::stackViewWithViews(&objc2_foundation::NSArray::from_slice(&[&*iv as &NSView]), mtm);
    tile.setEdgeInsets(objc2_foundation::NSEdgeInsets { top: 2.0, left: 2.0, bottom: 2.0, right: 2.0 });
    tile.setWantsLayer(true);
    if let Some(layer) = tile.layer() {
        let white = NSColor::whiteColor();
        let cg: *const CGColor = unsafe { msg_send![&*white, CGColor] };
        let _: () = unsafe { msg_send![&*layer, setBackgroundColor: cg] };
        let _: () = unsafe { msg_send![&*layer, setCornerRadius: 2.0f64] };
    }
    let title = NSTextField::labelWithString(&ns(w.name()), mtm);
    title.setFont(Some(&NSFont::systemFontOfSize(13.0)));
    let col = NSStackView::stackViewWithViews(&objc2_foundation::NSArray::from_slice(&[&*tile as &NSView, &*title]), mtm);
    col.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    col.setAlignment(NSLayoutAttribute::CenterX);
    col.setSpacing(4.0);
    col.setEdgeInsets(objc2_foundation::NSEdgeInsets { top: 6.0, left: 0.0, bottom: 6.0, right: 0.0 });
    Retained::into_super(col)
}

/// One widget's option cards (a new card at each Section), in Stats' row order.
fn option_cards(m: Module, w: Widget, mtm: MainThreadMarker) -> Vec<Retained<NSView>> {
    let p = prefs::lock();
    let mut cards = vec![];
    let mut rows: Vec<Retained<NSView>> = vec![];
    for o in widgets::options(m, w) {
        let key = widgets::opt_key(m, w, o.key);
        let ctl = match o.kind {
            Kind::Section => {
                if !rows.is_empty() {
                    cards.push(card(&std::mem::take(&mut rows), mtm));
                }
                continue;
            }
            Kind::Switch => switch(&key, p.on(&key), mtm),
            Kind::Choice(items) => popup(&key, items, p.get(&key), mtm),
            Kind::Color { from, skip } => popup(&key, &colors(from, skip), p.get(&key), mtm),
            Kind::Text => text_field(&key, &p.string(&key), mtm),
        };
        rows.push(line(o.label, &ctl, mtm));
    }
    if !rows.is_empty() {
        cards.push(card(&rows, mtm));
    }
    cards
}

/// Views stacked full width in the Widgets tab, top to bottom. Empty = Stats'
/// "No available widgets to configure" message.
pub fn build(m: Module, mtm: MainThreadMarker) -> Vec<Retained<NSView>> {
    let (active, merged) = {
        let p = prefs::lock();
        (widgets::active(m, &p), widgets::merged(m, &p))
    };
    if active.iter().all(|w| *w == Widget::Label) {
        return vec![];
    }
    let mut v = vec![];
    if active.len() > 1 {
        let key = format!("{}.oneview", m.key());
        v.push(card(&[line("Merge widgets", &switch(&key, merged, mtm), mtm)], mtm));
    }
    for w in active.into_iter().filter(|w| *w != Widget::Label) {
        v.push(header(m, w, mtm));
        v.extend(option_cards(m, w, mtm));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_menu_follows_stats() {
        let all = colors(0, &[widgets::C_PRESSURE]);
        assert_eq!(all[0], ("Based on utilization", 0));
        assert!(!all.iter().any(|(_, v)| *v == widgets::C_PRESSURE));
        // Separators before "System accent" and after "Monochrome accent".
        assert_eq!(all[2], ("", -1));
        assert_eq!(all[5], ("", -1));
        let speed = colors(widgets::C_ACCENT, &[]);
        assert_eq!(speed[0].1, widgets::C_ACCENT);
        assert_eq!(speed.iter().filter(|(t, _)| t.is_empty()).count(), 1);
    }
}
