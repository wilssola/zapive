//! Settings card and row (`settings-card.slint`, `settings-row.slint`).

use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::gpui_ui::theme;

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// One row of a card: label (and optional second line) with the control on the
/// right (`control`). With `on_click` the whole row is a button.
#[derive(IntoElement)]
pub struct SettingsRow {
    id: ElementId,
    label: SharedString,
    detail: Option<SharedString>,
    icon: Option<Icon>,
    control: Option<AnyElement>,
    on_click: Option<ClickHandler>,
}

impl SettingsRow {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self { id: id.into(), label: label.into(), detail: None, icon: None, control: None, on_click: None }
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        let detail = detail.into();
        self.detail = (!detail.is_empty()).then_some(detail);
        self
    }

    pub fn icon(mut self, icon: impl Into<Icon>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.control = Some(control.into_any_element());
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for SettingsRow {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let clickable = self.on_click.is_some();
        let mut row = div()
            .id(self.id)
            .flex()
            .items_center()
            .gap(px(12.))
            .min_h(px(46.))
            .px(px(14.))
            .py(px(8.))
            .hover(move |s| s.bg(p.hover))
            .when(clickable, |d| {
                d.cursor_pointer()
                    .focusable()
                    .tab_stop(true)
                    .role(Role::Button)
                    .aria_label(self.label.clone())
                    .focus_visible(|s| s.shadow(p.focus_ring()))
            })
            .when_some(self.icon, |d, icon| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .size(px(32.))
                        .rounded(px(8.))
                        .bg(p.hover)
                        .child(icon.with_size(px(18.)).text_color(p.icon)),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(div().text_size(px(14.)).text_color(p.text).child(self.label))
                    .when_some(self.detail, |d, detail| {
                        d.child(div().text_size(px(12.)).text_color(p.text_dim).child(detail))
                    }),
            )
            .when_some(self.control, |d, control| d.child(div().flex_shrink_0().child(control)));
        if let Some(handler) = self.on_click {
            row = row.on_click(move |event, window, cx| handler(event, window, cx));
        }
        row
    }
}

/// Titled group of rows on a rounded card, with an optional hint underneath.
#[derive(IntoElement)]
pub struct SettingsCard {
    title: SharedString,
    hint: Option<SharedString>,
    rows: Vec<AnyElement>,
}

impl SettingsCard {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self { title: title.into(), hint: None, rows: Vec::new() }
    }

    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        let hint = hint.into();
        self.hint = (!hint.is_empty()).then_some(hint);
        self
    }

    pub fn row(mut self, row: impl IntoElement) -> Self {
        self.rows.push(row.into_any_element());
        self
    }
}

impl RenderOnce for SettingsCard {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.text)
                    .child(self.title),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .py(px(2.))
                    .rounded(px(10.))
                    .overflow_hidden()
                    .bg(p.card)
                    .border_1()
                    .border_color(p.card_border())
                    .children(self.rows),
            )
            .when_some(self.hint, |d, hint| {
                d.child(div().text_size(px(12.)).text_color(p.text_dim).child(hint))
            })
    }
}
