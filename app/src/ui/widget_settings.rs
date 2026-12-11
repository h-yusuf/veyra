//! Widgets tab of a module's settings (Stats `loadWidgetSettings`): one
//! section per active widget with that widget's own options.

use crate::engine::Module;
use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_app_kit::NSView;

/// Views stacked full width in the Widgets tab, top to bottom. Empty = Stats'
/// "No available widgets to configure" message.
pub fn build(_m: Module, _mtm: MainThreadMarker) -> Vec<Retained<NSView>> {
    vec![]
}
