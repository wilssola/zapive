//! Privacy veil overlay (`ui/components/privacy-veil.slint`).
//!
//! An opaque or see-through cover in the surface colour with soft "text-line"
//! bars, drawn with plain quads (no blur). All geometry and the "is this
//! surface covered right now" decision live in `frontend::privacy`
//! ([`veil_layout`], [`PrivacySettings::hides`]); this module only paints.
//!
//! Place it last inside a `relative()` parent: it is `absolute` and fills the
//! parent, and it never occludes the pointer, so hover/click targets below it
//! still receive input (the owners drive the reveal state themselves).
//!
//! Accessibility: the veil is purely visual. Owners must not expose the
//! hidden text, names or thumbnails through `aria_label`s while
//! [`PrivacySettings::hides`] is true.

use gpui_kit::*;

use super::theme::{self, Color};
use crate::frontend::privacy::{
    BAR_ALPHA, PrivacySettings, Reveal, Surface, VeilKind, veil_layout,
};

#[derive(IntoElement)]
pub struct PrivacyVeil {
    kind: VeilKind,
    tint: Option<Color>,
    radius: Pixels,
}

impl PrivacyVeil {
    pub fn new(kind: VeilKind) -> Self {
        Self { kind, tint: None, radius: px(0.) }
    }

    /// See-through veil over text its owner already made transparent.
    pub fn text() -> Self {
        Self::new(VeilKind::Text)
    }

    /// Opaque cover over bubbles and cards (Slint `cover: true`).
    pub fn cover() -> Self {
        Self::new(VeilKind::Cover)
    }

    /// Opaque cover over pictures and video (Slint `blur > 12px`).
    #[allow(dead_code)]
    pub fn media() -> Self {
        Self::new(VeilKind::Media)
    }

    /// Maps a Slint call-site (`blur`, `cover`) pair.
    #[allow(dead_code)]
    pub fn from_blur(blur: f32, cover: bool) -> Self {
        Self::new(VeilKind::from_blur(blur, cover))
    }

    /// The veil only when `surface` is hidden under `settings` and `reveal`;
    /// `None` means draw nothing (the Slint `if root.blur-x && !hover`).
    #[allow(dead_code)]
    pub fn when_hidden(
        settings: &PrivacySettings,
        surface: Surface,
        reveal: Reveal,
        kind: VeilKind,
    ) -> Option<Self> {
        settings.hides(surface, reveal).then(|| Self::new(kind))
    }

    /// Surface colour the veil melts into (Slint `tint`; default panel).
    pub fn tint(mut self, tint: Color) -> Self {
        self.tint = Some(tint);
        self
    }

    pub fn radius(mut self, radius: Pixels) -> Self {
        self.radius = radius;
        self
    }

    #[allow(dead_code)]
    pub fn kind(&self) -> VeilKind {
        self.kind
    }
}

impl RenderOnce for PrivacyVeil {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let tint = self.tint.unwrap_or(p.panel);
        let bar_color = p.text_dim.with_alpha(BAR_ALPHA);
        let kind = self.kind;
        let radius = self.radius;
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let layout = veil_layout(
                    kind,
                    f32::from(bounds.size.width),
                    f32::from(bounds.size.height),
                );
                window.paint_quad(
                    fill(bounds, tint.with_alpha(layout.tint_alpha)).corner_radii(radius),
                );
                for bar in layout.bars {
                    let origin = bounds.origin + point(px(bar.x), px(bar.y));
                    let bar_bounds = Bounds { origin, size: size(px(bar.width), px(bar.height)) };
                    window.paint_quad(fill(bar_bounds, bar_color).corner_radii(px(bar.radius)));
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_blur_follows_slint_thresholds() {
        assert_eq!(PrivacyVeil::from_blur(8.0, false).kind(), VeilKind::Text);
        assert_eq!(PrivacyVeil::from_blur(8.0, true).kind(), VeilKind::Cover);
        assert_eq!(PrivacyVeil::from_blur(20.0, false).kind(), VeilKind::Media);
        assert_eq!(PrivacyVeil::from_blur(12.0, false).kind(), VeilKind::Text);
    }

    #[test]
    fn when_hidden_respects_flags_and_reveal() {
        let settings = PrivacySettings { messages: true, ..PrivacySettings::default() };
        let hidden = PrivacyVeil::when_hidden(&settings, Surface::MessageText, Reveal::NONE, VeilKind::Text);
        assert!(hidden.is_some());
        let revealed = PrivacyVeil::when_hidden(&settings, Surface::MessageText, Reveal::HOVER, VeilKind::Text);
        assert!(revealed.is_none());
        let off = PrivacyVeil::when_hidden(&settings, Surface::ChatName, Reveal::NONE, VeilKind::Text);
        assert!(off.is_none());
    }
}
