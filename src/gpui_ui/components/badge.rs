//! Unread/count pill (`icon-button.slint` badge and the chat-row unread pill).

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::gpui_ui::theme::{self, Color};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeKind {
    /// Cut out of an icon button: 2px border, 10px text, capped at `99+`.
    Rail,
    /// Chat-row unread pill: 11px text, the full count.
    Row,
}

/// Text inside the pill; `None` when there is nothing to show.
pub fn badge_label(kind: BadgeKind, count: u32) -> Option<String> {
    match (kind, count) {
        (_, 0) => None,
        (BadgeKind::Rail, n) if n > 99 => Some("99+".to_string()),
        (_, n) => Some(n.to_string()),
    }
}

#[derive(IntoElement)]
pub struct Badge {
    kind: BadgeKind,
    count: u32,
    dot: bool,
    border: Option<Color>,
}

impl Badge {
    pub fn rail(count: u32) -> Self {
        Self { kind: BadgeKind::Rail, count, dot: false, border: None }
    }

    pub fn row(count: u32) -> Self {
        Self { kind: BadgeKind::Row, count, dot: false, border: None }
    }

    /// Small dot without a number (Slint `badge-dot`).
    pub fn dot() -> Self {
        Self { kind: BadgeKind::Rail, count: 0, dot: true, border: None }
    }

    /// Colour of the ring that cuts the badge out of its icon
    /// (Slint `badge-border`; defaults to `Palette::badge_cut`).
    pub fn border(mut self, color: Color) -> Self {
        self.border = Some(color);
        self
    }

    pub fn is_visible(&self) -> bool {
        self.dot || self.count > 0
    }
}

impl RenderOnce for Badge {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let label = badge_label(self.kind, self.count);
        let ring = self.kind == BadgeKind::Rail;
        let size = if label.is_some() { 20.0 } else { 10.0 };
        div()
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .h(px(size))
            .min_w(px(size))
            .rounded(px(size / 2.0))
            .bg(p.accent)
            .when(ring, |d| d.border_2().border_color(self.border.unwrap_or(p.badge_cut)))
            .when_some(label, |d, text| {
                d.px(px(if ring { 4.0 } else { 6.0 }))
                    .text_size(px(if ring { 10.0 } else { 11.0 }))
                    .font_weight(FontWeight::BOLD)
                    .text_color(Color::WHITE)
                    .child(text)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rail_caps_at_99_plus() {
        assert_eq!(badge_label(BadgeKind::Rail, 0), None);
        assert_eq!(badge_label(BadgeKind::Rail, 7).as_deref(), Some("7"));
        assert_eq!(badge_label(BadgeKind::Rail, 99).as_deref(), Some("99"));
        assert_eq!(badge_label(BadgeKind::Rail, 100).as_deref(), Some("99+"));
    }

    #[test]
    fn row_shows_the_full_count() {
        assert_eq!(badge_label(BadgeKind::Row, 1234).as_deref(), Some("1234"));
    }

    #[test]
    fn visibility() {
        assert!(!Badge::rail(0).is_visible());
        assert!(Badge::rail(1).is_visible());
        assert!(Badge::dot().is_visible());
    }
}
