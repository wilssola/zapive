//! Message-level dialogs (`ui/components/message-dialogs.slint` + the
//! `modal.slint` usage): message details panel, edit-message dialog, plain
//! info dialog, confirm dialog and the reactions list.
//!
//! Each dialog is a small view (`Entity`) opened through the shell overlay
//! layer with `OverlayAnchor::Fill` (the `Modal` component paints the scrim and
//! the panel). A dialog emits one `DialogEvent` for the user's choice and then
//! closes itself; the host subscribes to the returned entity. Programmatic
//! close: `OverlayHandle::close(<ID constant>, cx)`.

use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::frontend::conversation::DeliveryStatus;
use crate::frontend::i18n::{tr, tr_args};
use crate::gpui_ui::components::{Avatar, DialogButton, IconButton, Modal};
use crate::gpui_ui::icons::AppIcon;
use crate::gpui_ui::message_parts::{MessagePalette, ticks};
use crate::gpui_ui::shell::{OverlayAnchor, OverlayHandle, OverlayOptions};
use crate::gpui_ui::theme::{self, Color, Palette};

pub const DETAILS_ID: &str = "dialog:details";
pub const EDIT_ID: &str = "dialog:edit";
pub const INFO_ID: &str = "dialog:info";
pub const CONFIRM_ID: &str = "dialog:confirm";
pub const REACTIONS_ID: &str = "dialog:reactions";

pub const MAX_EDIT_CHARS: usize = 4096;
pub const DETAILS_WIDTH: f32 = 336.0;
pub const EDIT_WIDTH: f32 = 520.0;
pub const INFO_WIDTH: f32 = 480.0;
pub const CONFIRM_WIDTH: f32 = 400.0;
pub const REACTIONS_WIDTH: f32 = 380.0;
const REACTION_ROW_H: f32 = 56.0;
const REACTIONS_MAX_H: f32 = 480.0;

#[derive(Clone, Debug, PartialEq)]
pub enum DialogEvent {
    /// Esc, scrim click or a close/cancel button.
    Dismissed,
    ConfirmAccept,
    ConfirmOther,
    EditSubmit { id: String, text: String },
    ReactionOpenDm { jid: String },
    ReactionRemoveOwn,
}

// ---- Pure helpers ------------------------------------------------------------

/// Slint `can-save`: something to save and within the protocol limit.
pub fn can_save(chars: usize) -> bool {
    chars > 0 && chars <= MAX_EDIT_CHARS
}

/// Character count (not bytes), like Slint's `character-count`.
pub fn char_count(text: &str) -> usize {
    text.chars().count()
}

/// Reactions panel height: `min(480, 108 + tabs + rows * 56)`.
pub fn reactions_height(has_tabs: bool, visible_rows: usize) -> f32 {
    (108.0 + if has_tabs { 44.0 } else { 0.0 } + visible_rows as f32 * REACTION_ROW_H).min(REACTIONS_MAX_H)
}

/// Rows shown for a tab: `None` is "All".
pub fn visible_rows(rows: &[ReactionRowVm], tab: Option<&str>) -> Vec<usize> {
    rows.iter()
        .enumerate()
        .filter(|(_, r)| tab.is_none_or(|emoji| r.emoji == emoji))
        .map(|(i, _)| i)
        .collect()
}

/// Accessible name of a reaction row (`name emoji[, click to remove]`).
pub fn reaction_row_label(row: &ReactionRowVm) -> String {
    let mut label = format!("{} {}", row.name, row.emoji);
    if row.own {
        label.push_str(", ");
        label.push_str(&tr("reactions.click_to_remove"));
    }
    label
}

// ---- View-models --------------------------------------------------------------

/// Slint `DetailRow.kind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetailKind {
    Heading,
    Person,
    ParticipantHeading,
    Status,
    Version,
    Text,
}

impl DetailKind {
    pub fn parse(kind: &str) -> Self {
        match kind {
            "heading" => Self::Heading,
            "person" => Self::Person,
            "participant-heading" => Self::ParticipantHeading,
            "status" => Self::Status,
            "version" => Self::Version,
            _ => Self::Text,
        }
    }
}

#[derive(Clone)]
pub struct DetailRowVm {
    pub kind: DetailKind,
    pub title: String,
    pub text: String,
    pub time: String,
    pub avatar: Option<ImageSource>,
    pub initial: String,
    pub color_idx: usize,
    pub status: DeliveryStatus,
}

#[derive(Clone)]
pub struct DetailsVm {
    pub text: String,
    pub image: Option<ImageSource>,
    pub rows: Vec<DetailRowVm>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReactionTabVm {
    pub emoji: String,
    pub count: u32,
}

#[derive(Clone)]
pub struct ReactionRowVm {
    pub own: bool,
    pub jid: String,
    pub name: String,
    pub emoji: String,
    pub avatar: Option<ImageSource>,
    pub initial: String,
    pub color_idx: usize,
}

// ---- Shared open/close plumbing -----------------------------------------------

fn open_view<V: EventEmitter<DialogEvent> + Render + 'static>(
    handle: &OverlayHandle,
    id: &'static str,
    label: String,
    view: &Entity<V>,
    cx: &mut App,
) {
    let weak = view.downgrade();
    let options = OverlayOptions::default().label(label).on_dismiss(move |_, _, cx| {
        let _ = weak.update(cx, |_, cx| cx.emit(DialogEvent::Dismissed));
    });
    handle.open(id, OverlayAnchor::Fill, view.clone(), options, cx);
}

fn finish<V: EventEmitter<DialogEvent> + 'static>(
    handle: &OverlayHandle,
    id: &'static str,
    event: DialogEvent,
    cx: &mut Context<V>,
) {
    cx.emit(event);
    handle.close(id, cx);
}

fn dialog_title(p: &Palette, size: f32, text: impl Into<SharedString>) -> Div {
    div().truncate().text_size(px(size)).font_weight(FontWeight::BOLD).text_color(p.text.hsla()).child(text.into())
}

fn button_row() -> Div {
    div().flex().flex_row().justify_end().gap(px(8.))
}

// ---- Info dialog (Slint `message-dialog-edit == false`) ------------------------------

pub struct InfoDialog {
    handle: OverlayHandle,
    title: String,
    text: String,
}

impl EventEmitter<DialogEvent> for InfoDialog {}

impl InfoDialog {
    pub fn open(
        handle: &OverlayHandle,
        title: impl Into<String>,
        text: impl Into<String>,
        cx: &mut App,
    ) -> Entity<Self> {
        let title = title.into();
        let view = cx.new(|_| Self { handle: handle.clone(), title: title.clone(), text: text.into() });
        open_view(handle, INFO_ID, title, &view, cx);
        view
    }
}

impl Render for InfoDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let dismiss = cx.listener(|this, _: &ClickEvent, _, cx| finish(&this.handle, INFO_ID, DialogEvent::Dismissed, cx));
        let handle = self.handle.clone();
        let weak = cx.weak_entity();
        Modal::new("info-modal")
            .width(INFO_WIDTH)
            .label(self.title.clone())
            .on_dismiss(move |_, cx| {
                let _ = weak.update(cx, |_, cx| finish(&handle, INFO_ID, DialogEvent::Dismissed, cx));
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .p(px(20.))
                    .gap(px(14.))
                    .child(div().text_size(px(18.)).text_color(p.text.hsla()).child(self.title.clone()))
                    .child(div().text_color(p.text_dim.hsla()).child(self.text.clone()))
                    .child(button_row().child(
                        DialogButton::new("info-close", tr("common.action.close")).on_click(dismiss),
                    )),
            )
            .into_any_element()
    }
}

// ---- Confirm dialog -----------------------------------------------------------------

pub struct ConfirmDialog {
    handle: OverlayHandle,
    title: String,
    text: String,
    action: String,
    secondary: Option<String>,
}

impl EventEmitter<DialogEvent> for ConfirmDialog {}

impl ConfirmDialog {
    /// `secondary`: optional middle button (Slint `confirm-secondary`).
    pub fn open(
        handle: &OverlayHandle,
        title: impl Into<String>,
        text: impl Into<String>,
        action: impl Into<String>,
        secondary: Option<String>,
        cx: &mut App,
    ) -> Entity<Self> {
        let title = title.into();
        let view = cx.new(|_| Self {
            handle: handle.clone(),
            title: title.clone(),
            text: text.into(),
            action: action.into(),
            secondary: secondary.filter(|s| !s.is_empty()),
        });
        open_view(handle, CONFIRM_ID, title, &view, cx);
        view
    }
}

impl Render for ConfirmDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let handle = self.handle.clone();
        let weak = cx.weak_entity();
        let cancel = cx.listener(|this, _: &ClickEvent, _, cx| {
            finish(&this.handle, CONFIRM_ID, DialogEvent::Dismissed, cx)
        });
        let accept = cx.listener(|this, _: &ClickEvent, _, cx| {
            finish(&this.handle, CONFIRM_ID, DialogEvent::ConfirmAccept, cx)
        });
        let other = cx.listener(|this, _: &ClickEvent, _, cx| {
            finish(&this.handle, CONFIRM_ID, DialogEvent::ConfirmOther, cx)
        });
        Modal::new("confirm-modal")
            .width(CONFIRM_WIDTH)
            .label(self.title.clone())
            .on_dismiss(move |_, cx| {
                let _ = weak.update(cx, |_, cx| finish(&handle, CONFIRM_ID, DialogEvent::Dismissed, cx));
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .p(px(22.))
                    .gap(px(14.))
                    .child(dialog_title(&p, 17., self.title.clone()).whitespace_normal())
                    .child(div().text_size(px(14.)).text_color(p.text_dim.hsla()).child(self.text.clone()))
                    .child(
                        button_row()
                            .child(DialogButton::new("confirm-cancel", tr("message.confirm.cancel")).on_click(cancel))
                            .when_some(self.secondary.clone(), |d, label| {
                                d.child(DialogButton::new("confirm-other", label).on_click(other))
                            })
                            .child(
                                DialogButton::new("confirm-accept", self.action.clone())
                                    .primary(true)
                                    .danger(true)
                                    .on_click(accept),
                            ),
                    ),
            )
            .into_any_element()
    }
}

// ---- Edit dialog ------------------------------------------------------------------------

pub struct EditMessageDialog {
    handle: OverlayHandle,
    message_id: String,
    input: Entity<TextareaState>,
    chars: usize,
    _subscription: Subscription,
}

impl EventEmitter<DialogEvent> for EditMessageDialog {}

impl EditMessageDialog {
    pub fn open(
        handle: &OverlayHandle,
        message_id: impl Into<String>,
        text: &str,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        let message_id = message_id.into();
        let initial = text.to_string();
        let view = cx.new(|cx| {
            let input = cx.new(|cx| TextareaState::new(window, cx));
            input.update(cx, |state, cx| {
                state.set_value(initial.clone(), window, cx);
                state.set_submit_on_enter(true, cx);
                state.focus(window, cx);
            });
            let subscription = cx.subscribe_in(&input, window, |this: &mut Self, _, event: &InputEvent, window, cx| {
                this.on_input_event(event, window, cx)
            });
            Self {
                handle: handle.clone(),
                message_id: message_id.clone(),
                input,
                chars: char_count(&initial),
                _subscription: subscription,
            }
        });
        open_view(handle, EDIT_ID, tr("message.dialog.edit_title"), &view, cx);
        view
    }

    fn on_input_event(&mut self, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::Change => {
                self.chars = char_count(&self.input.read(cx).value());
                cx.notify();
            }
            // Slint: Enter saves, Ctrl+Enter inserts a newline (Shift+Enter is
            // handled by the input itself).
            InputEvent::PressEnter { secondary: true, .. } => {
                self.input.update(cx, |state, cx| state.insert("\n", window, cx));
            }
            InputEvent::PressEnter { .. } => self.save(cx),
            _ => {}
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().to_string();
        if !can_save(char_count(&text)) {
            return;
        }
        let id = self.message_id.clone();
        finish(&self.handle, EDIT_ID, DialogEvent::EditSubmit { id, text }, cx);
    }
}

impl Render for EditMessageDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let handle = self.handle.clone();
        let weak = cx.weak_entity();
        let focused = self.input.read(cx).focus_handle(cx).contains_focused(window, cx);
        let save_enabled = can_save(self.chars);
        let over = self.chars > MAX_EDIT_CHARS;
        let counter = tr_args("message.dialog.counter", &[&self.chars.to_string()]);
        let cancel = cx.listener(|this, _: &ClickEvent, _, cx| finish(&this.handle, EDIT_ID, DialogEvent::Dismissed, cx));
        let close = cx.listener(|this, _: &ClickEvent, _, cx| finish(&this.handle, EDIT_ID, DialogEvent::Dismissed, cx));
        let save = cx.listener(|this, _: &ClickEvent, _, cx| this.save(cx));
        Modal::new("edit-modal")
            .width(EDIT_WIDTH)
            .label(tr("message.dialog.edit_title"))
            .on_dismiss(move |_, cx| {
                let _ = weak.update(cx, |_, cx| finish(&handle, EDIT_ID, DialogEvent::Dismissed, cx));
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .p(px(24.))
                    .gap(px(18.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(14.))
                            .child(
                                div()
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .justify_center()
                                    .size(px(44.))
                                    .rounded(px(14.))
                                    .bg(p.selected.hsla())
                                    .child(AppIcon::Edit.icon().with_size(px(22.)).text_color(p.accent_text.hsla())),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .justify_center()
                                    .child(dialog_title(&p, 18., tr("message.dialog.edit_title")))
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .text_color(p.text_dim.hsla())
                                            .child(tr("message.dialog.edit_subtitle")),
                                    ),
                            )
                            .child(
                                div().flex_none().child(
                                    IconButton::app_icon("edit-close", AppIcon::X, tr("common.action.close"))
                                        .on_click(close),
                                ),
                            ),
                    )
                    .child(
                        div()
                            .h(px(170.))
                            .rounded(px(16.))
                            .bg(p.field.hsla())
                            .border_1()
                            .border_color(if focused { p.accent.hsla() } else { p.field_border.hsla() })
                            .px(px(16.))
                            .py(px(14.))
                            .text_size(px(15.))
                            .text_color(p.text.hsla())
                            .child(
                                Textarea::new(&self.input)
                                    .appearance(false)
                                    .bordered(false)
                                    .h(px(142.))
                                    .aria_label(tr("message.dialog.edit_title")),
                            ),
                    )
                    .child(div().flex().justify_end().text_size(px(12.)).text_color(
                        if over { p.danger.hsla() } else { p.text_dim.hsla() },
                    ).child(counter))
                    .child(
                        button_row()
                            .child(DialogButton::new("edit-cancel", tr("message.dialog.cancel")).on_click(cancel))
                            .child(
                                div()
                                    .when(!save_enabled, |d| d.opacity(0.5))
                                    .child(
                                        DialogButton::new("edit-save", tr("message.dialog.save_changes"))
                                            .primary(true)
                                            .on_click(save),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }
}

// ---- Details panel (right-hand slide-in) ------------------------------------------------

pub struct DetailsPanel {
    handle: OverlayHandle,
    vm: DetailsVm,
}

impl EventEmitter<DialogEvent> for DetailsPanel {}

impl DetailsPanel {
    pub fn open(handle: &OverlayHandle, vm: DetailsVm, cx: &mut App) -> Entity<Self> {
        let view = cx.new(|_| Self { handle: handle.clone(), vm });
        open_view(handle, DETAILS_ID, tr("msg.details.title"), &view, cx);
        view
    }

    pub fn set_vm(&mut self, vm: DetailsVm, cx: &mut Context<Self>) {
        self.vm = vm;
        cx.notify();
    }

    fn render_row(&self, row: &DetailRowVm, index: usize, p: &Palette, mp: &MessagePalette) -> AnyElement {
        let compact = matches!(row.kind, DetailKind::Heading | DetailKind::Person | DetailKind::ParticipantHeading);
        let title_color: Color = match row.kind {
            DetailKind::ParticipantHeading => p.text_dim,
            DetailKind::Heading => p.accent,
            _ => p.text,
        };
        let title_size = match row.kind {
            DetailKind::Heading => 14.,
            DetailKind::Person => 12.,
            _ => 13.,
        };
        let bold = matches!(row.kind, DetailKind::Heading | DetailKind::Version | DetailKind::Person);
        let mut lead: Vec<AnyElement> = Vec::new();
        match row.kind {
            DetailKind::Person => {
                let mut avatar = Avatar::new(px(28.), row.initial.clone(), row.color_idx);
                if let Some(src) = row.avatar.clone() {
                    avatar = avatar.image(src);
                }
                lead.push(avatar.into_any_element());
            }
            DetailKind::Status | DetailKind::ParticipantHeading => {
                if let Some(t) = ticks(row.status, mp) {
                    lead.push(t);
                }
            }
            DetailKind::Version => lead.push(
                div()
                    .relative()
                    .flex_none()
                    .w(px(10.))
                    .self_stretch()
                    .child(div().absolute().left(px(4.)).top_0().w(px(2.)).h_full().bg(p.accent.hsla()))
                    .child(div().absolute().left_0().top(px(4.)).size(px(10.)).rounded(px(5.)).bg(p.accent.hsla()))
                    .into_any_element(),
            ),
            _ => {}
        }
        let person = row.kind == DetailKind::Person;
        div()
            .id(("detail-row", index))
            .flex()
            .flex_row()
            .items_start()
            .rounded(px(8.))
            .gap(px(if person { 8. } else { 10. }))
            .when(!compact, |d| d.p(px(10.)))
            .when(person, |d| d.h(px(38.)).items_center())
            .when(row.kind == DetailKind::ParticipantHeading, |d| d.h(px(28.)).items_center())
            .when(row.kind == DetailKind::Status, |d| d.bg(p.bubble_in.hsla()))
            .children(lead)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(if person { 1. } else { 5. }))
                    .child({
                        let t = div()
                            .text_size(px(title_size))
                            .text_color(title_color.hsla())
                            .font_weight(if bold { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                            .child(row.title.clone());
                        if person { t.truncate() } else { t }
                    })
                    .when(!row.text.is_empty(), |d| {
                        d.child(div().text_size(px(13.)).text_color(p.text.hsla()).child(row.text.clone()))
                    })
                    .when(!row.time.is_empty(), |d| {
                        d.child(div().text_size(px(11.)).text_color(p.text_dim.hsla()).child(row.time.clone()))
                    }),
            )
            .into_any_element()
    }
}

impl Render for DetailsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let mp = MessagePalette::new(p.dark, p.glass);
        let width = DETAILS_WIDTH.min(f32::from(window.viewport_size().width));
        let close_a = cx.listener(|this, _: &ClickEvent, _, cx| finish(&this.handle, DETAILS_ID, DialogEvent::Dismissed, cx));
        let close_b = cx.listener(|this, _: &ClickEvent, _, cx| finish(&this.handle, DETAILS_ID, DialogEvent::Dismissed, cx));
        let rows: Vec<AnyElement> =
            self.vm.rows.iter().enumerate().map(|(i, row)| self.render_row(row, i, &p, &mp)).collect();
        let image = self.vm.image.clone();
        div()
            .id("details-scrim")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .flex_row()
            .justify_end()
            .bg(p.scrim.hsla())
            .occlude()
            .role(Role::Dialog)
            .aria_label(tr("msg.details.title"))
            .on_click(close_a)
            .child(
                div()
                    .id("details-panel")
                    .flex()
                    .flex_col()
                    .w(px(width))
                    .h_full()
                    .bg(p.panel.hsla())
                    .border_1()
                    .border_color(p.border.hsla())
                    .occlude()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_none()
                            .items_center()
                            .h(px(64.))
                            .p(px(16.))
                            .bg(p.header.hsla())
                            .child(
                                div()
                                    .id("details-title")
                                    .flex_1()
                                    .text_size(px(17.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.text.hsla())
                                    .role(Role::Heading)
                                    .child(tr("msg.details.title")),
                            )
                            .child(
                                IconButton::app_icon("details-close", AppIcon::X, tr("common.action.close"))
                                    .size(px(28.))
                                    .icon_size(px(18.))
                                    .on_click(close_b),
                            ),
                    )
                    .child(
                        div()
                            .id("details-scroll")
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .p(px(16.))
                            .gap(px(12.))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .p(px(12.))
                                    .gap(px(8.))
                                    .rounded(px(10.))
                                    .bg(p.bubble_in.hsla())
                                    .when_some(image, |d, src| {
                                        d.child(img(src).w_full().h(px(154.)).object_fit(ObjectFit::Contain))
                                    })
                                    .child(div().text_color(p.text.hsla()).child(self.vm.text.clone())),
                            )
                            .children(rows),
                    ),
            )
    }
}

// ---- Reactions dialog -------------------------------------------------------------------------

pub struct ReactionsDialog {
    handle: OverlayHandle,
    title: String,
    tabs: Vec<ReactionTabVm>,
    rows: Vec<ReactionRowVm>,
    active_tab: Option<String>,
}

impl EventEmitter<DialogEvent> for ReactionsDialog {}

impl ReactionsDialog {
    pub fn open(
        handle: &OverlayHandle,
        title: impl Into<String>,
        tabs: Vec<ReactionTabVm>,
        rows: Vec<ReactionRowVm>,
        cx: &mut App,
    ) -> Entity<Self> {
        let title = title.into();
        let view = cx.new(|_| Self { handle: handle.clone(), title: title.clone(), tabs, rows, active_tab: None });
        open_view(handle, REACTIONS_ID, title, &view, cx);
        view
    }

    pub fn set_data(&mut self, tabs: Vec<ReactionTabVm>, rows: Vec<ReactionRowVm>, cx: &mut Context<Self>) {
        if let Some(active) = &self.active_tab {
            if !tabs.iter().any(|t| &t.emoji == active) {
                self.active_tab = None;
            }
        }
        self.tabs = tabs;
        self.rows = rows;
        cx.notify();
    }

    fn tab_chip(
        &self,
        id: SharedString,
        label: String,
        a11y: String,
        emoji: Option<String>,
        count_text: Option<String>,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.active_tab == emoji;
        let target = emoji.clone();
        let (bg, border) = if active {
            (p.chip_active_bg, p.chip_active_border)
        } else {
            (p.chip_bg, if p.glass { p.glass_rim_soft } else { p.border })
        };
        let hover = p.hover;
        div()
            .id(ElementId::from(id))
            .role(Role::Button)
            .aria_label(a11y)
            .flex()
            .flex_row()
            .flex_none()
            .items_center()
            .gap(px(5.))
            .h(px(34.))
            .px(px(11.))
            .rounded(px(17.))
            .border_1()
            .border_color(border.hsla())
            .bg(bg.hsla())
            .cursor_pointer()
            .focusable()
            .focus_visible(|s| s.shadow(p.focus_ring()))
            .when(!active, |d| d.hover(move |s| s.bg(hover.hsla())))
            .text_size(px(13.))
            .font_weight(if active { FontWeight::BOLD } else { FontWeight::MEDIUM })
            .text_color(p.text.hsla())
            .child(label)
            .when_some(count_text, |d, count| d.child(count))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.active_tab = target.clone();
                cx.notify();
            }))
            .into_any_element()
    }

    fn render_row(&self, index: usize, row: &ReactionRowVm, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let own = row.own;
        let jid = row.jid.clone();
        let mut avatar = Avatar::new(px(36.), row.initial.clone(), row.color_idx);
        if let Some(src) = row.avatar.clone() {
            avatar = avatar.image(src);
        }
        let hover = p.hover;
        div()
            .id(("reaction-row", index))
            .role(Role::Button)
            .aria_label(reaction_row_label(row))
            .flex()
            .flex_row()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .h(px(REACTION_ROW_H))
            .px(px(8.))
            .rounded(px(10.))
            .cursor_pointer()
            .focusable()
            .focus_visible(|s| s.shadow(p.focus_ring()))
            .hover(move |s| s.bg(hover.hsla()))
            .child(avatar)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().text_color(p.text.hsla()).child(row.name.clone()))
                    .when(own, |d| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(p.text_dim.hsla())
                                .child(tr("reactions.click_to_remove")),
                        )
                    }),
            )
            .child(div().flex_none().text_size(px(20.)).child(row.emoji.clone()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                let event = if own {
                    DialogEvent::ReactionRemoveOwn
                } else {
                    DialogEvent::ReactionOpenDm { jid: jid.clone() }
                };
                finish(&this.handle, REACTIONS_ID, event, cx);
            }))
            .into_any_element()
    }
}

impl Render for ReactionsDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let handle = self.handle.clone();
        let weak = cx.weak_entity();
        let shown = visible_rows(&self.rows, self.active_tab.as_deref());
        let height = reactions_height(!self.tabs.is_empty(), shown.len());
        let close = cx.listener(|this, _: &ClickEvent, _, cx| finish(&this.handle, REACTIONS_ID, DialogEvent::Dismissed, cx));

        let mut chips: Vec<AnyElement> = Vec::new();
        if !self.tabs.is_empty() {
            chips.push(self.tab_chip(
                "reactions-tab-all".into(),
                tr_args("reactions.tab_all", &[&self.rows.len().to_string()]),
                tr_args("reactions.tab_all", &[&self.rows.len().to_string()]),
                None,
                None,
                &p,
                cx,
            ));
            for (i, tab) in self.tabs.clone().into_iter().enumerate() {
                chips.push(self.tab_chip(
                    format!("reactions-tab-{i}").into(),
                    tab.emoji.clone(),
                    tab.emoji.clone(),
                    Some(tab.emoji),
                    Some(tab.count.to_string()),
                    &p,
                    cx,
                ));
            }
        }
        let rows: Vec<AnyElement> = shown.into_iter().map(|i| self.render_row(i, &self.rows[i], &p, cx)).collect();

        Modal::new("reactions-modal")
            .width(REACTIONS_WIDTH)
            .label(self.title.clone())
            .on_dismiss(move |_, cx| {
                let _ = weak.update(cx, |_, cx| finish(&handle, REACTIONS_ID, DialogEvent::Dismissed, cx));
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .h(px(height))
                    .p(px(18.))
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_none()
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .text_size(px(16.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.text.hsla())
                                    .child(self.title.clone()),
                            )
                            .child(
                                IconButton::app_icon("reactions-close", AppIcon::X, tr("common.action.close"))
                                    .on_click(close),
                            ),
                    )
                    .when(!chips.is_empty(), |d| {
                        d.child(div().flex().flex_row().flex_none().gap(px(6.)).children(chips))
                    })
                    .child(div().flex_none().h(px(1.)).bg(p.border.hsla()))
                    .child(
                        div()
                            .id("reactions-scroll")
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .children(rows),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(emoji: &str, own: bool) -> ReactionRowVm {
        ReactionRowVm {
            own,
            jid: "j".into(),
            name: "Ana".into(),
            emoji: emoji.into(),
            avatar: None,
            initial: "A".into(),
            color_idx: 0,
        }
    }

    #[test]
    fn save_needs_text_within_the_limit() {
        assert!(!can_save(0));
        assert!(can_save(1));
        assert!(can_save(MAX_EDIT_CHARS));
        assert!(!can_save(MAX_EDIT_CHARS + 1));
    }

    #[test]
    fn counts_characters_not_bytes() {
        assert_eq!(char_count("a\u{e9}\u{1f600}"), 3);
    }

    #[test]
    fn reactions_height_is_capped() {
        assert_eq!(reactions_height(false, 0), 108.0);
        assert_eq!(reactions_height(true, 2), 108.0 + 44.0 + 112.0);
        assert_eq!(reactions_height(true, 50), REACTIONS_MAX_H);
    }

    #[test]
    fn tab_filters_rows() {
        let rows = vec![row("a", false), row("b", true), row("a", false)];
        assert_eq!(visible_rows(&rows, None), vec![0, 1, 2]);
        assert_eq!(visible_rows(&rows, Some("a")), vec![0, 2]);
        assert!(visible_rows(&rows, Some("z")).is_empty());
    }

    #[test]
    fn detail_kinds_follow_slint_strings() {
        assert_eq!(DetailKind::parse("person"), DetailKind::Person);
        assert_eq!(DetailKind::parse("participant-heading"), DetailKind::ParticipantHeading);
        assert_eq!(DetailKind::parse("anything"), DetailKind::Text);
    }
}
