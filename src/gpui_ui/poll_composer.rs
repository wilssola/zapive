#![allow(dead_code)]

//! Create-a-poll dialog (`ui/components/poll-composer.slint`): a question,
//! 2..=12 options and a multi-answer switch.
//!
//! [`PollComposer`] is a view hosted by the shell overlay layer as
//! `OverlayAnchor::Fill` (it renders `components::Modal`, which paints its own
//! scrim). All editing rules live in the pure [`PollDraft`]; the text fields
//! are `gpui_kit::component::input` states kept in sync with the draft.
//! Sending hands `(question, 12 padded option slots, multiple)` to the owner,
//! the same shape as Slint's `create-poll(string, [string], bool)` callback,
//! which `bridge::polls::create_poll` already sanitizes.

use std::rc::Rc;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::frontend::i18n::tr;
use crate::gpui_ui::components::dialog_button::DialogButton;
use crate::gpui_ui::components::icon_button::IconButton;
use crate::gpui_ui::components::modal::Modal;
use crate::gpui_ui::components::toggle::Toggle;
use crate::gpui_ui::icons::AppIcon;
use crate::gpui_ui::shell::{OverlayAnchor, OverlayHandle, OverlayOptions};
use crate::gpui_ui::theme;

pub const OVERLAY_ID: &str = "poll-composer";
pub const MIN_OPTIONS: usize = 2;
pub const MAX_OPTIONS: usize = 12;
pub const PANEL_WIDTH: f32 = 440.0;
const FIELD_HEIGHT: f32 = 40.0;
const OPTION_HEIGHT: f32 = 38.0;

/// Editing state of the dialog (the Slint `question`, `o0..o11`, `count`,
/// `multi` properties).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PollDraft {
    pub question: String,
    pub options: Vec<String>,
    pub multiple: bool,
}

impl Default for PollDraft {
    fn default() -> Self {
        Self { question: String::new(), options: vec![String::new(); MIN_OPTIONS], multiple: false }
    }
}

impl PollDraft {
    pub fn count(&self) -> usize {
        self.options.len()
    }

    pub fn can_add(&self) -> bool {
        self.count() < MAX_OPTIONS
    }

    pub fn can_remove(&self) -> bool {
        self.count() > MIN_OPTIONS
    }

    pub fn add_option(&mut self) -> bool {
        if !self.can_add() {
            return false;
        }
        self.options.push(String::new());
        true
    }

    /// Removes option `i`, shifting the later ones up. No-op at the minimum.
    pub fn remove_option(&mut self, i: usize) -> bool {
        if !self.can_remove() || i >= self.count() {
            return false;
        }
        self.options.remove(i);
        true
    }

    pub fn set_option(&mut self, i: usize, value: &str) {
        if let Some(slot) = self.options.get_mut(i) {
            *slot = value.to_string();
        }
    }

    /// Slint `filled`: shown options that are not empty.
    pub fn filled(&self) -> usize {
        self.options.iter().filter(|o| !o.is_empty()).count()
    }

    /// Slint `valid`: a question and at least two filled options.
    pub fn is_valid(&self) -> bool {
        !self.question.is_empty() && self.filled() >= 2
    }

    /// The twelve slots Slint handed to `create-poll`, unused ones empty.
    pub fn padded_options(&self) -> Vec<String> {
        let mut slots = self.options.clone();
        slots.resize(MAX_OPTIONS, String::new());
        slots
    }
}

/// What the owner receives when the poll is sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewPoll {
    pub question: String,
    /// Always [`MAX_OPTIONS`] slots; empty ones are ignored by the bridge.
    pub options: Vec<String>,
    pub multiple: bool,
}

type CreateHandler = Rc<dyn Fn(NewPoll, &mut Window, &mut App)>;

pub struct PollComposer {
    draft: PollDraft,
    question: Entity<InputState>,
    options: Vec<Entity<InputState>>,
    overlay: OverlayHandle,
    on_create: CreateHandler,
    subscriptions: Vec<Subscription>,
}

impl PollComposer {
    pub fn new(
        overlay: OverlayHandle,
        on_create: impl Fn(NewPoll, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let question = cx.new(|cx| InputState::new(window, cx).placeholder(tr("poll.composer.question_placeholder")));
        let mut this = Self {
            draft: PollDraft::default(),
            question: question.clone(),
            options: Vec::new(),
            overlay,
            on_create: Rc::new(on_create),
            subscriptions: Vec::new(),
        };
        this.subscriptions.push(cx.subscribe_in(&question, window, |this, state, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.draft.question = state.read(cx).value().to_string();
                cx.notify();
            }
        }));
        for _ in 0..MIN_OPTIONS {
            this.push_option_input(window, cx);
        }
        this
    }

    pub fn draft(&self) -> &PollDraft {
        &self.draft
    }

    fn push_option_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let index = self.options.len();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(tr("poll.composer.option_placeholder")));
        self.subscriptions.push(cx.subscribe_in(&input, window, move |this, state, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                let value = state.read(cx).value().to_string();
                this.draft.set_option(index, &value);
                cx.notify();
            }
        }));
        self.options.push(input);
    }

    fn add_option(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.draft.add_option() {
            return;
        }
        if self.options.len() < self.draft.count() {
            self.push_option_input(window, cx);
        }
        let last = self.draft.count() - 1;
        self.options[last].update(cx, |state, cx| state.set_value("", window, cx));
        self.options[last].read(cx).focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    fn remove_option(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.draft.remove_option(i) {
            return;
        }
        for j in i..self.draft.count() {
            let value = self.draft.options[j].clone();
            self.options[j].update(cx, |state, cx| state.set_value(value, window, cx));
        }
        let spare = self.draft.count();
        self.options[spare].update(cx, |state, cx| state.set_value("", window, cx));
        cx.notify();
    }

    fn close(&self, window: &mut Window, cx: &mut App) {
        let overlay = self.overlay.clone();
        window.defer(cx, move |_, cx| {
            overlay.close(OVERLAY_ID, cx);
        });
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.draft.is_valid() {
            return;
        }
        let poll = NewPoll {
            question: self.draft.question.clone(),
            options: self.draft.padded_options(),
            multiple: self.draft.multiple,
        };
        let handler = self.on_create.clone();
        let overlay = self.overlay.clone();
        window.defer(cx, move |window, cx| {
            overlay.close(OVERLAY_ID, cx);
            handler(poll, window, cx);
        });
    }

    fn field(
        &self,
        id: impl Into<ElementId>,
        state: &Entity<InputState>,
        label: String,
        height: f32,
        window: &Window,
        cx: &App,
    ) -> Stateful<Div> {
        let p = theme::palette(cx);
        let focused = state.read(cx).focus_handle(cx).contains_focused(window, cx);
        div()
            .id(id)
            .flex_1()
            .min_w_0()
            .h(px(height))
            .px(px(4.))
            .rounded(px(12.))
            .bg(p.field)
            .border_1()
            .border_color(if focused { p.accent } else { p.field_border })
            .child(Input::new(state).appearance(false).bordered(false).focus_bordered(false).aria_label(label))
    }
}

impl Render for PollComposer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let valid = self.draft.is_valid();
        let count = self.draft.count();
        let can_remove = self.draft.can_remove();
        let multiple = self.draft.multiple;

        let mut option_rows: Vec<AnyElement> = Vec::with_capacity(count);
        for i in 0..count {
            let input = self.options[i].clone();
            option_rows.push(
                h_flex()
                    .id(("poll-option", i))
                    .gap(px(6.))
                    .h(px(OPTION_HEIGHT))
                    .child(self.field(("poll-option-field", i), &input, tr("poll.composer.options"), OPTION_HEIGHT, window, cx))
                    .child(
                        IconButton::app_icon(("poll-option-remove", i), AppIcon::Trash, tr("poll.composer.remove_option"))
                            .size(px(OPTION_HEIGHT))
                            .icon_size(px(18.))
                            .disabled(!can_remove)
                            .on_click(cx.listener(move |this, _, window, cx| this.remove_option(i, window, cx))),
                    )
                    .into_any_element(),
            );
        }

        let question_input = self.question.clone();
        let question_field =
            self.field("poll-question-field", &question_input, tr("poll.composer.question"), FIELD_HEIGHT, window, cx);

        let weak = cx.weak_entity();
        let close_weak = weak.clone();
        let body = v_flex()
            .id("poll-composer-form")
            .p(px(18.))
            .gap(px(10.))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "enter" && event.keystroke.modifiers.secondary(cx) {
                    this.submit(window, cx);
                }
            }))
            .child(
                h_flex()
                    .items_center()
                    .child(
                        div()
                            .id("poll-composer-title")
                            .flex_1()
                            .text_size(px(17.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.text)
                            .role(Role::Heading)
                            .child(tr("poll.composer.title")),
                    )
                    .child(
                        IconButton::app_icon("poll-close", AppIcon::X, tr("common.action.close")).on_click(
                            cx.listener(|this, _, window, cx| this.close(window, cx)),
                        ),
                    ),
            )
            .child(div().text_size(px(12.)).text_color(p.text_dim).child(tr("poll.composer.question")))
            .child(question_field)
            .child(div().text_size(px(12.)).text_color(p.text_dim).child(tr("poll.composer.options")))
            .child(v_flex().gap(px(6.)).children(option_rows))
            .when(self.draft.can_add(), |d| {
                d.child(
                    h_flex()
                        .id("poll-add-option")
                        .h(px(36.))
                        .pl(px(10.))
                        .gap(px(8.))
                        .items_center()
                        .rounded(px(12.))
                        .cursor_pointer()
                        .focusable()
                        .role(Role::Button)
                        .aria_label(tr("poll.composer.add_option"))
                        .hover(move |s| s.bg(p.hover))
                        .focus_visible(move |s| s.shadow(p.focus_ring()))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.add_option(window, cx)))
                        .child(AppIcon::Plus.icon().with_size(px(16.)).text_color(p.accent_text))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.accent_text)
                                .child(tr("poll.composer.add_option")),
                        ),
                )
            })
            .child(
                h_flex()
                    .h(px(48.))
                    .gap(px(12.))
                    .items_center()
                    .child(div().flex_1().text_size(px(14.)).text_color(p.text).child(tr("poll.composer.multiple")))
                    .child(Toggle::new("poll-multiple", multiple, tr("poll.composer.multiple")).on_change(
                        move |on, _, cx| {
                            weak.update(cx, |this, cx| {
                                this.draft.multiple = on;
                                cx.notify();
                            })
                            .ok();
                        },
                    )),
            )
            .child(
                h_flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(DialogButton::new("poll-cancel", tr("message.confirm.cancel")).on_click(
                        cx.listener(|this, _, window, cx| this.close(window, cx)),
                    ))
                    .child(
                        div()
                            .when(!valid, |d| d.opacity(0.4))
                            .child(
                                DialogButton::new("poll-send", tr("poll.composer.send"))
                                    .primary(true)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        if valid {
                                            this.submit(window, cx);
                                        }
                                    })),
                            ),
                    ),
            );

        Modal::new("poll-composer-modal")
            .width(PANEL_WIDTH)
            .label(tr("poll.composer.title"))
            .on_dismiss(move |window, cx| {
                close_weak
                    .update(cx, |this, cx| this.close(window, cx))
                    .ok();
            })
            .child(body)
    }
}

/// Opens the dialog in the shell overlay layer. `on_create` runs after the
/// dialog has closed; the owner must still check that the chat accepts polls.
pub fn open(
    overlay: &OverlayHandle,
    on_create: impl Fn(NewPoll, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let handle = overlay.clone();
    let view = cx.new(|cx| PollComposer::new(handle, on_create, window, cx));
    overlay.open(OVERLAY_ID, OverlayAnchor::Fill, view, OverlayOptions::default().not_dismissible(), cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(question: &str, options: &[&str]) -> PollDraft {
        PollDraft {
            question: question.to_string(),
            options: options.iter().map(|o| o.to_string()).collect(),
            multiple: false,
        }
    }

    #[test]
    fn needs_a_question_and_two_filled_options() {
        assert!(!PollDraft::default().is_valid());
        assert!(!draft("Q", &["a", ""]).is_valid());
        assert!(!draft("", &["a", "b"]).is_valid());
        assert!(draft("Q", &["a", "b"]).is_valid());
    }

    #[test]
    fn option_count_stays_between_two_and_twelve() {
        let mut d = PollDraft::default();
        for _ in 0..20 {
            d.add_option();
        }
        assert_eq!(d.count(), MAX_OPTIONS);
        assert!(!d.can_add());
        for _ in 0..20 {
            d.remove_option(0);
        }
        assert_eq!(d.count(), MIN_OPTIONS);
        assert!(!d.remove_option(0));
    }

    #[test]
    fn removing_shifts_later_options_up() {
        let mut d = draft("Q", &["a", "b", "c"]);
        assert!(d.remove_option(1));
        assert_eq!(d.options, vec!["a", "c"]);
    }

    #[test]
    fn padded_options_always_have_twelve_slots() {
        let d = draft("Q", &["a", "b", "c"]);
        let slots = d.padded_options();
        assert_eq!(slots.len(), MAX_OPTIONS);
        assert_eq!(&slots[..4], &["a", "b", "c", ""]);
    }

    #[test]
    fn hidden_slots_do_not_count_as_filled() {
        let mut d = draft("Q", &["a", "b", "c"]);
        d.remove_option(2);
        assert_eq!(d.filled(), 2);
    }
}
