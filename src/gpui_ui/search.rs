//! Search UI for the GPUI frontend: the sidebar search box and message-hit
//! results of `ui/components/app-window.slint`, and the `HitRow`
//! (`ui/components/rows/hit.slint`) that the in-chat search panel
//! (`chat_popovers.rs`) reuses.
//!
//! - [`HitRow`]: 68px result row (avatar, name, time, "sender: snippet").
//! - [`SearchBox`]: entity with the text field, search glyph and the Ctrl+F
//!   hint. It reports edits through a callback (Slint `search-changed`).
//! - [`SearchResults`]: entity with the "Messages" heading and the virtualized
//!   hit list (Slint `search-hits` + `open-hit(jid, id)`). The "Chats" heading
//!   that sits above the chat list is [`chats_heading`].
//!
//! Entities report through `Rc<dyn Fn(SearchEvent, &mut App)>` callbacks instead
//! of `EventEmitter` so the host never has to keep a `Subscription` alive.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::chat_list::navigate;
use super::components::Avatar;
use super::icons::AppIcon;
use super::theme::{self, Palette};
use crate::frontend::i18n::tr;

pub const HIT_ROW_HEIGHT: f32 = 68.0;
pub const HEADING_HEIGHT: f32 = 28.0;
pub const BOX_HEIGHT: f32 = 46.0;
const AVATAR: f32 = 40.0;

/// One search result (Slint `SearchHit`). `avatar` is `None` for the initials
/// disc (Slint `hasAvatar == false`). `face` is whose picture the row shows
/// (the author inside a chat).
#[derive(Clone)]
pub struct HitItem {
    pub jid: String,
    pub face: String,
    pub id: String,
    pub name: String,
    pub sender: String,
    pub snippet: String,
    pub time: String,
    pub avatar: Option<ImageSource>,
    pub initial: String,
    pub color_idx: usize,
}

impl HitItem {
    /// Stable row identity (Slint `row-id: hit.jid + ":" + hit.id`).
    pub fn key(&self) -> String {
        format!("{}:{}", self.jid, self.id)
    }

    /// Second line of the row: `sender: snippet`, or just the snippet.
    pub fn snippet_line(&self) -> String {
        if self.sender.is_empty() {
            self.snippet.clone()
        } else {
            format!("{}: {}", self.sender, self.snippet)
        }
    }

    /// Screen-reader text, same template as the Slint row.
    pub fn accessible_label(&self) -> String {
        format!("{}, {}, {}", self.name, self.snippet, self.time)
    }
}

/// What the search views report (Slint `search-changed(string)` and
/// `open-hit(string, string)`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchEvent {
    Changed(String),
    Open { jid: String, id: String },
}

pub type SearchHandler = Rc<dyn Fn(SearchEvent, &mut App)>;

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// Section title above a result list (accent, 13px bold, 28px tall).
pub fn heading(id: impl Into<ElementId>, text: impl Into<SharedString>, p: &Palette) -> Stateful<Div> {
    let text: SharedString = text.into();
    div()
        .id(id)
        .role(Role::Heading)
        .aria_label(text.clone())
        .flex_shrink_0()
        .h(px(HEADING_HEIGHT))
        .pl(px(16.))
        .flex()
        .items_center()
        .text_size(px(13.))
        .font_weight(FontWeight::BOLD)
        .text_color(p.accent)
        .child(text)
}

/// "Chats" heading shown above the chat list while a search is active
/// (`chat.search.chats_heading`).
pub fn chats_heading(cx: &App) -> Stateful<Div> {
    heading("search-chats-heading", tr("chat.search.chats_heading"), &theme::palette(cx))
}

/// A search result row (`rows/hit.slint`).
#[derive(IntoElement)]
pub struct HitRow {
    id: ElementId,
    hit: HitItem,
    active: bool,
    on_click: Option<ClickHandler>,
}

impl HitRow {
    pub fn new(id: impl Into<ElementId>, hit: HitItem) -> Self {
        Self { id: id.into(), hit, active: false, on_click: None }
    }

    /// Keyboard-active row (drawn with the focus ring).
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for HitRow {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let hit = self.hit;
        let label = hit.accessible_label();
        let active = self.active;

        let mut avatar = Avatar::new(px(AVATAR), hit.initial.clone(), hit.color_idx);
        if let Some(source) = hit.avatar.clone() {
            avatar = avatar.image(source);
        }

        let top = h_flex()
            .gap(px(6.))
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(14.))
                    .text_color(p.text)
                    .child(hit.name.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.))
                    .text_color(p.text_dim)
                    .child(hit.time.clone()),
            );

        let body = v_flex()
            .flex_1()
            .min_w_0()
            .justify_center()
            .gap(px(3.))
            .child(top)
            .child(
                div()
                    .truncate()
                    .text_size(px(13.))
                    .text_color(p.text_dim)
                    .child(hit.snippet_line()),
            );

        let mut row = h_flex()
            .id(self.id)
            .relative()
            .w_full()
            .h(px(HIT_ROW_HEIGHT))
            .flex_shrink_0()
            .items_center()
            .pl(px(13.))
            .pr(px(15.))
            .gap(px(13.))
            .cursor_pointer()
            .focusable()
            .role(Role::Button)
            .aria_label(label)
            .hover(move |s| s.bg(p.hover))
            .focus_visible(move |s| s.shadow(p.focus_ring()))
            .when(active, |d| d.bg(p.hover).shadow(p.focus_ring()))
            .child(avatar)
            .child(body)
            .child(
                div()
                    .absolute()
                    .left(px(66.))
                    .right_0()
                    .bottom_0()
                    .h(px(1.))
                    .bg(p.border),
            );

        if let Some(handler) = self.on_click {
            row = row.on_click(move |event, window, cx| handler(event, window, cx));
        }
        row
    }
}

/// Sidebar search field: search glyph, text input, `Ctrl F` hint. Accent border
/// while focused. Esc with text clears it (Slint `Esc` handler).
#[allow(dead_code)]
pub struct SearchBox {
    input: Entity<InputState>,
    on_event: SearchHandler,
    _subscription: Subscription,
}

#[allow(dead_code)]
impl SearchBox {
    pub fn new(window: &mut Window, cx: &mut Context<Self>, on_event: SearchHandler) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(tr("chat.search.placeholder")));
        let handler = on_event.clone();
        let subscription = cx.subscribe_in(&input, window, move |_this, state, event: &InputEvent, _window, cx| {
            if matches!(event, InputEvent::Change) {
                let text = state.read(cx).value().to_string();
                handler(SearchEvent::Changed(text), cx);
            }
        });
        Self { input, on_event, _subscription: subscription }
    }

    /// Ctrl+F: focus the field.
    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |state, cx| state.focus(window, cx));
    }

    pub fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    /// Empties the field without reporting the change. `set_value` emits no
    /// `InputEvent::Change`, and this does not call the host callback either,
    /// so it is safe from inside a host `update` (e.g. `Shell::set_view_filter`).
    /// Hosts that need the query cleared on their side must reset it themselves.
    pub fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |state, cx| state.set_value("", window, cx));
        cx.notify();
    }
}

fn key_cap(label: &'static str, width: f32, p: Palette) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(width))
        .h(px(22.))
        .rounded(px(5.))
        .bg(p.tile)
        .text_size(px(10.))
        .text_color(p.text_dim)
        .child(label)
}

impl Render for SearchBox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let focused = self.input.focus_handle(cx).contains_focused(window, cx);
        let border = if focused { p.accent } else { p.field_border };

        div()
            .id("sidebar-search")
            .flex_shrink_0()
            .h(px(BOX_HEIGHT))
            .px(px(14.))
            .flex()
            .items_center()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && !this.text(cx).is_empty() {
                    this.clear(window, cx);
                    let handler = this.on_event.clone();
                    cx.defer(move |cx| handler(SearchEvent::Changed(String::new()), cx));
                    cx.stop_propagation();
                }
            }))
            .child(
                h_flex()
                    .w_full()
                    .h(px(34.))
                    .rounded(px(10.))
                    .bg(p.field)
                    .border_1()
                    .border_color(border)
                    .pl(px(12.))
                    .pr(px(6.))
                    .gap(px(8.))
                    .items_center()
                    .child(AppIcon::Search.icon().with_size(px(16.)).text_color(p.icon))
                    .child(
                        div().flex_1().min_w_0().text_size(px(12.)).child(
                            Input::new(&self.input)
                                .appearance(false)
                                .bordered(false)
                                .focus_bordered(false)
                                .aria_label(tr("chat.search.placeholder")),
                        ),
                    )
                    .child(
                        h_flex()
                            .w(px(52.))
                            .flex_none()
                            .gap(px(4.))
                            .child(key_cap("Ctrl", 28., p))
                            .child(key_cap("F", 20., p)),
                    ),
            )
    }
}

/// "Messages" heading plus the virtualized hit list. Hidden (renders nothing)
/// while there are no hits. Arrow/Home/End/Page keys move the active row and
/// Enter/Space opens it.
#[allow(dead_code)]
pub struct SearchResults {
    hits: Rc<Vec<HitItem>>,
    active: Option<usize>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    on_event: SearchHandler,
}

#[allow(dead_code)]
impl SearchResults {
    pub fn new(cx: &mut Context<Self>, on_event: SearchHandler) -> Self {
        Self {
            hits: Rc::new(Vec::new()),
            active: None,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            on_event,
        }
    }

        pub fn set_hits(&mut self, hits: Vec<HitItem>, cx: &mut Context<Self>) {
        self.hits = Rc::new(hits);
        self.active = None;
        cx.notify();
    }

    pub fn len(&self) -> usize {
        self.hits.len()
    }

    pub fn is_empty(&self) -> bool {
        self.hits.is_empty()
    }

    fn page_size(&self) -> usize {
        let height = f32::from(self.scroll.0.borrow().base_handle.bounds().size.height);
        ((height / HIT_ROW_HEIGHT).floor() as usize).max(1)
    }
}

impl Render for SearchResults {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.hits.is_empty() {
            return div().id("search-results-empty").into_any_element();
        }
        let p = theme::palette(cx);
        let count = self.hits.len();
        let page = self.page_size();

        let list = uniform_list(
            "search-hits",
            count,
            cx.processor(move |this, range: Range<usize>, _window, _cx| {
                range
                    .filter_map(|ix| {
                        let hit = this.hits.get(ix)?.clone();
                        let handler = this.on_event.clone();
                        let (jid, id) = (hit.jid.clone(), hit.id.clone());
                        Some(
                            HitRow::new(("search-hit", ix), hit)
                                .active(this.active == Some(ix))
                                .on_click(move |_, _, cx| {
                                    handler(SearchEvent::Open { jid: jid.clone(), id: id.clone() }, cx)
                                }),
                        )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();

        v_flex()
            .id("search-results")
            .role(Role::List)
            .aria_label(tr("chat.search.messages_heading"))
            .key_context("SearchResults")
            .track_focus(&self.focus)
            .tab_stop(true)
            .size_full()
            .min_h_0()
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                let m = event.keystroke.modifiers;
                if m.control || m.alt || m.platform {
                    return;
                }
                let key = event.keystroke.key.as_str();
                if matches!(key, "enter" | "space") {
                    if let Some(hit) = this.active.and_then(|ix| this.hits.get(ix)) {
                        let handler = this.on_event.clone();
                        handler(SearchEvent::Open { jid: hit.jid.clone(), id: hit.id.clone() }, cx);
                        cx.stop_propagation();
                    }
                    return;
                }
                if let Some(next) = navigate(this.active, key, this.hits.len(), page) {
                    this.active = Some(next);
                    this.scroll.scroll_to_item(next, ScrollStrategy::Nearest);
                    cx.notify();
                    cx.stop_propagation();
                }
            }))
            .child(heading("search-messages-heading", tr("chat.search.messages_heading"), &p))
            .child(div().flex_1().min_h_0().child(list))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(sender: &str) -> HitItem {
        HitItem {
            jid: "a@s".into(),
            face: "a@s".into(),
            id: "m1".into(),
            name: "Ana".into(),
            sender: sender.into(),
            snippet: "hello".into(),
            time: "10:00".into(),
            avatar: None,
            initial: "A".into(),
            color_idx: 0,
        }
    }

    #[test]
    fn snippet_line_prefixes_the_sender() {
        assert_eq!(hit("").snippet_line(), "hello");
        assert_eq!(hit("Bia").snippet_line(), "Bia: hello");
    }

    #[test]
    fn key_and_label_follow_the_slint_templates() {
        assert_eq!(hit("").key(), "a@s:m1");
        assert_eq!(hit("").accessible_label(), "Ana, hello, 10:00");
    }
}
