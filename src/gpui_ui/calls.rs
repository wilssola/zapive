//! Call UI for the GPUI frontend, ported from `ui/components/call-window.slint`,
//! `call-action.slint` and `silenced-call-banner.slint`. All state and copy come
//! from the toolkit-neutral view-models in `frontend::calls` (`CallVm`,
//! `SilencedCallVm`); nothing here owns call logic.
//!
//! Two pieces:
//! - [`CallWindow`]: the content of the secondary "Zapive Call" window. It
//!   owns no backdrop: like the Slint call window it is opaque, and "glass" is
//!   a soft aurora gradient the translucent controls sit on (see
//!   [`aurora_stops`]). The title is deliberately not translated because the
//!   platform layer (`platform::focus_call_window`) finds the window by it.
//! - [`SilencedCallBanner`]: the card shown under the chat header for a call the
//!   anti-spam rule held back.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::components::Avatar;
use super::icons::AppIcon;
use super::theme::{Color, Palette};
use crate::frontend::calls::{CallActionKind, CallState, CallVm, SilencedCallVm};

/// Window title. Not translated: the platform layer locates the window by it
/// (`focus_call_window` in `src/platform/*`).
pub const CALL_WINDOW_TITLE: &str = "Zapive Call";

pub const ACTION_WIDTH: f32 = 74.0;
pub const ACTION_HEIGHT: f32 = 92.0;
pub const ACTION_DISC: f32 = 60.0;
pub const ACTION_ICON: f32 = 27.0;
/// The hang-up glyph is the handset turned 135 degrees.
pub const HANG_UP_ROTATION_DEG: f32 = 135.0;
pub const AVATAR_SIZE: f32 = 160.0;
pub const SELF_VIEW_SIZE: (f32, f32) = (116.0, 88.0);
pub const SELF_VIEW_MARGIN: f32 = 16.0;
pub const CONTENT_PADDING: f32 = 28.0;
pub const CONTENT_GAP: f32 = 16.0;
pub const SCRIM_TOP_HEIGHT: f32 = 110.0;
pub const SCRIM_BOTTOM_HEIGHT: f32 = 150.0;
pub const BANNER_HEIGHT: f32 = 56.0;
pub const BANNER_FADE_MS: u64 = 220;

/// What the host must react to. `CloseRequested` is the window's close button;
/// the Slint host treats it exactly like `Decline` (`decline_call` hangs up
/// once the call is active).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallEvent {
    Accept,
    Decline,
    HangUp,
    ToggleMute,
    ToggleVideo,
    CloseRequested,
}

impl CallEvent {
    pub fn from_action(kind: CallActionKind) -> Self {
        match kind {
            CallActionKind::Decline => Self::Decline,
            CallActionKind::Accept => Self::Accept,
            CallActionKind::ToggleVideo => Self::ToggleVideo,
            CallActionKind::ToggleMute => Self::ToggleMute,
            CallActionKind::HangUp => Self::HangUp,
        }
    }
}

fn solid(rgb: u32) -> Color {
    Color((rgb << 8) | 0xff)
}

/// Window background in the glass style. Slint uses three stops
/// (`#17323a`/`#101f26`/`#0b151b` dark, `#e3f3ee`/`#f2f6f7`/`#e4ecf2` light);
/// GPUI gradients have two, so the middle stop is dropped.
pub fn aurora_stops(dark: bool) -> (Color, Color) {
    if dark {
        (solid(0x17323a), solid(0x0b151b))
    } else {
        (solid(0xe3f3ee), solid(0xe4ecf2))
    }
}

fn aurora(dark: bool) -> Background {
    let (from, to) = aurora_stops(dark);
    linear_gradient(
        160.0,
        linear_color_stop(from.hsla(), 0.0),
        linear_color_stop(to.hsla(), 1.0),
    )
}

fn scrim(angle: f32) -> Background {
    linear_gradient(
        angle,
        linear_color_stop(Color(0x0000_00b0).hsla(), 0.0),
        linear_color_stop(Color(0x0000_0000).hsla(), 1.0),
    )
}

fn action_key(kind: CallActionKind) -> &'static str {
    match kind {
        CallActionKind::Decline => "call-decline",
        CallActionKind::Accept => "call-accept",
        CallActionKind::ToggleVideo => "call-toggle-video",
        CallActionKind::ToggleMute => "call-toggle-mute",
        CallActionKind::HangUp => "call-hang-up",
    }
}

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// One round call button with its caption underneath (`call-action.slint`).
/// Role `button` and the caption as accessible label, keyboard activation
/// through the focusable element's click (Enter/Space), focus ring on keyboard
/// focus.
#[derive(IntoElement)]
pub struct CallAction {
    key: &'static str,
    label: SharedString,
    icon: AppIcon,
    tint: Color,
    icon_tint: Color,
    rotated: bool,
    palette: Palette,
    on_click: Option<ClickHandler>,
}

impl CallAction {
    pub fn new(
        key: &'static str,
        label: impl Into<SharedString>,
        icon: AppIcon,
        tint: Color,
        palette: Palette,
    ) -> Self {
        Self {
            key,
            label: label.into(),
            icon,
            tint,
            icon_tint: Color::WHITE,
            rotated: false,
            palette,
            on_click: None,
        }
    }

    pub fn icon_tint(mut self, color: Color) -> Self {
        self.icon_tint = color;
        self
    }

    pub fn rotated(mut self, rotated: bool) -> Self {
        self.rotated = rotated;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for CallAction {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let group = SharedString::from(self.key);
        let mut icon: Icon = self.icon.icon().with_size(px(ACTION_ICON)).text_color(self.icon_tint);
        if self.rotated {
            icon = icon.rotate(radians(HANG_UP_ROTATION_DEG.to_radians()));
        }

        let disc = div()
            .id(SharedString::from(format!("{}-disc", self.key)))
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .size(px(ACTION_DISC))
            .rounded_full()
            .bg(self.tint)
            .when(p.glass, |d| d.border_1().border_color(p.glass_rim))
            .group_hover(group.clone(), |s| s.opacity(0.88))
            .group_active(group.clone(), |s| s.opacity(0.7))
            .when(p.glass, |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .rounded_full()
                        .bg(p.glass_sheen()),
                )
            })
            .child(icon);

        let mut button = div()
            .id(SharedString::from(self.key))
            .group(group)
            .flex()
            .flex_col()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .w(px(ACTION_WIDTH))
            .h(px(ACTION_HEIGHT))
            .rounded(px(8.))
            .cursor_pointer()
            .focusable()
            .role(Role::Button)
            .aria_label(self.label.clone())
            .focus_visible(|s| s.shadow(p.focus_ring()))
            .child(disc)
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(p.text)
                    .text_center()
                    .whitespace_nowrap()
                    .child(self.label),
            );
        if let Some(handler) = self.on_click {
            button = button.on_click(move |event, window, cx| handler(event, window, cx));
        }
        button
    }
}

/// Content of the call window (`call-window.slint`). Create it with [`open`]
/// and push state with [`CallWindow::set_call`], [`CallWindow::set_theme`],
/// [`CallWindow::set_avatar`], [`CallWindow::set_remote_video`] and
/// [`CallWindow::set_local_video`]; user intent comes back as [`CallEvent`].
pub struct CallWindow {
    vm: CallVm,
    dark: bool,
    glass: bool,
    avatar: Option<ImageSource>,
    remote_video: Option<Arc<RenderImage>>,
    local_video: Option<Arc<RenderImage>>,
    applied_size: (f32, f32),
    handle: Option<AnyWindowHandle>,
}

impl EventEmitter<CallEvent> for CallWindow {}

impl CallWindow {
    pub fn new(vm: CallVm, dark: bool, glass: bool) -> Self {
        let applied_size = vm.window_size();
        Self {
            vm,
            dark,
            glass,
            avatar: None,
            remote_video: None,
            local_video: None,
            applied_size,
            handle: None,
        }
    }

    #[allow(dead_code)]
    pub fn state(&self) -> CallState {
        self.vm.state()
    }


    #[allow(dead_code)]
    pub fn set_call(&mut self, vm: CallVm, cx: &mut Context<Self>) {
        if self.vm != vm {
            self.vm = vm;
            cx.notify();
        }
    }

    /// `glass` is the host's theme-style choice (not the main window's focus
    /// state: the call window has no OS backdrop of its own).
    #[allow(dead_code)]
    pub fn set_theme(&mut self, dark: bool, glass: bool, cx: &mut Context<Self>) {
        if self.dark != dark || self.glass != glass {
            self.dark = dark;
            self.glass = glass;
            cx.notify();
        }
    }

    #[allow(dead_code)]
    pub fn set_avatar(&mut self, avatar: Option<ImageSource>, cx: &mut Context<Self>) {
        self.avatar = avatar;
        cx.notify();
    }

    /// Replaces the peer's frame and releases the previous one from the GPU
    /// image cache.
    #[allow(dead_code)]
    pub fn set_remote_video(
        &mut self,
        frame: Option<Arc<RenderImage>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(old) = std::mem::replace(&mut self.remote_video, frame) {
            let _ = window.drop_image(old);
        }
        cx.notify();
    }

    #[allow(dead_code)]
    pub fn set_local_video(
        &mut self,
        frame: Option<Arc<RenderImage>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(old) = std::mem::replace(&mut self.local_video, frame) {
            let _ = window.drop_image(old);
        }
        cx.notify();
    }

    fn palette(&self) -> Palette {
        Palette::resolve(self.dark, self.glass)
    }

    // A fixed width/height would fight the user, so the host-driven resize
    // happens only when the call turns into (or out of) a video one.
    fn sync_window_size(&mut self, window: &mut Window) {
        let wanted = self.vm.window_size();
        if wanted != self.applied_size {
            self.applied_size = wanted;
            window.resize(size(px(wanted.0), px(wanted.1)));
        }
    }

    fn action(&self, kind: CallActionKind, p: Palette, cx: &mut Context<Self>) -> CallAction {
        let vm = &self.vm;
        let icon = AppIcon::from_tabler_name(kind.icon(vm.accept_is_video()))
            .unwrap_or(AppIcon::Phone);
        let tint = vm.action_tint(kind).map(solid).unwrap_or(p.control);
        let icon_tint = if vm.action_icon_white(kind) { Color::WHITE } else { p.text };
        let event = CallEvent::from_action(kind);
        CallAction::new(action_key(kind), vm.action_label(kind), icon, tint, p)
            .icon_tint(icon_tint)
            .rotated(kind.rotated())
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(event)))
    }
}

impl Render for CallWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_window_size(window);
        let p = self.palette();
        let remote = self.vm.has_remote_video;
        let name_color = if remote { Color::WHITE } else { p.text };
        let detail_color = if remote { solid(0xd0d8dc) } else { p.text_dim };

        let actions: Vec<CallAction> = self
            .vm
            .actions()
            .into_iter()
            .map(|kind| self.action(kind, p, cx))
            .collect();

        let mut avatar = Avatar::new(px(AVATAR_SIZE), self.vm.initial.clone(), self.vm.color_idx);
        if self.vm.has_avatar {
            if let Some(source) = self.avatar.clone() {
                avatar = avatar.image(source);
            }
        }

        let status = div()
            .id("call-status")
            .role(Role::Group)
            .aria_label(self.vm.accessible_label())
            .flex()
            .flex_col()
            .gap(px(CONTENT_GAP))
            .child(
                div()
                    .w_full()
                    .text_center()
                    .text_size(px(26.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(name_color)
                    .child(self.vm.peer_name.clone()),
            )
            .child(
                div()
                    .w_full()
                    .text_center()
                    .text_size(px(14.))
                    .text_color(detail_color)
                    .child(self.vm.primary_text().to_string()),
            );

        div()
            .id("call-window")
            .relative()
            .size_full()
            .overflow_hidden()
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.text)
            .when(self.glass, |d| d.bg(aurora(self.dark)))
            .when(!self.glass, |d| d.bg(p.bg))
            .when(remote, |d| {
                d.when_some(self.remote_video.clone(), |d, frame| {
                    d.child(
                        img(frame)
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full()
                            .object_fit(ObjectFit::Contain),
                    )
                })
            })
            .when_some(
                self.local_video.clone().filter(|_| self.vm.has_local_video),
                |d, frame| {
                    d.child(
                        div()
                            .absolute()
                            .top(px(SELF_VIEW_MARGIN))
                            .right(px(SELF_VIEW_MARGIN))
                            .w(px(SELF_VIEW_SIZE.0))
                            .h(px(SELF_VIEW_SIZE.1))
                            .rounded(px(8.))
                            .overflow_hidden()
                            .bg(Color(0x0000_00ff))
                            .child(img(frame).size_full().object_fit(ObjectFit::Cover)),
                    )
                },
            )
            .when(remote, |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .w_full()
                        .h(px(SCRIM_TOP_HEIGHT))
                        .bg(scrim(180.0)),
                )
                .child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .w_full()
                        .h(px(SCRIM_BOTTOM_HEIGHT))
                        .bg(scrim(0.0)),
                )
            })
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .flex_col()
                    .p(px(CONTENT_PADDING))
                    .gap(px(CONTENT_GAP))
                    .when(!remote, |d| d.child(div().flex_1()))
                    .child(status)
                    .when(!remote, |d| {
                        d.child(div().flex().justify_center().child(avatar))
                    })
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex()
                            .justify_center()
                            .gap(px(self.vm.action_spacing()))
                            .children(actions),
                    ),
            )
    }
}

/// Window options for the call window: a normal OS-decorated, resizable window
/// titled [`CALL_WINDOW_TITLE`], opened at the voice or video size of `vm`.
pub fn options(vm: &CallVm, cx: &App) -> WindowOptions {
    let (width, height) = vm.window_size();
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(width), px(height)),
            cx,
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some(CALL_WINDOW_TITLE.into()),
            ..Default::default()
        }),
        window_background: WindowBackgroundAppearance::Opaque,
        ..Default::default()
    }
}

/// Opens the call window and wires its close button to
/// [`CallEvent::CloseRequested`]. The window itself is always allowed to close;
/// the host decides what the close means for the call.
pub fn open(
    vm: CallVm,
    dark: bool,
    glass: bool,
    cx: &mut App,
) -> Result<(AnyWindowHandle, Entity<CallWindow>)> {
    let options = options(&vm, cx);
    let (handle, view) = gpui_kit::open_window(options, cx, move |window, cx| {
        let view = cx.new(|_| CallWindow::new(vm, dark, glass));
        let weak = view.downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            let _ = weak.update(cx, |_, cx| cx.emit(CallEvent::CloseRequested));
            true
        });
        view
    })?;
    view.update(cx, |call, _| call.handle = Some(handle));
    Ok((handle, view))
}

/// Brings the window forward the way `show_call_window` does in Slint:
/// toolkit activation, the process-owned window icon, then the platform
/// foreground hand-over that finds the window by its title.
fn present(handle: Option<AnyWindowHandle>, cx: &mut App) {
    if let Some(handle) = handle {
        let _ = handle.update(cx, |_, window, _| window.activate_window());
    }
    #[cfg(windows)]
    crate::stamp_window_icons();
    crate::platform::focus_call_window();
}

fn close(handle: Option<AnyWindowHandle>, cx: &mut App) {
    if let Some(handle) = handle {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    }
}

pub type CallHandler = Rc<dyn Fn(CallEvent, &mut App)>;

#[derive(Default)]
struct CallSlot {
    window: Option<WeakEntity<CallWindow>>,
    dismissed: bool,
}

impl Global for CallSlot {}

/// A call window is created only for a call that is still going. Closing the
/// window mid-call declines it, and the updates that follow must not bring it
/// back (the Slint window stays hidden until `show_call_window`); only a new
/// ringing or outgoing call does.
pub fn opens_window(state: CallState, dismissed: bool) -> bool {
    match state {
        CallState::Ended => false,
        CallState::Incoming | CallState::Outgoing => true,
        CallState::Connecting | CallState::Active => !dismissed,
    }
}

/// A ringing call has to be seen, so the window is raised when one starts
/// ringing, not on every update.
pub fn presents_window(previous: Option<CallState>, next: CallState) -> bool {
    next == CallState::Incoming && previous != Some(CallState::Incoming)
}

/// The open call window, if any, for the host to feed video frames and
/// avatars into.
#[allow(dead_code)]
pub fn current(cx: &App) -> Option<Entity<CallWindow>> {
    cx.try_global::<CallSlot>()
        .and_then(|slot| slot.window.as_ref())
        .and_then(|weak| weak.upgrade())
}

/// Single entry point for the host: `Some(vm)` opens or refreshes the one call
/// window, `None` closes it (the Slint `close_call_window` after the ended
/// screen lingered). `dark` and `glass` come from the host's theme, where
/// `glass` is the theme-style choice (`platform::call_window_glass`), not the
/// focus-dependent main-window glass. `on_event` is used when the window is
/// created.
#[allow(dead_code)]
pub fn sync(
    vm: Option<CallVm>,
    dark: bool,
    glass: bool,
    on_event: CallHandler,
    cx: &mut App,
) {
    match (vm, current(cx)) {
        (Some(vm), Some(view)) => {
            let previous = view.read(cx).state();
            let next = vm.state();
            let handle = view.read(cx).handle;
            view.update(cx, |call, cx| {
                call.set_call(vm, cx);
                call.set_theme(dark, glass, cx);
            });
            if presents_window(Some(previous), next) {
                present(handle, cx);
            }
        }
        (Some(vm), None) => {
            let dismissed = cx.try_global::<CallSlot>().is_some_and(|slot| slot.dismissed);
            if !opens_window(vm.state(), dismissed) {
                return;
            }
            let Ok((handle, view)) = open(vm, dark, glass, cx) else {
                eprintln!("[call] cannot open the call window");
                return;
            };
            cx.subscribe(&view, move |_, event: &CallEvent, cx| {
                if *event == CallEvent::CloseRequested {
                    cx.default_global::<CallSlot>().dismissed = true;
                }
                on_event(*event, cx)
            })
            .detach();
            cx.set_global(CallSlot { window: Some(view.downgrade()), dismissed: false });
            present(Some(handle), cx);
        }
        (None, Some(view)) => {
            let handle = view.read(cx).handle;
            close(handle, cx);
            cx.set_global(CallSlot::default());
        }
        (None, None) => {
            if cx.has_global::<CallSlot>() {
                cx.set_global(CallSlot::default());
            }
        }
    }
}

/// Card for a call the anti-spam rule held back (`silenced-call-banner.slint`):
/// no sound, no pulsing, a single finite fade-in. 56px tall, meant to sit under
/// the chat header. Reads the palette from `theme::palette(cx)`.
#[derive(IntoElement)]
pub struct SilencedCallBanner {
    call: SilencedCallVm,
    on_answer: Option<ClickHandler>,
    on_decline: Option<ClickHandler>,
}

impl SilencedCallBanner {
    pub fn new(call: SilencedCallVm) -> Self {
        Self { call, on_answer: None, on_decline: None }
    }

    pub fn on_answer(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_answer = Some(Box::new(handler));
        self
    }

    pub fn on_decline(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_decline = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for SilencedCallBanner {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = super::theme::palette(cx);
        let call = self.call;
        let answer_label = SharedString::from(call.answer_label());
        let decline_label = SharedString::from(call.decline_label());
        let glyph = if call.video { AppIcon::Video } else { AppIcon::Phone };
        let fade_id = format!("silenced-call-{}", call.id);

        let mut answer = div()
            .id("silenced-call-answer")
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .h(px(32.))
            .px(px(12.))
            .rounded(px(16.))
            .bg(p.accent)
            .hover(move |s| s.bg(p.accent.darker(0.1)))
            .active(move |s| s.bg(p.accent.darker(0.25)))
            .text_size(px(13.))
            .font_weight(FontWeight::BOLD)
            .text_color(Color::WHITE)
            .cursor_pointer()
            .focusable()
            .role(Role::Button)
            .aria_label(answer_label.clone())
            .focus_visible(|s| s.shadow(p.focus_ring()))
            .child(answer_label);
        if let Some(handler) = self.on_answer {
            answer = answer.on_click(move |event, window, cx| handler(event, window, cx));
        }

        let mut decline = div()
            .id("silenced-call-decline")
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .h(px(32.))
            .px(px(12.))
            .rounded(px(16.))
            .bg(p.danger.with_alpha(0.12))
            .border_1()
            .border_color(p.danger.with_alpha(0.45))
            .hover(move |s| s.bg(p.danger.with_alpha(0.22)))
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.danger)
            .cursor_pointer()
            .focusable()
            .role(Role::Button)
            .aria_label(decline_label.clone())
            .focus_visible(|s| s.shadow(p.focus_ring()))
            .child(decline_label);
        if let Some(handler) = self.on_decline {
            decline = decline.on_click(move |event, window, cx| handler(event, window, cx));
        }

        let card = div()
            .relative()
            .flex()
            .flex_1()
            .items_center()
            .gap(px(10.))
            .h(px(52.))
            .pl(px(12.))
            .pr(px(10.))
            .rounded(px(16.))
            .overflow_hidden()
            .bg(if p.glass { p.glass_fill_strong } else { p.panel })
            .border_1()
            .border_color(if p.glass { p.glass_rim } else { p.border })
            .when(p.glass, |d| {
                d.shadow(vec![
                    BoxShadow::new(px(0.), px(0.), p.glass_shadow.hsla()).blur_radius(px(14.)),
                ])
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .rounded(px(16.))
                        .bg(p.glass_sheen()),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .size(px(32.))
                    .rounded_full()
                    .bg(p.tile)
                    .child(glyph.icon().with_size(px(18.)).text_color(p.icon)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(1.))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text)
                            .child(call.name.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.5))
                            .text_color(p.text_dim)
                            .child(call.subtitle()),
                    ),
            )
            .child(answer)
            .child(decline);

        div()
            .id(fade_id.clone())
            .flex()
            .items_center()
            .w_full()
            .h(px(BANNER_HEIGHT))
            .px(px(12.))
            .child(card)
            .with_animation(
                fade_id,
                Animation::new(Duration::from_millis(BANNER_FADE_MS)).with_easing(ease_out_quint()),
                |banner, progress| banner.opacity(progress),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solid_adds_opaque_alpha() {
        assert_eq!(solid(0xea0038), Color(0xea00_38ff));
    }

    #[test]
    fn aurora_uses_slint_endpoints() {
        assert_eq!(aurora_stops(true), (Color(0x17323a_ff), Color(0x0b151b_ff)));
        assert_eq!(aurora_stops(false), (Color(0xe3f3ee_ff), Color(0xe4ecf2_ff)));
    }

    #[test]
    fn action_events_cover_every_button() {
        assert_eq!(CallEvent::from_action(CallActionKind::Accept), CallEvent::Accept);
        assert_eq!(CallEvent::from_action(CallActionKind::Decline), CallEvent::Decline);
        assert_eq!(CallEvent::from_action(CallActionKind::HangUp), CallEvent::HangUp);
        assert_eq!(CallEvent::from_action(CallActionKind::ToggleMute), CallEvent::ToggleMute);
        assert_eq!(CallEvent::from_action(CallActionKind::ToggleVideo), CallEvent::ToggleVideo);
    }

    #[test]
    fn every_action_icon_resolves_to_an_app_icon() {
        for kind in [
            CallActionKind::Decline,
            CallActionKind::Accept,
            CallActionKind::ToggleVideo,
            CallActionKind::ToggleMute,
            CallActionKind::HangUp,
        ] {
            assert!(AppIcon::from_tabler_name(kind.icon(true)).is_some());
            assert!(AppIcon::from_tabler_name(kind.icon(false)).is_some());
        }
    }

    #[test]
    fn only_a_live_call_opens_the_window() {
        assert!(opens_window(CallState::Incoming, false));
        assert!(opens_window(CallState::Outgoing, false));
        assert!(opens_window(CallState::Connecting, false));
        assert!(opens_window(CallState::Active, false));
        assert!(!opens_window(CallState::Ended, false));
    }

    #[test]
    fn a_closed_window_stays_closed_until_a_new_call() {
        assert!(!opens_window(CallState::Connecting, true));
        assert!(!opens_window(CallState::Active, true));
        assert!(opens_window(CallState::Incoming, true));
        assert!(opens_window(CallState::Outgoing, true));
    }

    #[test]
    fn only_a_new_ring_raises_the_window() {
        assert!(presents_window(None, CallState::Incoming));
        assert!(presents_window(Some(CallState::Ended), CallState::Incoming));
        assert!(!presents_window(Some(CallState::Incoming), CallState::Incoming));
        assert!(!presents_window(Some(CallState::Incoming), CallState::Active));
        assert!(!presents_window(None, CallState::Outgoing));
    }

    #[test]
    fn window_follows_the_video_state() {
        let voice = CallVm::new(CallState::Active, "a@s.whatsapp.net", "Ana", false);
        let mut video = voice.clone();
        video.peer_video = true;
        assert_ne!(voice.window_size(), video.window_size());
    }
}
