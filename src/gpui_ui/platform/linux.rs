use gpui_kit::{Window, WindowBackgroundAppearance};

use super::Chrome;

/// Compositor blur. Same gate as `apply_native_backdrop` in `src/main.rs`
/// (Slint `set_blur(true)`): only KDE Plasma on Wayland.
pub const GLASS_BACKGROUND: WindowBackgroundAppearance = WindowBackgroundAppearance::Blurred;

fn is_kde_wayland(session: Option<&str>, desktop: Option<&str>) -> bool {
    session.is_some_and(|session| session.eq_ignore_ascii_case("wayland"))
        && desktop.is_some_and(|desktop| desktop.to_ascii_uppercase().contains("KDE"))
}

pub fn backdrop_supported() -> bool {
    is_kde_wayland(
        std::env::var("XDG_SESSION_TYPE").ok().as_deref(),
        std::env::var("XDG_CURRENT_DESKTOP").ok().as_deref(),
    )
}

#[derive(Default)]
pub struct Native;

impl Native {
    pub fn apply(
        &mut self,
        _window: &mut Window,
        _chrome: Chrome,
        _supported: bool,
        _glass: bool,
    ) {
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blur_only_on_kde_wayland() {
        assert!(is_kde_wayland(Some("wayland"), Some("KDE")));
        assert!(is_kde_wayland(Some("Wayland"), Some("plasma:KDE")));
        assert!(!is_kde_wayland(Some("x11"), Some("KDE")));
        assert!(!is_kde_wayland(Some("wayland"), Some("GNOME")));
        assert!(!is_kde_wayland(None, Some("KDE")));
        assert!(!is_kde_wayland(Some("wayland"), None));
    }
}
