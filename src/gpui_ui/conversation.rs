//! Conversation pane for the GPUI frontend: the chat area of
//! `ui/components/app-window.slint` (floating header, pinned-message banner,
//! sync banner, "jump to latest" button, message list and composer dock), plus
//! the `special-message.slint` card (location / contact / poll / view-once) and
//! the `link-hover.slint` replacement.
//!
//! `link-hover.slint` existed only because Slint's `StyledText` could not show a
//! hand cursor or take clicks on a link while a `TextInput` lay over it. GPUI's
//! `InteractiveText` does both natively, so `linked_text` below is the whole
//! port: underlined ranges, pointing-hand cursor and a click callback.
//!
//! The pane owns no chat data. The host feeds it view-models and receives
//! `ConversationEvent`s; the message list and composer are separate entities
//! created by the host and re-emitted through this pane's event stream.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::component::Sizable as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::frontend::i18n::{tr, tr_args};
use crate::frontend::privacy::PrivacySettings;
use crate::gpui_ui::components::{Avatar, IconButton, MenuRow};
use crate::gpui_ui::composer::{Composer, ComposerEvent, floating_panel};
use crate::gpui_ui::icons::AppIcon;
use crate::gpui_ui::message_list::{MessageList, MessageListEvent};
use crate::gpui_ui::privacy_veil::PrivacyVeil;
use crate::gpui_ui::shell::{OverlayAnchor, OverlayHandle, OverlayOptions};
use crate::gpui_ui::theme::{self, Color, Palette};
use crate::gpui_ui::wallpaper::Wallpaper;

pub const HEADER_HEIGHT: f32 = 80.0;
pub const HEADER_PILL_HEIGHT: f32 = 64.0;
pub const HEADER_RADIUS: f32 = 18.0;
pub const PINNED_HEIGHT: f32 = 44.0;
pub const PINNED_RADIUS: f32 = 14.0;
pub const JUMP_SIZE: f32 = 42.0;
pub const PINNED_MENU_ID: &str = "overlay:pinned-menu";

// ---- View-models -------------------------------------------------------------------

/// Slint `PinnedItem`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedItemVm {
    pub msg_id: String,
    pub sender: String,
    pub text: String,
}

/// Header state (Slint `current-*` properties).
#[derive(Clone)]
pub struct HeaderVm {
    pub chat_id: String,
    pub name: String,
    pub status: String,
    pub initial: String,
    pub color_idx: usize,
    pub avatar: Option<ImageSource>,
    pub callable: bool,
    pub search_active: bool,
    pub menu_active: bool,
}

/// Which surfaces the privacy settings cover (Slint `blur-names` / `blur-photos`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HeaderPrivacy {
    pub names: bool,
    pub photos: bool,
}

impl From<&PrivacySettings> for HeaderPrivacy {
    fn from(settings: &PrivacySettings) -> Self {
        Self { names: settings.names, photos: settings.photos }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ConversationEvent {
    OpenInfo,
    Search,
    VideoCall,
    VoiceCall,
    /// Anchor for the chat menu popover (the dots button).
    ChatMenu { position: Point<Pixels> },
    OpenPinned { msg_id: String },
    UnpinMessage { msg_id: String },
    SyncBannerClicked,
    JumpToLatest,
    List(MessageListEvent),
    Composer(ComposerEvent),
}

// ---- Pure helpers -------------------------------------------------------------------

/// Clamps the banner index to the pinned list (Slint `safe-index`).
pub fn safe_index(index: usize, len: usize) -> usize {
    if len == 0 { 0 } else { index.min(len - 1) }
}

/// Index after a click on the banner: jump to the current one, then advance.
pub fn next_pinned_index(index: usize, len: usize) -> usize {
    if len == 0 { 0 } else { (safe_index(index, len) + 1) % len }
}

/// The header shows the name hidden until hover/focus when names are covered.
pub fn header_name_hidden(privacy: HeaderPrivacy, hovered: bool) -> bool {
    privacy.names && !hovered
}

pub fn header_avatar_blurred(privacy: HeaderPrivacy) -> bool {
    privacy.photos
}

// ---- Pane -----------------------------------------------------------------------------

pub struct ConversationPane {
    header: Option<HeaderVm>,
    privacy: HeaderPrivacy,
    pinned: Vec<PinnedItemVm>,
    pinned_index: usize,
    sync_banner: Option<String>,
    stick_bottom: bool,
    header_hovered: bool,
    list: Entity<MessageList>,
    composer: Entity<Composer>,
    overlays: OverlayHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ConversationEvent> for ConversationPane {}

impl ConversationPane {
    pub fn new(
        list: Entity<MessageList>,
        composer: Entity<Composer>,
        overlays: OverlayHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let list_sub = cx.subscribe_in(&list, window, |_, _, event: &MessageListEvent, _, cx| {
            cx.emit(ConversationEvent::List(event.clone()))
        });
        let composer_sub = cx.subscribe_in(&composer, window, |_, _, event: &ComposerEvent, _, cx| {
            cx.emit(ConversationEvent::Composer(event.clone()))
        });
        Self {
            header: None,
            privacy: HeaderPrivacy::default(),
            pinned: Vec::new(),
            pinned_index: 0,
            sync_banner: None,
            stick_bottom: true,
            header_hovered: false,
            list,
            composer,
            overlays,
            _subscriptions: vec![list_sub, composer_sub],
        }
    }

    /// `None` shows nothing (no chat open); the shell keeps its empty state.
    pub fn set_header(&mut self, header: Option<HeaderVm>, cx: &mut Context<Self>) {
        self.header = header;
        cx.notify();
    }

    pub fn set_privacy(&mut self, privacy: HeaderPrivacy, cx: &mut Context<Self>) {
        self.privacy = privacy;
        cx.notify();
    }

    pub fn set_pinned(&mut self, pinned: Vec<PinnedItemVm>, cx: &mut Context<Self>) {
        self.pinned_index = safe_index(self.pinned_index, pinned.len());
        self.pinned = pinned;
        cx.notify();
    }

    pub fn set_sync_banner(&mut self, text: Option<String>, cx: &mut Context<Self>) {
        self.sync_banner = text.filter(|t| !t.is_empty());
        cx.notify();
    }

    /// False shows the "jump to latest" button (Slint `!stick-bottom`).
    pub fn set_stick_bottom(&mut self, stick: bool, cx: &mut Context<Self>) {
        if self.stick_bottom != stick {
            self.stick_bottom = stick;
            cx.notify();
        }
    }

    pub fn message_list(&self) -> &Entity<MessageList> {
        &self.list
    }

    pub fn composer(&self) -> &Entity<Composer> {
        &self.composer
    }

    // -- Pinned banner ------------------------------------------------------------

    fn click_pinned(&mut self, cx: &mut Context<Self>) {
        let len = self.pinned.len();
        if len == 0 {
            return;
        }
        let current = safe_index(self.pinned_index, len);
        let msg_id = self.pinned[current].msg_id.clone();
        self.pinned_index = next_pinned_index(self.pinned_index, len);
        cx.emit(ConversationEvent::OpenPinned { msg_id });
        cx.notify();
    }

    fn open_pinned_menu(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(item) = self.pinned.get(safe_index(self.pinned_index, self.pinned.len())) else { return };
        let msg_id = item.msg_id.clone();
        let pane = cx.weak_entity();
        let handle = self.overlays.clone();
        let menu = cx.new(|_| PinnedMenu {
            on_unpin: Rc::new({
                let handle = handle.clone();
                move |_window, cx| {
                    handle.close(PINNED_MENU_ID, cx);
                    let msg_id = msg_id.clone();
                    let _ = pane.update(cx, |_, cx| cx.emit(ConversationEvent::UnpinMessage { msg_id }));
                }
            }),
        });
        self.overlays.open(
            PINNED_MENU_ID,
            OverlayAnchor::Point { position, corner: Anchor::TopRight },
            menu,
            OverlayOptions::default().label(tr("pinned.banner.menu")),
            cx,
        );
    }

    fn render_pinned(&self, p: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.pinned.is_empty() {
            return None;
        }
        let len = self.pinned.len();
        let index = safe_index(self.pinned_index, len);
        let item = &self.pinned[index];
        Some(
            div()
                .h(px(PINNED_HEIGHT))
                .mx(px(12.))
                .child(
                    floating_panel(p, PINNED_RADIUS)
                        .h(px(40.))
                        .child(
                            div()
                                .id("pinned-banner")
                                .relative()
                                .flex()
                                .flex_row()
                                .items_center()
                                .h_full()
                                .pl(px(12.))
                                .pr(px(4.))
                                .gap(px(10.))
                                .child(
                                    div()
                                        .id("pinned-open")
                                        .role(Role::Button)
                                        .aria_label(tr("pinned.banner.label"))
                                        .focusable()
                                        .cursor_pointer()
                                        .focus_visible(|s| s.shadow(p.focus_ring()))
                                        .flex()
                                        .flex_row()
                                        .flex_1()
                                        .min_w_0()
                                        .items_center()
                                        .gap(px(10.))
                                        .child(div().flex_none().w(px(3.)).h(px(22.)).rounded(px(1.5)).bg(p.accent.hsla()))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .flex_1()
                                                .min_w_0()
                                                .child(
                                                    div()
                                                        .truncate()
                                                        .text_size(px(11.5))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(p.accent_text.hsla())
                                                        .child(item.sender.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .truncate()
                                                        .text_size(px(13.))
                                                        .text_color(p.text.hsla())
                                                        .child(item.text.clone()),
                                                ),
                                        )
                                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.click_pinned(cx))),
                                )
                                .when(len > 1, |d| {
                                    d.child(
                                        div()
                                            .flex_none()
                                            .text_size(px(11.5))
                                            .text_color(p.text_dim.hsla())
                                            .child(tr_args(
                                                "pinned.banner.count",
                                                &[&(index + 1).to_string(), &len.to_string()],
                                            )),
                                    )
                                })
                                .child(
                                    IconButton::app_icon("pinned-menu", AppIcon::DotsVertical, tr("pinned.banner.menu"))
                                        .size(px(32.))
                                        .icon_size(px(18.))
                                        .on_click(cx.listener(|this, ev: &ClickEvent, _, cx| {
                                            this.open_pinned_menu(ev.position(), cx)
                                        })),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    // -- Header -----------------------------------------------------------------------

    fn render_header(&self, header: &HeaderVm, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let name_hidden = header_name_hidden(self.privacy, self.header_hovered);
        let open_label = tr_args("accessibility.open_chat_info", &[&header.name]);
        let blurred = header_avatar_blurred(self.privacy);
        let hovered = self.header_hovered;
        let mut avatar = Avatar::new(px(40.), header.initial.clone(), header.color_idx).privacy(blurred, hovered);
        if let Some(src) = header.avatar.clone() {
            avatar = avatar.image(src);
        }
        let text_color = |c: Color| if name_hidden { transparent_black() } else { c.hsla() };
        let titles = div()
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(4.))
            .h_full()
            .min_w_0()
            .child(
                div()
                    .relative()
                    .truncate()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(text_color(p.text))
                    .child(header.name.clone())
                    .when(name_hidden, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full()
                                .child(PrivacyVeil::text().tint(p.header).radius(px(3.))),
                        )
                    }),
            )
            .when(!header.status.is_empty(), |d| {
                d.child(
                    div()
                        .relative()
                        .truncate()
                        .text_size(px(11.))
                        .text_color(text_color(p.text_dim))
                        .child(header.status.clone())
                        .when(name_hidden, |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .size_full()
                                    .child(PrivacyVeil::text().tint(p.header).radius(px(3.))),
                            )
                        }),
                )
            });
        let action = |id: &'static str, icon: AppIcon, label: String| {
            IconButton::app_icon(id, icon, label).size(px(32.)).icon_size(px(20.))
        };
        div()
            .h(px(HEADER_HEIGHT))
            .px(px(12.))
            .pt(px(8.))
            .child(
                floating_panel(p, HEADER_RADIUS).h(px(HEADER_PILL_HEIGHT)).child(
                    div()
                        .relative()
                        .flex()
                        .flex_row()
                        .items_center()
                        .h_full()
                        .pl(px(18.))
                        .pr(px(14.))
                        .gap(px(12.))
                        .child(
                            div()
                                .id("header-info")
                                .role(Role::Button)
                                .aria_label(open_label)
                                .focusable()
                                .cursor_pointer()
                                .focus_visible(|s| s.shadow(p.focus_ring()))
                                .flex()
                                .flex_row()
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .items_center()
                                .gap(px(12.))
                                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                                    if this.header_hovered != *hovered {
                                        this.header_hovered = *hovered;
                                        cx.notify();
                                    }
                                }))
                                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(ConversationEvent::OpenInfo)))
                                .child(avatar)
                                .child(titles),
                        )
                        .child(
                            action("header-search", AppIcon::Search, tr("info.action.search"))
                                .active(header.search_active)
                                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(ConversationEvent::Search))),
                        )
                        .when(header.callable, |d| {
                            d.child(
                                action("header-video", AppIcon::Video, tr("accessibility.video_call")).on_click(
                                    cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(ConversationEvent::VideoCall)),
                                ),
                            )
                            .child(
                                action("header-voice", AppIcon::Phone, tr("accessibility.voice_call")).on_click(
                                    cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(ConversationEvent::VoiceCall)),
                                ),
                            )
                        })
                        .child(
                            action("header-menu", AppIcon::DotsVertical, tr("accessibility.chat_menu"))
                                .active(header.menu_active)
                                .on_click(cx.listener(|_, ev: &ClickEvent, _, cx| {
                                    cx.emit(ConversationEvent::ChatMenu { position: ev.position() })
                                })),
                        ),
                ),
            )
            .into_any_element()
    }

    fn render_sync_banner(&self, text: &str, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let hover = p.selected;
        div()
            .flex()
            .justify_center()
            .pt(px(6.))
            .child(
                div()
                    .id("sync-banner")
                    .role(Role::Button)
                    .aria_label(text.to_string())
                    .focusable()
                    .cursor_pointer()
                    .focus_visible(|s| s.shadow(p.focus_ring()))
                    .h(px(24.))
                    .px(px(22.))
                    .flex()
                    .items_center()
                    .rounded(px(12.))
                    .bg(p.pill.hsla())
                    .hover(move |s| s.bg(hover.hsla()))
                    .text_size(px(12.))
                    .text_color(p.text_dim.hsla())
                    .child(text.to_string())
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(ConversationEvent::SyncBannerClicked))),
            )
            .into_any_element()
    }

    fn render_jump(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let label = tr("accessibility.jump_to_latest");
        let tip = label.clone();
        div()
            .absolute()
            .right(px(24.))
            .bottom(px(16.))
            .child(
                floating_panel(p, JUMP_SIZE / 2.)
                    .size(px(JUMP_SIZE))
                    .when(p.glass, |d| d.border_1().border_color(p.glass_rim.hsla()))
                    .child(
                        div()
                            .id("jump-latest")
                            .role(Role::Button)
                            .aria_label(label)
                            .relative()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .focusable()
                            .focus_visible(|s| s.shadow(p.focus_ring()))
                            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                            .child(AppIcon::ChevronDown.icon().with_size(px(22.)).text_color(p.icon.hsla()))
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(ConversationEvent::JumpToLatest))),
                    ),
            )
            .into_any_element()
    }
}

impl Render for ConversationPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let Some(header) = self.header.clone() else {
            return div().size_full().into_any_element();
        };
        let header_el = self.render_header(&header, &p, cx);
        let pinned = self.render_pinned(&p, cx);
        let sync = self.sync_banner.clone().map(|text| self.render_sync_banner(&text, &p, cx));
        let jump = (!self.stick_bottom).then(|| self.render_jump(&p, cx));
        div()
            .id("conversation-pane")
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .child(div().absolute().top_0().left_0().size_full().child(Wallpaper::new()))
            .child(header_el)
            .children(pinned)
            .children(sync)
            .child(div().relative().flex_1().min_h_0().child(self.list.clone()).children(jump))
            .child(self.composer.clone())
            .into_any_element()
    }
}

// ---- Pinned banner menu (overlay content) ---------------------------------------------------

struct PinnedMenu {
    on_unpin: Rc<dyn Fn(&mut Window, &mut App)>,
}

impl Render for PinnedMenu {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let on_unpin = self.on_unpin.clone();
        div()
            .w(px(180.))
            .p(px(6.))
            .rounded(px(14.))
            .bg(p.panel.hsla())
            .border_1()
            .border_color(if p.glass { p.glass_rim.hsla() } else { p.border.hsla() })
            .shadow(vec![BoxShadow::new(px(0.), px(6.), p.glass_shadow.hsla()).blur_radius(px(18.))])
            .child(
                MenuRow::new("pinned-unpin", tr("pinned.banner.unpin"))
                    .app_icon(AppIcon::Pin)
                    .on_click(move |_, window, cx| on_unpin(window, cx)),
            )
    }
}

// ---- Links (replaces link-hover.slint) ------------------------------------------------------------

/// Underlined link/mention ranges with a pointing-hand cursor and a click
/// callback receiving the span index (into `spans`). `spans` are the byte ranges
/// of `markup::render_plain` (`PlainRender::spans`).
pub fn linked_text(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    spans: &[Range<usize>],
    link_color: Hsla,
    on_click: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> InteractiveText {
    let highlights = spans
        .iter()
        .map(|range| {
            (
                range.clone(),
                HighlightStyle {
                    color: Some(link_color),
                    underline: Some(UnderlineStyle { thickness: px(1.), color: Some(link_color), wavy: false }),
                    ..Default::default()
                },
            )
        })
        .collect::<Vec<_>>();
    InteractiveText::new(id, StyledText::new(text).with_highlights(highlights))
        .on_click(spans.to_vec(), on_click)
}

/// Only well-formed, ordered, non-overlapping, char-boundary ranges are safe for
/// `with_highlights`; bad spans are dropped rather than panicking.
pub fn valid_spans(text: &str, spans: &[(usize, usize)]) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    let mut last_end = 0;
    for &(start, end) in spans {
        if start < end
            && start >= last_end
            && end <= text.len()
            && text.is_char_boundary(start)
            && text.is_char_boundary(end)
        {
            out.push(start..end);
            last_end = end;
        }
    }
    out
}

// ---- Special message card (special-message.slint) ----------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardKind {
    Location,
    LiveLocation,
    Contact,
    Poll,
    ViewOnce,
    Other,
}

impl CardKind {
    /// Slint `cardKind` strings.
    pub fn parse(kind: &str) -> Self {
        match kind {
            "location" => Self::Location,
            "live-location" => Self::LiveLocation,
            "contact" => Self::Contact,
            "poll" => Self::Poll,
            "view-once" => Self::ViewOnce,
            _ => Self::Other,
        }
    }

    pub fn is_location(self) -> bool {
        matches!(self, Self::Location | Self::LiveLocation)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PollOptionRow {
    pub name: String,
    pub votes: u32,
    pub voted: bool,
    pub voters: Vec<String>,
}

#[derive(Clone)]
pub struct SpecialCardVm {
    pub id: String,
    pub kind: CardKind,
    pub from_me: bool,
    pub title: String,
    pub body: String,
    pub detail: String,
    pub initial: String,
    pub picture: Option<ImageSource>,
    /// Read-only options for polls the account cannot vote on yet.
    pub options: Vec<String>,
    pub poll_options: Vec<PollOptionRow>,
    pub poll_total: u32,
    pub poll_can_vote: bool,
    pub privacy_hidden: bool,
}

impl SpecialCardVm {
    pub fn is_interactive_poll(&self) -> bool {
        self.kind == CardKind::Poll && !self.poll_options.is_empty()
    }
}

/// Width of the poll bar fill: `votes / total` capped at 1, zero without votes.
pub fn poll_fraction(votes: u32, total: u32) -> f32 {
    if total == 0 { 0.0 } else { (votes as f32 / total as f32).min(1.0) }
}

/// Accessible name of a poll option (`name, votes`).
pub fn poll_option_label(option: &PollOptionRow) -> String {
    format!("{}, {}", option.name, option.votes)
}

/// Card surface colour (Slint `surface`, with the view-once override).
pub fn card_surface(p: &Palette, kind: CardKind, from_me: bool) -> Color {
    if kind == CardKind::ViewOnce {
        return if p.dark { Color(0x2034_3cff) } else { Color(0xe8f0_f1ff) };
    }
    if from_me {
        if p.glass {
            p.bubble_out
        } else if p.dark {
            Color(0x003c_32ff)
        } else {
            Color(0xc9ed_c6ff)
        }
    } else if p.glass {
        p.glass_fill_soft
    } else if p.dark {
        Color(0x1828_31ff)
    } else {
        Color(0xf3f6_f5ff)
    }
}

fn card_divider(p: &Palette, from_me: bool) -> Color {
    if from_me {
        if p.dark { Color(0x1752_47ff) } else { Color(0xb6dc_b4ff) }
    } else {
        p.border
    }
}

type DetailsHandler = Rc<dyn Fn(&mut Window, &mut App)>;
type VoteHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct SpecialMessage {
    vm: SpecialCardVm,
    on_details: Option<DetailsHandler>,
    on_vote: Option<VoteHandler>,
}

impl SpecialMessage {
    pub fn new(vm: SpecialCardVm) -> Self {
        Self { vm, on_details: None, on_vote: None }
    }

    pub fn on_details(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_details = Some(Rc::new(handler));
        self
    }

    pub fn on_vote(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_vote = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for SpecialMessage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let vm = self.vm;
        let kind = vm.kind;
        let surface = card_surface(&p, kind, vm.from_me);
        let expanded = window.use_keyed_state(
            ElementId::NamedChild(std::sync::Arc::new(ElementId::Name(vm.id.clone().into())), "voters".into()),
            cx,
            |_, _| None::<usize>,
        );
        let expanded_now = *expanded.read(cx);
        let meta_color = if vm.from_me { p.time_out } else { p.text_dim };
        let divider = card_divider(&p, vm.from_me);
        let accent_icon = kind.is_location() || kind == CardKind::Poll || kind == CardKind::ViewOnce;

        let mut card = div()
            .id(SharedString::from(format!("special-{}", vm.id)))
            .relative()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(12.))
            .bg(surface.hsla())
            .when(kind == CardKind::ViewOnce, |d| {
                d.border_1().border_color(if p.dark { Color(0x3b53_5cff).hsla() } else { Color(0xc3d4_d8ff).hsla() })
            });

        if kind.is_location() {
            let has_picture = vm.picture.is_some();
            let icon = if kind == CardKind::LiveLocation { AppIcon::CircleDot } else { AppIcon::Pin };
            card = card.child(
                div()
                    .relative()
                    .h(px(if has_picture { 158. } else { 92. }))
                    .bg(if p.dark { Color(0x142e_3cff).hsla() } else { Color(0xdce8_e9ff).hsla() })
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when_some(vm.picture.clone(), |d, src| {
                        d.child(img(src).absolute().top_0().left_0().size_full().object_fit(ObjectFit::Cover))
                    })
                    .when(!has_picture, |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(52.))
                                .rounded(px(26.))
                                .bg(if p.dark { Color(0x164d_4cff).hsla() } else { Color(0xc0dc_d4ff).hsla() })
                                .child(icon.icon().with_size(px(30.)).text_color(p.accent.hsla())),
                        )
                    }),
            );
        }

        let lead_size = if kind == CardKind::Contact || kind == CardKind::ViewOnce { 54. } else { 42. };
        let lead_bg = if kind == CardKind::Contact {
            p.accent
        } else if p.dark {
            Color(0x0754_48ff)
        } else {
            Color(0xd2e8_dfff)
        };
        let lead_icon = match kind {
            CardKind::Poll => AppIcon::ListDetails,
            CardKind::LiveLocation => AppIcon::CircleDot,
            CardKind::Location => AppIcon::Pin,
            CardKind::ViewOnce => AppIcon::ViewOnce,
            _ => AppIcon::FileText,
        };
        let lead = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(lead_size))
            .rounded(px(lead_size / 2.))
            .bg(lead_bg.hsla())
            .map(|d| {
                if kind == CardKind::Contact {
                    d.text_size(px(21.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Color::WHITE.hsla())
                        .child(vm.initial.clone())
                } else {
                    d.child(
                        lead_icon
                            .icon()
                            .with_size(px(23.))
                            .text_color(if accent_icon { p.accent.hsla() } else { p.icon.hsla() }),
                    )
                }
            });

        card = card.child(
            div()
                .flex()
                .flex_row()
                .p(px(14.))
                .gap(px(12.))
                .child(lead)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .justify_center()
                        .gap(px(5.))
                        .min_h(px(lead_size))
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.bubble_text.hsla())
                                .child(vm.title.clone()),
                        )
                        .when(!vm.body.is_empty(), |d| {
                            d.child(div().text_size(px(12.5)).text_color(meta_color.hsla()).child(vm.body.clone()))
                        }),
                ),
        );

        if vm.is_interactive_poll() {
            let can_vote = vm.poll_can_vote;
            let total = vm.poll_total;
            for (i, option) in vm.poll_options.iter().enumerate() {
                let on_vote = self.on_vote.clone();
                let voted = option.voted;
                let hover = p.hover;
                let bar = poll_fraction(option.votes, total);
                let has_voters = option.votes > 0 && !option.voters.is_empty();
                let showing = expanded_now == Some(i);
                let expanded_state = expanded.clone();
                let row = div()
                    .id(("poll-option", i))
                    .role(Role::CheckBox)
                    .aria_label(poll_option_label(option))
                    .aria_toggled(if voted { Toggled::True } else { Toggled::False })
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .mx(px(10.))
                    .px(px(4.))
                    .py(px(4.))
                    .rounded(px(8.))
                    .when(can_vote, |d| {
                        d.cursor_pointer()
                            .focusable()
                            .focus_visible(|s| s.shadow(p.focus_ring()))
                            .hover(move |s| s.bg(hover.hsla()))
                    })
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                div()
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .justify_center()
                                    .size(px(20.))
                                    .rounded(px(10.))
                                    .when(voted, |d| d.bg(p.accent.hsla()))
                                    .when(!voted, |d| {
                                        d.border_2().border_color(
                                            if vm.from_me { p.time_out.hsla() } else { p.text_dim.hsla() },
                                        )
                                    })
                                    .when(voted, |d| {
                                        d.child(AppIcon::Check.icon().with_size(px(14.)).text_color(Color::WHITE.hsla()))
                                    }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(14.))
                                    .text_color(p.bubble_text.hsla())
                                    .child(option.name.clone()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.bubble_text.hsla())
                                    .child(option.votes.to_string()),
                            ),
                    )
                    .child(
                        div()
                            .h(px(5.))
                            .w_full()
                            .rounded(px(2.5))
                            .bg(p.text_dim.with_alpha(0.2).hsla())
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(bar))
                                    .rounded(px(2.5))
                                    .bg(if voted { p.accent_text.hsla() } else { p.accent.hsla() }),
                            ),
                    )
                    .when(can_vote, |d| {
                        d.on_click(move |_, window, cx| {
                            if let Some(handler) = &on_vote {
                                handler(i, window, cx);
                            }
                        })
                    });
                card = card.child(row);
                if has_voters {
                    let toggle_label =
                        if showing { tr("poll.votes.hide") } else { tr("poll.votes.view") };
                    card = card.child(
                        div()
                            .id(("poll-voters-toggle", i))
                            .role(Role::Button)
                            .aria_label(toggle_label.clone())
                            .aria_expanded(showing)
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.))
                            .h(px(20.))
                            .mx(px(14.))
                            .cursor_pointer()
                            .focusable()
                            .focus_visible(|s| s.shadow(p.focus_ring()))
                            .text_size(px(11.5))
                            .text_color(p.accent_text.hsla())
                            .child(toggle_label)
                            .child(
                                if showing { AppIcon::ChevronUp } else { AppIcon::ChevronDown }
                                    .icon()
                                    .with_size(px(12.))
                                    .text_color(p.accent_text.hsla()),
                            )
                            .on_click(move |_, _, cx| {
                                expanded_state.update(cx, |state, cx| {
                                    *state = if *state == Some(i) { None } else { Some(i) };
                                    cx.notify();
                                });
                            }),
                    );
                    if showing {
                        card = card.child(
                            div().flex().flex_col().px(px(14.)).pb(px(6.)).children(option.voters.iter().map(|v| {
                                div().text_size(px(12.)).text_color(meta_color.hsla()).child(v.clone())
                            })),
                        );
                    }
                }
            }
        } else {
            for option in &vm.options {
                card = card.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .p(px(14.))
                        .gap(px(14.))
                        .border_t_1()
                        .border_color(divider.hsla())
                        .child(
                            div()
                                .flex_none()
                                .size(px(20.))
                                .rounded(px(10.))
                                .border_2()
                                .border_color(if vm.from_me { p.time_out.hsla() } else { p.text_dim.hsla() }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_h(px(20.))
                                .text_size(px(14.))
                                .text_color(p.bubble_text.hsla())
                                .child(option.clone()),
                        ),
                );
            }
        }

        if kind == CardKind::Poll && !vm.poll_can_vote && !vm.detail.is_empty() {
            card = card.child(
                div().p(px(14.)).text_size(px(11.5)).text_color(meta_color.hsla()).child(vm.detail.clone()),
            );
        }

        let on_details = self.on_details;
        let details_label = tr("message.special.view_details");
        let accent_tint = p.accent.with_alpha(0.12).hsla();
        card = card
            .child(div().h(px(1.)).w_full().bg(divider.hsla()))
            .child(
                div()
                    .id("special-details")
                    .role(Role::Button)
                    .aria_label(details_label.clone())
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .h(px(42.))
                    .cursor_pointer()
                    .focusable()
                    .focus_visible(|s| s.shadow(p.focus_ring()))
                    .hover(move |s| s.bg(accent_tint))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.bubble_text.hsla())
                    .child(AppIcon::InfoCircle.icon().with_size(px(17.)).text_color(p.bubble_text.hsla()))
                    .child(details_label)
                    .on_click(move |_, window, cx| {
                        if let Some(handler) = &on_details {
                            handler(window, cx);
                        }
                    }),
            );

        if vm.privacy_hidden {
            card = card.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .child(PrivacyVeil::cover().tint(surface).radius(px(12.))),
            );
        }
        card
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_index_wraps_after_the_last_item() {
        assert_eq!(next_pinned_index(0, 3), 1);
        assert_eq!(next_pinned_index(2, 3), 0);
        assert_eq!(next_pinned_index(5, 3), 0);
        assert_eq!(next_pinned_index(0, 0), 0);
    }

    #[test]
    fn pinned_index_is_clamped_when_items_shrink() {
        assert_eq!(safe_index(4, 2), 1);
        assert_eq!(safe_index(0, 0), 0);
    }

    #[test]
    fn names_stay_hidden_until_hover() {
        let on = HeaderPrivacy { names: true, photos: false };
        assert!(header_name_hidden(on, false));
        assert!(!header_name_hidden(on, true));
        assert!(!header_name_hidden(HeaderPrivacy::default(), false));
    }

    #[test]
    fn card_kinds_follow_slint_strings() {
        assert_eq!(CardKind::parse("live-location"), CardKind::LiveLocation);
        assert!(CardKind::parse("location").is_location());
        assert_eq!(CardKind::parse("poll"), CardKind::Poll);
        assert_eq!(CardKind::parse("x"), CardKind::Other);
    }

    #[test]
    fn poll_bar_is_capped_and_safe_without_votes() {
        assert_eq!(poll_fraction(1, 0), 0.0);
        assert_eq!(poll_fraction(1, 4), 0.25);
        assert_eq!(poll_fraction(9, 4), 1.0);
    }

    #[test]
    fn poll_option_label_has_name_and_votes() {
        let option = PollOptionRow { name: "Yes".into(), votes: 3, voted: false, voters: vec![] };
        assert_eq!(poll_option_label(&option), "Yes, 3");
    }

    #[test]
    fn view_once_card_has_its_own_surface() {
        let dark = Palette::resolve(true, false);
        assert_eq!(card_surface(&dark, CardKind::ViewOnce, true), Color(0x2034_3cff));
        assert_eq!(card_surface(&dark, CardKind::Poll, true), Color(0x003c_32ff));
        assert_eq!(card_surface(&dark, CardKind::Poll, false), Color(0x1828_31ff));
    }

    #[test]
    fn invalid_link_spans_are_dropped() {
        let text = "a\u{e9}b https://x.y";
        let spans = valid_spans(text, &[(0, 1), (1, 2), (4, 4), (4, 99), (4, text.len())]);
        assert_eq!(spans, vec![0..1, 4..text.len()]);
    }
}
