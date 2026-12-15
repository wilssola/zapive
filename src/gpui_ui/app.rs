use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use gpui_kit::assets::AllAssets;
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;

use super::calls::CallWindow;
use super::chat_list;
use super::composer::{Composer, ComposerEvent};
use super::conversation::{ConversationEvent, ConversationPane, HeaderVm};
use super::message_list::{MessageList, MessageListEvent};
use super::overlays::{self, AppFn, ConversationHooks, SETTINGS_ID};
use super::settings_pane::{SettingsEvent, SettingsPaneState};
use super::shell::{HomeAction, OverlayHandle, Selection, Shell, SidebarContent};
use super::window::{self, Config};
use crate::frontend::conversation::{MessageVm, TimelineItem, timeline_by_date};
use crate::frontend::i18n::Locale;
use crate::frontend::live::{Command, Event, LiveSource, Snapshot};
use crate::frontend::privacy::PrivacyCategory;

const EVENT_POLL_MS: u64 = 50;

pub struct AppState {
    source: Arc<dyn LiveSource>,
    snapshot: Snapshot,
    shell: Option<WeakEntity<Shell>>,
    list: Option<WeakEntity<MessageList>>,
    pane: Option<WeakEntity<ConversationPane>>,
    selection_shell: Option<WeakEntity<Shell>>,
    timeline_jid: Option<String>,
    overlay: Option<OverlayHandle>,
    window: Option<AnyWindowHandle>,
    call_window: Option<WeakEntity<CallWindow>>,
}

impl AppState {
    fn new(source: Arc<dyn LiveSource>) -> Self {
        let snapshot = source.snapshot();
        Self {
            source,
            snapshot,
            shell: None,
            list: None,
            pane: None,
            selection_shell: None,
            timeline_jid: None,
            overlay: None,
            window: None,
            call_window: None,
        }
    }

    fn bind(
        &mut self,
        shell: &Entity<Shell>,
        list: &Entity<MessageList>,
        pane: &Entity<ConversationPane>,
        overlay: OverlayHandle,
        window: AnyWindowHandle,
    ) {
        self.shell = Some(shell.downgrade());
        self.selection_shell = Some(shell.downgrade());
        self.list = Some(list.downgrade());
        self.pane = Some(pane.downgrade());
        self.overlay = Some(overlay);
        self.window = Some(window);
    }

    /// Pushes the snapshot into the timeline, header and shell selection. The
    /// timeline and header stay empty until this runs, so it runs at bind time
    /// and after every event.
    fn sync_view(&mut self, cx: &mut Context<Self>) {
        let active = self.snapshot.active.clone();
        // Same chat: keep scroll anchor, selection and focus (set_items diffs).
        // Chat switch: reset the timeline (replace_items).
        let jid = active.as_ref().map(|active| active.jid.clone());
        let switched = jid != self.timeline_jid;
        self.timeline_jid = jid;
        if let Some(list) = self.list.as_ref().and_then(|list| list.upgrade()) {
            let items = match active.as_ref() {
                Some(active) => message_timeline(&active.messages),
                None => Vec::new(),
            };
            list.update(cx, |list, cx| {
                if switched {
                    list.replace_items(items, cx);
                } else {
                    list.set_items(items, cx);
                }
            });
        }
        let chat = active
            .as_ref()
            .and_then(|active| self.snapshot.chats.iter().find(|chat| chat.id == active.jid));
        let header = chat.map(|chat| HeaderVm {
            chat_id: chat.id.clone(),
            name: chat.title.clone(),
            status: chat.status.clone(),
            initial: chat.avatar_initial.clone(),
            color_idx: chat.color_idx,
            // No photo source in the snapshot yet: the header falls back to the
            // initial and colour of the chat, never an invented image.
            avatar: None,
            callable: chat.callable,
            search_active: false,
            menu_active: false,
        });
        let selection = chat.map(|chat| Selection {
            chat_id: Some(chat.id.clone()),
            title: Some(chat.title.clone()),
            subtitle: None,
        });
        if let Some(pane) = self.pane.as_ref().and_then(|pane| pane.upgrade()) {
            pane.update(cx, |pane, cx| pane.set_header(header, cx));
        }
        if let Some(shell) = self.selection_shell.as_ref().and_then(|shell| shell.upgrade()) {
            let has_conversation = active.is_some();
            let pane = self.pane.as_ref().and_then(|pane| pane.upgrade());
            shell.update(cx, |shell, cx| {
                let view = pane.filter(|_| has_conversation).map(|pane| pane.into());
                shell.set_conversation(view, cx);
                let chat_id = selection.as_ref().and_then(|selection| selection.chat_id.clone());
                shell.sync_selection(selection.unwrap_or_default(), cx);
                if switched {
                    shell.sync_selected_chat(chat_id.as_deref(), cx);
                }
            });
        }
    }

    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    pub fn dispatch(&self, command: Command) {
        self.source.dispatch(command);
    }

    /// Re-reads the source snapshot and pushes it into the views.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.snapshot = self.source.snapshot();
        self.sync_chats(cx);
        self.sync_view(cx);
        cx.notify();
    }

    /// Pushes the chat list to the sidebar. Runs before `sync_view` so that the
    /// selection it mirrors resolves against the new ids.
    fn sync_chats(&mut self, cx: &mut Context<Self>) {
        if let Some(shell) = self.shell.as_ref().and_then(|shell| shell.upgrade()) {
            let chats = self.snapshot.chats.clone();
            // Same rule as `Store::sidebar_unread_counts` and the chip count: the
            // number of chats with unread messages, not the sum of messages.
            // Channels and communities are not separable in `ChatListItem` yet.
            let unread = u32::try_from(self.snapshot.chats.iter().filter(|chat| chat.unread > 0).count()).unwrap_or(u32::MAX);
            shell.update(cx, |shell, cx| {
                shell.set_chats(chats, cx);
                shell.set_unread_count(unread, cx);
            });
        }
    }

    fn apply(&mut self, event: Event, cx: &mut Context<Self>) {
        // A MessagesChanged for a chat that is not the active one only affects
        // the sidebar (unread/preview), never the open timeline.
        self.snapshot = self.source.snapshot();
        let active_jid = self.snapshot.active.as_ref().map(|active| active.jid.clone());
        let for_active = match &event {
            Event::MessagesChanged(jid) => active_jid.as_deref() == Some(jid.as_str()),
            _ => true,
        };
        if matches!(event, Event::ChatsChanged | Event::MessagesChanged(_)) {
            self.sync_chats(cx);
        }
        if for_active {
            self.sync_view(cx);
        }
        if matches!(event, Event::PrivacyChanged) {
            if let Some(shell) = self.shell.as_ref().and_then(|shell| shell.upgrade()) {
                overlays::show_privacy_veil(&shell, self.snapshot.privacy.veil, cx);
            }
        }
        if matches!(event, Event::CallChanged) {
            if let Some(vm) = self.snapshot.call.clone() {
                match self.call_window.as_ref().and_then(|window| window.upgrade()) {
                    Some(window) => window.update(cx, |window, cx| window.set_call(vm, cx)),
                    None => {
                        self.call_window = overlays::open_call_window(vm, Rc::new(|_, _| {}), cx).map(|w| w.downgrade());
                    }
                }
            }
        }
        if matches!(event, Event::StatusChanged) {
            if let (Some(vm), Some(overlay), Some(window)) =
                (self.snapshot.status.clone(), self.overlay.clone(), self.window)
            {
                let _ = window.update(cx, |_, window, cx| {
                    overlays::open_status_viewer(&overlay, vm, Rc::new(|_, _| {}), window, cx);
                });
            }
        }
        cx.notify();
    }
}

/// Day markers come from the view-model (`day_label`, else `timestamp`) through
/// `timeline_by_date`; a message id is never a day. Used for demo and live.
fn message_timeline(messages: &[MessageVm]) -> Vec<TimelineItem> {
    timeline_by_date(messages.to_vec())
}

fn spawn_event_loop(state: &Entity<AppState>, receiver: Receiver<Event>, cx: &mut App) -> Task<()> {
    let state = state.downgrade();
    let exec = cx.background_executor().clone();
    cx.spawn(async move |cx| {
        loop {
            match receiver.try_recv() {
                Ok(event) => {
                    if state.update(cx, |state, cx| state.apply(event, cx)).is_err() {
                        break;
                    }
                }
                Err(TryRecvError::Empty) => {
                    exec.timer(Duration::from_millis(EVENT_POLL_MS)).await;
                }
                Err(TryRecvError::Disconnected) => break,
            }
        }
    })
}

fn send_hook(source: Arc<dyn LiveSource>) -> Rc<dyn Fn(&ConversationEvent, &mut Window, &mut App)> {
    Rc::new(move |event, _window, _cx| match event {
        ConversationEvent::Composer(ComposerEvent::Send { text }) => {
            let Some(jid) = source.snapshot().active.map(|active| active.jid) else {
                return;
            };
            source.dispatch(Command::SendText { jid, text: text.clone() });
        }
        ConversationEvent::List(MessageListEvent::ReplyOption { id, index }) => {
            source.dispatch(Command::SelectReplyOption { message_id: id.clone(), index: *index });
        }
        ConversationEvent::List(MessageListEvent::AudioToggle { id }) => {
            source.dispatch(Command::AudioToggle { message_id: id.clone() });
        }
        ConversationEvent::List(MessageListEvent::AudioSeek { id, fraction }) => {
            source.dispatch(Command::AudioSeek { message_id: id.clone(), fraction: *fraction });
        }
        ConversationEvent::List(MessageListEvent::AudioCycleRate) => {
            source.dispatch(Command::AudioCycleRate);
        }
        ConversationEvent::Composer(ComposerEvent::RecordStart) => source.dispatch(Command::RecordStart),
        ConversationEvent::Composer(ComposerEvent::RecordPause | ComposerEvent::RecordResume) => {
            source.dispatch(Command::RecordPauseResume);
        }
        ConversationEvent::Composer(ComposerEvent::RecordPreview) => {
            source.dispatch(Command::RecordPreviewToggle);
        }
        ConversationEvent::Composer(ComposerEvent::RecordCancel) => source.dispatch(Command::RecordCancel),
        ConversationEvent::Composer(ComposerEvent::RecordStop) => {
            source.dispatch(Command::RecordStop { send: true });
        }
        _ => {}
    })
}

fn settings_hook(source: Arc<dyn LiveSource>) -> AppFn<SettingsEvent> {
    Rc::new(move |event, _cx| match event {
        SettingsEvent::Setting { key, value } => {
            source.dispatch(Command::SetSetting { key: (*key).to_string(), value: (*value).to_string() });
        }
        SettingsEvent::Privacy { category, blurred } => {
            source.dispatch(Command::SetSetting {
                key: category.setting_key().to_string(),
                value: if *blurred { "1" } else { "0" }.to_string(),
            });
        }
        SettingsEvent::Closed | SettingsEvent::ShowShortcuts => {}
        other => log::debug!("[gpui] settings event without command: {}", settings_event_name(other)),
    })
}

fn settings_event_name(event: &SettingsEvent) -> &'static str {
    match event {
        SettingsEvent::Closed => "Closed",
        SettingsEvent::Section(_) => "Section",
        SettingsEvent::Query(_) => "Query",
        SettingsEvent::Setting { .. } => "Setting",
        SettingsEvent::ThemeMode(_) => "ThemeMode",
        SettingsEvent::ThemeStyle(_) => "ThemeStyle",
        SettingsEvent::Language(_) => "Language",
        SettingsEvent::GraphicsRenderer(_) => "GraphicsRenderer",
        SettingsEvent::WallpaperScale(_) => "WallpaperScale",
        SettingsEvent::WallpaperReset => "WallpaperReset",
        SettingsEvent::WallpaperColors { .. } => "WallpaperColors",
        SettingsEvent::WallpaperHex { .. } => "WallpaperHex",
        SettingsEvent::Privacy { .. } => "Privacy",
        SettingsEvent::Notifications(_) => "Notifications",
        SettingsEvent::NotifyPreviews(_) => "NotifyPreviews",
        SettingsEvent::MessageSound(_) => "MessageSound",
        SettingsEvent::CallSilenceRepeat(_) => "CallSilenceRepeat",
        SettingsEvent::CallSilenceMinutes(_) => "CallSilenceMinutes",
        SettingsEvent::Device { .. } => "Device",
        SettingsEvent::Autostart(_) => "Autostart",
        SettingsEvent::ShowShortcuts => "ShowShortcuts",
        SettingsEvent::McpEnabled(_) => "McpEnabled",
        SettingsEvent::McpCopyConfig => "McpCopyConfig",
        SettingsEvent::McpRegenerateToken => "McpRegenerateToken",
        SettingsEvent::McpToggleTokenVisible => "McpToggleTokenVisible",
        SettingsEvent::SavePin { .. } => "SavePin",
        SettingsEvent::RemovePin { .. } => "RemovePin",
        SettingsEvent::Logout => "Logout",
        SettingsEvent::SwitchAccount(_) => "SwitchAccount",
        SettingsEvent::AddAccount => "AddAccount",
        SettingsEvent::RemoveAccount(_) => "RemoveAccount",
        SettingsEvent::SendReceipts(_) => "SendReceipts",
        SettingsEvent::ApplyDeletions(_) => "ApplyDeletions",
        SettingsEvent::AutoDownload { .. } => "AutoDownload",
        SettingsEvent::ShowWhatsNew => "ShowWhatsNew",
        SettingsEvent::ChangelogLoad { .. } => "ChangelogLoad",
        SettingsEvent::UpdateCheck => "UpdateCheck",
        SettingsEvent::UpdateApply => "UpdateApply",
        SettingsEvent::UpdateRestart => "UpdateRestart",
        SettingsEvent::Translation(_) => "Translation",
    }
}

fn open_settings_from(source: &Arc<dyn LiveSource>, overlay: &OverlayHandle, cx: &mut App) {
    let snapshot = source.snapshot();
    let state = SettingsPaneState { app: snapshot.settings.app, ..SettingsPaneState::default() };
    overlays::open_settings(overlay, state, settings_hook(source.clone()), cx);
}

/// Demo shows the fixture list from the start; the live source starts empty and
/// receives its chats through `set_chats` so no fixture is ever shown.
fn make_sidebar(cfg: &Config, demo: bool) -> Box<dyn SidebarContent> {
    if demo {
        chat_list::demo_sidebar(cfg.locale == Locale::En, cfg.translucent())
    } else {
        Box::new(chat_list::ChatList::new(Vec::new(), cfg.translucent()))
    }
}

// Everything below up to `run` is the demo-only hook. It prints chat ids and
// titles, so it is compiled out of builds without the `demo` feature.
#[cfg(feature = "demo")]
const HOOK_TIMER_MS: u64 = 800;

#[cfg(feature = "demo")]
fn line(tag: &str, body: String) {
    println!("[gpui-hook] {tag} {body}");
}

#[cfg(feature = "demo")]
fn report(shell: &Entity<Shell>, window: &Window, cfg: &Config, cx: &App) {
    let shell = shell.read(cx);
    let r = shell.report(window);
    line("ids", format!("count={} order={:?}", shell.chat_ids().len(), shell.chat_ids()));
    line(
        "selection",
        format!("chat_id={:?} header={:?} subtitle={:?}", r.selection.chat_id, r.selection.title, r.selection.subtitle),
    );
    line(
        "window",
        format!(
            "viewport={:.0}x{:.0} scale_factor={} translucent={} configured_backdrop={:?} theme={}",
            r.viewport.0,
            r.viewport.1,
            r.scale_factor,
            r.translucent,
            cfg.backdrop(),
            if cfg.dark { "dark" } else { "light" }
        ),
    );
}

/// Demo-only hook: runs entirely on internal GPUI state (no OS input). It is
/// armed only by an explicit `--gpui-hook*` flag, selects a chat through the
/// same path a click uses, reports ids/order/header/backdrop and exits.
#[cfg(feature = "demo")]
fn arm_hook(cfg: &Config, window: &mut Window, shell: &Entity<Shell>, cx: &mut App) {
    let Some(hook) = cfg.hook.clone() else { return };
    let cfg = cfg.clone();
    let shell = shell.clone();
    let exec = cx.background_executor().clone();
    use std::time::Duration;
    window
        .spawn(cx, async move |cx| {
            exec.timer(Duration::from_millis(HOOK_TIMER_MS)).await;
            let _ = cx.update(|window, cx| {
                line("start", format!("select_index={:?} exit_after_ms={}", hook.select_index, hook.exit_after_ms));
                report(&shell, window, &cfg, cx);
            });
            if let Some(index) = hook.select_index {
                let selected = cx
                    .update(|_, cx| shell.update(cx, |shell, cx| shell.select_index(index, cx)))
                    .unwrap_or(false);
                line("select", format!("index={index} ok={selected}"));
                exec.timer(Duration::from_millis(400)).await;
                let _ = cx.update(|window, cx| report(&shell, window, &cfg, cx));
            }
            exec.timer(Duration::from_millis(hook.exit_after_ms)).await;
            line("exit", "requested".into());
            let _ = cx.update(|_, cx| cx.quit());
        })
        .detach();
}

pub fn run_with(source: Arc<dyn LiveSource>) -> i32 {
    run_source(source, false)
}

fn run_source(source: Arc<dyn LiveSource>, demo: bool) -> i32 {
    let args: Vec<String> = std::env::args().collect();
    let cfg = match Config::from_args(&args) {
        Ok(cfg) => cfg,
        Err(message) => {
            eprintln!("[gpui] {message}");
            return 2;
        }
    };
    window::apply_locale(&cfg);

    let failed = std::rc::Rc::new(std::cell::Cell::new(false));
    let failed_in_run = failed.clone();
    let app = gpui_kit::application().with_assets(AllAssets);
    app.run(move |cx| {
        gpui_kit::init(cx);
        Theme::change(if cfg.dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);

        let translucent = cfg.translucent();
        let cfg_in_window = cfg.clone();
        let source = source.clone();
        let result = window::open(&cfg, cx, move |window, cx| {
            let state = cx.new(|_| AppState::new(source.clone()));
            let shell = cx.new(|_| Shell::new(make_sidebar(&cfg_in_window, demo), translucent));
            let overlay = overlays::install(&shell, window, cx);
            let settings_source = source.clone();
            let settings_overlay = overlay.clone();
            let settings_window = window.window_handle();
            let search_shell = shell.downgrade();
            cx.intercept_keystrokes(move |event, window, cx| {
                if window.window_handle() != settings_window {
                    return;
                }
                let stroke = &event.keystroke;
                if stroke.key == "," && stroke.modifiers.secondary(cx) && !stroke.modifiers.shift {
                    if settings_overlay.active(cx).is_some_and(|id| id.as_ref() == SETTINGS_ID) {
                        settings_overlay.close(SETTINGS_ID, cx);
                    } else {
                        open_settings_from(&settings_source, &settings_overlay, cx);
                    }
                    cx.stop_propagation();
                }
                if stroke.key == "f" && stroke.modifiers.secondary(cx) && !stroke.modifiers.shift {
                    let _ = search_shell.update(cx, |shell, cx| shell.focus_search(window, cx));
                    cx.stop_propagation();
                }
            })
            .detach();
            let list = cx.new(|cx| MessageList::new(Vec::new(), cx));
            let composer = cx.new(|cx| Composer::new(window, cx));
            let pane = cx.new(|cx| ConversationPane::new(list.clone(), composer, overlay.clone(), window, cx));
            let hooks = ConversationHooks {
                on_event: Some(send_hook(source.clone())),
                ..ConversationHooks::default()
            };
            overlays::wire_conversation(&pane, &overlay, hooks, window, cx);
            let select_source = source.clone();
            let home_source = source.clone();
            let home_overlay = overlay.clone();
            let home_shell = shell.downgrade();
            shell.update(cx, |shell, cx| {
                shell.on_selection(move |selection| {
                    if let Some(jid) = selection.chat_id.clone() {
                        select_source.dispatch(Command::OpenChat { jid: jid.clone() });
                        select_source.dispatch(Command::MarkRead { jid });
                    }
                });
                shell.on_home_action(move |action, window, cx| match action {
                    HomeAction::Settings => open_settings_from(&home_source, &home_overlay, cx),
                    HomeAction::Conversations => {
                        let _ = home_shell.update(cx, |shell, cx| shell.set_view_filter(false, window, cx));
                    }
                    HomeAction::Groups => {
                        let _ = home_shell.update(cx, |shell, cx| shell.set_view_filter(true, window, cx));
                    }
                });
                shell.set_conversation(Some(pane.clone().into()), cx)
            });
            state.update(cx, |state, cx| {
                state.bind(&shell, &list, &pane, overlay.clone(), window.window_handle());
                state.refresh(cx);
            });
            let receiver = source.subscribe();
            spawn_event_loop(&state, receiver, cx).detach();
            #[cfg(feature = "demo")]
            arm_hook(&cfg_in_window, window, &shell, cx);
            shell
        });
        if let Err(error) = result {
            eprintln!("[gpui] failed to open window: {error:#}");
            failed_in_run.set(true);
            cx.quit();
            return;
        }

        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
    if failed.get() { 1 } else { 0 }
}

pub fn run() -> i32 {
    let args: Vec<String> = std::env::args().collect();
    let en = match Config::from_args(&args) {
        Ok(cfg) => cfg.locale == Locale::En,
        Err(message) => {
            eprintln!("[gpui] {message}");
            return 2;
        }
    };
    run_source(Arc::new(crate::frontend::demo_fixtures::DemoSource::new(en)), true)
}
