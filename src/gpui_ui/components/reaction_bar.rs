//! Quick-reaction pill (`app-window.slint` "Quick reactions"): six fixed emoji, each
//! a button, then a "more reactions" button that opens the full picker. Stateless:
//! the owner decides when it shows and handles `on_react` / `on_more`.
//!
//! [`ReactionTrigger`] is the round hover action that opens the pill on a message
//! (`reaction-button`). Both use the same focus ring and tab stop as the rest of
//! the design system.

use std::rc::Rc;

use gpui_kit::component::{Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::frontend::i18n::{tr, tr_args};
use crate::gpui_ui::emoji::emoji_text;
use crate::gpui_ui::icons::AppIcon;
use crate::gpui_ui::theme;

pub const QUICK_EMOJI: [&str; 6] = ["\u{1f44d}", "\u{2764}\u{fe0f}", "\u{1f602}", "\u{1f62e}", "\u{1f622}", "\u{1f64f}"];
pub const WIDTH: f32 = 252.0;
pub const HEIGHT: f32 = 44.0;
const CELL_SIZE: f32 = 30.0;
const MORE_SIZE: f32 = 32.0;
const GLYPH_SIZE: f32 = 20.0;
const TRIGGER_SIZE: f32 = 32.0;

type EmojiHandler = Rc<dyn Fn(&str, &mut Window, &mut App) + 'static>;
type ClickHandler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

/// Accessible name of one emoji button (`accessibility.react_with`, `{0}` = emoji).
pub fn react_label(emoji: &str) -> String {
    tr_args("accessibility.react_with", &[emoji])
}

#[derive(IntoElement)]
pub struct ReactionBar {
    id: ElementId,
    on_react: Option<EmojiHandler>,
    on_more: Option<ClickHandler>,
}

impl ReactionBar {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { id: id.into(), on_react: None, on_more: None }
    }

    /// Called with the picked emoji, one of [`QUICK_EMOJI`].
    pub fn on_react(mut self, handler: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_react = Some(Rc::new(handler));
        self
    }

    /// Called by the trailing "more reactions" button.
    pub fn on_more(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_more = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ReactionBar {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let ring = p.focus_ring();

        let mut row = h_flex()
            .id(self.id)
            .w(px(WIDTH))
            .h(px(HEIGHT))
            .px(px(8.))
            .gap(px(4.))
            .items_center()
            .rounded(px(HEIGHT / 2.))
            .bg(p.panel)
            .when(p.glass, |d| d.border_1().border_color(p.glass_rim))
            .shadow(vec![BoxShadow::new(px(0.), px(2.), p.glass_shadow.hsla()).blur_radius(px(8.))]);

        for (ix, emoji) in QUICK_EMOJI.iter().copied().enumerate() {
            let handler = self.on_react.clone();
            let ring = ring.clone();
            row = row.child(
                div()
                    .id(("reaction-quick", ix))
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .size(px(CELL_SIZE))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .focusable()
                    .tab_stop(true)
                    .role(Role::Button)
                    .aria_label(react_label(emoji))
                    .hover(move |s| s.bg(p.menu_hover))
                    .focus_visible(move |s| s.shadow(ring.clone()))
                    .on_click(move |_, window, cx| {
                        if let Some(handler) = &handler {
                            handler(emoji, window, cx);
                        }
                    })
                    .child(emoji_text(emoji).text_size(px(GLYPH_SIZE))),
            );
        }

        let more = self.on_more;
        let more_ring = p.focus_ring();
        row.child(
            div()
                .id("reaction-more")
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .size(px(MORE_SIZE))
                .rounded(px(MORE_SIZE / 2.))
                .bg(p.tile)
                .cursor_pointer()
                .focusable()
                .tab_stop(true)
                .role(Role::Button)
                .aria_label(tr("accessibility.more_reactions"))
                .hover(move |s| s.bg(p.menu_hover))
                .focus_visible(move |s| s.shadow(more_ring.clone()))
                .on_click(move |_, window, cx| {
                    if let Some(handler) = &more {
                        handler(window, cx);
                    }
                })
                .child(AppIcon::Plus.icon().with_size(px(16.)).text_color(p.text_dim)),
        )
    }
}

/// Round hover action that opens the reaction pill on a message.
#[derive(IntoElement)]
pub struct ReactionTrigger {
    id: ElementId,
    label: SharedString,
    on_click: Option<ClickHandler>,
}

impl ReactionTrigger {
    /// `label` is the accessible name (`message.menu.react`).
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self { id: id.into(), label: label.into(), on_click: None }
    }

    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ReactionTrigger {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let ring = p.focus_ring();
        let mut trigger = div()
            .id(self.id)
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .size(px(TRIGGER_SIZE))
            .rounded(px(TRIGGER_SIZE / 2.))
            .bg(p.panel)
            .cursor_pointer()
            .focusable()
            .tab_stop(true)
            .role(Role::Button)
            .aria_label(self.label)
            .hover(move |s| s.bg(p.menu_hover))
            .focus_visible(move |s| s.shadow(ring.clone()))
            .child(AppIcon::MoodSmile.icon().with_size(px(18.)).text_color(p.icon));
        if let Some(handler) = self.on_click {
            trigger = trigger.on_click(move |_, window, cx| handler(window, cx));
        }
        trigger
    }
}
