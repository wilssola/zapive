//! Round avatar: picture, or coloured disc with the initial (`avatar.slint`).

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::gpui_ui::theme::{self, Color};

/// Slint rule: the letter is drawn only without a picture, and hidden while the
/// privacy blur is on and the user has not revealed it. The colour stays so
/// contacts remain tellable apart.
pub fn initial_visible(has_image: bool, privacy_blurred: bool, privacy_reveal: bool) -> bool {
    !has_image && !(privacy_blurred && !privacy_reveal)
}

#[derive(IntoElement)]
pub struct Avatar {
    size: Pixels,
    initial: SharedString,
    color_idx: usize,
    image: Option<ImageSource>,
    privacy_blurred: bool,
    privacy_reveal: bool,
}

impl Avatar {
    pub fn new(size: Pixels, initial: impl Into<SharedString>, color_idx: usize) -> Self {
        Self {
            size,
            initial: initial.into(),
            color_idx,
            image: None,
            privacy_blurred: false,
            privacy_reveal: false,
        }
    }

    pub fn image(mut self, source: impl Into<ImageSource>) -> Self {
        self.image = Some(source.into());
        self
    }

    pub fn privacy(mut self, blurred: bool, reveal: bool) -> Self {
        self.privacy_blurred = blurred;
        self.privacy_reveal = reveal;
        self
    }
}

impl RenderOnce for Avatar {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let has_image = self.image.is_some();
        let show_initial = initial_visible(has_image, self.privacy_blurred, self.privacy_reveal);
        let size = self.size;
        div()
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .size(size)
            .rounded_full()
            .overflow_hidden()
            .when(!has_image, |d| d.bg(theme::avatar_color(self.color_idx)))
            .when_some(self.image, |d, source| {
                d.child(img(source).size_full().object_fit(ObjectFit::Cover))
            })
            .when(show_initial, |d| {
                d.text_size(size * 0.4)
                    .text_color(Color::WHITE)
                    .child(self.initial)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_follows_slint_rule() {
        assert!(initial_visible(false, false, false));
        assert!(!initial_visible(true, false, false));
        assert!(!initial_visible(false, true, false));
        assert!(initial_visible(false, true, true));
    }
}
