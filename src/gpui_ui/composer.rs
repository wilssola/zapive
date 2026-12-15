//! Message composer dock for the GPUI frontend: the composer half of
//! `ui/components/app-window.slint` (reply/edit preview, attachments, input
//! pill, voice-recording bar, selection bar and the "cannot send" notices).
//!
//! The view owns only presentation state. Every action leaves as a
//! `ComposerEvent`; the host (conversation pane / bridge) decides what it
//! means. Popovers (attach menu, emoji, mentions) are opened by their owners
//! from `AttachRequested` / `EmojiRequested` through the shell overlay layer.

use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::frontend::i18n::{tr, tr_n};
use crate::gpui_ui::components::IconButton;
use crate::gpui_ui::icons::AppIcon;
use crate::gpui_ui::theme::{self, Color, Palette};

pub const MAX_INPUT_ROWS: usize = 6;
pub const PILL_RADIUS: f32 = 18.0;
pub const DOCK_MARGIN: f32 = 12.0;
const WAVE_AREA_H: f32 = 32.0;
const WAVE_PITCH: f32 = 7.0;

/// Whether the account may post in the open chat (Slint `current-can-send` /
/// `current-left`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ComposerAccess {
    #[default]
    Open,
    NotMember,
    AdminsOnly,
}

/// A quoted message shown above the input while replying or editing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuotePreview {
    pub name: String,
    pub text: String,
}

/// A pending attachment chip (file, photo...) waiting to be sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentChip {
    pub id: String,
    pub label: String,
    pub icon: AttachmentIcon,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachmentIcon {
    Photo,
    Document,
    Audio,
}

impl AttachmentIcon {
    fn app_icon(self) -> AppIcon {
        match self {
            Self::Photo => AppIcon::Photo,
            Self::Document => AppIcon::FileText,
            Self::Audio => AppIcon::Music,
        }
    }
}

/// Live voice-recording state (Slint `rec-*` properties).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct RecordingVm {
    pub elapsed: String,
    pub paused: bool,
    pub previewing: bool,
    pub view_once: bool,
    pub levels: Vec<f32>,
    /// Number of bars captured so far.
    pub filled: usize,
    /// Playhead position while previewing, in bars.
    pub head: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ComposerEvent {
    Send { text: String },
    TextChanged { text: String, cursor: usize },
    CancelReply,
    CancelEdit,
    RemoveAttachment { id: String },
    /// Anchor for the attach popover: where the button was clicked.
    AttachRequested { position: Point<Pixels> },
    EmojiRequested { position: Point<Pixels> },
    /// Up arrow on an empty composer: edit my last message.
    EditLastRequested,
    PasteFiles { paths: Vec<std::path::PathBuf> },
    PasteImage { bytes: Vec<u8> },
    RecordStart,
    RecordStop,
    RecordCancel,
    RecordPause,
    RecordResume,
    RecordPreview,
    RecordViewOnceChanged(bool),
    SelectionCancel,
    SelectionStar,
    SelectionCopy,
    SelectionForward,
    SelectionDelete,
}

/// Mention-picker hook (Up/Down/Tab/Enter/Escape while the picker is open).
/// Returns true when it consumed the key. Called in the capture phase.
pub type KeyInterceptor = Rc<dyn Fn(&str, &Modifiers, &mut Window, &mut App) -> bool>;

// ---- Pure helpers (unit-testable without a window) -------------------------

pub fn can_send(text: &str) -> bool {
    !text.trim().is_empty()
}

/// Up on an empty composer, without modifiers, asks to edit the last message.
pub fn edit_last_requested(key: &str, modifiers: &Modifiers, text_is_empty: bool) -> bool {
    key == "up" && !modifiers.modified() && text_is_empty
}

/// Height of one recording bar: live bars follow the level, bars not yet
/// captured stay at the 4px floor.
pub fn bar_height(level: f32, index: usize, filled: usize, area_height: f32) -> f32 {
    if index < filled {
        (level.clamp(0.0, 1.0) * (area_height - 10.0)).max(4.0)
    } else {
        4.0
    }
}

pub fn bar_width() -> f32 {
    (WAVE_PITCH * 0.55).max(2.0)
}

/// Whether the send button replaces the microphone (Slint: `text != ""`).
pub fn shows_send(has_text: bool) -> bool {
    has_text
}

// ---- Shared surface helper -------------------------------------------------

/// The floating glass/opaque pill used by the composer and the selection bar
/// (`conversation.rs` reuses it for the header and the pinned banner).
pub fn floating_panel(p: &Palette, radius: f32) -> Div {
    div()
        .relative()
        .rounded(px(radius))
        .bg(p.panel.hsla())
        .overflow_hidden()
        .shadow(vec![BoxShadow::new(px(0.), px(2.), p.glass_shadow.hsla()).blur_radius(px(10.))])
        .when(p.glass, |d| {
            d.child(div().absolute().top_0().left_0().size_full().rounded(px(radius)).bg(p.glass_sheen()))
        })
}

fn row() -> Div {
    div().flex().flex_row().items_center()
}

// ---- View ------------------------------------------------------------------

pub struct Composer {
    input: Entity<TextareaState>,
    access: ComposerAccess,
    reply: Option<QuotePreview>,
    editing: Option<QuotePreview>,
    attachments: Vec<AttachmentChip>,
    recording: Option<RecordingVm>,
    selection: Option<usize>,
    has_text: bool,
    interceptor: Option<KeyInterceptor>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ComposerEvent> for Composer {}

impl Composer {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextareaState::new(window, cx));
        input.update(cx, |state, cx| {
            state.set_auto_grow(1, MAX_INPUT_ROWS, cx);
            state.set_submit_on_enter(true, cx);
            state.set_placeholder(tr("chat.composer.placeholder"), window, cx);
        });
        let subscription = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
            this.on_input_event(event, window, cx)
        });
        Self {
            input,
            access: ComposerAccess::Open,
            reply: None,
            editing: None,
            attachments: Vec::new(),
            recording: None,
            selection: None,
            has_text: false,
            interceptor: None,
            _subscriptions: vec![subscription],
        }
    }

    // -- State the host drives --------------------------------------------

    pub fn set_access(&mut self, access: ComposerAccess, cx: &mut Context<Self>) {
        if self.access != access {
            self.access = access;
            cx.notify();
        }
    }

    pub fn set_reply(&mut self, reply: Option<QuotePreview>, cx: &mut Context<Self>) {
        self.reply = reply;
        cx.notify();
    }

    /// Entering edit mode fills the input with the preview text and focuses it.
    pub fn set_editing(&mut self, editing: Option<QuotePreview>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(preview) = &editing {
            self.set_text(&preview.text, window, cx);
            self.focus(window, cx);
        }
        self.editing = editing;
        cx.notify();
    }

    pub fn set_attachments(&mut self, attachments: Vec<AttachmentChip>, cx: &mut Context<Self>) {
        self.attachments = attachments;
        cx.notify();
    }

    pub fn set_recording(&mut self, recording: Option<RecordingVm>, cx: &mut Context<Self>) {
        self.recording = recording;
        cx.notify();
    }

    /// `Some(count)` shows the selection bar instead of the input.
    pub fn set_selection(&mut self, count: Option<usize>, cx: &mut Context<Self>) {
        if self.selection != count {
            self.selection = count;
            cx.notify();
        }
    }

    pub fn set_key_interceptor(&mut self, interceptor: Option<KeyInterceptor>) {
        self.interceptor = interceptor;
    }

    /// Re-applies localized strings after a runtime locale switch.
    pub fn refresh_texts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |state, cx| {
            state.set_placeholder(tr("chat.composer.placeholder"), window, cx);
        });
        cx.notify();
    }

    // -- Input access (mention picker, emoji picker, drafts) --------------

    pub fn input_state(&self) -> &Entity<TextareaState> {
        &self.input
    }

    pub fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    pub fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_string();
        self.input.update(cx, |state, cx| state.set_value(text, window, cx));
        self.has_text = !self.input.read(cx).value().is_empty();
        cx.notify();
    }

    /// Inserts at the caret (emoji picker, mention completion).
    pub fn insert_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_string();
        self.input.update(cx, |state, cx| state.insert(text, window, cx));
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |state, cx| state.focus(window, cx));
    }

    // -- Internals ----------------------------------------------------------

    fn on_input_event(&mut self, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::Change => {
                let (text, cursor) = {
                    let state = self.input.read(cx);
                    (state.value().to_string(), state.cursor())
                };
                self.has_text = !text.is_empty();
                cx.emit(ComposerEvent::TextChanged { text, cursor });
                cx.notify();
            }
            InputEvent::PressEnter { shift: false, .. } => self.submit(window, cx),
            _ => {}
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().to_string();
        if !can_send(&text) {
            return;
        }
        cx.emit(ComposerEvent::Send { text });
        self.set_text("", window, cx);
        if self.editing.take().is_some() {
            cx.notify();
        }
    }

    fn on_key_capture(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        if let Some(interceptor) = self.interceptor.clone() {
            if interceptor(key, &event.keystroke.modifiers, window, cx) {
                cx.stop_propagation();
                return;
            }
        }
        if edit_last_requested(key, &event.keystroke.modifiers, !self.has_text) {
            cx.emit(ComposerEvent::EditLastRequested);
            cx.stop_propagation();
        }
    }

    fn on_paste(&mut self, item: &ClipboardItem, cx: &mut Context<Self>) -> bool {
        let mut paths = Vec::new();
        for entry in item.entries() {
            match entry {
                ClipboardEntry::ExternalPaths(external) => paths.extend(external.paths().iter().cloned()),
                ClipboardEntry::Image(image) => {
                    cx.emit(ComposerEvent::PasteImage { bytes: image.bytes().to_vec() });
                    return true;
                }
                ClipboardEntry::String(_) => {}
            }
        }
        if paths.is_empty() {
            return false;
        }
        cx.emit(ComposerEvent::PasteFiles { paths });
        true
    }

    // -- Rendering ------------------------------------------------------------

    fn render_quote(&self, p: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (preview, editing) = match (&self.editing, &self.reply) {
            (Some(preview), _) => (preview, true),
            (None, Some(preview)) => (preview, false),
            (None, None) => return None,
        };
        let title = if editing { tr("chat.composer.editing") } else { preview.name.clone() };
        let cancel_label =
            if editing { tr("accessibility.cancel_edit") } else { tr("accessibility.cancel_reply") };
        Some(
            row()
                .h(px(58.))
                .px(px(DOCK_MARGIN + 2.))
                .pt(px(6.))
                .gap(px(10.))
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .rounded(px(6.))
                        .bg(p.pill.hsla())
                        .overflow_hidden()
                        .child(div().absolute().left_0().top_0().w(px(4.)).h_full().bg(p.accent.hsla()))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .justify_center()
                                .h_full()
                                .pl(px(12.))
                                .pr(px(8.))
                                .gap(px(2.))
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(p.accent_text.hsla())
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(13.))
                                        .text_color(p.text_dim.hsla())
                                        .child(preview.text.clone()),
                                ),
                        ),
                )
                .child(
                    div().flex().items_center().child(
                        IconButton::app_icon("composer-cancel-quote", AppIcon::X, cancel_label).on_click(
                            cx.listener(move |_, _: &ClickEvent, _, cx| {
                                cx.emit(if editing {
                                    ComposerEvent::CancelEdit
                                } else {
                                    ComposerEvent::CancelReply
                                })
                            }),
                        ),
                    ),
                )
                .into_any_element(),
        )
    }

    fn render_attachments(&self, p: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.attachments.is_empty() {
            return None;
        }
        let chips: Vec<AnyElement> = self
            .attachments
            .iter()
            .map(|chip| {
                let id = chip.id.clone();
                row()
                    .id(SharedString::from(format!("attachment-{}", chip.id)))
                    .h(px(32.))
                    .pl(px(8.))
                    .pr(px(2.))
                    .gap(px(6.))
                    .rounded(px(16.))
                    .bg(p.tile.hsla())
                    .child(chip.icon.app_icon().icon().with_size(px(16.)).text_color(p.icon.hsla()))
                    .child(
                        div()
                            .max_w(px(160.))
                            .truncate()
                            .text_size(px(13.))
                            .text_color(p.text.hsla())
                            .child(chip.label.clone()),
                    )
                    .child(
                        IconButton::app_icon(
                            SharedString::from(format!("attachment-remove-{}", chip.id)),
                            AppIcon::X,
                            tr("accessibility.remove_attachment"),
                        )
                        .size(px(28.))
                        .icon_size(px(14.))
                        .radius(px(14.))
                        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                            cx.emit(ComposerEvent::RemoveAttachment { id: id.clone() })
                        })),
                    )
                    .into_any_element()
            })
            .collect();
        Some(
            row()
                .px(px(DOCK_MARGIN + 2.))
                .pt(px(4.))
                .gap(px(8.))
                .flex_wrap()
                .children(chips)
                .into_any_element(),
        )
    }

    fn selection_action(
        &self,
        id: &'static str,
        icon: AppIcon,
        label: String,
        event: ComposerEvent,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> IconButton {
        IconButton::app_icon(id, icon, label)
            .disabled(!enabled)
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(event.clone())))
    }

    fn render_selection_bar(&self, count: usize, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let enabled = count > 0;
        div()
            .h(px(56.))
            .mx(px(DOCK_MARGIN))
            .child(
                floating_panel(p, PILL_RADIUS).h_full().child(
                    row()
                        .relative()
                        .h_full()
                        .px(px(10.))
                        .gap(px(8.))
                        .child(self.selection_action(
                            "selection-cancel",
                            AppIcon::X,
                            tr("accessibility.cancel_selection"),
                            ComposerEvent::SelectionCancel,
                            true,
                            cx,
                        ))
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(15.))
                                .text_color(p.text.hsla())
                                .child(tr_n("selection.messages.count.one", count as i64)),
                        )
                        .child(self.selection_action(
                            "selection-star",
                            AppIcon::Star,
                            tr("message.menu.star"),
                            ComposerEvent::SelectionStar,
                            enabled,
                            cx,
                        ))
                        .child(self.selection_action(
                            "selection-copy",
                            AppIcon::Copy,
                            tr("accessibility.copy"),
                            ComposerEvent::SelectionCopy,
                            enabled,
                            cx,
                        ))
                        .child(self.selection_action(
                            "selection-forward",
                            AppIcon::CornerUpRight,
                            tr("message.menu.forward"),
                            ComposerEvent::SelectionForward,
                            enabled,
                            cx,
                        ))
                        .child(self.selection_action(
                            "selection-delete",
                            AppIcon::Trash,
                            tr("message.menu.delete"),
                            ComposerEvent::SelectionDelete,
                            enabled,
                            cx,
                        )),
                ),
            )
            .into_any_element()
    }

    fn render_notice(&self, p: &Palette) -> AnyElement {
        let body = match self.access {
            ComposerAccess::NotMember => div().child(tr("chat.composer.not_member")),
            _ => row()
                .gap(px(4.))
                .child(tr("chat.composer.admins_only_prefix"))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.accent_text.hsla())
                        .child(tr("chat.composer.admins_only_highlight")),
                )
                .child(tr("chat.composer.admins_only_suffix")),
        };
        div()
            .mx(px(DOCK_MARGIN))
            .child(
                floating_panel(p, PILL_RADIUS).child(
                    div()
                        .relative()
                        .p(px(16.))
                        .flex()
                        .justify_center()
                        .text_size(px(14.))
                        .text_color(p.text_dim.hsla())
                        .child(body),
                ),
            )
            .into_any_element()
    }

    fn render_recording(&self, rec: &RecordingVm, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let dot = if rec.paused { p.text_dim } else { p.danger_solid };
        let head = rec.head;
        let paused = rec.paused;
        let mut bars: Vec<AnyElement> = Vec::new();
        for (i, level) in rec.levels.iter().enumerate() {
            if i == head && paused {
                bars.push(div().w(px(2.)).h(px(WAVE_AREA_H - 8.)).rounded(px(1.)).bg(p.text.hsla()).into_any_element());
            }
            let color = if i < head { p.accent_text } else { p.text_dim.with_alpha(0.35) };
            bars.push(
                div()
                    .flex_none()
                    .w(px(bar_width()))
                    .mr(px(WAVE_PITCH - bar_width()))
                    .h(px(bar_height(*level, i, rec.filled, WAVE_AREA_H)))
                    .rounded(px(bar_width() / 2.))
                    .bg(color.hsla())
                    .into_any_element(),
            );
        }
        let view_once = rec.view_once;
        let view_once_label = tr("accessibility.view_once");
        let tip = view_once_label.clone();
        let pause_icon = if paused { AppIcon::Microphone } else { AppIcon::PlayerPause };
        let pause_label =
            if paused { tr("accessibility.resume_recording") } else { tr("accessibility.pause_recording") };
        let previewing = rec.previewing;
        let preview_label =
            if previewing { tr("accessibility.stop_preview") } else { tr("accessibility.preview_recording") };
        div()
            .mx(px(DOCK_MARGIN))
            .child(
                floating_panel(p, PILL_RADIUS).child(
                    row()
                        .relative()
                        .py(px(8.))
                        .px(px(12.))
                        .gap(px(10.))
                        .child(
                            IconButton::app_icon("rec-discard", AppIcon::Trash, tr("accessibility.discard_recording"))
                                .tip(tr("accessibility.discard_recording"))
                                .radius(px(20.))
                                .background(p.tile)
                                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(ComposerEvent::RecordCancel))),
                        )
                        .child(div().flex_none().size(px(10.)).rounded(px(5.)).bg(dot.hsla()))
                        .child(
                            div()
                                .flex_none()
                                .min_w(px(56.))
                                .text_size(px(18.))
                                .text_color(p.text.hsla())
                                .child(rec.elapsed.clone()),
                        )
                        .child(
                            row()
                                .flex_1()
                                .min_w(px(60.))
                                .h(px(WAVE_AREA_H))
                                .overflow_hidden()
                                .justify_center()
                                .children(bars),
                        )
                        .child(
                            div()
                                .id("rec-view-once")
                                .role(Role::Switch)
                                .aria_label(view_once_label)
                                .aria_toggled(if view_once { Toggled::True } else { Toggled::False })
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_none()
                                .size(px(40.))
                                .rounded(px(20.))
                                .cursor_pointer()
                                .focusable()
                                .focus_visible(|s| s.shadow(p.focus_ring()))
                                .when(view_once, |d| d.bg(p.selected.hsla()))
                                .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                                .child(
                                    AppIcon::ViewOnce
                                        .icon()
                                        .with_size(px(22.))
                                        .text_color(if view_once { p.accent.hsla() } else { p.icon.hsla() }),
                                )
                                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                                    cx.emit(ComposerEvent::RecordViewOnceChanged(!view_once))
                                })),
                        )
                        .when(paused, |d| {
                            d.child(
                                IconButton::app_icon(
                                    "rec-preview",
                                    if previewing { AppIcon::PlayerStop } else { AppIcon::PlayerPlay },
                                    preview_label.clone(),
                                )
                                .tip(preview_label.clone())
                                .radius(px(20.))
                                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(ComposerEvent::RecordPreview))),
                            )
                        })
                        .child(
                            IconButton::app_icon("rec-pause", pause_icon, pause_label.clone())
                                .tip(pause_label)
                                .radius(px(20.))
                                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                                    cx.emit(if paused { ComposerEvent::RecordResume } else { ComposerEvent::RecordPause })
                                })),
                        )
                        .child(
                            IconButton::app_icon("rec-send", AppIcon::Send2, tr("accessibility.send_recording"))
                                .tip(tr("accessibility.send_recording"))
                                .radius(px(20.))
                                .background(p.send)
                                .tint(Color::WHITE)
                                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(ComposerEvent::RecordStop))),
                        ),
                ),
            )
            .into_any_element()
    }

    fn render_input_row(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let paste_view = cx.weak_entity();
        let textarea = Textarea::new(&self.input)
            .appearance(false)
            .bordered(false)
            .aria_label(tr("chat.composer.placeholder"))
            .on_paste(move |item, _, cx| paste_view.update(cx, |this, cx| this.on_paste(item, cx)).unwrap_or(false));
        let trailing = if shows_send(self.has_text) {
            IconButton::app_icon("composer-send", AppIcon::Send2, tr("accessibility.send"))
                .tip(tr("accessibility.send"))
                .size(px(32.))
                .icon_size(px(20.))
                .radius(px(10.))
                .background(p.send)
                .tint(Color::WHITE)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.submit(window, cx)))
        } else {
            IconButton::app_icon("composer-record", AppIcon::Microphone, tr("accessibility.record_voice"))
                .tip(tr("accessibility.record_voice"))
                .size(px(32.))
                .icon_size(px(20.))
                .radius(px(10.))
                .hover_tint(Color::WHITE)
                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(ComposerEvent::RecordStart)))
        };
        div()
            .mx(px(DOCK_MARGIN))
            .child(
                floating_panel(p, PILL_RADIUS).child(
                    row()
                        .relative()
                        .items_end()
                        .py(px(8.))
                        .px(px(12.))
                        .gap(px(8.))
                        .child(
                            IconButton::app_icon("composer-attach", AppIcon::Plus, tr("accessibility.attach"))
                                .size(px(32.))
                                .icon_size(px(20.))
                                .radius(px(10.))
                                .background(p.tile)
                                .on_click(cx.listener(|_, ev: &ClickEvent, _, cx| {
                                    cx.emit(ComposerEvent::AttachRequested { position: ev.position() })
                                })),
                        )
                        .child(
                            IconButton::app_icon("composer-emoji", AppIcon::MoodSmile, tr("accessibility.emoji"))
                                .size(px(32.))
                                .icon_size(px(20.))
                                .on_click(cx.listener(|_, ev: &ClickEvent, _, cx| {
                                    cx.emit(ComposerEvent::EmojiRequested { position: ev.position() })
                                })),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .rounded(px(10.))
                                .border_1()
                                .border_color(p.field_border.hsla())
                                .px(px(8.))
                                .py(px(4.))
                                .text_size(px(15.))
                                .text_color(p.text.hsla())
                                .child(textarea),
                        )
                        .child(trailing),
                ),
            )
            .into_any_element()
    }
}

impl Render for Composer {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let main = if let Some(count) = self.selection {
            self.render_selection_bar(count, &p, cx)
        } else if self.access != ComposerAccess::Open {
            self.render_notice(&p)
        } else if let Some(rec) = self.recording.clone() {
            self.render_recording(&rec, &p, cx)
        } else {
            self.render_input_row(&p, cx)
        };
        let show_extras =
            self.selection.is_none() && self.access == ComposerAccess::Open && self.recording.is_none();
        let quote = if show_extras { self.render_quote(&p, cx) } else { None };
        let attachments = if show_extras { self.render_attachments(&p, cx) } else { None };
        div()
            .id("composer-dock")
            .flex()
            .flex_col()
            .w_full()
            .py(px(8.))
            .gap(px(6.))
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.on_key_capture(event, window, cx)
            }))
            .children(quote)
            .children(attachments)
            .child(main)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_text_cannot_be_sent() {
        assert!(!can_send(""));
        assert!(!can_send(" \n\t"));
        assert!(can_send(" a "));
    }

    #[test]
    fn up_on_empty_composer_edits_last_message() {
        let none = Modifiers::default();
        assert!(edit_last_requested("up", &none, true));
        assert!(!edit_last_requested("up", &none, false));
        assert!(!edit_last_requested("down", &none, true));
        let shift = Modifiers { shift: true, ..Default::default() };
        assert!(!edit_last_requested("up", &shift, true));
    }

    #[test]
    fn recording_bars_follow_levels_until_filled() {
        assert_eq!(bar_height(1.0, 0, 5, 32.0), 22.0);
        assert_eq!(bar_height(0.0, 0, 5, 32.0), 4.0);
        assert_eq!(bar_height(1.0, 7, 5, 32.0), 4.0);
    }

    #[test]
    fn send_button_replaces_microphone_once_text_exists() {
        assert!(!shows_send(false));
        assert!(shows_send(true));
    }

    #[test]
    fn bar_width_has_a_two_pixel_floor() {
        assert!(bar_width() >= 2.0);
    }
}
