//! Composer/header popovers of `ui/components/chat-popovers.slint`, shown
//! through the shell's overlay layer (`shell::OverlayHandle`):
//!
//! | Slint layer       | View here           | Overlay anchor                        |
//! | ----------------- | ------------------- | ------------------------------------- |
//! | `PickerLayer`     | [`PickerPopover`]   | `Point`, bottom-left above the dock   |
//! | `AttachLayer`     | [`AttachMenu`]      | `Point`, bottom-left above the dock   |
//! | `ChatMenuLayer`   | [`ChatMenu`]        | `Point`, top-right under the header   |
//! | `ChatSearchLayer` | [`ChatSearchPanel`] | `Fill` (right-hand 380px side panel)  |
//!
//! The caller computes window coordinates (Slint used `conv-x/-y/-h/-w` and
//! `dock-h`; see each `open_*`). Esc and a press outside dismiss through the
//! shell; `on_closed` then tells the host (Slint `picker-open = false`,
//! `chat-menu-open = false`, `chat-search-close()` ...). Closing by the view
//! itself (a pick, the close button) calls `on_closed` too; closing with
//! `OverlayHandle::close` does not.

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::chat_row_menu::{divider, menu_item, menu_panel};
use super::components::{FilterChip, IconButton};
use super::emoji::{EmojiPicker, EmojiPickerEvent};
use super::icons::AppIcon;
use super::search::{HitItem, HitRow, SearchEvent};
use super::shell::{OverlayAnchor, OverlayHandle, OverlayOptions};
use super::theme::{self, Palette};
use crate::frontend::i18n::tr;

pub const PICKER_WIDTH: f32 = 380.0;
pub const PICKER_HEIGHT: f32 = 320.0;
pub const ATTACH_WIDTH: f32 = 220.0;
pub const CHAT_MENU_WIDTH: f32 = 260.0;
pub const SEARCH_PANEL_WIDTH: f32 = 380.0;
const CELL: f32 = 84.0;
const CELL_GAP: f32 = 6.0;
const CELL_ROW: f32 = 92.0;
const STICKER_IMAGE: f32 = 76.0;
const OPEN_MS: u64 = 180;

pub const PICKER_ID: &str = "chat-picker";
pub const ATTACH_ID: &str = "chat-attach-menu";
pub const CHAT_MENU_ID: &str = "chat-header-menu";
pub const CHAT_SEARCH_ID: &str = "chat-search-panel";

pub type ClosedHandler = Rc<dyn Fn(&mut App)>;

/// Shared closing logic: close the overlay, then tell the host.
#[derive(Clone)]
struct Closer {
    overlay: OverlayHandle,
    id: &'static str,
    on_closed: ClosedHandler,
}

impl Closer {
    fn close(&self, window: &mut Window, cx: &mut App) {
        let this = self.clone();
        // Deferred: the shell may be rendering this view when the click lands.
        window.defer(cx, move |_, cx| {
            this.overlay.close(this.id, cx);
            (this.on_closed)(cx);
        });
    }

    fn options(&self) -> OverlayOptions {
        let on_closed = self.on_closed.clone();
        OverlayOptions::default().on_dismiss(move |_, _, cx| on_closed(cx))
    }
}

fn fade_in<E: Styled + IntoElement + 'static>(element: E, id: &'static str) -> AnimationElement<E> {
    element.with_animation(
        ElementId::NamedChild(Arc::new(ElementId::from(id)), "open".into()),
        Animation::new(std::time::Duration::from_millis(OPEN_MS)).with_easing(ease_out_quint()),
        |element, progress| element.opacity(progress),
    )
}

/// Tab of the picker (Slint `picker-tab`: "emoji", "sticker", "fav", "gif").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PickerTab {
    #[default]
    Emoji,
    Sticker,
    Fav,
    Gif,
}

impl PickerTab {
    #[allow(dead_code)]
    pub fn as_str(self) -> &'static str {
        match self {
            PickerTab::Emoji => "emoji",
            PickerTab::Sticker => "sticker",
            PickerTab::Fav => "fav",
            PickerTab::Gif => "gif",
        }
    }

    #[allow(dead_code)]
    pub fn parse(value: &str) -> PickerTab {
        match value {
            "sticker" => PickerTab::Sticker,
            "fav" => PickerTab::Fav,
            "gif" => PickerTab::Gif,
            _ => PickerTab::Emoji,
        }
    }
}

/// One sticker/GIF cell (Slint `StickerCell`). `pic` is `None` until decoded
/// (Slint `ready == false`: an empty hover tile).
#[derive(Clone)]
pub struct StickerCell {
    pub id: String,
    pub pic: Option<ImageSource>,
}

/// What the picker reports (Slint `emoji-pick`, `sticker-send`, `gif-send`,
/// `gif-search`). Sticker and GIF picks close the picker; emoji picks do not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickerEvent {
    EmojiPick(String),
    StickerSend(String),
    GifSend(String),
    GifSearch(String),
}

pub type PickerHandler = Rc<dyn Fn(PickerEvent, &mut App)>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum GridKind {
    Sticker,
    Gif,
    Fav,
}

pub struct PickerPopover {
    tab: PickerTab,
    emoji: Entity<EmojiPicker>,
    sticker_rows: Rc<Vec<Vec<StickerCell>>>,
    gif_rows: Rc<Vec<Vec<StickerCell>>>,
    fav_rows: Rc<Vec<Vec<StickerCell>>>,
    gif_hint: SharedString,
    fav_hint: SharedString,
    gif_input: Entity<InputState>,
    sticker_scroll: UniformListScrollHandle,
    gif_scroll: UniformListScrollHandle,
    fav_scroll: UniformListScrollHandle,
    closer: Closer,
    on_event: PickerHandler,
    _subscriptions: Vec<Subscription>,
}

impl PickerPopover {
    fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        tab: PickerTab,
        closer: Closer,
        on_event: PickerHandler,
    ) -> Self {
        let emoji = cx.new(|cx| EmojiPicker::new(cx));
        let gif_input = cx.new(|cx| InputState::new(window, cx).placeholder(tr("chat.picker.search_gifs")));

        let handler = on_event.clone();
        let emoji_sub = cx.subscribe(&emoji, move |_this, _emoji, event: &EmojiPickerEvent, cx| {
            let EmojiPickerEvent::Picked(emoji) = event;
            handler(PickerEvent::EmojiPick(emoji.clone()), cx);
        });
        let handler = on_event.clone();
        let input_sub =
            cx.subscribe_in(&gif_input, window, move |_this, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    handler(PickerEvent::GifSearch(state.read(cx).value().to_string()), cx);
                }
            });

        Self {
            tab,
            emoji,
            sticker_rows: Rc::default(),
            gif_rows: Rc::default(),
            fav_rows: Rc::default(),
            gif_hint: SharedString::default(),
            fav_hint: SharedString::default(),
            gif_input,
            sticker_scroll: UniformListScrollHandle::new(),
            gif_scroll: UniformListScrollHandle::new(),
            fav_scroll: UniformListScrollHandle::new(),
            closer,
            on_event,
            _subscriptions: vec![emoji_sub, input_sub],
        }
    }

    pub fn set_tab(&mut self, tab: PickerTab, cx: &mut Context<Self>) {
        if self.tab != tab {
            self.tab = tab;
            cx.notify();
        }
    }

    pub fn tab(&self) -> PickerTab {
        self.tab
    }

    #[allow(dead_code)]
    pub fn set_sticker_rows(&mut self, rows: Vec<Vec<StickerCell>>, cx: &mut Context<Self>) {
        self.sticker_rows = Rc::new(rows);
        cx.notify();
    }

    #[allow(dead_code)]
    pub fn set_gif_rows(&mut self, rows: Vec<Vec<StickerCell>>, cx: &mut Context<Self>) {
        self.gif_rows = Rc::new(rows);
        cx.notify();
    }

    #[allow(dead_code)]
    pub fn set_fav_rows(&mut self, rows: Vec<Vec<StickerCell>>, cx: &mut Context<Self>) {
        self.fav_rows = Rc::new(rows);
        cx.notify();
    }

    #[allow(dead_code)]
    pub fn set_gif_hint(&mut self, hint: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.gif_hint = hint.into();
        cx.notify();
    }

    #[allow(dead_code)]
    pub fn set_fav_hint(&mut self, hint: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.fav_hint = hint.into();
        cx.notify();
    }

    /// Rebuilds translated text after a language change.
    pub fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.emoji.update(cx, |emoji, cx| emoji.reload(cx));
        self.gif_input
            .update(cx, |state, cx| state.set_placeholder(tr("chat.picker.search_gifs"), window, cx));
        cx.notify();
    }

    fn tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let chips: [(&'static str, String, PickerTab); 4] = [
            ("picker-tab-emoji", tr("chat.picker.tab_emoji"), PickerTab::Emoji),
            ("picker-tab-stickers", tr("chat.picker.tab_stickers"), PickerTab::Sticker),
            ("picker-tab-favorites", tr("chat.picker.tab_favorites"), PickerTab::Fav),
            ("picker-tab-gif", "GIF".to_string(), PickerTab::Gif),
        ];
        h_flex().gap(px(8.)).flex_shrink_0().children(chips.into_iter().map(|(id, label, tab)| {
            let view = cx.weak_entity();
            FilterChip::new(id, label).active(self.tab == tab).on_click(move |_, _, cx| {
                if let Some(view) = view.upgrade() {
                    view.update(cx, |this, cx| this.set_tab(tab, cx));
                }
            })
        }))
    }

    fn hint(text: &SharedString, p: &Palette) -> Option<Div> {
        (!text.is_empty()).then(|| div().flex_shrink_0().text_size(px(11.)).text_color(p.text_dim).child(text.clone()))
    }

    fn grid(
        &self,
        kind: GridKind,
        rows: Rc<Vec<Vec<StickerCell>>>,
        scroll: &UniformListScrollHandle,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id = match kind {
            GridKind::Sticker => "picker-stickers",
            GridKind::Gif => "picker-gifs",
            GridKind::Fav => "picker-favorites",
        };
        let count = rows.len();
        let list = uniform_list(
            id,
            count,
            cx.processor(move |this, range: Range<usize>, _window, _cx| {
                range
                    .filter_map(|ix| {
                        let row = rows.get(ix)?;
                        let closer = this.closer.clone();
                        let handler = this.on_event.clone();
                        Some(
                            h_flex()
                                .id((id, ix))
                                .w_full()
                                .h(px(CELL_ROW))
                                .gap(px(CELL_GAP))
                                .children(row.iter().enumerate().map(|(cell_ix, cell)| {
                                    let (closer, handler, sticker_id) =
                                        (closer.clone(), handler.clone(), cell.id.clone());
                                    grid_cell((id, ix * 1000 + cell_ix), cell, kind, p).on_click(
                                        move |_, window, cx| {
                                            let event = match kind {
                                                GridKind::Gif => PickerEvent::GifSend(sticker_id.clone()),
                                                _ => PickerEvent::StickerSend(sticker_id.clone()),
                                            };
                                            handler(event, cx);
                                            closer.close(window, cx);
                                        },
                                    )
                                })),
                        )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(scroll)
        .size_full();
        div().flex_1().min_h_0().child(list)
    }
}

fn grid_cell(id: (&'static str, usize), cell: &StickerCell, kind: GridKind, p: Palette) -> Stateful<Div> {
    let source = cell.pic.clone();
    let label = match kind {
        GridKind::Gif => tr("preview.gif"),
        GridKind::Sticker | GridKind::Fav => tr("preview.sticker"),
    };
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .focusable()
        .tab_stop(true)
        .flex_none()
        .size(px(CELL))
        .rounded(px(8.))
        .cursor_pointer()
        .overflow_hidden()
        .hover(move |s| s.bg(p.hover))
        .when_some(source, |d, source| match kind {
            GridKind::Gif => d.child(img(source).size_full().object_fit(ObjectFit::Cover)),
            _ => d.flex().items_center().justify_center().child(
                img(source).size(px(STICKER_IMAGE)).object_fit(ObjectFit::Contain),
            ),
        })
}

impl Render for PickerPopover {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let body: AnyElement = match self.tab {
            PickerTab::Emoji => div().flex_1().min_h_0().child(self.emoji.clone()).into_any_element(),
            PickerTab::Sticker => {
                let (rows, scroll) = (self.sticker_rows.clone(), self.sticker_scroll.clone());
                self.grid(GridKind::Sticker, rows, &scroll, p, cx).into_any_element()
            }
            PickerTab::Fav => {
                let (rows, scroll) = (self.fav_rows.clone(), self.fav_scroll.clone());
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .gap(px(8.))
                    .children(Self::hint(&self.fav_hint, &p))
                    .child(self.grid(GridKind::Fav, rows, &scroll, p, cx))
                    .into_any_element()
            }
            PickerTab::Gif => {
                let (rows, scroll) = (self.gif_rows.clone(), self.gif_scroll.clone());
                let view = cx.weak_entity();
                let input = self.gif_input.clone();
                let search = IconButton::app_icon("picker-gif-search", AppIcon::Search, tr("chat.picker.search_gifs"))
                    .on_click(move |_, _, cx| {
                        if let Some(view) = view.upgrade() {
                            view.update(cx, |this, cx| {
                                let text = this.gif_input.read(cx).value().to_string();
                                (this.on_event.clone())(PickerEvent::GifSearch(text), cx);
                            });
                        }
                    });
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .gap(px(6.))
                    .child(
                        h_flex()
                            .gap(px(6.))
                            .flex_shrink_0()
                            .child(div().flex_1().min_w_0().child(Input::new(&input).aria_label(tr("chat.picker.search_gifs"))))
                            .child(search),
                    )
                    .children(Self::hint(&self.gif_hint, &p))
                    .child(self.grid(GridKind::Gif, rows, &scroll, p, cx))
                    .into_any_element()
            }
        };

        let panel = menu_panel(&p, PICKER_WIDTH, 16., 10., 8., false)
            .id("chat-picker-panel")
            .h(px(PICKER_HEIGHT))
            .gap(px(8.))
            .role(Role::Dialog)
            .aria_label(tr("accessibility.emoji"))
            .child(self.tabs(cx))
            .child(body);
        fade_in(panel, "chat-picker-panel")
    }
}

/// Opens the picker with its bottom-left corner at `bottom_left` (window
/// coordinates). Slint: `x = conv-x + 12`, bottom = conversation bottom -
/// composer dock height - 8. Returns the entity so the host can feed sticker /
/// GIF / favourite rows and hints as they load.
pub fn open_picker(
    overlay: &OverlayHandle,
    window: &mut Window,
    bottom_left: Point<Pixels>,
    tab: PickerTab,
    on_event: impl Fn(PickerEvent, &mut App) + 'static,
    on_closed: impl Fn(&mut App) + 'static,
    cx: &mut App,
) -> Entity<PickerPopover> {
    let closer = Closer { overlay: overlay.clone(), id: PICKER_ID, on_closed: Rc::new(on_closed) };
    let options = closer.options().label(tr("accessibility.emoji"));
    let handler: PickerHandler = Rc::new(on_event);
    let view = cx.new(|cx| PickerPopover::new(window, cx, tab, closer, handler));
    overlay.open(
        PICKER_ID,
        OverlayAnchor::Point { position: bottom_left, corner: Anchor::BottomLeft },
        view.clone(),
        options,
        cx,
    );
    view
}

/// Attach menu choices (Slint `attach-doc/-poll/-image/-audio/-sticker`), in
/// the order the menu lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachAction {
    Document,
    Poll,
    Photos,
    Audio,
    Sticker,
}

impl AttachAction {
    pub const ALL: [AttachAction; 5] = [
        AttachAction::Document,
        AttachAction::Poll,
        AttachAction::Photos,
        AttachAction::Audio,
        AttachAction::Sticker,
    ];

    pub fn label_id(self) -> &'static str {
        match self {
            AttachAction::Document => "chat.attach.document",
            AttachAction::Poll => "chat.attach.poll",
            AttachAction::Photos => "chat.attach.photos",
            AttachAction::Audio => "chat.attach.audio",
            AttachAction::Sticker => "chat.attach.sticker",
        }
    }

    pub fn icon(self) -> AppIcon {
        match self {
            AttachAction::Document => AppIcon::FileText,
            AttachAction::Poll => AppIcon::ListDetails,
            AttachAction::Photos => AppIcon::Photo,
            AttachAction::Audio => AppIcon::Music,
            AttachAction::Sticker => AppIcon::Sticker2,
        }
    }

    fn element_id(self) -> &'static str {
        match self {
            AttachAction::Document => "attach-document",
            AttachAction::Poll => "attach-poll",
            AttachAction::Photos => "attach-photos",
            AttachAction::Audio => "attach-audio",
            AttachAction::Sticker => "attach-sticker",
        }
    }
}

pub struct AttachMenu {
    closer: Closer,
    on_action: Rc<dyn Fn(AttachAction, &mut App)>,
}

impl Render for AttachMenu {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let rows = AttachAction::ALL.map(|action| {
            menu_item(action.element_id(), tr(action.label_id()), action.icon(), cx, move |this: &mut Self, window, cx| {
                let handler = this.on_action.clone();
                this.closer.close(window, cx);
                handler(action, cx);
            })
        });
        let panel = menu_panel(&p, ATTACH_WIDTH, 16., 8., 8., false)
            .id("chat-attach-panel")
            .role(Role::Menu)
            .aria_label(tr("accessibility.attach"))
            .gap(px(2.))
            .children(rows);
        fade_in(panel, "chat-attach-panel")
    }
}

/// Opens the attach menu with its bottom-left corner at `bottom_left` (same
/// placement rule as [`open_picker`]).
pub fn open_attach_menu(
    overlay: &OverlayHandle,
    bottom_left: Point<Pixels>,
    on_action: impl Fn(AttachAction, &mut App) + 'static,
    on_closed: impl Fn(&mut App) + 'static,
    cx: &mut App,
) {
    let closer = Closer { overlay: overlay.clone(), id: ATTACH_ID, on_closed: Rc::new(on_closed) };
    let options = closer.options().label(tr("accessibility.attach"));
    let view = cx.new(|_| AttachMenu { closer, on_action: Rc::new(on_action) });
    overlay.open(
        ATTACH_ID,
        OverlayAnchor::Point { position: bottom_left, corner: Anchor::BottomLeft },
        view,
        options,
        cx,
    );
}

/// A chat label for the "lists" page (Slint `LabelItem`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LabelItem {
    pub id: String,
    pub name: String,
    pub active: bool,
}

/// Flags the host fills from the open chat (Slint `current-*`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatMenuState {
    pub left: bool,
    pub is_group: bool,
    pub admin: bool,
    pub muted: bool,
    pub mute_label: String,
    pub favorite: bool,
    /// Disappearing-messages timer in seconds (0 = off).
    pub ephemeral: u32,
    pub ephemeral_label: String,
    pub labels: Vec<LabelItem>,
}

pub const EPHEMERAL_24H: u32 = 86_400;
pub const EPHEMERAL_7D: u32 = 604_800;
pub const EPHEMERAL_90D: u32 = 7_776_000;

/// What the header menu reports (Slint `menu-*` callbacks, `open-info`,
/// `select-start("")`, `new-list-open = true`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatMenuAction {
    AddMember,
    Info,
    Search,
    Starred,
    SelectMessages,
    /// Hours; 0 unmutes, -1 for good.
    Mute(i32),
    /// Seconds; 0 turns it off.
    Ephemeral(u32),
    Favorite,
    /// Toggles the label; the menu stays open (the host updates the state).
    ToggleList(String),
    NewList,
    Export,
    CloseChat,
    Clear,
    ExitGroup,
    DeleteChat,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChatMenuPage {
    #[default]
    Root,
    Mute,
    Ephemeral,
    Lists,
}

impl ChatMenuState {
    /// Disappearing messages are offered unless the chat was left, and only to
    /// admins in groups.
    pub fn shows_ephemeral(&self) -> bool {
        !self.left && (!self.is_group || self.admin)
    }

    pub fn shows_add_member(&self) -> bool {
        self.is_group && !self.left
    }

    pub fn shows_exit_group(&self) -> bool {
        self.is_group && !self.left
    }

    pub fn shows_delete(&self) -> bool {
        !self.is_group || self.left
    }
}

pub struct ChatMenu {
    state: ChatMenuState,
    page: ChatMenuPage,
    closer: Closer,
    on_action: Rc<dyn Fn(ChatMenuAction, &mut App)>,
}

impl ChatMenu {
    /// Replaces the chat flags (e.g. after toggling a list or a mute).
    pub fn set_state(&mut self, state: ChatMenuState, cx: &mut Context<Self>) {
        self.state = state;
        cx.notify();
    }

    pub fn page(&self) -> ChatMenuPage {
        self.page
    }

    fn pick(&mut self, action: ChatMenuAction, window: &mut Window, cx: &mut Context<Self>) {
        let handler = self.on_action.clone();
        if !matches!(action, ChatMenuAction::ToggleList(_)) {
            self.closer.close(window, cx);
        }
        handler(action, cx);
    }

    fn go(&mut self, page: ChatMenuPage, cx: &mut Context<Self>) {
        self.page = page;
        cx.notify();
    }

    fn back_row(&self, id: &'static str, label_id: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = theme::palette(cx);
        vec![
            menu_item(id, tr(label_id), AppIcon::ArrowLeft, cx, |this: &mut Self, _, cx| this.go(ChatMenuPage::Root, cx))
                .into_any_element(),
            divider(&p).into_any_element(),
        ]
    }

    fn root_page(&self, p: &Palette, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let s = self.state.clone();
        let mut out: Vec<AnyElement> = Vec::new();
        if s.shows_add_member() {
            out.push(
                menu_item("chat-menu-add-member", tr("group.add_member.title"), AppIcon::UserPlus, cx, |this: &mut Self, w, cx| {
                    this.pick(ChatMenuAction::AddMember, w, cx)
                })
                .into_any_element(),
            );
        }
        let info = if s.is_group { tr("info.panel.group_title") } else { tr("info.panel.contact_title") };
        out.push(
            menu_item("chat-menu-info", info, AppIcon::InfoCircle, cx, |this: &mut Self, w, cx| {
                this.pick(ChatMenuAction::Info, w, cx)
            })
            .into_any_element(),
        );
        out.push(
            menu_item("chat-menu-search", tr("chat.in_chat_search.placeholder"), AppIcon::Search, cx, |this: &mut Self, w, cx| {
                this.pick(ChatMenuAction::Search, w, cx)
            })
            .into_any_element(),
        );
        out.push(
            menu_item("chat-menu-starred", tr("starred.title"), AppIcon::Star, cx, |this: &mut Self, w, cx| {
                this.pick(ChatMenuAction::Starred, w, cx)
            })
            .into_any_element(),
        );
        out.push(
            menu_item("chat-menu-select", tr("chat.menu.select_messages"), AppIcon::Checkbox, cx, |this: &mut Self, w, cx| {
                this.pick(ChatMenuAction::SelectMessages, w, cx)
            })
            .into_any_element(),
        );

        let muted = s.muted;
        let (mute_label, mute_icon) =
            if muted { (tr("info.action.unmute"), AppIcon::Bell) } else { (tr("info.action.mute"), AppIcon::BellOff) };
        out.push(
            menu_item("chat-menu-mute", mute_label, mute_icon, cx, move |this: &mut Self, w, cx| {
                if muted {
                    this.pick(ChatMenuAction::Mute(0), w, cx);
                } else {
                    this.go(ChatMenuPage::Mute, cx);
                }
            })
            .detail(s.mute_label.clone())
            .submenu(!muted)
            .into_any_element(),
        );
        if s.shows_ephemeral() {
            out.push(
                menu_item("chat-menu-ephemeral", tr("chat.disappearing.title"), AppIcon::ClockPause, cx, |this: &mut Self, _, cx| {
                    this.go(ChatMenuPage::Ephemeral, cx)
                })
                .detail(s.ephemeral_label.clone())
                .submenu(true)
                .into_any_element(),
            );
        }
        let (fav_label, fav_icon) = if s.favorite {
            (tr("chat.menu.favorite_remove"), AppIcon::HeartFilled)
        } else {
            (tr("chat.menu.favorite_add"), AppIcon::Heart)
        };
        out.push(
            menu_item("chat-menu-favorite", fav_label, fav_icon, cx, |this: &mut Self, w, cx| {
                this.pick(ChatMenuAction::Favorite, w, cx)
            })
            .into_any_element(),
        );
        out.push(
            menu_item("chat-menu-lists", tr("chat.list.picker_title"), AppIcon::ListDetails, cx, |this: &mut Self, _, cx| {
                this.go(ChatMenuPage::Lists, cx)
            })
            .submenu(true)
            .into_any_element(),
        );
        out.push(
            menu_item("chat-menu-export", tr("chat.menu.export"), AppIcon::Download, cx, |this: &mut Self, w, cx| {
                this.pick(ChatMenuAction::Export, w, cx)
            })
            .into_any_element(),
        );
        out.push(
            menu_item("chat-menu-close", tr("chat.menu.close"), AppIcon::CircleX, cx, |this: &mut Self, w, cx| {
                this.pick(ChatMenuAction::CloseChat, w, cx)
            })
            .into_any_element(),
        );
        out.push(divider(p).into_any_element());
        out.push(
            menu_item("chat-menu-clear", tr("chat.menu.clear"), AppIcon::CircleMinus, cx, |this: &mut Self, w, cx| {
                this.pick(ChatMenuAction::Clear, w, cx)
            })
            .into_any_element(),
        );
        if s.shows_exit_group() {
            out.push(
                menu_item("chat-menu-exit-group", tr("chat.menu.exit_group"), AppIcon::Logout, cx, |this: &mut Self, w, cx| {
                    this.pick(ChatMenuAction::ExitGroup, w, cx)
                })
                .tint(p.danger_solid)
                .into_any_element(),
            );
        }
        if s.shows_delete() {
            out.push(
                menu_item("chat-menu-delete", tr("chat.menu.delete"), AppIcon::Trash, cx, |this: &mut Self, w, cx| {
                    this.pick(ChatMenuAction::DeleteChat, w, cx)
                })
                .tint(p.danger_solid)
                .into_any_element(),
            );
        }
        out
    }

    fn mute_page(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = self.back_row("chat-menu-mute-back", "info.action.mute", cx);
        let lengths: [(&'static str, &str, i32); 3] = [
            ("chat-menu-mute-8h", "chat.mute.duration_8h", 8),
            ("chat-menu-mute-1w", "chat.mute.duration_1w", 168),
            ("chat-menu-mute-always", "chat.mute.duration_always", -1),
        ];
        for (id, key, hours) in lengths {
            out.push(
                menu_item(id, tr(key), AppIcon::BellOff, cx, move |this: &mut Self, w, cx| {
                    this.pick(ChatMenuAction::Mute(hours), w, cx)
                })
                .into_any_element(),
            );
        }
        out
    }

    fn ephemeral_page(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = self.back_row("chat-menu-ephemeral-back", "chat.disappearing.title", cx);
        let current = self.state.ephemeral;
        let choices: [(&'static str, &str, u32); 4] = [
            ("chat-menu-ephemeral-24h", "chat.disappearing.duration_24h", EPHEMERAL_24H),
            ("chat-menu-ephemeral-7d", "chat.disappearing.duration_7d", EPHEMERAL_7D),
            ("chat-menu-ephemeral-90d", "chat.disappearing.duration_90d", EPHEMERAL_90D),
            ("chat-menu-ephemeral-off", "chat.disappearing.off", 0),
        ];
        for (id, key, secs) in choices {
            let icon = if current == secs {
                AppIcon::Check
            } else if secs == 0 {
                AppIcon::CircleX
            } else {
                AppIcon::ClockPause
            };
            out.push(
                menu_item(id, tr(key), icon, cx, move |this: &mut Self, w, cx| {
                    this.pick(ChatMenuAction::Ephemeral(secs), w, cx)
                })
                .into_any_element(),
            );
        }
        out
    }

    fn lists_page(&self, p: &Palette, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = self.back_row("chat-menu-lists-back", "chat.list.picker_title", cx);
        for (ix, label) in self.state.labels.iter().enumerate() {
            let id = label.id.clone();
            let icon = if label.active { AppIcon::Check } else { AppIcon::ListDetails };
            let mut row = menu_item(("chat-menu-list", ix), label.name.clone(), icon, cx, move |this: &mut Self, w, cx| {
                this.pick(ChatMenuAction::ToggleList(id.clone()), w, cx)
            });
            if label.active {
                row = row.tint(p.accent);
            }
            out.push(row.into_any_element());
        }
        out.push(
            menu_item("chat-menu-list-new", tr("chat.list.new_title"), AppIcon::Plus, cx, |this: &mut Self, w, cx| {
                this.pick(ChatMenuAction::NewList, w, cx)
            })
            .into_any_element(),
        );
        out
    }
}

impl Render for ChatMenu {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let rows = match self.page {
            ChatMenuPage::Root => self.root_page(&p, cx),
            ChatMenuPage::Mute => self.mute_page(cx),
            ChatMenuPage::Ephemeral => self.ephemeral_page(cx),
            ChatMenuPage::Lists => self.lists_page(&p, cx),
        };
        let panel = menu_panel(&p, CHAT_MENU_WIDTH, 16., 6., 10., false)
            .id("chat-menu-panel")
            .role(Role::Menu)
            .aria_label(tr("accessibility.chat_menu"))
            .children(rows);
        fade_in(panel, "chat-menu-panel")
    }
}

/// Opens the header menu with its top-right corner at `top_right` (window
/// coordinates). Slint: right edge = conversation right - 8, top =
/// conversation top + 50. Returns the entity so the host can push state
/// changes (`ChatMenu::set_state`) while the lists page is open.
pub fn open_chat_menu(
    overlay: &OverlayHandle,
    top_right: Point<Pixels>,
    state: ChatMenuState,
    on_action: impl Fn(ChatMenuAction, &mut App) + 'static,
    on_closed: impl Fn(&mut App) + 'static,
    cx: &mut App,
) -> Entity<ChatMenu> {
    let closer = Closer { overlay: overlay.clone(), id: CHAT_MENU_ID, on_closed: Rc::new(on_closed) };
    let options = closer.options().label(tr("accessibility.chat_menu"));
    let view = cx.new(|_| ChatMenu { state, page: ChatMenuPage::Root, closer, on_action: Rc::new(on_action) });
    overlay.open(
        CHAT_MENU_ID,
        OverlayAnchor::Point { position: top_right, corner: Anchor::TopRight },
        view.clone(),
        options,
        cx,
    );
    view
}

/// What the panel reports (Slint `chat-search-changed`, `chat-search-step`,
/// `chat-search-close`, `open-hit`). `Step(1)` is the previous-result button
/// (chevron up), `Step(-1)` the next-result one (chevron down) and `Step(0)`
/// Enter in the field, exactly as the Slint callbacks pass them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatSearchEvent {
    Changed(String),
    Step(i32),
    Close,
    Open { jid: String, id: String },
}

pub type ChatSearchHandler = Rc<dyn Fn(ChatSearchEvent, &mut App)>;

pub struct ChatSearchPanel {
    input: Entity<InputState>,
    rows: Rc<Vec<HitItem>>,
    count: SharedString,
    scroll: UniformListScrollHandle,
    needs_focus: bool,
    closer: Closer,
    on_event: ChatSearchHandler,
    _subscription: Subscription,
}

impl ChatSearchPanel {
    fn new(window: &mut Window, cx: &mut Context<Self>, closer: Closer, on_event: ChatSearchHandler) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(tr("chat.in_chat_search.placeholder")));
        let handler = on_event.clone();
        let subscription = cx.subscribe_in(&input, window, move |_this, state, event: &InputEvent, _window, cx| {
            match event {
                InputEvent::Change => handler(ChatSearchEvent::Changed(state.read(cx).value().to_string()), cx),
                InputEvent::PressEnter { .. } => handler(ChatSearchEvent::Step(0), cx),
                _ => {}
            }
        });
        Self {
            input,
            rows: Rc::default(),
            count: SharedString::default(),
            scroll: UniformListScrollHandle::new(),
            needs_focus: true,
            closer,
            on_event,
            _subscription: subscription,
        }
    }

    #[allow(dead_code)]
    pub fn set_rows(&mut self, rows: Vec<HitItem>, cx: &mut Context<Self>) {
        self.rows = Rc::new(rows);
        cx.notify();
    }

    /// "3 of 12"-style counter under the field (Slint `chat-search-count`).
    #[allow(dead_code)]
    pub fn set_count(&mut self, count: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.count = count.into();
        cx.notify();
    }

    #[allow(dead_code)]
    pub fn query(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handler = self.on_event.clone();
        self.closer.close(window, cx);
        handler(ChatSearchEvent::Close, cx);
    }
}

impl Render for ChatSearchPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        if self.needs_focus {
            self.needs_focus = false;
            self.input.update(cx, |state, cx| state.focus(window, cx));
        }
        let has_rows = !self.rows.is_empty();
        let query_empty = self.input.read(cx).value().is_empty();
        let view = cx.weak_entity();

        let step = |id: &'static str, icon: AppIcon, label: String, delta: i32, view: WeakEntity<Self>| {
            IconButton::app_icon(id, icon, label).disabled(!has_rows).on_click(move |_, _, cx| {
                if let Some(view) = view.upgrade() {
                    let handler = view.read(cx).on_event.clone();
                    handler(ChatSearchEvent::Step(delta), cx);
                }
            })
        };
        let close_view = view.clone();
        let header = h_flex()
            .flex_shrink_0()
            .h(px(54.))
            .px(px(10.))
            .gap(px(10.))
            .items_center()
            .bg(p.header)
            .child(
                IconButton::app_icon("chat-search-close", AppIcon::X, tr("common.action.close")).on_click(
                    move |_, window, cx| {
                        if let Some(view) = close_view.upgrade() {
                            view.update(cx, |this, cx| this.close(window, cx));
                        }
                    },
                ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(16.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.text)
                    .child(tr("chat.in_chat_search.title")),
            )
            .child(step("chat-search-prev", AppIcon::ChevronUp, tr("accessibility.previous_result"), 1, view.clone()))
            .child(step("chat-search-next", AppIcon::ChevronDown, tr("accessibility.next_result"), -1, view.clone()));

        let count = self.count.clone();
        let rows = self.rows.clone();
        let list = uniform_list(
            "chat-search-hits",
            rows.len(),
            cx.processor(move |this, range: Range<usize>, _window, _cx| {
                range
                    .filter_map(|ix| {
                        let hit = this.rows.get(ix)?.clone();
                        let handler = this.on_event.clone();
                        let (jid, id) = (hit.jid.clone(), hit.id.clone());
                        Some(HitRow::new(("chat-search-hit", ix), hit).on_click(move |_, _, cx| {
                            handler(ChatSearchEvent::Open { jid: jid.clone(), id: id.clone() }, cx)
                        }))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();

        let panel = v_flex()
            .id("chat-search-panel")
            .role(Role::Dialog)
            .aria_label(tr("chat.in_chat_search.title"))
            .absolute()
            .top_0()
            .right_0()
            .w(px(SEARCH_PANEL_WIDTH))
            .h_full()
            .bg(p.panel)
            .when(p.glass, |d| d.border_1().border_color(p.glass_rim))
            .occlude()
            .when(p.glass, |d| {
                d.child(div().absolute().top_0().left_0().size_full().bg(p.glass_sheen()))
            })
            .child(header)
            .child(
                div()
                    .flex_shrink_0()
                    .h(px(58.))
                    .p(px(10.))
                    .child(Input::new(&self.input).aria_label(tr("chat.in_chat_search.placeholder"))),
            )
            .when(!count.is_empty(), |d| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .justify_center()
                        .text_size(px(12.))
                        .text_color(p.text_dim)
                        .child(count),
                )
            })
            .when(query_empty, |d| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .justify_center()
                        .text_size(px(13.))
                        .text_color(p.text_dim)
                        .child(tr("chat.in_chat_search.hint")),
                )
            })
            .child(div().flex_1().min_h_0().child(list));

        let outside = cx.weak_entity();
        div()
            .id("chat-search-layer")
            .size_full()
            .on_click(move |_, window, cx| {
                if let Some(view) = outside.upgrade() {
                    view.update(cx, |this, cx| this.close(window, cx));
                }
            })
            .child(fade_in(panel, "chat-search-panel-fade"))
    }
}

/// Opens the in-chat search panel as a full-window layer with the 380px panel
/// docked right (Slint `ChatSearchLayer`; the window is the layer's parent).
/// A click outside the panel, Esc and the close button all call
/// `ChatSearchEvent::Close` (the host clears its search state). The field takes
/// focus on open (Slint `init => self.focus()`).
pub fn open_chat_search(
    overlay: &OverlayHandle,
    window: &mut Window,
    on_event: impl Fn(ChatSearchEvent, &mut App) + 'static,
    cx: &mut App,
) -> Entity<ChatSearchPanel> {
    let handler: ChatSearchHandler = Rc::new(on_event);
    let notify = handler.clone();
    let closer = Closer {
        overlay: overlay.clone(),
        id: CHAT_SEARCH_ID,
        on_closed: Rc::new(|_| {}),
    };
    let options = OverlayOptions::default()
        .label(tr("chat.in_chat_search.title"))
        .on_dismiss(move |_, _, cx| notify(ChatSearchEvent::Close, cx));
    let view = cx.new(|cx| ChatSearchPanel::new(window, cx, closer, handler));
    overlay.open(CHAT_SEARCH_ID, OverlayAnchor::Fill, view.clone(), options, cx);
    view
}

/// Forwards a [`SearchEvent`] from `search.rs` rows to the panel's event type.
impl From<SearchEvent> for ChatSearchEvent {
    fn from(event: SearchEvent) -> Self {
        match event {
            SearchEvent::Changed(text) => ChatSearchEvent::Changed(text),
            SearchEvent::Open { jid, id } => ChatSearchEvent::Open { jid, id },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_tab_round_trips_the_slint_strings() {
        for tab in [PickerTab::Emoji, PickerTab::Sticker, PickerTab::Fav, PickerTab::Gif] {
            assert_eq!(PickerTab::parse(tab.as_str()), tab);
        }
        assert_eq!(PickerTab::parse("unknown"), PickerTab::Emoji);
    }

    #[test]
    fn chat_menu_visibility_rules_match_slint() {
        let dm = ChatMenuState::default();
        assert!(dm.shows_ephemeral() && dm.shows_delete());
        assert!(!dm.shows_add_member() && !dm.shows_exit_group());

        let group = ChatMenuState { is_group: true, ..Default::default() };
        assert!(!group.shows_ephemeral());
        assert!(group.shows_add_member() && group.shows_exit_group() && !group.shows_delete());

        let admin = ChatMenuState { is_group: true, admin: true, ..Default::default() };
        assert!(admin.shows_ephemeral());

        let left = ChatMenuState { is_group: true, left: true, admin: true, ..Default::default() };
        assert!(!left.shows_ephemeral() && !left.shows_exit_group());
        assert!(left.shows_delete());
    }

    #[test]
    fn attach_menu_lists_five_actions_in_slint_order() {
        let ids: Vec<&str> = AttachAction::ALL.iter().map(|a| a.label_id()).collect();
        assert_eq!(
            ids,
            [
                "chat.attach.document",
                "chat.attach.poll",
                "chat.attach.photos",
                "chat.attach.audio",
                "chat.attach.sticker"
            ]
        );
    }
}
