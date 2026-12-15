#![allow(dead_code)]

//! Message context menu (`ui/components/message-menu.slint`).
//!
//! The menu is a view meant to be hosted by the shell overlay layer as an
//! `OverlayAnchor::Point` (the shell flips/snaps it inside the window and
//! dismisses it on an outside press or Esc). The set of rows is computed by
//! the pure [`build_entries`] from a [`MessageMenuSubject`], so the visibility
//! rules of the Slint menu are testable without a window.
//!
//! The rows are rendered here (32px, 34px for the destructive row) instead of
//! through `components::MenuRow`, which has a fixed 40px height.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::frontend::conversation::{MessageKind, MessageVm};
use crate::frontend::i18n::tr;
use crate::gpui_ui::icons::AppIcon;
use crate::gpui_ui::shell::{OverlayAnchor, OverlayHandle, OverlayOptions};
use crate::gpui_ui::theme::{self, Color, Palette};

pub const OVERLAY_ID: &str = "message-menu";
pub const MENU_WIDTH: f32 = 264.0;
pub const WINDOW_MARGIN: f32 = 8.0;
pub const PADDING: f32 = 6.0;
pub const RADIUS: f32 = 12.0;
pub const ROW_HEIGHT: f32 = 32.0;
pub const DANGER_ROW_HEIGHT: f32 = 34.0;
pub const OPEN_MS: u64 = 180;

/// Everything the Slint menu read from `MessageItem`. The view-model
/// `MessageVm` does not carry the delivery, translation and media state yet,
/// so the owner fills those fields after [`MessageMenuSubject::from_vm`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MessageMenuSubject {
    pub id: String,
    pub kind: Option<MessageKind>,
    pub is_video: bool,
    /// Slint `text != ""`.
    pub has_text: bool,
    pub send_pending: bool,
    pub send_retry: bool,
    /// Already localized status line shown on top while sending.
    pub send_state: String,
    /// Group message from someone else with a known sender.
    pub private_reply: bool,
    /// Slint `can-translate(message)`.
    pub can_translate: bool,
    pub translation_busy: bool,
    /// Slint `translationText != ""`.
    pub translation_shown: bool,
    /// Slint `translationSource` (language name, may be empty).
    pub translation_source: String,
    pub media_ready: bool,
    /// Slint `linkUrl != ""`.
    pub has_link: bool,
    pub editable: bool,
    pub pinned: bool,
    pub starred: bool,
}

impl MessageMenuSubject {
    /// Fills what `MessageVm` knows. `media_ready` is assumed for image, audio
    /// and document payloads; the owner overrides it when media is still
    /// downloading.
    pub fn from_vm(vm: &MessageVm) -> Self {
        let kind = vm.kind();
        let has_text = match kind {
            MessageKind::Text | MessageKind::Image | MessageKind::Document => !vm.plain_text().is_empty(),
            _ => false,
        };
        Self {
            id: vm.id.clone(),
            kind: Some(kind),
            has_text,
            media_ready: matches!(kind, MessageKind::Image | MessageKind::Audio | MessageKind::Document),
            pinned: vm.flags.pinned,
            starred: vm.flags.starred,
            ..Self::default()
        }
    }

    fn is(&self, kind: MessageKind) -> bool {
        self.kind == Some(kind)
    }
}

/// One action of the menu. [`MessageAction::bridge_name`] is the string the
/// Slint `message-action(id, name)` callback carried.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageAction {
    Retry,
    Recover,
    Cancel,
    Reply,
    PrivateReply,
    Forward,
    Translate,
    HideTranslation,
    AlwaysTranslate,
    NeverTranslate,
    CopyText,
    CopyImage,
    CopyLink,
    SaveAs,
    React,
    Edit,
    TogglePin,
    MarkUnread,
    ToggleStar,
    SelectStart,
    Details,
    Delete,
}

impl MessageAction {
    /// `Some(name)` for the actions Slint routed through `message-action`;
    /// `None` for those with their own callback (`request-reply`,
    /// `request-forward`, `react-pick`, `toggle-star`, `select-start`,
    /// `copy-text`, `copy-image`).
    pub fn bridge_name(self) -> Option<&'static str> {
        Some(match self {
            Self::Retry => "retry",
            Self::Recover => "recover",
            Self::Cancel => "cancel",
            Self::PrivateReply => "private",
            Self::Translate => "translate",
            Self::HideTranslation => "translation-hide",
            Self::AlwaysTranslate => "translation-always",
            Self::NeverTranslate => "translation-never",
            Self::CopyLink => "link",
            Self::SaveAs => "save",
            Self::Edit => "edit",
            Self::TogglePin => "pin",
            Self::MarkUnread => "unread",
            Self::Details => "details",
            Self::Delete => "delete",
            Self::Reply
            | Self::Forward
            | Self::CopyText
            | Self::CopyImage
            | Self::React
            | Self::ToggleStar
            | Self::SelectStart => return None,
        })
    }
}

/// Chosen action, delivered after the menu closed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageMenuCommand {
    pub message_id: String,
    pub action: MessageAction,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuItem {
    pub action: MessageAction,
    pub icon: AppIcon,
    pub label: String,
    pub enabled: bool,
    pub danger: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuEntry {
    /// Dimmed, non-interactive status line ("Sending...").
    Status(String),
    Item(MenuItem),
    Separator,
}

/// Replaces `{}` (in order) and `{N}` placeholders; the catalogs still use
/// the legacy `{}` form for some ids.
fn fill(template: String, args: &[&str]) -> String {
    let mut out = template;
    for (i, arg) in args.iter().enumerate() {
        out = out.replace(&format!("{{{i}}}"), arg);
        out = out.replacen("{}", arg, 1);
    }
    out
}

fn item(action: MessageAction, icon: AppIcon, label: String) -> MenuEntry {
    MenuEntry::Item(MenuItem { action, icon, label, enabled: true, danger: false })
}

/// The rows of the menu, in `message-menu.slint` order and with the same
/// visibility conditions.
pub fn build_entries(s: &MessageMenuSubject) -> Vec<MenuEntry> {
    use MessageAction as A;
    let mut out = Vec::new();
    let text_like = s.is(MessageKind::Text) || s.is(MessageKind::Image) || s.is_video;

    if s.send_pending {
        out.push(MenuEntry::Status(s.send_state.clone()));
    }
    if s.send_retry {
        out.push(item(A::Retry, AppIcon::Refresh, tr("settings.about.retry_action")));
        if s.is(MessageKind::Text) {
            out.push(item(A::Recover, AppIcon::Copy, tr("message.action.copy_to_composer")));
        }
    }
    if s.send_pending && !s.send_retry {
        out.push(item(A::Cancel, AppIcon::X, tr("chat.list.new_cancel")));
    }
    out.push(item(A::Reply, AppIcon::MessageCircle, tr("message.menu.reply")));
    if s.private_reply {
        out.push(item(A::PrivateReply, AppIcon::Users, tr("message.menu.reply_privately")));
    }
    out.push(item(A::Forward, AppIcon::CornerUpRight, tr("message.menu.forward")));
    if s.can_translate {
        let label = if s.translation_busy { tr("chat.message.translating") } else { tr("chat.message.translate") };
        out.push(MenuEntry::Item(MenuItem {
            action: A::Translate,
            icon: AppIcon::Translate,
            label,
            enabled: !s.translation_busy,
            danger: false,
        }));
        if s.translation_shown {
            out.push(item(A::HideTranslation, AppIcon::X, tr("chat.message.hide_translation")));
        }
        if !s.translation_source.is_empty() {
            let source = s.translation_source.as_str();
            out.push(item(
                A::AlwaysTranslate,
                AppIcon::Translate,
                fill(tr("chat.message.always_translate_from"), &[source]),
            ));
            out.push(item(
                A::NeverTranslate,
                AppIcon::CircleMinus,
                fill(tr("chat.message.never_translate_from"), &[source]),
            ));
        }
    }
    if s.has_text && text_like {
        out.push(item(A::CopyText, AppIcon::Copy, tr("chat.message.copy_original_text")));
    }
    if s.is(MessageKind::Image) && s.media_ready {
        out.push(item(A::CopyImage, AppIcon::Photo, tr("message.menu.copy_image")));
    }
    if s.has_link {
        out.push(item(A::CopyLink, AppIcon::Copy, tr("message.menu.copy_link")));
    }
    if !s.is(MessageKind::Text) && s.media_ready {
        out.push(item(A::SaveAs, AppIcon::Download, tr("message.menu.save_as")));
    }
    out.push(item(A::React, AppIcon::MoodSmile, tr("message.menu.react")));
    if s.editable {
        out.push(item(A::Edit, AppIcon::FileText, tr("message.menu.edit")));
    }
    out.push(item(
        A::TogglePin,
        AppIcon::Pin,
        if s.pinned { tr("message.menu.unpin") } else { tr("message.menu.pin") },
    ));
    out.push(item(A::MarkUnread, AppIcon::MessageCircle, tr("message.menu.mark_unread")));
    out.push(item(
        A::ToggleStar,
        AppIcon::Star,
        if s.starred { tr("message.menu.unstar") } else { tr("message.menu.star") },
    ));
    out.push(item(A::SelectStart, AppIcon::Checkbox, tr("message.menu.select")));
    out.push(item(A::Details, AppIcon::InfoCircle, tr("message.menu.details")));
    out.push(MenuEntry::Separator);
    out.push(MenuEntry::Item(MenuItem {
        action: A::Delete,
        icon: AppIcon::Trash,
        label: tr("message.menu.delete"),
        enabled: true,
        danger: true,
    }));
    out
}

/// Index of the next enabled item after `from` in direction `forward`,
/// wrapping around. `from == None` starts at the first/last item.
pub fn step_active(entries: &[MenuEntry], from: Option<usize>, forward: bool) -> Option<usize> {
    let enabled = |ix: usize| matches!(&entries[ix], MenuEntry::Item(i) if i.enabled);
    let len = entries.len();
    if len == 0 {
        return None;
    }
    let start = match (from, forward) {
        (Some(ix), true) => ix + 1,
        (Some(ix), false) => ix + len - 1,
        (None, true) => 0,
        (None, false) => len - 1,
    };
    (0..len)
        .map(|offset| if forward { (start + offset) % len } else { (start + len - offset) % len })
        .find(|&ix| enabled(ix))
}

fn border_color(p: &Palette) -> Color {
    if p.glass {
        p.glass_rim
    } else if p.dark {
        Color(0xffff_ff18)
    } else {
        p.border
    }
}

type CommandHandler = Rc<dyn Fn(MessageMenuCommand, &mut Window, &mut App)>;

pub struct MessageMenu {
    message_id: String,
    entries: Vec<MenuEntry>,
    active: Option<usize>,
    focus: FocusHandle,
    overlay: OverlayHandle,
    on_command: CommandHandler,
}

impl MessageMenu {
    pub fn new(
        subject: &MessageMenuSubject,
        overlay: OverlayHandle,
        on_command: impl Fn(MessageMenuCommand, &mut Window, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            message_id: subject.id.clone(),
            entries: build_entries(subject),
            active: None,
            focus: cx.focus_handle(),
            overlay,
            on_command: Rc::new(on_command),
        }
    }

    pub fn entries(&self) -> &[MenuEntry] {
        &self.entries
    }

    fn close(&self, window: &mut Window, cx: &mut App) {
        let overlay = self.overlay.clone();
        window.defer(cx, move |_, cx| {
            overlay.close(OVERLAY_ID, cx);
        });
    }

    fn activate(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(MenuEntry::Item(item)) = self.entries.get(ix) else {
            return;
        };
        if !item.enabled {
            return;
        }
        let command = MessageMenuCommand { message_id: self.message_id.clone(), action: item.action };
        let handler = self.on_command.clone();
        let overlay = self.overlay.clone();
        window.defer(cx, move |window, cx| {
            overlay.close(OVERLAY_ID, cx);
            handler(command, window, cx);
        });
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "down" => self.active = step_active(&self.entries, self.active, true),
            "up" => self.active = step_active(&self.entries, self.active, false),
            "home" => self.active = step_active(&self.entries, None, true),
            "end" => self.active = step_active(&self.entries, None, false),
            "enter" | "space" => {
                if let Some(ix) = self.active {
                    self.activate(ix, window, cx);
                }
            }
            "escape" => self.close(window, cx),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn render_row(&self, ix: usize, entry: &MenuEntry, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        match entry {
            MenuEntry::Separator => div().h(px(1.)).w_full().flex_shrink_0().bg(p.border).into_any_element(),
            MenuEntry::Status(text) => div()
                .px(px(6.))
                .py(px(2.))
                .text_size(px(12.))
                .text_color(p.text_dim)
                .child(text.clone())
                .into_any_element(),
            MenuEntry::Item(item) => {
                let tint = if item.danger { p.danger } else { p.text };
                let icon_color = if item.danger { p.danger } else { p.icon };
                let height = if item.danger { DANGER_ROW_HEIGHT } else { ROW_HEIGHT };
                let enabled = item.enabled;
                let active = self.active == Some(ix);
                let mut row = h_flex()
                    .id(("message-menu-item", ix))
                    .w_full()
                    .h(px(height))
                    .flex_shrink_0()
                    .items_center()
                    .px(px(12.))
                    .gap(px(10.))
                    .rounded(px(6.))
                    .role(Role::MenuItem)
                    .aria_label(item.label.clone())
                    .aria_selected(active)
                    .when(active, |d| d.bg(p.hover))
                    .when(!enabled, |d| d.opacity(0.5))
                    .when(enabled, |d| {
                        d.cursor_pointer()
                            .focusable()
                            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                if *hovered && this.active != Some(ix) {
                                    this.active = Some(ix);
                                    cx.notify();
                                }
                            }))
                            .hover(move |s| s.bg(p.hover))
                            .focus_visible(move |s| s.shadow(p.focus_ring()))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.activate(ix, window, cx);
                            }))
                    })
                    .child(
                        div()
                            .flex_shrink_0()
                            .child(item.icon.icon().with_size(px(18.)).text_color(icon_color)),
                    )
                    .child(div().flex_1().min_w_0().truncate().text_size(px(14.)).text_color(tint).child(item.label.clone()));
                if active {
                    row = row.aria_active_descendant();
                }
                row.into_any_element()
            }
        }
    }
}

impl Render for MessageMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        if !self.focus.contains_focused(window, cx) {
            self.focus.focus(window, cx);
        }
        let max_height = (f32::from(window.viewport_size().height) - WINDOW_MARGIN * 2.0).max(0.0);
        let rows: Vec<AnyElement> = self
            .entries
            .clone()
            .iter()
            .enumerate()
            .map(|(ix, entry)| self.render_row(ix, entry, p, cx))
            .collect();

        div()
            .id("message-menu")
            .track_focus(&self.focus)
            .role(Role::Menu)
            .w(px(MENU_WIDTH))
            .max_h(px(max_height))
            .p(px(PADDING))
            .rounded(px(RADIUS))
            .bg(p.panel)
            .border_1()
            .border_color(border_color(&p))
            .shadow(vec![BoxShadow::new(px(0.), px(0.), p.glass_shadow.hsla()).blur_radius(px(24.))])
            .occlude()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.key_down(event, window, cx)))
            .child(
                v_flex()
                    .id("message-menu-items")
                    .gap(px(1.))
                    .max_h(px((max_height - PADDING * 2.0 - 2.0).max(0.0)))
                    .overflow_y_scroll()
                    .children(rows),
            )
            .with_animation(
                "message-menu-open",
                Animation::new(Duration::from_millis(OPEN_MS)).with_easing(ease_out_quint()),
                |menu, progress| menu.opacity(progress),
            )
    }
}

/// Opens the menu at `position` (window coordinates, the click point) in the
/// shell overlay layer. `on_command` runs after the menu has closed.
pub fn open(
    overlay: &OverlayHandle,
    subject: &MessageMenuSubject,
    position: Point<Pixels>,
    on_command: impl Fn(MessageMenuCommand, &mut Window, &mut App) + 'static,
    cx: &mut App,
) {
    let handle = overlay.clone();
    let subject = subject.clone();
    let view = cx.new(|cx| MessageMenu::new(&subject, handle, on_command, cx));
    overlay.open(
        OVERLAY_ID,
        OverlayAnchor::Point { position, corner: Anchor::TopLeft },
        view,
        OverlayOptions::default(),
        cx,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actions(entries: &[MenuEntry]) -> Vec<MessageAction> {
        entries
            .iter()
            .filter_map(|e| match e {
                MenuEntry::Item(i) => Some(i.action),
                _ => None,
            })
            .collect()
    }

    fn text_subject() -> MessageMenuSubject {
        MessageMenuSubject {
            id: "m1".into(),
            kind: Some(MessageKind::Text),
            has_text: true,
            ..MessageMenuSubject::default()
        }
    }

    #[test]
    fn plain_text_message_rows() {
        use MessageAction as A;
        let entries = build_entries(&text_subject());
        assert_eq!(
            actions(&entries),
            vec![
                A::Reply,
                A::Forward,
                A::CopyText,
                A::React,
                A::TogglePin,
                A::MarkUnread,
                A::ToggleStar,
                A::SelectStart,
                A::Details,
                A::Delete
            ]
        );
        assert_eq!(entries[entries.len() - 2], MenuEntry::Separator);
    }

    #[test]
    fn failed_send_offers_retry_and_recover() {
        use MessageAction as A;
        let mut s = text_subject();
        s.send_pending = true;
        s.send_retry = true;
        s.send_state = "Failed".into();
        let entries = build_entries(&s);
        assert_eq!(entries[0], MenuEntry::Status("Failed".into()));
        let a = actions(&entries);
        assert_eq!(&a[..3], &[A::Retry, A::Recover, A::Reply]);
        assert!(!a.contains(&A::Cancel));
    }

    #[test]
    fn pending_send_offers_cancel() {
        let mut s = text_subject();
        s.send_pending = true;
        assert_eq!(actions(&build_entries(&s))[0], MessageAction::Cancel);
    }

    #[test]
    fn busy_translation_is_disabled() {
        let mut s = text_subject();
        s.can_translate = true;
        s.translation_busy = true;
        let entries = build_entries(&s);
        let translate = entries
            .iter()
            .find_map(|e| match e {
                MenuEntry::Item(i) if i.action == MessageAction::Translate => Some(i),
                _ => None,
            })
            .expect("translate row");
        assert!(!translate.enabled);
    }

    #[test]
    fn image_with_ready_media_can_be_copied_and_saved() {
        use MessageAction as A;
        let mut s = text_subject();
        s.kind = Some(MessageKind::Image);
        s.media_ready = true;
        let a = actions(&build_entries(&s));
        assert!(a.contains(&A::CopyImage) && a.contains(&A::SaveAs) && a.contains(&A::CopyText));
    }

    #[test]
    fn stepping_skips_separator_and_disabled_rows() {
        let mut s = text_subject();
        s.can_translate = true;
        s.translation_busy = true;
        let entries = build_entries(&s);
        let first = step_active(&entries, None, true).expect("first");
        assert!(matches!(&entries[first], MenuEntry::Item(i) if i.action == MessageAction::Reply));
        let last = step_active(&entries, None, false).expect("last");
        assert!(matches!(&entries[last], MenuEntry::Item(i) if i.action == MessageAction::Delete));
        let wrapped = step_active(&entries, Some(last), true).expect("wrap");
        assert_eq!(wrapped, first);
    }

    #[test]
    fn bridge_names_match_slint() {
        assert_eq!(MessageAction::PrivateReply.bridge_name(), Some("private"));
        assert_eq!(MessageAction::TogglePin.bridge_name(), Some("pin"));
        assert_eq!(MessageAction::Reply.bridge_name(), None);
    }

    #[test]
    fn fill_handles_both_placeholder_forms() {
        assert_eq!(fill("From {}".into(), &["Dutch"]), "From Dutch");
        assert_eq!(fill("From {0}".into(), &["Dutch"]), "From Dutch");
    }
}
