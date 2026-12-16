// The system material behind the glass style on macOS.
//
// The material goes under the view Slint draws into, in that view's parent,
// so it also backs the title bar. Without it a see-through window leaves the
// title bar see-through too, and a material added inside the view could cover
// the whole interface.
use std::ptr::NonNull;

use objc2_app_kit::NSView;
use slint::winit_030::winit::raw_window_handle::{
    AppKitWindowHandle, HandleError, HasWindowHandle, RawWindowHandle, WindowHandle,
};
use slint::winit_030::winit::window::{Theme, Window};
use window_vibrancy::{
    LiquidGlassOptions, NSGlassEffectViewStyle, NSVisualEffectMaterial, apply_liquid_glass,
    apply_vibrancy,
};

struct Frame(NonNull<NSView>);

impl HasWindowHandle for Frame {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let handle = AppKitWindowHandle::new(self.0.cast());
        // SAFETY: the view outlives `self`; the window that owns it is
        // borrowed for the whole call that builds this value.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::AppKit(handle)) })
    }
}

fn frame_of(window: &Window) -> Option<Frame> {
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return None;
    };
    // SAFETY: winit hands out the live content view of this window, and this
    // runs on the main thread.
    let view: &NSView = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    let parent = unsafe { view.superview() }?;
    Some(Frame(NonNull::from(&*parent)))
}

// "system" follows the desktop; the other two pin the material and the title
// bar to the palette the app draws with.
pub fn set_glass_appearance(window: &Window, theme_mode: &str) {
    window.set_theme(match theme_mode {
        "dark" => Some(Theme::Dark),
        "light" => Some(Theme::Light),
        _ => None,
    });
}

// Liquid Glass on macOS 26, the older vibrancy material before it. `false`
// leaves the window to the opaque palette.
pub fn apply_glass_backdrop(window: &Window) -> bool {
    let Some(frame) = frame_of(window) else {
        return false;
    };
    let options = LiquidGlassOptions::new(NSGlassEffectViewStyle::Regular);
    if apply_liquid_glass(&frame, options).is_ok() {
        return true;
    }
    match apply_vibrancy(
        &frame,
        NSVisualEffectMaterial::UnderWindowBackground,
        None,
        None,
    ) {
        Ok(()) => true,
        Err(error) => {
            eprintln!("[glass] no system material: {error}");
            false
        }
    }
}
