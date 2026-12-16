//! Menu row for popovers and context menus (`ui/components/rows/menu.slint`):
//! 18px icon, label, optional dimmer detail line and optional submenu chevron.
//! Height is 40px, or 50px with a detail line.

use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::gpui_ui::icons::AppIcon;
use crate::gpui_ui::theme::{self, Color};

pub const HEIGHT: f32 = 40.0;
pub const HEIGHT_WITH_DETAIL: f32 = 50.0;
pub const RADIUS: f32 = 6.0;

pub fn row_height(has_detail: bool) -> f32 {
    if has_detail { HEIGHT_WITH_DETAIL } else { HEIGHT }
}

/// Slint accessible label: `label, detail` when there is a detail line.
pub fn accessible_label(label: &str, detail: &str) -> String {
    if detail.is_empty() { label.to_string() } else { format!("{label}, {detail}") }
}

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct MenuRow {
    id: ElementId,
    icon: Option<Icon>,
    label: SharedString,
    detail: SharedString,
    submenu: bool,
    tint: Option<Color>,
    disabled: bool,
    on_click: Option<ClickHandler>,
}

impl MenuRow {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            icon: None,
            label: label.into(),
            detail: SharedString::default(),
            submenu: false,
            tint: None,
            disabled: false,
            on_click: None,
        }
    }

    pub fn icon(mut self, icon: impl Into<Icon>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    pub fn app_icon(self, icon: AppIcon) -> Self {
        self.icon(icon.icon())
    }

    /// A second, dimmer line under the label ("Muted always").
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = detail.into();
        self
    }

    pub fn submenu(mut self, submenu: bool) -> Self {
        self.submenu = submenu;
        self
    }

    /// Label colour (e.g. `Palette::danger`); the icon follows it. Unset uses
    /// the text colour with the regular icon colour.
    pub fn tint(mut self, tint: Color) -> Self {
        self.tint = Some(tint);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for MenuRow {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let has_detail = !self.detail.is_empty();
        let label_color = self.tint.unwrap_or(p.text);
        let icon_color = self.tint.unwrap_or(p.icon);
        let a11y = accessible_label(&self.label, &self.detail);
        let disabled = self.disabled;

        let mut row = h_flex()
            .id(self.id)
            .w_full()
            .h(px(row_height(has_detail)))
            .flex_shrink_0()
            .items_center()
            .px(px(12.))
            .gap(px(10.))
            .rounded(px(RADIUS))
            .role(Role::Button)
            .aria_label(a11y)
            .when(disabled, |d| d.opacity(0.5))
            .when(!disabled, |d| {
                d.cursor_pointer()
                    .focusable()
                    .tab_stop(true)
                    .hover(move |s| s.bg(p.menu_hover))
                    .focus_visible(move |s| s.shadow(p.focus_ring()))
            })
            .when_some(self.icon, |d, icon| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .child(icon.with_size(px(18.)).text_color(icon_color)),
                )
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .justify_center()
                    .gap(px(1.))
                    .child(div().truncate().text_size(px(14.)).text_color(label_color).child(self.label))
                    .when(has_detail, |d| {
                        d.child(div().truncate().text_size(px(11.)).text_color(p.text_dim).child(self.detail))
                    }),
            )
            .when(self.submenu, |d| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .child(AppIcon::ChevronRight.icon().with_size(px(14.)).text_color(p.text_dim)),
                )
            });
        if !disabled && let Some(handler) = self.on_click {
            row = row.on_click(move |event, window, cx| handler(event, window, cx));
        }
        row
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn height_depends_on_detail() {
        assert_eq!(row_height(false), 40.0);
        assert_eq!(row_height(true), 50.0);
    }

    #[test]
    fn accessible_label_joins_detail() {
        assert_eq!(accessible_label("Mute", ""), "Mute");
        assert_eq!(accessible_label("Mute", "Always"), "Mute, Always");
    }
}
