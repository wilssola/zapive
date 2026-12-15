use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use gpui_kit::component::{ActiveTheme, Sizable as _, TitleBar, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::frontend::chat_list::ChatListItem;
use crate::gpui_ui::components::IconButton;
use crate::gpui_ui::icons::AppIcon;
use crate::frontend::i18n::tr;

/// Sidebar column width; matches the Slint `app-window.slint` sidebar (380px).
pub const SIDEBAR_WIDTH: f32 = 380.0;

/// App mark for the title bar: the same PNG the Slint window and the login
/// logo use (`ui/zapive.png`, `app-window.slint` window icon). Decoded once.
static TITLE_LOGO: OnceLock<Arc<Image>> = OnceLock::new();

fn title_logo_source() -> ImageSource {
    TITLE_LOGO
        .get_or_init(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../../ui/zapive.png").to_vec(),
            ))
        })
        .clone()
        .into()
}

/// Icon rail column width (Slint `app-window.slint` rail, 60px).
pub const RAIL_WIDTH: f32 = 60.0;

/// Where an overlay is placed (the overlay layer contract used by menus,
/// popovers, dialogs and viewers).
///
/// - `Fill`: the content fills the window and paints its own scrim and
///   dismissal (e.g. `components::Modal`, the media viewer). The shell only
///   provides focus and the Esc fallback.
/// - `Center`: the shell paints the scrim and centres the content; Esc and a
///   click on the scrim dismiss (subject to `OverlayOptions`).
/// - `Point`: the content's `corner` is placed at `position` (window
///   coordinates), flipped/snapped to stay inside the window. A press outside
///   the content dismisses and is consumed (context-menu behaviour).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OverlayAnchor {
    Fill,
    Center,
    Point { position: Point<Pixels>, corner: Anchor },
}

impl OverlayAnchor {
    fn is_point(self) -> bool {
        matches!(self, OverlayAnchor::Point { .. })
    }
}

/// Why the shell dismissed an overlay on its own. Programmatic closes
/// (`close_overlay`) never invoke `on_dismiss`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DismissReason {
    Escape,
    Outside,
}

type DismissCallback = Rc<dyn Fn(DismissReason, &mut Window, &mut App)>;

#[derive(Clone)]
pub struct OverlayOptions {
    pub dismiss_on_escape: bool,
    pub dismiss_on_outside: bool,
    /// Accessible name of the layer (`Role::Dialog` for `Center`).
    pub label: Option<SharedString>,
    pub on_dismiss: Option<DismissCallback>,
}

impl Default for OverlayOptions {
    fn default() -> Self {
        Self { dismiss_on_escape: true, dismiss_on_outside: true, label: None, on_dismiss: None }
    }
}

impl OverlayOptions {
    pub fn not_dismissible(mut self) -> Self {
        self.dismiss_on_escape = false;
        self.dismiss_on_outside = false;
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn on_dismiss(mut self, f: impl Fn(DismissReason, &mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(f));
        self
    }
}

struct Overlay {
    id: SharedString,
    anchor: OverlayAnchor,
    view: AnyView,
    options: OverlayOptions,
    focus: FocusHandle,
}

/// Cloneable handle for views that do not own a `Context<Shell>` (the chat
/// list, conversation, composer, ...). Do not call it from inside a
/// `Shell::update` (re-entrancy); use `window.defer` in that case.
#[derive(Clone)]
pub struct OverlayHandle {
    shell: WeakEntity<Shell>,
}

impl OverlayHandle {
    pub fn open(
        &self,
        id: impl Into<SharedString>,
        anchor: OverlayAnchor,
        view: impl Into<AnyView>,
        options: OverlayOptions,
        cx: &mut App,
    ) {
        let (id, view) = (id.into(), view.into());
        let _ = self.shell.update(cx, |shell, cx| shell.open_overlay(id, anchor, view, options, cx));
    }

    pub fn close(&self, id: &str, cx: &mut App) -> bool {
        self.shell.update(cx, |shell, cx| shell.close_overlay(id, cx)).unwrap_or(false)
    }

    pub fn active(&self, cx: &App) -> Option<SharedString> {
        self.shell.read_with(cx, |shell, _| shell.active_overlay().cloned()).ok().flatten()
    }
}

/// What the shell needs from the chat list module. Implemented by the chat
/// list view (Ken) over the Donald view-models; the shell never reads chat data.
pub trait SidebarContent: 'static {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement;

    /// Chat ids in display order (same order as Slint's `Store::sorted_chats`).
    /// Used only by the demo hook to compare ordering across toolkits.
    #[cfg_attr(not(feature = "demo"), allow(dead_code))]
    fn chat_ids(&self) -> Vec<String>;

    /// Selects the chat at `index` (display order), as a click would, and
    /// returns the resulting selection. Demo hook only; no OS input involved.
    fn select_index(&mut self, index: usize) -> Option<Selection>;

    /// Replaces the displayed chats from the snapshot. Keeps the selected and
    /// active chat by id, so unread and order updates do not drop the selection.
    fn set_chats(&mut self, items: Vec<ChatListItem>);

    /// Drops the selected and active row (no scroll, no callback).
    fn clear_selection(&mut self);

    /// Ctrl+F: focuses the sidebar search field.
    fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Shell>);

    /// Home tiles: `false` shows every chat, `true` only groups. Resets scroll.
    fn set_view_filter(&mut self, group_only: bool);

    /// Clears the search text and focuses the field, so a Home tile never lands
    /// on a list still filtered by an old query.
    fn reset_search(&mut self, window: &mut Window, cx: &mut Context<Shell>);
}

/// Rail destinations that have no GPUI screen yet. Picking one shows its own
/// explicit state instead of a fake tab, so the gap stays visible.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RailView {
    Status,
    Calls,
    Channels,
    Communities,
}

impl RailView {
    fn icon(self) -> AppIcon {
        match self {
            Self::Status => AppIcon::CircleDot,
            Self::Calls => AppIcon::Phone,
            Self::Channels => AppIcon::Speakerphone,
            Self::Communities => AppIcon::UsersGroup,
        }
    }

    fn label(self) -> String {
        tr(match self {
            Self::Status => "navigation.status",
            Self::Calls => "navigation.calls",
            Self::Channels => "navigation.channels",
            Self::Communities => "navigation.communities",
        })
    }

    fn id(self) -> &'static str {
        match self {
            Self::Status => "rail-status",
            Self::Calls => "rail-calls",
            Self::Channels => "rail-channels",
            Self::Communities => "rail-communities",
        }
    }
}

/// Quick actions on the Home screen (the three tiles).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeAction {
    Conversations,
    Groups,
    Settings,
}

/// Header/selection state the shell exposes to the demo hook and to views.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    pub chat_id: Option<String>,
    pub title: Option<String>,
    pub subtitle: Option<String>,
}

/// Snapshot used by the automatable demo hook (internal events only). Demo
/// builds only: real-account builds never expose chat ids or titles this way.
#[cfg(feature = "demo")]
#[derive(Clone, Debug, PartialEq)]
pub struct HookReport {
    pub selection: Selection,
    pub translucent: bool,
    pub viewport: (f32, f32),
    pub scale_factor: f32,
}

/// Top-level screen the window shows. Switching screens is `Shell::set_screen`;
/// the chat screen keeps its sidebar/conversation state across overlays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Login,
    Sync,
    Home,
}

/// Events the shell emits to the app layer (`overlays::install` wiring). Views
/// without a `Context<Shell>` emit through `Shell::emit` or `ShellHandle`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShellEvent {
    ScreenChanged(Screen),
    OverlayClosed { id: SharedString, reason: Option<DismissReason> },
}

pub struct Shell {
    sidebar: Box<dyn SidebarContent>,
    selection: Selection,
    translucent: bool,
    on_selection: Option<Rc<dyn Fn(&Selection)>>,
    on_home_action: Option<Rc<dyn Fn(HomeAction, &mut Window, &mut App)>>,
    rail_unread: u32,
    rail_view: Option<RailView>,
    screen: Screen,
    screen_view: Option<AnyView>,
    conversation_view: Option<AnyView>,
    banner: Option<AnyView>,
    privacy_veil: Option<AnyView>,
    overlays: Vec<Overlay>,
    saved_focus: Option<Option<WeakFocusHandle>>,
}

impl EventEmitter<ShellEvent> for Shell {}

// `selection`, `on_selection` and `set_translucent` are the contract M2
// (conversation view) and the platform layer will consume.
impl Shell {
    pub fn new(sidebar: Box<dyn SidebarContent>, translucent: bool) -> Self {
        Shell {
            sidebar,
            selection: Selection::default(),
            translucent,
            on_selection: None,
            on_home_action: None,
            rail_unread: 0,
            rail_view: None,
            screen: Screen::Home,
            screen_view: None,
            conversation_view: None,
            banner: None,
            privacy_veil: None,
            overlays: Vec::new(),
            saved_focus: None,
        }
    }

    pub fn screen(&self) -> Screen {
        self.screen
    }

    /// Switches the top-level screen. `view` replaces the whole home layout
    /// for `Login`/`Sync`; `Home` ignores it and shows the chat layout.
    pub fn set_screen(&mut self, screen: Screen, view: Option<AnyView>, cx: &mut Context<Self>) {
        self.screen = screen;
        self.screen_view = if screen == Screen::Home { None } else { view };
        cx.emit(ShellEvent::ScreenChanged(screen));
        cx.notify();
    }

    /// Conversation view for the Home layout (the `ConversationPane` built by
    /// the app layer). `None` falls back to the `Selection` header placeholder.
    /// Vertical icon rail (Slint `app-window.slint` "Icon rail", 60px). Only
    /// entries with a real destination are shown: Chats (the list is always
    /// visible in this layout) and Settings (opens the settings overlay).
    fn render_rail(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = super::theme::palette(cx);
        let unread = self.rail_unread;
        let settings = self.on_home_action.clone();
        // Chats is the current destination unless an overlay (settings) covers it.
        let chats_active = self.active_overlay().is_none() && self.rail_view.is_none();
        let current = self.rail_view;
        let shell = cx.entity().downgrade();
        let pick = move |view: Option<RailView>| {
            let shell = shell.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = shell.update(cx, |shell, cx| shell.set_rail_view(view, cx));
            }
        };
        let mut destinations = Vec::new();
        for view in [RailView::Status, RailView::Calls, RailView::Channels, RailView::Communities] {
            destinations.push(
                IconButton::app_icon(view.id(), view.icon(), view.label())
                    .tip(view.label())
                    .active(current == Some(view))
                    .on_click(pick(Some(view))),
            );
        }
        v_flex()
            .id("icon-rail")
            .role(Role::Navigation)
            .aria_label(tr("accessibility.conversations"))
            .w(px(RAIL_WIDTH))
            .flex_none()
            .h_full()
            .py_2p5()
            .gap_2()
            .items_center()
            .bg(p.rail.hsla())
            .child(
                IconButton::app_icon("rail-chats", AppIcon::MessageCircle, tr("navigation.chats"))
                    .tip(tr("navigation.chats"))
                    .active(chats_active)
                    .badge(unread)
                    .on_click(pick(None)),
            )
            .children(destinations)
            .child(div().flex_1())
            .child(
                IconButton::app_icon("rail-settings", AppIcon::Settings, tr("navigation.settings"))
                    .tip(tr("navigation.settings"))
                    .on_click(move |_, window, cx| {
                        if let Some(settings) = settings.as_ref() {
                            settings(HomeAction::Settings, window, cx);
                        }
                    }),
            )
    }

    /// Unread badge on the rail's Chats button (sum over non-archived chats).
    pub fn set_unread_count(&mut self, count: u32, cx: &mut Context<Self>) {
        if self.rail_unread != count {
            self.rail_unread = count;
            cx.notify();
        }
    }

    /// Switches the rail destination. `None` goes back to chats.
    pub fn set_rail_view(&mut self, view: Option<RailView>, cx: &mut Context<Self>) {
        if self.rail_view != view {
            self.rail_view = view;
            cx.notify();
        }
    }

    /// Forwards the snapshot's chat list to the sidebar content.
    pub fn set_chats(&mut self, items: Vec<ChatListItem>, cx: &mut Context<Self>) {
        self.sidebar.set_chats(items);
        cx.notify();
    }

    /// Receives the Home screen's quick actions (conversations, groups,
    /// settings). The app layer decides what each one does.
    pub fn on_home_action(&mut self, callback: impl Fn(HomeAction, &mut Window, &mut App) + 'static) {
        self.on_home_action = Some(Rc::new(callback));
    }

    pub fn set_conversation(&mut self, view: Option<AnyView>, cx: &mut Context<Self>) {
        self.conversation_view = view;
        cx.notify();
    }

    /// Focuses the sidebar search field (Ctrl+F). Returns to the chat list first,
    /// since the field lives there.
    /// Shows all chats or groups only in the sidebar, leaving any rail view.
    pub fn set_view_filter(&mut self, group_only: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.rail_view = None;
        self.sidebar.set_view_filter(group_only);
        self.sidebar.reset_search(window, cx);
        cx.notify();
    }

    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.rail_view = None;
        self.sidebar.focus_search(window, cx);
        cx.notify();
    }

    /// Fixed slot below the title bar (update available, silenced call, ...).
    /// `None` removes it. Not an overlay: it never takes focus or input.
    pub fn set_banner(&mut self, banner: Option<AnyView>, cx: &mut Context<Self>) {
        self.banner = banner;
        cx.notify();
    }

    /// Painted above every overlay and blocks input to all content below.
    /// Used for the privacy veil; `None` removes it.
    pub fn set_privacy_veil(&mut self, veil: Option<AnyView>, cx: &mut Context<Self>) {
        self.privacy_veil = veil;
        cx.notify();
    }

    pub fn overlay_handle(&self, cx: &Context<Self>) -> OverlayHandle {
        OverlayHandle { shell: cx.weak_entity() }
    }

    /// Opens (or replaces, when `id` is already open) an overlay on top of the
    /// stack. Opening a `Point` overlay first closes any `Point` overlays on top
    /// (one menu/popover at a time). Focus moves into the overlay; when the
    /// stack empties, focus returns to what held it before the first overlay.
    pub fn open_overlay(
        &mut self,
        id: impl Into<SharedString>,
        anchor: OverlayAnchor,
        view: impl Into<AnyView>,
        options: OverlayOptions,
        cx: &mut Context<Self>,
    ) {
        let id = id.into();
        self.overlays.retain(|o| o.id != id);
        if anchor.is_point() {
            while self.overlays.last().is_some_and(|o| o.anchor.is_point()) {
                self.overlays.pop();
            }
        }
        self.overlays.push(Overlay { id, anchor, view: view.into(), options, focus: cx.focus_handle() });
        cx.notify();
    }

    /// Closes the overlay `id` without invoking `on_dismiss`. Returns whether
    /// it was open.
    pub fn close_overlay(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        let before = self.overlays.len();
        self.overlays.retain(|o| o.id.as_ref() != id);
        let closed = self.overlays.len() != before;
        if closed {
            cx.emit(ShellEvent::OverlayClosed { id: SharedString::from(id), reason: None });
            cx.notify();
        }
        closed
    }

    /// Id of the topmost overlay, if any.
    pub fn active_overlay(&self) -> Option<&SharedString> {
        self.overlays.last().map(|o| &o.id)
    }

    pub fn is_overlay_open(&self, id: &str) -> bool {
        self.overlays.iter().any(|o| o.id.as_ref() == id)
    }

    fn dismiss_top(&mut self, reason: DismissReason, window: &mut Window, cx: &mut Context<Self>) {
        let Some(top) = self.overlays.last() else { return };
        let allowed = match reason {
            DismissReason::Escape => top.options.dismiss_on_escape,
            DismissReason::Outside => top.options.dismiss_on_outside,
        };
        if !allowed {
            return;
        }
        let removed = self.overlays.pop().expect("checked non-empty");
        cx.emit(ShellEvent::OverlayClosed { id: removed.id.clone(), reason: Some(reason) });
        cx.notify();
        if let Some(callback) = removed.options.on_dismiss {
            callback(reason, window, cx);
        }
    }

    fn sync_overlay_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(top) = self.overlays.last() {
            if self.saved_focus.is_none() {
                self.saved_focus = Some(window.focused(cx).map(|focus| focus.downgrade()));
            }
            if !top.focus.contains_focused(window, cx) {
                top.focus.focus(window, cx);
            }
        } else if let Some(saved) = self.saved_focus.take() {
            if let Some(focus) = saved.and_then(|weak| weak.upgrade()) {
                focus.focus(window, cx);
            }
        }
    }

    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    pub fn set_selection(&mut self, selection: Selection, cx: &mut Context<Self>) {
        // Picking a chat leaves any rail view that was covering the pane, even
        // when it is the chat already selected.
        self.rail_view = None;
        if self.selection == selection {
            cx.notify();
            return;
        }
        self.selection = selection;
        if let Some(callback) = &self.on_selection {
            callback(&self.selection);
        }
        cx.notify();
    }

    /// Mirrors the snapshot's selection without firing `on_selection`, so a
    /// refresh never re-sends `OpenChat`/`MarkRead` to the source.
    pub fn sync_selection(&mut self, selection: Selection, cx: &mut Context<Self>) {
        if self.selection != selection {
            self.selection = selection;
            cx.notify();
        }
    }

    /// Marks the sidebar row for `chat_id` as selected and active (scrolling it
    /// into view) without firing `on_selection`. Unknown ids leave the list as is.
    pub fn sync_selected_chat(&mut self, chat_id: Option<&str>, cx: &mut Context<Self>) {
        let index = chat_id.and_then(|id| self.sidebar.chat_ids().iter().position(|candidate| candidate == id));
        match index {
            Some(ix) => {
                self.sidebar.select_index(ix);
            }
            None => self.sidebar.clear_selection(),
        }
        cx.notify();
    }

    pub fn on_selection(&mut self, callback: impl Fn(&Selection) + 'static) {
        self.on_selection = Some(Rc::new(callback));
    }

    pub fn set_translucent(&mut self, translucent: bool, cx: &mut Context<Self>) {
        if self.translucent != translucent {
            self.translucent = translucent;
            cx.notify();
        }
    }

    fn render_overlays(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.sync_overlay_focus(window, cx);
        let scrim = crate::gpui_ui::theme::palette(cx).scrim.hsla();
        let mut layers = Vec::with_capacity(self.overlays.len());
        for (index, overlay) in self.overlays.iter().enumerate() {
            let base = div()
                .id(ElementId::from(overlay.id.clone()))
                .track_focus(&overlay.focus)
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        this.dismiss_top(DismissReason::Escape, window, cx);
                        cx.stop_propagation();
                    }
                }));
            let view = overlay.view.clone();
            let layer = match overlay.anchor {
                OverlayAnchor::Fill => base.child(view).into_any_element(),
                OverlayAnchor::Center => base
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(scrim)
                    .occlude()
                    .role(Role::Dialog)
                    .when_some(overlay.options.label.clone(), |d, label| d.aria_label(label))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.dismiss_top(DismissReason::Outside, window, cx);
                    }))
                    .child(div().occlude().child(view))
                    .into_any_element(),
                OverlayAnchor::Point { position, corner } => base
                    .occlude()
                    .when_some(overlay.options.label.clone(), |d, label| d.aria_label(label))
                    .on_any_mouse_down(cx.listener(|this, _: &MouseDownEvent, window, cx| {
                        this.dismiss_top(DismissReason::Outside, window, cx);
                        cx.stop_propagation();
                    }))
                    .child(
                        anchored()
                            .position(position)
                            .anchor(corner)
                            .snap_to_window_with_margin(px(8.))
                            .child(div().occlude().child(view)),
                    )
                    .into_any_element(),
            };
            layers.push(deferred(layer).with_priority(100 + index).into_any_element());
        }
        layers
    }

    #[cfg(feature = "demo")]
    pub fn chat_ids(&self) -> Vec<String> {
        self.sidebar.chat_ids()
    }

    pub fn select_index(&mut self, index: usize, cx: &mut Context<Self>) -> bool {
        match self.sidebar.select_index(index) {
            Some(selection) => {
                self.set_selection(selection, cx);
                true
            }
            None => false,
        }
    }

    #[cfg(feature = "demo")]
    pub fn report(&self, window: &Window) -> HookReport {
        let viewport = window.viewport_size();
        HookReport {
            selection: self.selection.clone(),
            translucent: self.translucent,
            viewport: (f32::from(viewport.width), f32::from(viewport.height)),
            scale_factor: window.scale_factor(),
        }
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (bg, panel, border, fg, muted) = (
            theme.background,
            theme.sidebar,
            theme.border,
            theme.foreground,
            theme.muted_foreground,
        );
        let root_bg = if self.translucent { transparent_black() } else { bg };
        let panel_bg = if self.translucent { panel.opacity(0.55) } else { panel };
        let screen_view = self.screen_view.clone();
        let banner = self.banner.clone();
        let privacy_veil = self.privacy_veil.clone();
        let conversation_view = self.conversation_view.clone();
        let sidebar = self.sidebar.render(window, cx);
        let overlays = self.render_overlays(window, cx);

        let conversation = match (self.rail_view, conversation_view, &self.selection.title) {
            (Some(view), _, _) => v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_2()
                .text_color(muted)
                .child(view.icon().icon().with_size(px(32.)).text_color(muted))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(view.label()))
                .child(div().text_xs().child(tr("navigation.unavailable")))
                .into_any_element(),
            (None, Some(view), _) => div().size_full().child(view).into_any_element(),
            (None, None, Some(title)) => v_flex()
                .size_full()
                .child(
                    h_flex()
                        .id("conversation-header")
                        .role(Role::Heading)
                        .aria_label(title.clone())
                        .h(px(56.))
                        .px_4()
                        .gap_3()
                        .items_center()
                        .border_b_1()
                        .border_color(border)
                        .child(
                            v_flex()
                                .min_w_0()
                                .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(title.clone()))
                                .when_some(self.selection.subtitle.clone(), |d, sub| {
                                    d.child(div().truncate().text_xs().text_color(muted).child(sub))
                                }),
                        ),
                )
                .into_any_element(),
            (None, None, None) => {
                let mut home = super::login::HomeScreen::new();
                if let Some(action) = self.on_home_action.clone() {
                    let (a, b, c) = (action.clone(), action.clone(), action);
                    home = home
                        .on_conversations(move |w, cx| a(HomeAction::Conversations, w, cx))
                        .on_groups(move |w, cx| b(HomeAction::Groups, w, cx))
                        .on_settings(move |w, cx| c(HomeAction::Settings, w, cx));
                }
                home.into_any_element()
            }
        };

        v_flex()
            .relative()
            .size_full()
            .bg(root_bg)
            .text_color(fg)
            .child(
                TitleBar::new().child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .gap_2()
                        .items_center()
                        .child(
                            img(title_logo_source())
                                .size(px(18.))
                                .flex_none()
                                .object_fit(ObjectFit::Contain),
                        )
                        .child(div().font_weight(FontWeight::SEMIBOLD).flex_none().child("Zapive"))
                        .when_some(self.selection.title.clone(), |d, title| {
                            d.child(div().text_color(muted).truncate().min_w_0().child(title))
                        }),
                ),
            )
            .children(banner.map(|view| view.into_any_element()))
            .child(match screen_view {
                Some(view) => div().flex_1().min_h_0().child(view).into_any_element(),
                None => h_flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.render_rail(cx))
                    .child(
                        div()
                            .id("sidebar")
                            .role(Role::Navigation)
                            .aria_label(tr("accessibility.conversations"))
                            .w(px(SIDEBAR_WIDTH))
                            .flex_none()
                            .h_full()
                            .bg(panel_bg)
                            .border_r_1()
                            .border_color(border)
                            .child(sidebar),
                    )
                    .child(
                        div()
                            .id("conversation")
                            .role(Role::Main)
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(conversation),
                    )
                    .into_any_element(),
            })
            .children(overlays)
            .children(privacy_veil.map(|view| {
                deferred(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .occlude()
                        .child(view),
                )
                .with_priority(usize::MAX)
                .into_any_element()
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_default_is_empty() {
        assert_eq!(Selection::default().chat_id, None);
        assert_eq!(Selection::default().title, None);
    }

    #[test]
    fn selection_equality_drives_change_detection() {
        let a = Selection { chat_id: Some("1".into()), title: Some("Ana".into()), subtitle: None };
        let b = Selection { chat_id: Some("1".into()), title: Some("Ana".into()), subtitle: None };
        let c = Selection { chat_id: Some("2".into()), ..a.clone() };
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn overlay_options_default_to_dismissible() {
        let options = OverlayOptions::default();
        assert!(options.dismiss_on_escape && options.dismiss_on_outside);
        let locked = OverlayOptions::default().not_dismissible();
        assert!(!locked.dismiss_on_escape && !locked.dismiss_on_outside);
    }

    #[test]
    fn only_point_anchors_are_popovers() {
        assert!(!OverlayAnchor::Fill.is_point());
        assert!(!OverlayAnchor::Center.is_point());
        let at = OverlayAnchor::Point { position: point(px(1.), px(2.)), corner: Anchor::TopLeft };
        assert!(at.is_point());
    }
}
