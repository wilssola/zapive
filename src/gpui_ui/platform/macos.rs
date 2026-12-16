//! Native glass behind the GPUI view, ported from `spikes/gpui-s0/src/glass.rs`.
//!
//! NOT VALIDATED: this module has never been compiled or run on macOS (the
//! cross-check from Windows stops earlier, in `gpui-pre-apple`). It only
//! counts as working after a native macOS test, preferably on macOS 26 where
//! `NSGlassEffectView` exists; on older systems it silently falls back to
//! `NSVisualEffectView`, so a passing build proves nothing about Liquid Glass.

use gpui_kit::{Window, WindowBackgroundAppearance};
use objc2::rc::Retained;
use objc2::runtime::AnyClass;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSGlassEffectView, NSGlassEffectViewStyle, NSView,
    NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
    NSWindowOrderingMode,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::Chrome;

/// GPUI draws transparently and the native view underneath shows through.
pub const GLASS_BACKGROUND: WindowBackgroundAppearance = WindowBackgroundAppearance::Transparent;

pub fn backdrop_supported() -> bool {
    true
}

enum NativePane {
    Liquid(Retained<NSGlassEffectView>),
    Vibrancy(Retained<NSVisualEffectView>),
}

fn liquid_glass_available() -> bool {
    AnyClass::get(c"NSGlassEffectView").is_some()
}

impl NativePane {
    fn new(mtm: MainThreadMarker) -> Self {
        let frame = CGRect::new(CGPoint::new(0., 0.), CGSize::new(0., 0.));
        if liquid_glass_available() {
            let glass = NSGlassEffectView::initWithFrame(NSGlassEffectView::alloc(mtm), frame);
            glass.setStyle(NSGlassEffectViewStyle::Regular);
            Self::Liquid(glass)
        } else {
            let effect = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), frame);
            effect.setMaterial(NSVisualEffectMaterial::Sidebar);
            effect.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
            effect.setState(NSVisualEffectState::FollowsWindowActiveState);
            effect.setWantsLayer(true);
            Self::Vibrancy(effect)
        }
    }

    fn view(&self) -> &NSView {
        match self {
            Self::Liquid(view) => view,
            Self::Vibrancy(view) => view,
        }
    }
}

fn attach_below(window: &impl HasWindowHandle) -> Option<NativePane> {
    let mtm = MainThreadMarker::new()?;
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return None;
    };
    let gpui_view: &NSView = unsafe { appkit.ns_view.cast::<NSView>().as_ref() };
    let parent = unsafe { gpui_view.superview() }?;
    let pane = NativePane::new(mtm);
    pane.view().setFrame(parent.bounds());
    pane.view().setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    parent.addSubview_positioned_relativeTo(
        pane.view(),
        NSWindowOrderingMode::Below,
        Some(gpui_view),
    );
    Some(pane)
}

#[derive(Default)]
pub struct Native {
    pane: Option<NativePane>,
}

impl Native {
    pub fn apply(&mut self, window: &mut Window, _chrome: Chrome, _supported: bool, glass: bool) {
        if glass {
            if self.pane.is_none() {
                self.pane = attach_below(&*window);
            }
        } else if let Some(pane) = self.pane.take() {
            pane.view().removeFromSuperview();
        }
    }
}
