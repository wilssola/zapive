//! Mount point for every screen, dialog and overlay of the GPUI frontend.
//!
//! [`install`] runs once after the `Shell` entity exists. It returns the
//! [`OverlayHandle`] that views without a `Context<Shell>` use, stores it as a
//! global ([`handle`]) and binds the window-level shortcut for the shortcuts
//! dialog. Everything else is a plain function taking the handle (overlays) or
//! the shell entity (screens, banner and privacy veil slots):
//!
//! - screens: [`mount_login`], [`mount_sync`], [`show_splash`]
//! - slots: [`show_update_banner`], [`show_silenced_call`], [`show_privacy_veil`]
//! - conversation: [`wire_conversation`] routes `ConversationEvent` to the
//!   menus, popovers and dialogs below
//! - menus and popovers: [`open_row_menu`], [`open_message_menu`],
//!   [`open_mention_picker`]
//! - dialogs: [`open_info`], [`open_confirm`], [`open_edit_message`],
//!   [`open_details`], [`open_reactions`], [`open_poll_composer`],
//!   [`open_shortcuts`], [`open_whats_new`], [`open_sync_dialog`],
//!   [`open_alert`], [`open_share_history`]
//! - panels and viewers: [`open_settings`], [`open_info_panel`],
//!   [`open_starred_panel`], [`open_forward`], [`open_member_pick`],
//!   [`open_new_list`], [`open_status_viewer`], [`open_media_viewer`],
//!   [`open_account_switcher`]
//! - separate window: [`open_call_window`]
//!
//! Host actions (store, bridge calls) never live here: they come in as
//! callbacks and hook structs, so this module only owns placement, focus and
//! the close rules.

use std::rc::Rc;

use gpui_kit::*;

use super::accounts::{AccountSwitcher, AlertDialog, SyncDialog, switcher_origin};
use super::calls::{self, CallEvent, CallWindow, SilencedCallBanner};
use super::chat_popovers::{
    AttachAction, ChatMenuAction, ChatMenuState, ChatSearchEvent, PickerEvent, PickerTab,
    open_attach_menu, open_chat_menu, open_chat_search, open_picker,
};
use super::chat_row_menu::{self, RowMenuAction, RowMenuState};
use super::conversation::{ConversationEvent, ConversationPane};
use super::dialogs::{
    ConfirmDialog, DetailsPanel, DetailsVm, DialogEvent, EditMessageDialog, InfoDialog,
    ReactionRowVm, ReactionTabVm, ReactionsDialog,
};
use super::info_panel::{
    ForwardDialog, ForwardEvent, ImageLookup, InfoPanel, InfoPanelEvent, MemberPickDialog,
    MemberPickEvent, NewListDialog, NewListEvent, ShareDialog, StarredPanel, StarredPanelEvent,
};
use super::login::{LoginScreen, Splash, SyncScreen};
use super::media_viewer::{MediaViewer, MediaViewerEvent, ViewerContent};
use super::mention_picker::{MentionPicker, MentionRow};
use super::message_list::MessageListEvent;
use super::message_menu::{self, MessageMenuCommand, MessageMenuSubject};
use super::poll_composer::{self, NewPoll};
use super::privacy_veil::PrivacyVeil;
use super::settings_pane::{SettingsEvent, SettingsPane, SettingsPaneState};
use super::shell::{OverlayAnchor, OverlayHandle, OverlayOptions, Screen, Shell};
use super::shortcuts_dialog::ShortcutsDialog;
use super::status_viewer::{StatusViewer, StatusViewerEvent};
use super::theme;
use super::update_banner::{UpdateBanner, UpdateState};
use super::whats_new::{Changelog, WhatsNew};
use crate::frontend::accounts::AccountsVm;
use crate::frontend::calls::{CallVm, SilencedCallVm};
use crate::frontend::i18n::tr;
use crate::frontend::info::{
    ForwardVm, InfoVm, MemberPickVm, ShareHistoryVm, StarredVm,
};
use crate::frontend::status::StatusVm;

#[allow(dead_code)]
pub const SHORTCUTS_ID: &str = "shortcuts";
#[allow(dead_code)]
pub const WHATS_NEW_ID: &str = "whats-new";
#[allow(dead_code)]
pub const SETTINGS_ID: &str = "settings";
#[allow(dead_code)]
pub const ACCOUNTS_ID: &str = "account-switcher";
#[allow(dead_code)]
pub const SYNC_DIALOG_ID: &str = "sync-dialog";
#[allow(dead_code)]
pub const ALERT_ID: &str = "alert-dialog";
#[allow(dead_code)]
pub const SHARE_ID: &str = "share-history";
#[allow(dead_code)]
pub const INFO_PANEL_ID: &str = "info-panel";
#[allow(dead_code)]
pub const STARRED_ID: &str = "starred-panel";
#[allow(dead_code)]
pub const FORWARD_ID: &str = "forward-dialog";
#[allow(dead_code)]
pub const MEMBER_PICK_ID: &str = "member-pick-dialog";
#[allow(dead_code)]
pub const NEW_LIST_ID: &str = "new-list-dialog";
#[allow(dead_code)]
pub const STATUS_ID: &str = "status-viewer";
#[allow(dead_code)]
pub const MEDIA_ID: &str = "media-viewer";
#[allow(dead_code)]
pub const MENTION_ID: &str = "mention-picker";
#[allow(dead_code)]
pub const SPLASH_ID: &str = "splash";

#[allow(dead_code)]
pub type WinFn = Rc<dyn Fn(&mut Window, &mut App)>;
#[allow(dead_code)]
pub type AppFn<E> = Rc<dyn Fn(&E, &mut App)>;

struct Installed {
    handle: OverlayHandle,
    shell: WeakEntity<Shell>,
    update_banner: Option<AnyView>,
    call_banner: Option<AnyView>,
}

impl Global for Installed {}

/// Wires the overlay layer: stores the handle globally and binds the
/// shortcuts-dialog key (Ctrl/Cmd + `/`, window-scoped). Call once, after
/// `cx.new(|_| Shell::new(..))`, from the window build closure.
pub fn install(shell: &Entity<Shell>, window: &mut Window, cx: &mut App) -> OverlayHandle {
    let handle = shell.update(cx, |shell, cx| shell.overlay_handle(cx));
    cx.set_global(Installed {
        handle: handle.clone(),
        shell: shell.downgrade(),
        update_banner: None,
        call_banner: None,
    });
    let window_id = window.window_handle();
    let for_keys = handle.clone();
    cx.intercept_keystrokes(move |event, window, cx| {
        if window.window_handle() != window_id {
            return;
        }
        let stroke = &event.keystroke;
        if stroke.key == "/" && stroke.modifiers.secondary(cx) && !stroke.modifiers.shift {
            if for_keys.active(cx).is_some_and(|id| id.as_ref() == SHORTCUTS_ID) {
                for_keys.close(SHORTCUTS_ID, cx);
            } else {
                open_shortcuts(&for_keys, cx);
            }
            cx.stop_propagation();
        }
    })
    .detach();
    handle
}

/// The handle stored by [`install`], for code that was not given one.
#[allow(dead_code)]
pub fn handle(cx: &App) -> Option<OverlayHandle> {
    cx.try_global::<Installed>().map(|installed| installed.handle.clone())
}

/// A view that renders a stateless `RenderOnce` element from owned state, so
/// element-style screens (`WhatsNew`, `ShortcutsDialog`, `AccountSwitcher`,
/// ...) can be mounted in the overlay layer and refreshed with `set_state`.
#[allow(dead_code)]
pub struct Hosted<S: 'static> {
    state: S,
    build: Rc<dyn Fn(&S, &mut Window, &mut App) -> AnyElement>,
}

#[allow(dead_code)]
impl<S: 'static> Hosted<S> {
    pub fn new(state: S, build: impl Fn(&S, &mut Window, &mut App) -> AnyElement + 'static) -> Self {
        Self { state, build: Rc::new(build) }
    }

    pub fn state(&self) -> &S {
        &self.state
    }

    pub fn set_state(&mut self, state: S, cx: &mut Context<Self>) {
        self.state = state;
        cx.notify();
    }
}

impl<S: 'static> Render for Hosted<S> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        (self.build)(&self.state, window, cx)
    }
}

#[allow(dead_code)]
fn labelled(label: impl Into<SharedString>) -> OverlayOptions {
    OverlayOptions::default().label(label)
}

#[allow(dead_code)]
fn open_hosted<S: 'static>(
    handle: &OverlayHandle,
    id: &'static str,
    anchor: OverlayAnchor,
    options: OverlayOptions,
    state: S,
    build: impl Fn(&S, &mut Window, &mut App) -> AnyElement + 'static,
    cx: &mut App,
) -> Entity<Hosted<S>> {
    let view = cx.new(|_| Hosted::new(state, build));
    handle.open(id, anchor, view.clone(), options, cx);
    view
}

#[allow(dead_code)]
fn present<V, E>(
    handle: &OverlayHandle,
    id: &'static str,
    anchor: OverlayAnchor,
    options: OverlayOptions,
    view: Entity<V>,
    is_close: fn(&E) -> bool,
    on_event: AppFn<E>,
    cx: &mut App,
) -> Entity<V>
where
    V: Render + EventEmitter<E>,
    E: 'static,
{
    let closer = handle.clone();
    cx.subscribe(&view, move |_, event: &E, cx| {
        if is_close(event) {
            closer.close(id, cx);
        }
        on_event(event, cx);
    })
    .detach();
    handle.open(id, anchor, view.clone(), options, cx);
    view
}

#[allow(dead_code)]
fn noop<E>() -> AppFn<E> {
    Rc::new(|_, _| {})
}

/// Replaces the window content with the login screen. Events: `LoginEvent`.
#[allow(dead_code)]
pub fn mount_login(shell: &Entity<Shell>, window: &mut Window, cx: &mut App) -> Entity<LoginScreen> {
    let view = cx.new(|cx| LoginScreen::new(window, cx));
    let any: AnyView = view.clone().into();
    shell.update(cx, |shell, cx| shell.set_screen(Screen::Login, Some(any), cx));
    view
}

/// Replaces the window content with the sync page. The host calls
/// `set_open(true, ..)` and `set_vm(..)`. Events: `SyncEvent`.
#[allow(dead_code)]
pub fn mount_sync(shell: &Entity<Shell>, cx: &mut App) -> Entity<SyncScreen> {
    let view = cx.new(|_| SyncScreen::new());
    let any: AnyView = view.clone().into();
    shell.update(cx, |shell, cx| shell.set_screen(Screen::Sync, Some(any), cx));
    view
}

/// Back to the chat layout.
#[allow(dead_code)]
pub fn show_home(shell: &Entity<Shell>, cx: &mut App) {
    shell.update(cx, |shell, cx| shell.set_screen(Screen::Home, None, cx));
}

/// Loading card above everything. After `set_loading(false, ..)` fades out
/// and `is_mounted()` turns false, the host calls `close(SPLASH_ID)`.
#[allow(dead_code)]
pub fn show_splash(handle: &OverlayHandle, window: &mut Window, cx: &mut App) -> Entity<Splash> {
    let view = cx.new(|cx| Splash::new(window, cx));
    handle.open(SPLASH_ID, OverlayAnchor::Fill, view.clone(), OverlayOptions::default().not_dismissible(), cx);
    view
}

#[allow(dead_code)]
pub fn show_privacy_veil(shell: &Entity<Shell>, on: bool, cx: &mut App) {
    let view: Option<AnyView> = on.then(|| {
        let view = cx.new(|_| Hosted::new((), |_, _, _| PrivacyVeil::cover().into_any_element()));
        view.into()
    });
    shell.update(cx, |shell, cx| shell.set_privacy_veil(view, cx));
}

#[allow(dead_code)]
fn refresh_banner(cx: &mut App) {
    let Some(installed) = cx.try_global::<Installed>() else { return };
    let banner = installed.call_banner.clone().or_else(|| installed.update_banner.clone());
    let shell = installed.shell.clone();
    let _ = shell.update(cx, |shell, cx| shell.set_banner(banner, cx));
}

#[allow(dead_code)]
#[derive(Clone, Default)]
pub struct UpdateBannerHooks {
    pub on_apply: Option<WinFn>,
    pub on_restart: Option<WinFn>,
    pub on_view_news: Option<WinFn>,
}

#[allow(dead_code)]
fn call_win(f: &Option<WinFn>, window: &mut Window, cx: &mut App) {
    if let Some(f) = f {
        f(window, cx);
    }
}

/// Update banner in the shell's banner slot; hidden when the state has no
/// banner. A silenced-call banner takes the slot while it is shown.
#[allow(dead_code)]
pub fn show_update_banner(
    state: UpdateState,
    version: String,
    error: String,
    hooks: UpdateBannerHooks,
    cx: &mut App,
) {
    let view: Option<AnyView> = state.is_visible().then(|| {
        let hooks = Rc::new(hooks);
        let view = cx.new(|_| {
            Hosted::new((state, version, error), move |(state, version, error), _, _| {
                let (apply, restart, news) =
                    (hooks.on_apply.clone(), hooks.on_restart.clone(), hooks.on_view_news.clone());
                UpdateBanner::new(*state)
                    .version(version.clone())
                    .error(error.clone())
                    .on_apply(move |w, cx| call_win(&apply, w, cx))
                    .on_restart(move |w, cx| call_win(&restart, w, cx))
                    .on_view_news(move |w, cx| call_win(&news, w, cx))
                    .into_any_element()
            })
        });
        view.into()
    });
    if cx.has_global::<Installed>() {
        cx.global_mut::<Installed>().update_banner = view;
        refresh_banner(cx);
    }
}

/// Silenced incoming-call banner; `None` removes it.
#[allow(dead_code)]
pub fn show_silenced_call(
    call: Option<SilencedCallVm>,
    on_answer: Option<WinFn>,
    on_decline: Option<WinFn>,
    cx: &mut App,
) {
    let view: Option<AnyView> = call.map(|call| {
        let view = cx.new(|_| {
            Hosted::new(call, move |call, _, _| {
                let (answer, decline) = (on_answer.clone(), on_decline.clone());
                SilencedCallBanner::new(call.clone())
                    .on_answer(move |_, w, cx| call_win(&answer, w, cx))
                    .on_decline(move |_, w, cx| call_win(&decline, w, cx))
                    .into_any_element()
            })
        });
        view.into()
    });
    if cx.has_global::<Installed>() {
        cx.global_mut::<Installed>().call_banner = view;
        refresh_banner(cx);
    }
}

/// Host side of the conversation overlays. Every field is optional; a missing
/// hook leaves the matching action a no-op (the menu still opens).
#[allow(dead_code)]
#[derive(Clone, Default)]
pub struct ConversationHooks {
    pub message_subject: Option<Rc<dyn Fn(&str) -> Option<MessageMenuSubject>>>,
    pub on_message_command: Option<Rc<dyn Fn(MessageMenuCommand, &mut Window, &mut App)>>,
    pub chat_menu_state: Option<Rc<dyn Fn() -> ChatMenuState>>,
    pub on_chat_menu_action: Option<AppFn<ChatMenuAction>>,
    pub on_chat_search: Option<AppFn<ChatSearchEvent>>,
    pub on_picker_event: Option<AppFn<PickerEvent>>,
    pub on_attach: Option<AppFn<AttachAction>>,
    pub on_new_poll: Option<Rc<dyn Fn(NewPoll, &mut Window, &mut App)>>,
    pub on_event: Option<Rc<dyn Fn(&ConversationEvent, &mut Window, &mut App)>>,
}

/// Routes the pane's events to the overlays: chat header menu, in-chat
/// search, message context menu, attach menu (poll composer included) and the
/// emoji/sticker/GIF picker. Every event is also forwarded to
/// `hooks.on_event`.
#[allow(dead_code)]
pub fn wire_conversation(
    pane: &Entity<ConversationPane>,
    overlay: &OverlayHandle,
    hooks: ConversationHooks,
    window: &mut Window,
    cx: &mut App,
) {
    let overlay = overlay.clone();
    let window_id = window.window_handle();
    window
        .subscribe(pane, cx, move |_, event: &ConversationEvent, window, cx| {
            match event {
                ConversationEvent::ChatMenu { position } => {
                    let state = hooks.chat_menu_state.as_ref().map(|f| f()).unwrap_or_default();
                    let handler = hooks.on_chat_menu_action.clone().unwrap_or_else(noop);
                    open_chat_menu(&overlay, *position, state, move |a, cx| handler(&a, cx), |_| {}, cx);
                }
                ConversationEvent::Search => {
                    let handler = hooks.on_chat_search.clone().unwrap_or_else(noop);
                    open_chat_search(&overlay, window, move |e, cx| handler(&e, cx), cx);
                }
                ConversationEvent::List(MessageListEvent::ContextMenu { id, position }) => {
                    let subject = hooks.message_subject.as_ref().and_then(|f| f(id));
                    if let Some(subject) = subject {
                        let on_command = hooks.on_message_command.clone();
                        message_menu::open(
                            &overlay,
                            &subject,
                            *position,
                            move |command, window, cx| {
                                if let Some(f) = &on_command {
                                    f(command, window, cx);
                                }
                            },
                            cx,
                        );
                    }
                }
                ConversationEvent::Composer(super::composer::ComposerEvent::AttachRequested { position }) => {
                    let overlay = overlay.clone();
                    let on_attach = hooks.on_attach.clone();
                    let on_new_poll = hooks.on_new_poll.clone();
                    open_attach_menu(
                        &overlay.clone(),
                        *position,
                        move |action, cx| {
                            if action == AttachAction::Poll {
                                let overlay = overlay.clone();
                                let on_new_poll = on_new_poll.clone();
                                cx.defer(move |cx| {
                                    let _ = window_id.update(cx, |_, window, cx| {
                                        open_poll_composer(&overlay, on_new_poll, window, cx);
                                    });
                                });
                            } else if let Some(f) = &on_attach {
                                f(&action, cx);
                            }
                        },
                        |_| {},
                        cx,
                    );
                }
                ConversationEvent::Composer(super::composer::ComposerEvent::EmojiRequested { position }) => {
                    let handler = hooks.on_picker_event.clone().unwrap_or_else(noop);
                    open_picker(
                        &overlay,
                        window,
                        *position,
                        PickerTab::Emoji,
                        move |e, cx| handler(&e, cx),
                        |_| {},
                        cx,
                    );
                }
                _ => {}
            }
            if let Some(f) = &hooks.on_event {
                f(event, window, cx);
            }
        })
        .detach();
}

/// Chat-row context menu at the click position.
#[allow(dead_code)]
pub fn open_row_menu(
    handle: &OverlayHandle,
    position: Point<Pixels>,
    state: RowMenuState,
    on_action: impl Fn(&str, RowMenuAction, &mut App) + 'static,
    cx: &mut App,
) {
    chat_row_menu::open(handle, position, state, on_action, cx);
}

#[allow(dead_code)]
pub fn open_message_menu(
    handle: &OverlayHandle,
    subject: &MessageMenuSubject,
    position: Point<Pixels>,
    on_command: impl Fn(MessageMenuCommand, &mut Window, &mut App) + 'static,
    cx: &mut App,
) {
    message_menu::open(handle, subject, position, on_command, cx);
}

/// "@" list with its bottom-left corner at `bottom_left` (the top edge of the
/// composer). Re-call on every selection change: the same id replaces it.
#[allow(dead_code)]
pub fn open_mention_picker(
    handle: &OverlayHandle,
    rows: Vec<MentionRow>,
    selected: usize,
    member_count: usize,
    bottom_left: Point<Pixels>,
    window: &Window,
    on_pick: WinFn,
    cx: &mut App,
) {
    let viewport = window.viewport_size();
    let width = super::mention_picker::width_for(f32::from(viewport.width));
    let available = (f32::from(bottom_left.y) - 12.0).max(0.0);
    let height = super::mention_picker::height_for(&rows, available);
    open_hosted(
        handle,
        MENTION_ID,
        OverlayAnchor::Point { position: bottom_left, corner: Anchor::BottomLeft },
        OverlayOptions::default(),
        (rows, selected, member_count),
        move |(rows, selected, member_count), _, _| {
            let on_pick = on_pick.clone();
            MentionPicker::new(rows.clone(), *selected)
                .member_count(*member_count)
                .width(width)
                .height(height)
                .on_pick(move |_, w, cx| on_pick(w, cx))
                .into_any_element()
        },
        cx,
    );
}

#[allow(dead_code)]
fn forward_dialog(on_event: AppFn<DialogEvent>, entity: Entity<impl EventEmitter<DialogEvent>>, cx: &mut App) {
    cx.subscribe(&entity, move |_, event: &DialogEvent, cx| on_event(event, cx)).detach();
}

#[allow(dead_code)]
pub fn open_info(
    handle: &OverlayHandle,
    title: impl Into<String>,
    text: impl Into<String>,
    on_event: AppFn<DialogEvent>,
    cx: &mut App,
) -> Entity<InfoDialog> {
    let entity = InfoDialog::open(handle, title, text, cx);
    forward_dialog(on_event, entity.clone(), cx);
    entity
}

#[allow(dead_code)]
pub fn open_confirm(
    handle: &OverlayHandle,
    title: impl Into<String>,
    text: impl Into<String>,
    action: impl Into<String>,
    secondary: Option<String>,
    on_event: AppFn<DialogEvent>,
    cx: &mut App,
) -> Entity<ConfirmDialog> {
    let entity = ConfirmDialog::open(handle, title, text, action, secondary, cx);
    forward_dialog(on_event, entity.clone(), cx);
    entity
}

#[allow(dead_code)]
pub fn open_edit_message(
    handle: &OverlayHandle,
    message_id: impl Into<String>,
    text: &str,
    on_event: AppFn<DialogEvent>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<EditMessageDialog> {
    let entity = EditMessageDialog::open(handle, message_id, text, window, cx);
    forward_dialog(on_event, entity.clone(), cx);
    entity
}

#[allow(dead_code)]
pub fn open_details(
    handle: &OverlayHandle,
    vm: DetailsVm,
    on_event: AppFn<DialogEvent>,
    cx: &mut App,
) -> Entity<DetailsPanel> {
    let entity = DetailsPanel::open(handle, vm, cx);
    forward_dialog(on_event, entity.clone(), cx);
    entity
}

#[allow(dead_code)]
pub fn open_reactions(
    handle: &OverlayHandle,
    title: impl Into<String>,
    tabs: Vec<ReactionTabVm>,
    rows: Vec<ReactionRowVm>,
    on_event: AppFn<DialogEvent>,
    cx: &mut App,
) -> Entity<ReactionsDialog> {
    let entity = ReactionsDialog::open(handle, title, tabs, rows, cx);
    forward_dialog(on_event, entity.clone(), cx);
    entity
}

#[allow(dead_code)]
pub fn open_poll_composer(
    handle: &OverlayHandle,
    on_create: Option<Rc<dyn Fn(NewPoll, &mut Window, &mut App)>>,
    window: &mut Window,
    cx: &mut App,
) {
    poll_composer::open(
        handle,
        move |poll, window, cx| {
            if let Some(f) = &on_create {
                f(poll, window, cx);
            }
        },
        window,
        cx,
    );
}

#[allow(dead_code)]
pub fn open_shortcuts(handle: &OverlayHandle, cx: &mut App) {
    let closer = handle.clone();
    open_hosted(
        handle,
        SHORTCUTS_ID,
        OverlayAnchor::Fill,
        OverlayOptions::default(),
        (),
        move |_, _, _| {
            let closer = closer.clone();
            ShortcutsDialog::new()
                .is_macos(cfg!(target_os = "macos"))
                .on_close(move |_, cx| {
                    closer.close(SHORTCUTS_ID, cx);
                })
                .into_any_element()
        },
        cx,
    );
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WhatsNewState {
    pub changelog: Changelog,
    pub update: UpdateState,
    pub update_version: String,
    pub app_version: String,
}

#[allow(dead_code)]
#[derive(Clone, Default)]
pub struct WhatsNewHooks {
    pub on_close: Option<WinFn>,
    pub on_load: Option<Rc<dyn Fn(bool, &mut Window, &mut App)>>,
    pub on_apply: Option<WinFn>,
    pub on_restart: Option<WinFn>,
}

/// Release-notes dialog. The returned entity takes `set_state` when the
/// changelog or update phase changes while it is open.
#[allow(dead_code)]
pub fn open_whats_new(
    handle: &OverlayHandle,
    state: WhatsNewState,
    hooks: WhatsNewHooks,
    cx: &mut App,
) -> Entity<Hosted<WhatsNewState>> {
    let closer = handle.clone();
    let hooks = Rc::new(hooks);
    let dismiss_hooks = hooks.clone();
    let options = OverlayOptions::default().on_dismiss(move |_, window, cx| {
        call_win(&dismiss_hooks.on_close, window, cx);
    });
    open_hosted(
        handle,
        WHATS_NEW_ID,
        OverlayAnchor::Fill,
        options,
        state,
        move |state, _, _| {
            let (closer, hooks) = (closer.clone(), hooks.clone());
            let (load, apply, restart) = (hooks.on_load.clone(), hooks.on_apply.clone(), hooks.on_restart.clone());
            WhatsNew::new(state.changelog.clone())
                .update(state.update, state.update_version.clone())
                .app_version(state.app_version.clone())
                .on_close(move |window, cx| {
                    closer.close(WHATS_NEW_ID, cx);
                    call_win(&hooks.on_close, window, cx);
                })
                .on_load(move |refresh, window, cx| {
                    if let Some(f) = &load {
                        f(refresh, window, cx);
                    }
                })
                .on_apply(move |window, cx| call_win(&apply, window, cx))
                .on_restart(move |window, cx| call_win(&restart, window, cx))
                .into_any_element()
        },
        cx,
    )
}

/// Sync-progress dialog; refresh the detail line with `set_state`.
#[allow(dead_code)]
pub fn open_sync_dialog(
    handle: &OverlayHandle,
    detail: String,
    on_close: Option<WinFn>,
    cx: &mut App,
) -> Entity<Hosted<String>> {
    let closer = handle.clone();
    open_hosted(
        handle,
        SYNC_DIALOG_ID,
        OverlayAnchor::Fill,
        OverlayOptions::default(),
        detail,
        move |detail, _, _| {
            let (closer, on_close) = (closer.clone(), on_close.clone());
            SyncDialog::new(detail.clone())
                .on_close(move |window, cx| {
                    closer.close(SYNC_DIALOG_ID, cx);
                    call_win(&on_close, window, cx);
                })
                .into_any_element()
        },
        cx,
    )
}

/// Connection alert with a retry action.
#[allow(dead_code)]
pub fn open_alert(
    handle: &OverlayHandle,
    title: String,
    text: String,
    action: String,
    on_retry: Option<WinFn>,
    on_dismiss: Option<WinFn>,
    cx: &mut App,
) -> Entity<Hosted<(String, String, String)>> {
    let closer = handle.clone();
    open_hosted(
        handle,
        ALERT_ID,
        OverlayAnchor::Fill,
        OverlayOptions::default(),
        (title, text, action),
        move |(title, text, action), _, _| {
            let (retry_closer, dismiss_closer) = (closer.clone(), closer.clone());
            let (retry, dismiss) = (on_retry.clone(), on_dismiss.clone());
            AlertDialog::new(title.clone(), text.clone(), action.clone())
                .on_retry(move |window, cx| {
                    retry_closer.close(ALERT_ID, cx);
                    call_win(&retry, window, cx);
                })
                .on_dismiss(move |window, cx| {
                    dismiss_closer.close(ALERT_ID, cx);
                    call_win(&dismiss, window, cx);
                })
                .into_any_element()
        },
        cx,
    )
}

/// "Share history with new member" prompt.
#[allow(dead_code)]
pub fn open_share_history(
    handle: &OverlayHandle,
    vm: ShareHistoryVm,
    on_accept: Option<WinFn>,
    on_cancel: Option<WinFn>,
    cx: &mut App,
) -> Entity<Hosted<ShareHistoryVm>> {
    let closer = handle.clone();
    open_hosted(
        handle,
        SHARE_ID,
        OverlayAnchor::Fill,
        OverlayOptions::default(),
        vm,
        move |vm, _, _| {
            let (accept_closer, cancel_closer) = (closer.clone(), closer.clone());
            let (accept, cancel) = (on_accept.clone(), on_cancel.clone());
            ShareDialog::new(vm.clone())
                .on_accept(move |window, cx| {
                    accept_closer.close(SHARE_ID, cx);
                    call_win(&accept, window, cx);
                })
                .on_cancel(move |window, cx| {
                    cancel_closer.close(SHARE_ID, cx);
                    call_win(&cancel, window, cx);
                })
                .into_any_element()
        },
        cx,
    )
}

/// Settings pane over the whole window. `Closed` and `ShowShortcuts` are
/// handled here; every event (those two included) reaches `on_event`.
#[allow(dead_code)]
pub fn open_settings(
    handle: &OverlayHandle,
    state: SettingsPaneState,
    on_event: AppFn<SettingsEvent>,
    cx: &mut App,
) -> Entity<SettingsPane> {
    let view = cx.new(|_| SettingsPane::new(state));
    let overlay = handle.clone();
    cx.subscribe(&view, move |_, event: &SettingsEvent, cx| {
        match event {
            SettingsEvent::Closed => {
                overlay.close(SETTINGS_ID, cx);
            }
            SettingsEvent::ShowShortcuts => open_shortcuts(&overlay, cx),
            _ => {}
        }
        on_event(event, cx);
    })
    .detach();
    handle.open(SETTINGS_ID, OverlayAnchor::Fill, view.clone(), labelled(tr("settings.title")), cx);
    view
}

#[allow(dead_code)]
pub fn open_info_panel(
    handle: &OverlayHandle,
    vm: InfoVm,
    images: ImageLookup,
    on_event: AppFn<InfoPanelEvent>,
    cx: &mut App,
) -> Entity<InfoPanel> {
    let view = cx.new(|cx| InfoPanel::new(vm, images, cx));
    present(
        handle,
        INFO_PANEL_ID,
        OverlayAnchor::Fill,
        OverlayOptions::default(),
        view,
        |e| matches!(e, InfoPanelEvent::Close),
        on_event,
        cx,
    )
}

#[allow(dead_code)]
pub fn open_starred_panel(
    handle: &OverlayHandle,
    vm: StarredVm,
    images: ImageLookup,
    on_event: AppFn<StarredPanelEvent>,
    cx: &mut App,
) -> Entity<StarredPanel> {
    let view = cx.new(|cx| StarredPanel::new(vm, images, cx));
    present(
        handle,
        STARRED_ID,
        OverlayAnchor::Fill,
        OverlayOptions::default(),
        view,
        |e| matches!(e, StarredPanelEvent::Close),
        on_event,
        cx,
    )
}

#[allow(dead_code)]
pub fn open_forward(
    handle: &OverlayHandle,
    vm: ForwardVm,
    preview_image: Option<ImageSource>,
    images: ImageLookup,
    on_event: AppFn<ForwardEvent>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<ForwardDialog> {
    let view = cx.new(|cx| ForwardDialog::new(vm, preview_image, images, window, cx));
    present(
        handle,
        FORWARD_ID,
        OverlayAnchor::Fill,
        OverlayOptions::default(),
        view,
        |e| matches!(e, ForwardEvent::Close),
        on_event,
        cx,
    )
}

#[allow(dead_code)]
pub fn open_member_pick(
    handle: &OverlayHandle,
    vm: MemberPickVm,
    images: ImageLookup,
    on_event: AppFn<MemberPickEvent>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<MemberPickDialog> {
    let view = cx.new(|cx| MemberPickDialog::new(vm, images, window, cx));
    present(
        handle,
        MEMBER_PICK_ID,
        OverlayAnchor::Fill,
        OverlayOptions::default(),
        view,
        |e| matches!(e, MemberPickEvent::Close | MemberPickEvent::Confirm(_)),
        on_event,
        cx,
    )
}

#[allow(dead_code)]
pub fn open_new_list(
    handle: &OverlayHandle,
    on_event: AppFn<NewListEvent>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<NewListDialog> {
    let view = cx.new(|cx| NewListDialog::new(window, cx));
    present(
        handle,
        NEW_LIST_ID,
        OverlayAnchor::Fill,
        OverlayOptions::default(),
        view,
        |e| matches!(e, NewListEvent::Close | NewListEvent::Create(_)),
        on_event,
        cx,
    )
}

#[allow(dead_code)]
pub fn open_status_viewer(
    handle: &OverlayHandle,
    vm: StatusVm,
    on_event: AppFn<StatusViewerEvent>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<StatusViewer> {
    let view = cx.new(|cx| StatusViewer::new(vm, window, cx));
    present(
        handle,
        STATUS_ID,
        OverlayAnchor::Fill,
        OverlayOptions::default(),
        view,
        |e| matches!(e, StatusViewerEvent::Close),
        on_event,
        cx,
    )
}

#[allow(dead_code)]
pub fn open_media_viewer(
    handle: &OverlayHandle,
    content: ViewerContent,
    on_event: AppFn<MediaViewerEvent>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<MediaViewer> {
    let (dark, glass) = {
        let palette = theme::palette(cx);
        (palette.dark, palette.glass)
    };
    let view = cx.new(|cx| MediaViewer::new(content, None, dark, glass, window, cx));
    present(
        handle,
        MEDIA_ID,
        OverlayAnchor::Fill,
        OverlayOptions::default(),
        view,
        |e| matches!(e, MediaViewerEvent::Close),
        on_event,
        cx,
    )
}

#[allow(dead_code)]
#[derive(Clone, Default)]
pub struct AccountHooks {
    pub on_switch: Option<Rc<dyn Fn(&str, &mut Window, &mut App)>>,
    pub on_remove: Option<Rc<dyn Fn(&str, &mut Window, &mut App)>>,
    pub on_add: Option<WinFn>,
    pub on_logout: Option<WinFn>,
}

/// Account switcher panel above the icon rail (`switcher_origin`), dismissed
/// by a press outside or any choice.
#[allow(dead_code)]
pub fn open_account_switcher(
    handle: &OverlayHandle,
    vm: AccountsVm,
    window_height: f32,
    hooks: AccountHooks,
    cx: &mut App,
) -> Entity<Hosted<AccountsVm>> {
    let (x, y) = switcher_origin(window_height, vm.rows.len(), vm.can_add);
    let closer = handle.clone();
    let hooks = Rc::new(hooks);
    open_hosted(
        handle,
        ACCOUNTS_ID,
        OverlayAnchor::Point { position: point(px(x), px(y)), corner: Anchor::TopLeft },
        OverlayOptions::default(),
        vm,
        move |vm, _, _| {
            let (c_switch, c_remove, c_add, c_logout, c_close) =
                (closer.clone(), closer.clone(), closer.clone(), closer.clone(), closer.clone());
            let (h_switch, h_remove, h_add, h_logout) =
                (hooks.clone(), hooks.clone(), hooks.clone(), hooks.clone());
            AccountSwitcher::new(vm.clone())
                .on_switch(move |id, window, cx| {
                    c_switch.close(ACCOUNTS_ID, cx);
                    if let Some(f) = &h_switch.on_switch {
                        f(id, window, cx);
                    }
                })
                .on_remove(move |id, window, cx| {
                    c_remove.close(ACCOUNTS_ID, cx);
                    if let Some(f) = &h_remove.on_remove {
                        f(id, window, cx);
                    }
                })
                .on_add(move |window, cx| {
                    c_add.close(ACCOUNTS_ID, cx);
                    call_win(&h_add.on_add, window, cx);
                })
                .on_logout(move |window, cx| {
                    c_logout.close(ACCOUNTS_ID, cx);
                    call_win(&h_logout.on_logout, window, cx);
                })
                .on_close(move |_, cx| {
                    c_close.close(ACCOUNTS_ID, cx);
                })
                .into_any_element()
        },
        cx,
    )
}

/// Call window (its own OS window, not an overlay). `None` when the window
/// could not be created. Events: `CallEvent`.
#[allow(dead_code)]
pub fn open_call_window(
    vm: CallVm,
    on_event: AppFn<CallEvent>,
    cx: &mut App,
) -> Option<Entity<CallWindow>> {
    let (dark, glass) = {
        let palette = theme::palette(cx);
        (palette.dark, palette.glass)
    };
    let (_, view) = calls::open(vm, dark, glass, cx).ok()?;
    cx.subscribe(&view, move |_, event: &CallEvent, cx| on_event(event, cx)).detach();
    Some(view)
}
