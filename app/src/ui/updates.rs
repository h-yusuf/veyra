//! Sparkle is loaded from the signed application bundle in packaged builds.

use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{msg_send, MainThreadMarker};
use objc2_foundation::{NSBundle, NSString};
use std::cell::OnceCell;

thread_local! {
    static CONTROLLER: OnceCell<Retained<AnyObject>> = const { OnceCell::new() };
}

pub(super) fn start(_mtm: MainThreadMarker) {
    if let Some(controller) = load() {
        let _ = CONTROLLER.with(|current| current.set(controller));
    }
}

fn load() -> Option<Retained<AnyObject>> {
    let frameworks = NSBundle::mainBundle().privateFrameworksURL()?;
    let url = frameworks.URLByAppendingPathComponent(&NSString::from_str("Sparkle.framework"))?;
    let bundle = NSBundle::bundleWithURL(&url)?;
    if let Err(error) = unsafe { bundle.loadAndReturnError() } {
        eprintln!("Could not load the Veyra updater: {}", error.localizedDescription());
        return None;
    }

    let class = AnyClass::get(c"SPUStandardUpdaterController")?;
    let controller: Allocated<AnyObject> = unsafe { msg_send![class, alloc] };
    unsafe { msg_send![controller, initWithStartingUpdater: true, updaterDelegate: None::<&AnyObject>, userDriverDelegate: None::<&AnyObject>] }
}

pub(super) fn controller() -> Option<Retained<AnyObject>> {
    CONTROLLER.with(|current| current.get().cloned())
}

pub(super) fn updater() -> Option<Retained<AnyObject>> {
    let controller = controller()?;
    unsafe { msg_send![&*controller, updater] }
}
