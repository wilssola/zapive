//! Square icon button with optional badge and tooltip (`icon-button.slint`).

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::badge::Badge;
use crate::gpui_ui::icons::AppIcon;
use crate::gpui_ui::theme::{self, Color};

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    icon: Icon,
    label: SharedString,
    tip: Option<SharedString>,
    active: bool,
    disabled: bool,
    size: Pixels,
    icon_size: Pixels,
    radius: Pixels,
    tint: Option<Color>,
    hover_tint: Option<Color>,
    background: Option<Color>,
    badge_count: u32,
    badge_dot: bool,
    badge_border: Option<Color>,
    on_click: Option<ClickHandler>,
}

impl IconButton {
    /// `label` is the accessible name (Slint `label`); it is also the tooltip
    /// unless `tip` is set.
    pub fn new(id: impl Into<ElementId>, icon: impl Into<Icon>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            icon: icon.into(),
            label: label.into(),
            tip: None,
            active: false,
            disabled: false,
            size: px(40.),
            icon_size: px(22.),
            radius: px(8.),
            tint: None,
            hover_tint: None,
            background: None,
            badge_count: 0,
            badge_dot: false,
            badge_border: None,
            on_click: None,
        }
    }

    pub fn app_icon(id: impl Into<ElementId>, icon: AppIcon, label: impl Into<SharedString>) -> Self {
        Self::new(id, icon.icon(), label)
    }

    pub fn tip(mut self, tip: impl Into<SharedString>) -> Self {
        self.tip = Some(tip.into());
        self
    }

    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }

    pub fn icon_size(mut self, size: Pixels) -> Self {
        self.icon_size = size;
        self
    }

    pub fn radius(mut self, radius: Pixels) -> Self {
        self.radius = radius;
        self
    }

    pub fn tint(mut self, color: Color) -> Self {
        self.tint = Some(color);
        self
    }

    pub fn hover_tint(mut self, color: Color) -> Self {
        self.hover_tint = Some(color);
        self
    }

    pub fn background(mut self, color: Color) -> Self {
        self.background = Some(color);
        self
    }

    pub fn badge(mut self, count: u32) -> Self {
        self.badge_count = count;
        self
    }

    pub fn badge_dot(mut self, dot: bool) -> Self {
        self.badge_dot = dot;
        self
    }

    pub fn badge_border(mut self, color: Color) -> Self {
        self.badge_border = Some(color);
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for IconButton {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let tint = self.tint.unwrap_or(p.icon);
        let hover_tint = self.hover_tint.unwrap_or(tint);
        let rest_bg = self.background.unwrap_or(Color::TRANSPARENT);
        let bg = if self.active { p.selected } else { rest_bg };
        let tip = self.tip.clone().unwrap_or_else(|| self.label.clone());
        let disabled = self.disabled;
        let badge = Badge::rail(self.badge_count);
        let show_badge = self.badge_count > 0 || self.badge_dot;
        let badge = if self.badge_dot && self.badge_count == 0 { Badge::dot() } else { badge };
        let badge = badge.border(self.badge_border.unwrap_or(p.badge_cut));

        let mut button = div()
            .id(self.id)
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .size(self.size)
            .rounded(self.radius)
            .bg(bg)
            .text_color(tint)
            .role(Role::Button)
            .aria_label(self.label)
            .when(disabled, |d| d.opacity(0.5))
            .when(!disabled, |d| {
                d.focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .focus_visible(|s| s.shadow(p.focus_ring()))
                    .when(!self.active, |d| {
                        d.hover(move |s| s.bg(p.hover).text_color(hover_tint))
                    })
                    .active(|s| s.opacity(0.82))
                    .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            })
            .child(self.icon.with_size(self.icon_size).text_color(tint));

        if !disabled && let Some(handler) = self.on_click {
            button = button.on_click(move |event, window, cx| handler(event, window, cx));
        }
        button.when(show_badge, |d| {
            d.child(div().absolute().top(px(-2.)).right(px(-2.)).child(badge))
        })
    }
}
