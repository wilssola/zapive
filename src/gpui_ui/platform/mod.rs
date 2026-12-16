//! Window backdrop and title bar chrome per operating system.
//!
//! Mirrors the Slint rule in `ui/components/app-window.slint` (`glass` =
//! native backdrop && `theme_style == "glass"` && window active) and the
//! title bar handling of `src/main.rs` (`Focused` events) and
//! `src/platform/windows.rs::set_title_bar_theme`. Glass is only requested
//! while the window is focused; every other state falls back to opaque.

use gpui_kit::{Window, WindowBackgroundAppearance};

#[cfg(all(unix, not(target_os = "macos")))]
mod linux;
#[cfg(all(unix, not(target_os = "macos")))]
use self::linux as imp;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use self::macos as imp;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
use self::windows as imp;

/// Title of the main window. The Windows title bar is located by process id
/// and this exact title (as `src/platform/windows.rs` does for Slint), so the
/// window must be created with it.
pub const WINDOW_TITLE: &str = "Zapive";

/// The `theme_style` vault setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeStyle {
    #[default]
    Glass,
    Opaque,
}

impl ThemeStyle {
    /// Same parsing as `src/main.rs`: only `"opaque"` disables glass.
    #[allow(dead_code)]
    pub fn from_setting(value: Option<&str>) -> Self {
        if value == Some("opaque") {
            Self::Opaque
        } else {
            Self::Glass
        }
    }
}

/// Everything the platform layer needs to restyle the window chrome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chrome {
    pub dark: bool,
    pub style: ThemeStyle,
    pub active: bool,
}

/// Whether this OS can show a translucent backdrop at all.
pub fn backdrop_supported() -> bool {
    imp::backdrop_supported()
}

/// Slint's `glass` property: backdrop available, glass chosen, window focused.
pub fn glass_active(supported: bool, chrome: Chrome) -> bool {
    supported && chrome.style == ThemeStyle::Glass && chrome.active
}

/// Glass flag of the call window: backdrop available and glass chosen, but
/// not focus-dependent (Slint `Bridge::main_glass`); the call window draws its
/// own aurora and has no OS backdrop.
#[allow(dead_code)]
pub fn call_window_glass(style: ThemeStyle) -> bool {
    backdrop_supported() && style == ThemeStyle::Glass
}

/// Background the GPUI window must be drawn with for this state.
pub fn background_appearance(supported: bool, chrome: Chrome) -> WindowBackgroundAppearance {
    if glass_active(supported, chrome) {
        imp::GLASS_BACKGROUND
    } else {
        WindowBackgroundAppearance::Opaque
    }
}

/// Background for `WindowOptions::window_background` at creation time: the
/// window starts focused.
pub fn initial_background(style: ThemeStyle) -> WindowBackgroundAppearance {
    background_appearance(
        backdrop_supported(),
        Chrome {
            dark: true,
            style,
            active: true,
        },
    )
}

/// Owns the per-window native state (the glass view on macOS) and applies
/// the chrome. Call [`Backdrop::apply`] once after the window exists and
/// again on every focus change, theme change or `theme_style` change.
#[allow(dead_code)]
#[derive(Default)]
pub struct Backdrop {
    native: imp::Native,
}

#[allow(dead_code)]
impl Backdrop {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns whether glass is showing after the call.
    pub fn apply(&mut self, window: &mut Window, chrome: Chrome) -> bool {
        let supported = backdrop_supported();
        let glass = glass_active(supported, chrome);
        window.set_background_appearance(background_appearance(supported, chrome));
        self.native.apply(window, chrome, supported, glass);
        glass
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chrome(style: ThemeStyle, active: bool) -> Chrome {
        Chrome {
            dark: true,
            style,
            active,
        }
    }

    #[test]
    fn theme_style_defaults_to_glass_and_only_opaque_disables_it() {
        assert_eq!(ThemeStyle::from_setting(None), ThemeStyle::Glass);
        assert_eq!(ThemeStyle::from_setting(Some("glass")), ThemeStyle::Glass);
        assert_eq!(ThemeStyle::from_setting(Some("junk")), ThemeStyle::Glass);
        assert_eq!(ThemeStyle::from_setting(Some("opaque")), ThemeStyle::Opaque);
    }

    #[test]
    fn glass_needs_support_glass_style_and_focus() {
        assert!(glass_active(true, chrome(ThemeStyle::Glass, true)));
        assert!(!glass_active(false, chrome(ThemeStyle::Glass, true)));
        assert!(!glass_active(true, chrome(ThemeStyle::Opaque, true)));
        assert!(!glass_active(true, chrome(ThemeStyle::Glass, false)));
    }

    #[test]
    fn call_window_glass_ignores_focus_and_follows_style() {
        assert!(!call_window_glass(ThemeStyle::Opaque));
        assert_eq!(
            call_window_glass(ThemeStyle::Glass),
            backdrop_supported()
        );
    }

    #[test]
    fn every_non_glass_state_is_opaque() {
        for (supported, style, active) in [
            (false, ThemeStyle::Glass, true),
            (true, ThemeStyle::Opaque, true),
            (true, ThemeStyle::Glass, false),
            (true, ThemeStyle::Opaque, false),
        ] {
            assert_eq!(
                background_appearance(supported, chrome(style, active)),
                WindowBackgroundAppearance::Opaque
            );
        }
    }

    #[test]
    fn glass_state_uses_the_platform_material() {
        assert_eq!(
            background_appearance(true, chrome(ThemeStyle::Glass, true)),
            imp::GLASS_BACKGROUND
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_uses_mica_not_acrylic() {
        assert_eq!(
            imp::GLASS_BACKGROUND,
            WindowBackgroundAppearance::MicaBackdrop
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_unsupported_session_is_opaque() {
        if !backdrop_supported() {
            assert_eq!(
                initial_background(ThemeStyle::Glass),
                WindowBackgroundAppearance::Opaque
            );
        }
    }
}
