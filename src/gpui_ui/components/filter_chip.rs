//! Pill tab for the chat filters (`filter-chip.slint`).

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::gpui_ui::theme::{self, Color, Palette};

/// Text colour of the chip (Slint: active -> `#c5f1db` on dark / accent on light).
pub fn chip_text_color(p: &Palette, active: bool) -> Color {
    if !active {
        p.text_dim
    } else if p.dark {
        Color(0xc5f1_dbff)
    } else {
        p.accent
    }
}

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct FilterChip {
    id: ElementId,
    label: SharedString,
    count: u32,
    active: bool,
    on_click: Option<ClickHandler>,
}

impl FilterChip {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self { id: id.into(), label: label.into(), count: 0, active: false, on_click: None }
    }

    pub fn count(mut self, count: u32) -> Self {
        self.count = count;
        self
    }

    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for FilterChip {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let active = self.active;
        let text = chip_text_color(&p, active);
        let border = if active {
            p.chip_active_border
        } else if p.glass {
            p.glass_rim_soft
        } else {
            p.border
        };
        let bg = if active { p.chip_active_bg } else { p.chip_bg };
        let mut chip = div()
            .id(self.id)
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(5.))
            .h(px(28.))
            .px(px(11.))
            .rounded(px(14.))
            .border_1()
            .border_color(border)
            .bg(bg)
            .text_size(px(11.))
            .text_color(text)
            .cursor_pointer()
            .focusable()
            .tab_stop(true)
            .role(Role::Tab)
            .aria_label(self.label.clone())
            .aria_selected(active)
            .focus_visible(|s| s.shadow(p.focus_ring()))
            .when(!active, |d| d.hover(move |s| s.bg(p.selected)))
            .active(|s| s.opacity(0.84))
            .child(
                div()
                    .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                    .child(self.label),
            )
            .when(self.count > 0, |d| {
                d.child(div().font_weight(FontWeight::SEMIBOLD).child(self.count.to_string()))
            });
        if let Some(handler) = self.on_click {
            chip = chip.on_click(move |event, window, cx| handler(event, window, cx));
        }
        chip
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_colour_follows_slint() {
        let dark = Palette::resolve(true, false);
        let light = Palette::resolve(false, false);
        assert_eq!(chip_text_color(&dark, false), dark.text_dim);
        assert_eq!(chip_text_color(&dark, true), Color(0xc5f1_dbff));
        assert_eq!(chip_text_color(&light, true), light.accent);
    }
}
