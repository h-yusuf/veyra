//! Clock settings (Stats Modules/Clock/settings.swift and the popup's clock
//! list): the clock list editor for the Module tab and the per-clock popup
//! switches for the Popup tab. Rows instead of Stats' NSTableView; same columns.

use super::{menubar, settings};
use crate::clock::{self, Clock};
use crate::prefs;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBezelStyle, NSButton, NSColor, NSControlSize, NSFont, NSLayoutAttribute, NSMenuItem, NSPopUpButton, NSStackView, NSTextField,
    NSUserInterfaceLayoutOrientation, NSView, NSWorkspace,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSString, NSURL};
use std::cell::RefCell;

/// Column widths: name, format, time zone, calendar (Stats: flexible, 160, 132, 60).
const COLS: [f64; 4] = [90.0, 130.0, 100.0, 76.0];

fn ns(s: &str) -> Retained<NSString> {
    NSString::from_str(s)
}

/// Change the stored clock list and apply it (menu bar, clock timer).
fn edit(mtm: MainThreadMarker, f: impl FnOnce(&mut Vec<Clock>)) {
    {
        let mut p = prefs::lock();
        let mut v = clock::list(&p);
        f(&mut v);
        clock::set_list(&mut p, &v);
        p.save();
    }
    menubar::apply_prefs(mtm);
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "PBClockSettings"]
    struct Target;

    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        #[unsafe(method(clockName:))]
        fn name(&self, f: &NSTextField) {
            let s = clock::clean(&f.stringValue().to_string());
            edit(self.mtm(), |v| if let Some(c) = v.get_mut(f.tag() as usize) { c.name = s });
        }

        #[unsafe(method(clockFormat:))]
        fn format(&self, f: &NSTextField) {
            let s = clock::clean(&f.stringValue().to_string());
            edit(self.mtm(), |v| if let Some(c) = v.get_mut(f.tag() as usize) { c.format = s });
        }

        #[unsafe(method(clockZone:))]
        fn zone(&self, b: &NSPopUpButton) {
            let Some((key, _)) = clock::zones().into_iter().nth(b.indexOfSelectedItem().max(0) as usize) else { return };
            if !key.is_empty() {
                edit(self.mtm(), |v| if let Some(c) = v.get_mut(b.tag() as usize) { c.tz = key });
            }
        }

        #[unsafe(method(clockCalendar:))]
        fn calendar(&self, b: &NSPopUpButton) {
            let Some((key, _)) = clock::calendars().into_iter().nth(b.indexOfSelectedItem().max(0) as usize) else { return };
            edit(self.mtm(), |v| if let Some(c) = v.get_mut(b.tag() as usize) { c.calendar = key });
        }

        #[unsafe(method(clockEnabled:))]
        fn enabled(&self, b: &NSButton) {
            edit(self.mtm(), |v| if let Some(c) = v.get_mut(b.tag() as usize) { c.enabled = b.state() == 1 });
        }

        #[unsafe(method(clockPopup:))]
        fn popup(&self, b: &NSButton) {
            edit(self.mtm(), |v| if let Some(c) = v.get_mut(b.tag() as usize) { c.popup = b.state() == 1 });
        }

        #[unsafe(method(clockAdd:))]
        fn add(&self, _s: Option<&AnyObject>) {
            edit(self.mtm(), |v| v.push(Clock::new_nth(v.len())));
            settings::reload_pane_later();
        }

        #[unsafe(method(clockDelete:))]
        fn delete(&self, b: &NSButton) {
            // Commit a field still being edited while its row tag is valid.
            if let Some(w) = b.window() {
                w.makeFirstResponder(None);
            }
            let i = b.tag() as usize;
            edit(self.mtm(), |v| {
                if i < v.len() {
                    v.remove(i);
                }
            });
            settings::reload_pane_later();
        }

        #[unsafe(method(clockHelp:))]
        fn help(&self, _s: Option<&AnyObject>) {
            if let Some(url) = NSURL::URLWithString(&ns("https://www.nsdateformatter.com")) {
                NSWorkspace::sharedWorkspace().openURL(&url);
            }
        }
    }
);

thread_local! {
    /// Controls do not retain their target: keep one alive for the app's lifetime.
    static TARGET: RefCell<Option<Retained<Target>>> = const { RefCell::new(None) };
}

fn target(mtm: MainThreadMarker) -> Retained<Target> {
    TARGET.with(|t| t.borrow_mut().get_or_insert_with(|| unsafe { msg_send![Target::alloc(mtm), init] }).clone())
}

fn hstack(views: &[&NSView], mtm: MainThreadMarker) -> Retained<NSStackView> {
    let s = NSStackView::stackViewWithViews(&objc2_foundation::NSArray::from_slice(views), mtm);
    s.setSpacing(6.0);
    s
}

fn width(v: &NSView, w: f64) {
    v.widthAnchor().constraintEqualToConstant(w).setActive(true);
}

fn caption(s: &str, w: f64, mtm: MainThreadMarker) -> Retained<NSTextField> {
    let l = NSTextField::labelWithString(&ns(s), mtm);
    l.setFont(Some(&NSFont::systemFontOfSize(11.0)));
    l.setTextColor(Some(&NSColor::secondaryLabelColor()));
    width(&l, w);
    l
}

fn field(value: &str, tag: usize, action: objc2::runtime::Sel, w: f64, t: &Target, mtm: MainThreadMarker) -> Retained<NSTextField> {
    let f = NSTextField::textFieldWithString(&ns(value), mtm);
    f.setTag(tag as isize);
    f.setUsesSingleLineMode(true);
    unsafe {
        f.setTarget(Some(t));
        f.setAction(Some(action));
    }
    // Commit on Return and when focus leaves the field (Stats saves while typing).
    if let Some(c) = f.cell() {
        c.setSendsActionOnEndEditing(true);
    }
    width(&f, w);
    f
}

/// Small pop-up over `items` (an empty key is a separator), `selected` key ticked.
fn select(items: &[(String, String)], selected: &str, tag: usize, action: objc2::runtime::Sel, w: f64, t: &Target, mtm: MainThreadMarker) -> Retained<NSPopUpButton> {
    let b = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), super::draw::rect(0.0, 0.0, w, 22.0), false);
    b.setControlSize(NSControlSize::Small);
    b.setFont(Some(&NSFont::systemFontOfSize(11.0)));
    let menu = b.menu().expect("popup menu");
    for (key, title) in items {
        let item = if key.is_empty() {
            NSMenuItem::separatorItem(mtm)
        } else {
            unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &ns(title), None, &ns("")) }
        };
        menu.addItem(&item);
    }
    b.selectItemAtIndex(items.iter().position(|(k, _)| k == selected).unwrap_or(0) as isize);
    b.setTag(tag as isize);
    unsafe {
        b.setTarget(Some(t));
        b.setAction(Some(action));
    }
    width(&b, w);
    b
}

fn vstack(rows: &[Retained<NSView>], mtm: MainThreadMarker) -> Retained<NSView> {
    let s = NSStackView::new(mtm);
    s.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    s.setAlignment(NSLayoutAttribute::Leading);
    s.setSpacing(6.0);
    for r in rows {
        s.addArrangedSubview(r);
    }
    Retained::into_super(s)
}

/// Module tab: one row per clock (name, format, zone, calendar, menu bar
/// switch, delete), then add and date-format help buttons.
pub fn editor(mtm: MainThreadMarker) -> Retained<NSView> {
    let t = target(mtm);
    let list = clock::list(&prefs::lock());
    let (zones, calendars) = (clock::zones(), clock::calendars());
    let mut rows: Vec<Retained<NSView>> = vec![];
    let head = [caption("Name", COLS[0], mtm), caption("Format", COLS[1], mtm), caption("Time zone", COLS[2], mtm), caption("Calendar", COLS[3], mtm)];
    let refs: Vec<&NSView> = head.iter().map(|v| v.as_ref()).collect();
    rows.push(Retained::into_super(hstack(&refs, mtm)));
    for (i, c) in list.iter().enumerate() {
        let name = field(&c.name, i, sel!(clockName:), COLS[0], &t, mtm);
        let format = field(&c.format, i, sel!(clockFormat:), COLS[1], &t, mtm);
        let zone = select(&zones, &c.tz, i, sel!(clockZone:), COLS[2], &t, mtm);
        let cal = select(&calendars, &c.calendar, i, sel!(clockCalendar:), COLS[3], &t, mtm);
        let on = unsafe { NSButton::checkboxWithTitle_target_action(&ns(""), Some(&t), Some(sel!(clockEnabled:)), mtm) };
        on.setState(c.enabled as isize);
        on.setTag(i as isize);
        on.setToolTip(Some(&ns("Show in the menu bar widget")));
        let del = unsafe { NSButton::buttonWithTitle_target_action(&ns("−"), Some(&t), Some(sel!(clockDelete:)), mtm) };
        del.setControlSize(NSControlSize::Small);
        del.setTag(i as isize);
        del.setToolTip(Some(&ns("Delete clock")));
        let views: [&NSView; 6] = [&name, &format, &zone, &cal, &on, &del];
        rows.push(Retained::into_super(hstack(&views, mtm)));
    }
    let add = unsafe { NSButton::buttonWithTitle_target_action(&ns("+"), Some(&t), Some(sel!(clockAdd:)), mtm) };
    add.setToolTip(Some(&ns("Add new clock")));
    let help = unsafe { NSButton::buttonWithTitle_target_action(&ns(""), Some(&t), Some(sel!(clockHelp:)), mtm) };
    help.setBezelStyle(NSBezelStyle::HelpButton);
    help.setToolTip(Some(&ns("Help with datetime format")));
    rows.push(Retained::into_super(hstack(&[&add, &help], mtm)));
    vstack(&rows, mtm)
}

/// Popup tab: which clocks the popup lists (Stats popup clock list switches).
pub fn popup_list(mtm: MainThreadMarker) -> Retained<NSView> {
    let t = target(mtm);
    let rows: Vec<Retained<NSView>> = clock::list(&prefs::lock())
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let b = unsafe { NSButton::checkboxWithTitle_target_action(&ns(&c.name), Some(&t), Some(sel!(clockPopup:)), mtm) };
            b.setState(c.popup as isize);
            b.setTag(i as isize);
            Retained::into_super(Retained::into_super(b))
        })
        .collect();
    vstack(&rows, mtm)
}
