//! Round accent button for dialogs (`dialog-button.slint`).

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::gpui_ui::theme::{self, Color, Palette};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogButtonStyle {
    Secondary,
    Primary,
    PrimaryDanger,
}

/// Resting and hover background (Slint `dialog-button.slint`). `None` means
/// transparent.
pub fn background(p: &Palette, style: DialogButtonStyle, hovered: bool) -> Option<Color> {
    match (style, hovered) {
        (DialogButtonStyle::PrimaryDanger, false) => Some(Color(0xea00_38ff)),
        (DialogButtonStyle::PrimaryDanger, true) => Some(Color(0xc930_2cff)),
        (DialogButtonStyle::Primary, false) => Some(p.accent),
        (DialogButtonStyle::Primary, true) => Some(p.accent.darker(0.15)),
        (DialogButtonStyle::Secondary, true) => Some(p.selected),
        (DialogButtonStyle::Secondary, false) => p.glass.then_some(p.glass_fill_soft),
    }
}

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct DialogButton {
    id: ElementId,
    label: SharedString,
    primary: bool,
    danger: bool,
    disabled: bool,
    on_click: Option<ClickHandler>,
}

impl DialogButton {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self { id: id.into(), label: label.into(), primary: false, danger: false, disabled: false, on_click: None }
    }

    pub fn primary(mut self, primary: bool) -> Self {
        self.primary = primary;
        self
    }

    /// Slint `enabled: false`: dimmed, not focusable, ignores clicks.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Only affects primary buttons, like the Slint component.
    pub fn danger(mut self, danger: bool) -> Self {
        self.danger = danger;
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    fn style(&self) -> DialogButtonStyle {
        match (self.primary, self.danger) {
            (true, true) => DialogButtonStyle::PrimaryDanger,
            (true, false) => DialogButtonStyle::Primary,
            _ => DialogButtonStyle::Secondary,
        }
    }
}

impl RenderOnce for DialogButton {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let style = self.style();
        let rest = background(&p, style, false);
        let hover = background(&p, style, true);
        let text = if self.primary { Color::WHITE } else { p.accent_text };
        let bordered = !self.primary && p.glass;
        let mut button = div()
            .id(self.id)
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .h(px(36.))
            .px(px(16.))
            .rounded(px(18.))
            .text_size(px(14.))
            .font_weight(FontWeight::BOLD)
            .text_color(text)
            .role(Role::Button)
            .aria_label(self.label.clone())
            .when_some(rest, |d, c| d.bg(c))
            .when(bordered, |d| d.border_1().border_color(p.glass_rim_soft))
            .when(self.disabled, |d| d.opacity(0.5))
            .when(!self.disabled, |d| {
                d.cursor_pointer()
                    .focusable()
                    .tab_stop(true)
                    .when_some(hover, |d, c| d.hover(move |s| s.bg(c)))
                    .focus_visible(|s| s.shadow(p.focus_ring()))
                    .active(|s| s.opacity(0.84))
            })
            .child(self.label);
        if self.disabled {
            return button;
        }
        if let Some(handler) = self.on_click {
            button = button.on_click(move |event, window, cx| handler(event, window, cx));
        }
        button
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_follow_slint() {
        let p = Palette::resolve(true, false);
        assert_eq!(background(&p, DialogButtonStyle::Primary, false), Some(p.accent));
        assert_eq!(background(&p, DialogButtonStyle::PrimaryDanger, false), Some(Color(0xea00_38ff)));
        assert_eq!(background(&p, DialogButtonStyle::PrimaryDanger, true), Some(Color(0xc930_2cff)));
        assert_eq!(background(&p, DialogButtonStyle::Secondary, false), None);
        assert_eq!(background(&p, DialogButtonStyle::Secondary, true), Some(p.selected));
    }

    #[test]
    fn secondary_rests_on_soft_glass() {
        let p = Palette::resolve(true, true);
        assert_eq!(background(&p, DialogButtonStyle::Secondary, false), Some(p.glass_fill_soft));
    }

    #[test]
    fn danger_only_applies_to_primary() {
        let b = DialogButton::new("x", "Cancel").danger(true);
        assert_eq!(b.style(), DialogButtonStyle::Secondary);
        assert_eq!(b.primary(true).style(), DialogButtonStyle::PrimaryDanger);
    }
}
