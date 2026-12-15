use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::base::ScrollableMask;
use gpui_kit::*;

use super::perf;
use super::search::{SearchBox, SearchEvent};
use super::shell::{Selection, Shell, SidebarContent};
use crate::frontend::chat_list::{ChatListItem, color_idx_of};
use crate::frontend::demo_fixtures::demo_chat_items;
use crate::frontend::i18n::{tr, tr_args, tr_n};
use crate::search::fold;

pub const ROW_HEIGHT: f32 = 56.0;
const DEMO_ARCHIVED_UNREAD: u32 = 3;
const AVATAR: f32 = 40.0;
const AVATAR_COLORS: [u32; 8] = [
    0x6bcbef, 0xe17ab0, 0x91ab01, 0xf05d4d, 0xffbc38, 0x8b7add, 0x02a698, 0xee6e51,
];
const FALLBACK_PAGE: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub text: Hsla,
    pub text_dim: Hsla,
    pub hover: Hsla,
    pub selected: Hsla,
    pub selected_border: Hsla,
    pub accent: Hsla,
    pub warning: Hsla,
    pub tick: Hsla,
    pub tick_read: Hsla,
}

fn rgb_hex(value: u32) -> Hsla {
    rgb(value).into()
}

fn rgba_hex(value: u32) -> Hsla {
    rgba(value).into()
}

impl Palette {
    pub fn new(dark: bool, glass: bool) -> Palette {
        let pick =
            |dark_glass: u32, light_glass: u32, dark_opaque: u32, light_opaque: u32| -> u32 {
                match (dark, glass) {
                    (true, true) => dark_glass,
                    (false, true) => light_glass,
                    (true, false) => dark_opaque,
                    (false, false) => light_opaque,
                }
            };
        Palette {
            text: rgb_hex(pick(0xe9edef, 0x0b141a, 0xe9edef, 0x111b21)),
            text_dim: rgb_hex(pick(0xb4c2ca, 0x43545e, 0x8696a0, 0x667781)),
            hover: rgba_hex(pick(0xffffff16, 0xffffff99, 0x202c33ff, 0xf5f6f6ff)),
            selected: rgba_hex(pick(0x00a88430, 0x00806522, 0x182f30ff, 0xe2f3e9ff)),
            selected_border: rgb_hex(if dark { 0x255044 } else { 0xa6d8bf }),
            accent: rgb_hex(if dark { 0x00a884 } else { 0x008069 }),
            warning: rgb_hex(0xd99028),
            tick: rgb_hex(pick(0xd6efe8, 0x3d5f4f, 0x99beb5, 0x587a68)),
            tick_read: rgb_hex(0x53bdeb),
        }
    }
}

pub fn avatar_color(color_idx: usize) -> Hsla {
    rgb_hex(AVATAR_COLORS[color_idx % AVATAR_COLORS.len()])
}

pub fn accessible_label(item: &ChatListItem) -> String {
    let unread = if item.unread > 0 {
        tr_n("accessibility.unread.one", i64::from(item.unread))
    } else {
        String::new()
    };
    let activity = if item.typing {
        tr("presence.typing")
    } else {
        item.preview.clone()
    };
    tr_args(
        "accessibility.chat_row",
        &[
            item.title.as_str(),
            unread.as_str(),
            activity.as_str(),
            item.time_label.as_str(),
        ],
    )
}

pub fn navigate(current: Option<usize>, key: &str, len: usize, page: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let last = len - 1;
    let page = page.max(1);
    match key {
        "down" => Some(current.map_or(0, |c| (c + 1).min(last))),
        "up" => Some(current.map_or(0, |c| c.saturating_sub(1))),
        "home" => Some(0),
        "end" => Some(last),
        "pagedown" => Some(current.map_or(0, |c| (c + page).min(last))),
        "pageup" => Some(current.map_or(0, |c| c.saturating_sub(page))),
        _ => None,
    }
}

pub fn synthetic_items(base: &[ChatListItem], count: usize) -> Vec<ChatListItem> {
    if base.is_empty() {
        return Vec::new();
    }
    (0..count)
        .map(|i| {
            let mut item = base[i % base.len()].clone();
            let lap = i / base.len();
            if lap > 0 {
                item.id = format!("{}-{lap}", item.id);
                item.title = format!("{} {lap}", item.title);
                item.color_idx = color_idx_of(&item.id);
                item.pinned = false;
            }
            item
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatTab {
    All,
    Unread,
    Favorites,
    Groups,
    Archived,
}

impl ChatTab {
    const CHIPS: [ChatTab; 5] = [
        ChatTab::All,
        ChatTab::Unread,
        ChatTab::Favorites,
        ChatTab::Groups,
        ChatTab::Archived,
    ];

    fn key(self) -> &'static str {
        match self {
            ChatTab::All => "chat.filter.all",
            ChatTab::Unread => "chat.filter.unread",
            ChatTab::Favorites => "chat.filter.favorites",
            ChatTab::Groups => "chat.filter.groups",
            ChatTab::Archived => "chat.filter.archived",
        }
    }

    // Mirrors `bridge::chats::visible_chats`: the archive is its own view, and
    // outside it archived chats stay hidden unless a search is running.
    fn keeps(self, item: &ChatListItem, searching: bool) -> bool {
        if self == ChatTab::Archived {
            return item.archived;
        }
        if item.archived && !searching {
            return false;
        }
        match self {
            ChatTab::All => true,
            ChatTab::Unread => item.unread > 0,
            ChatTab::Favorites => item.favorite,
            ChatTab::Groups => item.is_group,
            ChatTab::Archived => false,
        }
    }
}

// Rows that pass the tab and the search text. The query and the title are both
// passed through `crate::search::fold` (lowercase, accents folded), the same
// normalization `bridge::chats::visible_chats` uses.
fn visible_indices(items: &[ChatListItem], tab: ChatTab, query: &str) -> Vec<usize> {
    let query = fold(query.trim());
    let searching = !query.is_empty();
    items
        .iter()
        .enumerate()
        .filter(|(_, item)| tab.keeps(item, searching))
        .filter(|(_, item)| !searching || fold(&item.title).contains(&query))
        .map(|(ix, _)| ix)
        .collect()
}

struct State {
    items: Rc<Vec<ChatListItem>>,
    selected: Option<usize>,
    active: Option<usize>,
    tab: ChatTab,
    query: String,
    archived_unread: u32,
}

pub struct ChatList {
    state: Rc<RefCell<State>>,
    scroll: UniformListScrollHandle,
    focus: Option<FocusHandle>,
    search: Option<Entity<SearchBox>>,
    chips_scroll: ScrollHandle,
    glass: bool,
    perf: Option<perf::Config>,
    recorder: perf::Recorder,
}

impl ChatList {
    pub fn new(items: Vec<ChatListItem>, glass: bool) -> ChatList {
        ChatList {
            state: Rc::new(RefCell::new(State {
                items: Rc::new(items),
                selected: None,
                active: None,
                tab: ChatTab::All,
                query: String::new(),
                archived_unread: 0,
            })),
            scroll: UniformListScrollHandle::new(),
            focus: None,
            search: None,
            chips_scroll: ScrollHandle::new(),
            glass,
            perf: perf::Config::from_env(),
            recorder: perf::Recorder::default(),
        }
    }

    pub fn demo(en: bool, glass: bool) -> ChatList {
        let started = Instant::now();
        let base = demo_chat_items(en);
        let items = match perf::chats_from_env() {
            Some(count) => synthetic_items(&base, count),
            None => base,
        };
        let list = ChatList::new(items, glass);
        // Slint demo fixture (`src/demo/data.rs:958`): archived-unread-count = 3
        // although no archived chat is listed. Count only, no invented chats.
        // The Unread chip is derived from the rows (3 unread chats); Slint
        // hardcodes chats-unread-count = 4 at `src/demo/data.rs:957`, a known
        // divergence kept out of this file.
        list.state.borrow_mut().archived_unread = DEMO_ARCHIVED_UNREAD;
        list.recorder.note_vm_build(started.elapsed(), list.len());
        list
    }

    /// Ctrl+F: focuses the sidebar search field. No-op until the first render
    /// has created it. The host (shell/app) owns the shortcut and calls this.
    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Shell>) {
        if let Some(search) = self.search.clone() {
            search.update(cx, |search, cx| search.focus(window, cx));
        }
    }

    /// Unread count shown on the archive row. Real sources would set this from
    /// the archived chats; the demo fixture sets it in `ChatList::demo`.
    pub fn set_archived_unread(&mut self, count: u32) {
        self.state.borrow_mut().archived_unread = count;
    }

    pub fn len(&self) -> usize {
        self.state.borrow().items.len()
    }


    pub fn selected_id(&self) -> Option<String> {
        let state = self.state.borrow();
        state
            .selected
            .and_then(|ix| state.items.get(ix))
            .map(|item| item.id.clone())
    }

    fn page_size(&self) -> usize {
        let height = f32::from(self.scroll.0.borrow().base_handle.bounds().size.height);
        if height > 0.0 {
            ((height / ROW_HEIGHT) as usize).max(1)
        } else {
            FALLBACK_PAGE
        }
    }
}

pub fn demo_sidebar(en: bool, glass: bool) -> Box<dyn SidebarContent> {
    Box::new(ChatList::demo(en, glass))
}

fn selection_of(item: &ChatListItem) -> Selection {
    Selection {
        chat_id: Some(item.id.clone()),
        title: Some(item.title.clone()),
        subtitle: None,
    }
}

impl SidebarContent for ChatList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
        let started = Instant::now();
        let focus = self.focus.get_or_insert_with(|| cx.focus_handle()).clone();
        let search = match self.search.clone() {
            Some(search) => search,
            None => {
                let state = self.state.clone();
                let shell = cx.entity();
                let search = cx.new(|cx| {
                    SearchBox::new(
                        window,
                        cx,
                        Rc::new(move |event: SearchEvent, cx: &mut App| {
                            if let SearchEvent::Changed(text) = event {
                                state.borrow_mut().query = text;
                                shell.update(cx, |_, cx| cx.notify());
                            }
                        }),
                    )
                });
                self.search = Some(search.clone());
                search
            }
        };
        let (items, selected, active, tab, query, archived_unread) = {
            let state = self.state.borrow();
            (
                state.items.clone(),
                state.selected,
                state.active,
                state.tab,
                state.query.clone(),
                state.archived_unread,
            )
        };
        let searching = !query.trim().is_empty();
        let visible = Rc::new(visible_indices(&items, tab, &query));
        let no_results = searching && visible.is_empty();
        let count = visible.len();
        // Same rule as `Store::sidebar_unread_counts`: chats with unread
        // messages, counted from the rows so chip and filter always agree.
        let unread_count = items.iter().filter(|item| item.unread > 0).count();

        if let Some(config) = self.perf.take() {
            let scroll = self.scroll.clone();
            perf::start(
                config,
                self.recorder.clone(),
                count,
                window,
                cx,
                move |step, _, _| {
                    let handle = scroll.0.borrow().base_handle.clone();
                    let viewport = f32::from(handle.bounds().size.height);
                    let travel = count as f32 * ROW_HEIGHT - viewport;
                    if travel > 0.0 {
                        let y = (step as f32 * 6.0) % travel;
                        handle.set_offset(point(px(0.0), px(-y)));
                    }
                },
            );
        }

        let palette = Palette::new(cx.theme().is_dark(), self.glass);
        let focused = focus.is_focused(window);
        let entity = cx.entity();
        let recorder = self.recorder.clone();
        let row_focus = focus.clone();
        let row_entity = entity.clone();
        let rows_visible = visible.clone();

        let list = uniform_list(
            "chat-list",
            count,
            move |range: Range<usize>, _window, _cx| {
                let built = Instant::now();
                let rows: Vec<Stateful<Div>> = range
                    .filter_map(|pos| {
                        let ix = *rows_visible.get(pos)?;
                        let item = items.get(ix)?;
                        Some(row(
                            ix,
                            pos,
                            item,
                            selected == Some(ix),
                            focused && active == Some(ix),
                            count,
                            palette,
                            &row_focus,
                            &row_entity,
                        ))
                    })
                    .collect();
                recorder.note_rows(rows.len(), built.elapsed());
                rows
            },
        )
        .track_scroll(&self.scroll)
        .size_full();

        let state = self.state.clone();
        let scroll = self.scroll.clone();
        let page = self.page_size();
        let key_entity = entity;
        let key_visible = visible.clone();

        let empty_state = no_results.then(|| {
            div()
                .flex_none()
                .px(px(16.))
                .py(px(12.))
                .text_size(px(13.))
                .text_color(palette.text_dim)
                .child(tr("chat.search.no_chats"))
        });

        let chips_strip = self.chips_scroll.clone();
        let chips_state = self.state.clone();
        let chips_scroll = self.scroll.clone();
        let header = v_flex()
            .flex_none()
            .child(
                div()
                    .h(px(56.))
                    .px(px(16.))
                    .flex()
                    .items_center()
                    .text_size(px(21.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(palette.text)
                    .child(tr("navigation.chats")),
            )
            .child(
                div()
                    .w_full()
                    .h(px(40.))
                    .relative()
                    .child(
                        h_flex()
                            .id("chat-filter-strip")
                            .size_full()
                            .px(px(14.))
                            .gap(px(5.))
                            .items_center()
                            .overflow_x_scroll()
                            .track_scroll(&chips_strip)
                            .children(ChatTab::CHIPS.map(|chip_tab| {
                                let chip_count = if chip_tab == ChatTab::Unread { unread_count } else { 0 };
                                filter_chip(
                                    chip_tab,
                                    tab == chip_tab,
                                    chip_count,
                                    palette,
                                    chips_state.clone(),
                                    chips_scroll.clone(),
                                    key_entity.clone(),
                                )
                            })),
                    )
                    .child(ScrollableMask::vertical_wheel(&chips_strip).id("chat-filter-strip-wheel")),
            )
            .child(search.clone())
            .children(empty_state)
            .when(!searching, |d| {
                d.child(archive_row(
                    tab,
                    archived_unread,
                    palette,
                    chips_state.clone(),
                    chips_scroll.clone(),
                    key_entity.clone(),
                ))
            });

        let search_for_keys = search.clone();
        let element = div()
            .id("chat-list-root")
            .role(Role::List)
            .aria_label(tr("accessibility.conversations"))
            .key_context("ChatList")
            .track_focus(&focus)
            .tab_stop(true)
            .size_full()
            .min_h_0()
            .on_key_down(move |event, window, cx| {
                let modifiers = event.keystroke.modifiers;
                if modifiers.control && event.keystroke.key == "f" {
                    search_for_keys.update(cx, |search, cx| search.focus(window, cx));
                    cx.stop_propagation();
                    return;
                }
                if modifiers.control || modifiers.alt || modifiers.platform {
                    return;
                }
                let key = event.keystroke.key.as_str();
                let (len, current) = {
                    let state = state.borrow();
                    let cursor = state.active.or(state.selected);
                    let pos = cursor.and_then(|ix| key_visible.iter().position(|&v| v == ix));
                    (key_visible.len(), pos)
                };
                if matches!(key, "enter" | "space") {
                    if let Some(ix) = current.and_then(|pos| key_visible.get(pos).copied()) {
                        key_entity.update(cx, |shell, cx| shell.select_index(ix, cx));
                        cx.stop_propagation();
                    }
                    return;
                }
                if let Some(next) = navigate(current, key, len, page) {
                    state.borrow_mut().active = key_visible.get(next).copied();
                    scroll.scroll_to_item(next, ScrollStrategy::Nearest);
                    key_entity.update(cx, |_, cx| cx.notify());
                    cx.stop_propagation();
                }
            })
            .child(
                v_flex()
                    .size_full()
                    .min_h_0()
                    .child(header)
                    .child(div().flex_1().min_h_0().w_full().child(list)),
            )
            .into_any_element();

        self.recorder.note_render(started.elapsed());
        element
    }

    fn chat_ids(&self) -> Vec<String> {
        self.state
            .borrow()
            .items
            .iter()
            .map(|item| item.id.clone())
            .collect()
    }

    fn set_chats(&mut self, items: Vec<ChatListItem>) {
        let mut state = self.state.borrow_mut();
        if state.items.as_slice() == items.as_slice() {
            return;
        }
        let remap = |cursor: Option<usize>| {
            cursor
                .and_then(|ix| state.items.get(ix))
                .and_then(|old| items.iter().position(|item| item.id == old.id))
        };
        let (selected, active) = (remap(state.selected), remap(state.active));
        state.selected = selected;
        state.active = active;
        state.items = Rc::new(items);
    }

    fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Shell>) {
        ChatList::focus_search(self, window, cx);
    }

    fn set_view_filter(&mut self, group_only: bool) {
        let tab = if group_only { ChatTab::Groups } else { ChatTab::All };
        let mut state = self.state.borrow_mut();
        state.tab = tab;
        self.scroll.0.borrow().base_handle.set_offset(point(px(0.0), px(0.0)));
    }

    fn reset_search(&mut self, window: &mut Window, cx: &mut Context<Shell>) {
        self.state.borrow_mut().query.clear();
        if let Some(search) = self.search.clone() {
            search.update(cx, |search, cx| {
                search.clear(window, cx);
                search.focus(window, cx);
            });
        }
    }

    fn clear_selection(&mut self) {
        let mut state = self.state.borrow_mut();
        state.selected = None;
        state.active = None;
    }

    fn select_index(&mut self, index: usize) -> Option<Selection> {
        let selection = {
            let mut state = self.state.borrow_mut();
            let selection = selection_of(state.items.get(index)?);
            state.selected = Some(index);
            state.active = Some(index);
            selection
        };
        let (items, tab, query) = {
            let state = self.state.borrow();
            (state.items.clone(), state.tab, state.query.clone())
        };
        if let Some(pos) = visible_indices(&items, tab, &query).iter().position(|&ix| ix == index) {
            self.scroll.scroll_to_item(pos, ScrollStrategy::Nearest);
        }
        Some(selection)
    }
}

// The Slint archive row (`app-window.slint:1844`): hidden while a search runs,
// toggles the Archived view, badge = unread count of the archive.
fn archive_row(
    tab: ChatTab,
    count: u32,
    p: Palette,
    state: Rc<RefCell<State>>,
    scroll: UniformListScrollHandle,
    shell: Entity<Shell>,
) -> Stateful<Div> {
    let active = tab == ChatTab::Archived;
    let label = tr(ChatTab::Archived.key());
    div()
        .id("chat-archive-row")
        .role(Role::Button)
        .aria_label(label.clone())
        .aria_selected(active)
        .h(px(48.))
        .w_full()
        .px(px(24.))
        .flex()
        .items_center()
        .gap(px(24.))
        .when(active, |d| d.bg(p.selected))
        .when(!active, |d| d.hover(move |s| s.bg(p.hover)))
        .cursor_pointer()
        .on_click(move |_, _, cx| {
            let mut s = state.borrow_mut();
            s.tab = if s.tab == ChatTab::Archived { ChatTab::All } else { ChatTab::Archived };
            drop(s);
            scroll.0.borrow().base_handle.set_offset(point(px(0.0), px(0.0)));
            shell.update(cx, |_, cx| cx.notify());
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(14.))
                .text_color(p.text)
                .child(label),
        )
        .when(count > 0, |d| {
            d.child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.accent)
                    .child(count.to_string()),
            )
        })
}

fn filter_chip(
    tab: ChatTab,
    active: bool,
    count: usize,
    p: Palette,
    state: Rc<RefCell<State>>,
    scroll: UniformListScrollHandle,
    shell: Entity<Shell>,
) -> Stateful<Div> {
    let label = tr(tab.key());
    let ink = if active { p.accent } else { p.text_dim };
    div()
        .id(("chat-filter", tab as usize))
        .role(Role::Tab)
        .aria_label(label.clone())
        .aria_selected(active)
        .h(px(28.))
        .px(px(11.))
        .flex()
        .items_center()
        .gap(px(5.))
        .rounded(px(14.))
        .border_1()
        .border_color(if active { p.selected_border } else { transparent_black() })
        .when(active, |d| d.bg(p.selected))
        .when(!active, |d| d.hover(move |s| s.bg(p.hover)))
        .cursor_pointer()
        .on_click(move |_, _, cx| {
            state.borrow_mut().tab = tab;
            scroll.0.borrow().base_handle.set_offset(point(px(0.0), px(0.0)));
            shell.update(cx, |_, cx| cx.notify());
        })
        .child(
            div()
                .text_size(px(11.))
                .text_color(ink)
                .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                .child(label),
        )
        .when(count > 0, |d| {
            d.child(
                div()
                    .text_size(px(11.))
                    .text_color(ink)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(count.to_string()),
            )
        })
}

#[allow(clippy::too_many_arguments)]
fn row(
    ix: usize,
    pos: usize,
    item: &ChatListItem,
    selected: bool,
    key_active: bool,
    count: usize,
    p: Palette,
    focus: &FocusHandle,
    shell: &Entity<Shell>,
) -> Stateful<Div> {
    let bold = selected || item.unread > 0;
    let border = if selected {
        p.selected_border
    } else if key_active {
        p.accent
    } else {
        transparent_black()
    };
    let click_focus = focus.clone();
    let click_shell = shell.clone();

    let top = h_flex()
        .gap(px(6.0))
        .items_center()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(14.0))
                .text_color(p.text)
                .font_weight(if bold {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .child(item.title.clone()),
        )
        .child(
            div()
                .flex_none()
                .text_size(px(11.0))
                .text_color(if item.unread > 0 {
                    p.accent
                } else {
                    p.text_dim
                })
                .child(item.time_label.clone()),
        );

    let preview_color = if item.draft {
        p.warning
    } else if item.typing {
        p.accent
    } else {
        p.text_dim
    };
    let bottom = h_flex()
        .gap(px(6.0))
        .items_center()
        .when(!item.ticks.is_empty(), |d| {
            d.child(ticks(&item.ticks, item.ticks_blue, p))
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(13.0))
                .text_color(preview_color)
                .child(item.preview.clone()),
        )
        .when(item.muted, |d| {
            d.child(glyph(IconName::BellOff, 14.0, p.text_dim))
        })
        .when(item.pinned, |d| {
            d.child(glyph(IconName::Pin, 14.0, p.text_dim))
        })
        .when(item.mentioned, |d| {
            d.child(glyph(IconName::AtSign, 15.0, p.accent))
        })
        .when(item.unread > 0, |d| d.child(badge(item.unread, p)));

    let inner = h_flex()
        .size_full()
        .items_center()
        .pl(px(14.0))
        .pr(px(18.0))
        .gap(px(13.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(border)
        .when(selected, |d| d.bg(p.selected))
        .when(!selected, |d| d.hover(move |s| s.bg(p.hover)))
        .child(avatar(item))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(4.0))
                .child(top)
                .child(bottom),
        );

    div()
        .id(("chat", ix))
        .role(Role::ListItem)
        .aria_label(accessible_label(item))
        .aria_selected(selected)
        .aria_position_in_set(pos + 1)
        .aria_size_of_set(count)
        .h(px(ROW_HEIGHT))
        .w_full()
        .px(px(4.0))
        .py(px(1.0))
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            click_focus.focus(window, cx);
            click_shell.update(cx, |shell, cx| shell.select_index(ix, cx));
        })
        .child(inner)
}

fn avatar(item: &ChatListItem) -> Div {
    div()
        .flex_none()
        .size(px(AVATAR))
        .rounded_full()
        .bg(avatar_color(item.color_idx))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(AVATAR * 0.4))
        .text_color(white())
        .child(item.avatar_initial.clone())
}

fn glyph(name: IconName, size: f32, color: Hsla) -> Icon {
    Icon::new(name).size(px(size)).text_color(color)
}

fn ticks(kind: &str, read: bool, p: Palette) -> Icon {
    let color = if read { p.tick_read } else { p.tick };
    let name = match kind {
        "pending" => IconName::Clock,
        "✓✓" => IconName::CheckCheck,
        _ => IconName::Check,
    };
    glyph(name, 14.0, color)
}

fn badge(unread: u32, p: Palette) -> Div {
    div()
        .flex_none()
        .min_w(px(20.0))
        .h(px(20.0))
        .px(px(6.0))
        .rounded_full()
        .bg(p.accent)
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(11.0))
        .font_weight(FontWeight::BOLD)
        .text_color(white())
        .child(unread.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str) -> ChatListItem {
        ChatListItem {
            id: id.into(),
            title: id.into(),
            ..Default::default()
        }
    }

    #[test]
    fn navigation_clamps_at_both_ends() {
        assert_eq!(navigate(None, "down", 5, 3), Some(0));
        assert_eq!(navigate(Some(4), "down", 5, 3), Some(4));
        assert_eq!(navigate(Some(0), "up", 5, 3), Some(0));
        assert_eq!(navigate(Some(2), "up", 5, 3), Some(1));
        assert_eq!(navigate(Some(1), "pagedown", 5, 3), Some(4));
        assert_eq!(navigate(Some(3), "pageup", 5, 3), Some(0));
        assert_eq!(navigate(Some(2), "home", 5, 3), Some(0));
        assert_eq!(navigate(Some(2), "end", 5, 3), Some(4));
        assert_eq!(navigate(Some(2), "a", 5, 3), None);
        assert_eq!(navigate(None, "down", 0, 3), None);
    }

    #[test]
    fn synthetic_items_keep_order_and_unique_ids() {
        let base = vec![item("a"), item("b"), item("c")];
        let list = synthetic_items(&base, 8);
        assert_eq!(list.len(), 8);
        assert_eq!(&list[..3], &base[..]);
        let mut ids: Vec<&str> = list.iter().map(|i| i.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 8);
        assert!(synthetic_items(&[], 5).is_empty());
    }

    #[test]
    fn selecting_updates_selection_and_active() {
        let mut list = ChatList::new(vec![item("a"), item("b")], false);
        assert_eq!(list.chat_ids(), vec!["a".to_string(), "b".to_string()]);
        let selection = list.select_index(1).expect("row exists");
        assert_eq!(selection.chat_id.as_deref(), Some("b"));
        assert_eq!(selection.title.as_deref(), Some("b"));
        assert_eq!(list.selected_id().as_deref(), Some("b"));
        assert_eq!(list.state.borrow().active, Some(1));
        assert!(list.select_index(2).is_none());
        assert_eq!(list.selected_id().as_deref(), Some("b"));
    }

    #[test]
    fn avatar_palette_wraps_like_slint() {
        assert_eq!(avatar_color(0), rgb_hex(0x6bcbef));
        assert_eq!(avatar_color(7), rgb_hex(0xee6e51));
        assert_eq!(avatar_color(8), avatar_color(0));
    }

    #[test]
    fn palette_differs_between_themes() {
        assert_ne!(Palette::new(true, false), Palette::new(false, false));
        assert_ne!(
            Palette::new(true, true).hover,
            Palette::new(true, false).hover
        );
    }

    #[test]
    fn accessible_label_reports_unread_preview_and_time() {
        let _guard = crate::i18n::LOCALE_TEST_LOCK.lock().unwrap();
        crate::i18n::set_locale(crate::i18n::Locale::En);
        let mut chat = item("x");
        chat.title = "Helena".into();
        chat.preview = "see you".into();
        chat.time_label = "09:41".into();
        chat.unread = 2;
        let label = accessible_label(&chat);
        assert!(label.contains("Helena") && label.contains("see you") && label.contains("09:41"));
        assert!(label.contains("2 unread messages"), "{label}");
    }
}
