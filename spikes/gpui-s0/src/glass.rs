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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Material {
    Liquid,
    Vibrancy,
}

pub enum NativePane {
    Liquid(Retained<NSGlassEffectView>),
    Vibrancy(Retained<NSVisualEffectView>),
}

pub fn liquid_glass_available() -> bool {
    AnyClass::get(c"NSGlassEffectView").is_some()
}

impl NativePane {
    pub fn new(mtm: MainThreadMarker) -> Self {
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

    pub fn material(&self) -> Material {
        match self {
            Self::Liquid(_) => Material::Liquid,
            Self::Vibrancy(_) => Material::Vibrancy,
        }
    }

    pub fn view(&self) -> &NSView {
        match self {
            Self::Liquid(view) => view,
            Self::Vibrancy(view) => view,
        }
    }

    pub fn set_radius(&self, radius: f64) {
        match self {
            Self::Liquid(view) => view.setCornerRadius(radius),
            Self::Vibrancy(view) => {
                if let Some(layer) = view.layer() {
                    layer.setCornerRadius(radius);
                    layer.setMasksToBounds(true);
                }
            }
        }
    }

    pub fn set_frame(&self, x: f64, y: f64, width: f64, height: f64) {
        self.view()
            .setFrame(CGRect::new(CGPoint::new(x, y), CGSize::new(width, height)));
    }
}

pub fn attach_below(window: &impl HasWindowHandle) -> Option<NativePane> {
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
