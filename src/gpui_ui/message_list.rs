#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use gpui_kit::component::{ActiveTheme, h_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::components::{ReactionBar, ReactionTrigger};
use super::message_parts::{
    AVATAR_SIZE, AudioControls, MessagePalette, ReplyPick, SELECT_COLUMN, avatar, day_pill, message_bubble,
    selection_mark, system_notice, unread_separator,
};
use crate::frontend::conversation::{MessageKind, MessagePayload, MessageVm, TimelineItem};
use crate::frontend::i18n::{tr, tr_args};

const OVERDRAW: f32 = 600.0;
const PAGE_FRACTION: f32 = 0.9;

#[derive(Clone, Debug, PartialEq)]
pub enum MessageListEvent {
    LoadOlder,
    Activate { id: String },
    ReplyRequested { id: String },
    ReplyOption { id: String, index: usize },
    AudioToggle { id: String },
    AudioSeek { id: String, fraction: f32 },
    AudioCycleRate,
    React { id: String, emoji: String },
    ContextMenu { id: String, position: Point<Pixels> },
    ActiveChanged { id: Option<String> },
    SelectionChanged { ids: Vec<String> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimelineChange {
    Unchanged,
    Prepended(usize),
    Appended(usize),
    Edited(Vec<usize>),
    Rebuilt,
}

pub fn diff_timeline(old: &[TimelineItem], new: &[TimelineItem]) -> TimelineChange {
    if old == new {
        return TimelineChange::Unchanged;
    }
    if old.is_empty() || new.is_empty() {
        return TimelineChange::Rebuilt;
    }
    if new.len() > old.len() {
        let added = new.len() - old.len();
        if new[added..] == *old {
            return TimelineChange::Prepended(added);
        }
        if new[..old.len()] == *old {
            return TimelineChange::Appended(added);
        }
    }
    if new.len() == old.len() && old.iter().zip(new).all(|(a, b)| a.id() == b.id()) {
        let changed = old
            .iter()
            .zip(new)
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .map(|(ix, _)| ix)
            .collect();
        return TimelineChange::Edited(changed);
    }
    TimelineChange::Rebuilt
}

pub fn index_of_id(items: &[TimelineItem], id: &str) -> Option<usize> {
    items.iter().position(|item| item.id() == id)
}

pub fn step_message(items: &[TimelineItem], from: Option<usize>, forward: bool) -> Option<usize> {
    let is_message = |ix: &usize| matches!(items.get(*ix), Some(TimelineItem::Message(_)));
    match (from, forward) {
        (None, true) => (0..items.len()).find(is_message),
        (None, false) => (0..items.len()).rev().find(is_message),
        (Some(ix), true) => (ix + 1..items.len()).find(is_message),
        (Some(ix), false) => (0..ix).rev().find(is_message),
    }
}

pub fn message_at_or_after(items: &[TimelineItem], ix: usize) -> Option<usize> {
    let is_message = |i: &usize| matches!(items.get(*i), Some(TimelineItem::Message(_)));
    (ix..items.len())
        .find(is_message)
        .or_else(|| (0..ix.min(items.len())).rev().find(is_message))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavCommand {
    Prev,
    Next,
    PagePrev,
    PageNext,
    First,
    Last,
    Activate,
    Toggle,
    Escape,
    Menu,
}

pub fn nav_command(key: &str, modifiers: &Modifiers) -> Option<NavCommand> {
    if modifiers.control || modifiers.alt || modifiers.platform {
        return None;
    }
    Some(match (key, modifiers.shift) {
        ("up", false) => NavCommand::Prev,
        ("down", false) => NavCommand::Next,
        ("pageup", false) => NavCommand::PagePrev,
        ("pagedown", false) => NavCommand::PageNext,
        ("home", false) => NavCommand::First,
        ("end", false) => NavCommand::Last,
        ("enter", false) => NavCommand::Activate,
        ("space", false) => NavCommand::Toggle,
        ("escape", false) => NavCommand::Escape,
        ("f2", false) => NavCommand::Menu,
        ("f10", true) => NavCommand::Menu,
        _ => return None,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct MessageAnchor {
    pub id: String,
    pub offset_px: f32,
    pub fraction: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnchorSnapshot {
    pub id: String,
    pub offset_px: f32,
    pub top_px: Option<f32>,
    pub count: usize,
}

struct Shared {
    items: Rc<Vec<TimelineItem>>,
    ordinals: Rc<Vec<Option<usize>>>,
    message_count: usize,
    palette: MessagePalette,
    select_mode: bool,
    selected: HashSet<String>,
    active_id: Option<String>,
    focused: bool,
    unread_before: Option<String>,
    reaction_bar_id: Option<String>,
}

fn ordinals_of(items: &[TimelineItem]) -> (Vec<Option<usize>>, usize) {
    let mut n = 0;
    let ords = items
        .iter()
        .map(|item| match item {
            TimelineItem::Message(_) => {
                n += 1;
                Some(n)
            }
            TimelineItem::Day { .. } => None,
        })
        .collect();
    (ords, n)
}

pub struct MessageList {
    shared: Rc<RefCell<Shared>>,
    list: ListState,
    focus: FocusHandle,
    glass: bool,
    last_width: Pixels,
    last_anchor: Option<MessageAnchor>,
    rescale: Option<MessageAnchor>,
}

impl EventEmitter<MessageListEvent> for MessageList {}

impl MessageList {
    pub fn new(items: Vec<TimelineItem>, cx: &mut Context<Self>) -> Self {
        let (ordinals, message_count) = ordinals_of(&items);
        let active_id = step_message(&items, None, false).map(|ix| items[ix].id().to_string());
        let list = ListState::new(items.len(), ListAlignment::Bottom, px(OVERDRAW));
        let shared = Shared {
            items: Rc::new(items),
            ordinals: Rc::new(ordinals),
            message_count,
            palette: MessagePalette::new(cx.theme().is_dark(), false),
            select_mode: false,
            selected: HashSet::new(),
            active_id,
            focused: false,
            unread_before: None,
            reaction_bar_id: None,
        };
        Self {
            shared: Rc::new(RefCell::new(shared)),
            list,
            focus: cx.focus_handle(),
            glass: false,
            last_width: Pixels::ZERO,
            last_anchor: None,
            rescale: None,
        }
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    pub fn set_glass(&mut self, glass: bool, cx: &mut Context<Self>) {
        if self.glass != glass {
            self.glass = glass;
            cx.notify();
        }
    }

    pub fn replace_items(&mut self, items: Vec<TimelineItem>, cx: &mut Context<Self>) {
        let (ordinals, message_count) = ordinals_of(&items);
        let active_id = step_message(&items, None, false).map(|ix| items[ix].id().to_string());
        self.list.reset(items.len());
        {
            let mut s = self.shared.borrow_mut();
            s.items = Rc::new(items);
            s.ordinals = Rc::new(ordinals);
            s.message_count = message_count;
            s.selected.clear();
            s.select_mode = false;
            s.unread_before = None;
            s.active_id = active_id;
        }
        self.last_anchor = None;
        self.rescale = None;
        cx.notify();
    }

    pub fn set_items(&mut self, items: Vec<TimelineItem>, cx: &mut Context<Self>) {
        let old = self.shared.borrow().items.clone();
        let change = diff_timeline(&old, &items);
        let anchor = self.capture_anchor();
        let (ordinals, message_count) = ordinals_of(&items);
        let new_len = items.len();
        {
            let mut s = self.shared.borrow_mut();
            s.items = Rc::new(items);
            s.ordinals = Rc::new(ordinals);
            s.message_count = message_count;
            let items = s.items.clone();
            if let Some(id) = s.active_id.clone() {
                if index_of_id(&items, &id).is_none() {
                    s.active_id = step_message(&items, None, false).map(|ix| items[ix].id().to_string());
                }
            }
            s.selected.retain(|id| index_of_id(&items, id).is_some());
        }
        match change {
            TimelineChange::Unchanged => {}
            TimelineChange::Prepended(count) => self.list.splice(0..0, count),
            TimelineChange::Appended(count) => self.list.splice(new_len - count..new_len - count, count),
            TimelineChange::Edited(indices) => {
                for ix in indices {
                    self.list.remeasure_items(ix..ix + 1);
                }
            }
            TimelineChange::Rebuilt => {
                self.list.reset(new_len);
                self.restore_anchor(anchor.as_ref(), false);
            }
        }
        cx.notify();
    }

    pub fn set_unread_boundary(&mut self, message_id: Option<String>, cx: &mut Context<Self>) {
        let mut s = self.shared.borrow_mut();
        if s.unread_before != message_id {
            s.unread_before = message_id;
            drop(s);
            self.list.remeasure();
            cx.notify();
        }
    }

    pub fn set_select_mode(&mut self, on: bool, cx: &mut Context<Self>) {
        {
            let mut s = self.shared.borrow_mut();
            if s.select_mode == on {
                return;
            }
            s.select_mode = on;
            if !on {
                s.selected.clear();
            }
        }
        self.list.remeasure();
        self.emit_selection(cx);
        cx.notify();
    }

    pub fn toggle_selected(&mut self, id: &str, cx: &mut Context<Self>) {
        {
            let mut s = self.shared.borrow_mut();
            if !s.selected.remove(id) {
                s.selected.insert(id.to_string());
            }
        }
        self.emit_selection(cx);
        cx.notify();
    }

    pub fn scroll_to_end(&mut self, cx: &mut Context<Self>) {
        self.list.scroll_to_end();
        cx.notify();
    }

    pub fn scroll_to_message(&mut self, id: &str, cx: &mut Context<Self>) {
        let items = self.shared.borrow().items.clone();
        if let Some(ix) = index_of_id(&items, id) {
            self.list.scroll_to_reveal_item(ix);
            cx.notify();
        }
    }

    pub fn active_id(&self) -> Option<String> {
        self.shared.borrow().active_id.clone()
    }

    pub fn selected_ids(&self) -> Vec<String> {
        let s = self.shared.borrow();
        s.items
            .iter()
            .filter(|item| s.selected.contains(item.id()))
            .map(|item| item.id().to_string())
            .collect()
    }


    pub fn item_ids(&self) -> Vec<String> {
        self.shared.borrow().items.iter().map(|i| i.id().to_string()).collect()
    }

    pub fn visible_ids(&self) -> Vec<String> {
        let items = self.shared.borrow().items.clone();
        let viewport = self.list.viewport_bounds();
        let first = self.list.logical_scroll_top().item_ix;
        let mut out = Vec::new();
        for ix in first..items.len() {
            match self.list.bounds_for_item(ix) {
                Some(b) if b.top() < viewport.bottom() => out.push(items[ix].id().to_string()),
                _ => break,
            }
        }
        out
    }

    pub fn anchor_snapshot(&self) -> Option<AnchorSnapshot> {
        let items = self.shared.borrow().items.clone();
        let top = self.list.logical_scroll_top();
        let item = items.get(top.item_ix)?;
        Some(AnchorSnapshot {
            id: item.id().to_string(),
            offset_px: f32::from(top.offset_in_item),
            top_px: self.list.bounds_for_item(top.item_ix).map(|b| f32::from(b.top())),
            count: items.len(),
        })
    }


    fn capture_anchor(&self) -> Option<MessageAnchor> {
        let items = self.shared.borrow().items.clone();
        let top = self.list.logical_scroll_top();
        if top.item_ix >= items.len() {
            return None;
        }
        let offset = f32::from(top.offset_in_item);
        let height = self.list.bounds_for_item(top.item_ix).map(|b| f32::from(b.size.height));
        let fraction = height.filter(|h| *h > 0.0).map_or(0.0, |h| (offset / h).clamp(0.0, 1.0));
        match &items[top.item_ix] {
            TimelineItem::Message(m) => Some(MessageAnchor {
                id: m.id.clone(),
                offset_px: offset,
                fraction,
            }),
            TimelineItem::Day { .. } => message_at_or_after(&items, top.item_ix)
                .and_then(|ix| items.get(ix))
                .map(|item| MessageAnchor {
                    id: item.id().to_string(),
                    offset_px: 0.0,
                    fraction: 0.0,
                }),
        }
    }

    fn restore_anchor(&mut self, anchor: Option<&MessageAnchor>, rescale: bool) -> bool {
        let Some(anchor) = anchor else {
            return false;
        };
        let items = self.shared.borrow().items.clone();
        let Some(ix) = index_of_id(&items, &anchor.id) else {
            return false;
        };
        self.list.scroll_to(ListOffset {
            item_ix: ix,
            offset_in_item: px(anchor.offset_px),
        });
        self.rescale = rescale.then(|| anchor.clone());
        true
    }

    fn track_width(&mut self, cx: &mut Context<Self>) {
        let width = self.list.viewport_bounds().size.width;
        let resized = self.last_width != Pixels::ZERO && width != self.last_width;
        self.last_width = width;

        if let Some(pending) = self.rescale.take() {
            let items = self.shared.borrow().items.clone();
            if let Some(ix) = index_of_id(&items, &pending.id) {
                match self.list.bounds_for_item(ix) {
                    Some(b) => {
                        let target = pending.fraction * f32::from(b.size.height);
                        let current = f32::from(self.list.logical_scroll_top().offset_in_item);
                        if (target - current).abs() > 1.0 {
                            self.list.scroll_to(ListOffset {
                                item_ix: ix,
                                offset_in_item: px(target),
                            });
                        }
                    }
                    None => {
                        self.rescale = Some(pending);
                        cx.notify();
                    }
                }
            }
            return;
        }

        if resized {
            let anchor = self.last_anchor.take();
            if self.restore_anchor(anchor.as_ref(), true) {
                cx.notify();
            }
        } else {
            self.last_anchor = self.capture_anchor();
        }
    }


    fn emit_selection(&mut self, cx: &mut Context<Self>) {
        let ids = self.selected_ids();
        cx.emit(MessageListEvent::SelectionChanged { ids });
    }

    fn set_active(&mut self, id: Option<String>, reveal: bool, cx: &mut Context<Self>) {
        {
            let mut s = self.shared.borrow_mut();
            if s.active_id == id {
                return;
            }
            s.active_id = id.clone();
        }
        if reveal {
            if let Some(id) = &id {
                let items = self.shared.borrow().items.clone();
                if let Some(ix) = index_of_id(&items, id) {
                    self.list.scroll_to_reveal_item(ix);
                }
            }
        }
        cx.emit(MessageListEvent::ActiveChanged { id });
        cx.notify();
    }

    fn active_index(&self) -> Option<usize> {
        let s = self.shared.borrow();
        s.active_id.as_deref().and_then(|id| index_of_id(&s.items, id))
    }

    fn row_clicked(&mut self, id: &str, click_count: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        self.set_active(Some(id.to_string()), false, cx);
        if self.shared.borrow().select_mode {
            self.toggle_selected(id, cx);
        } else if click_count >= 2 {
            cx.emit(MessageListEvent::ReplyRequested { id: id.to_string() });
        } else {
            cx.emit(MessageListEvent::Activate { id: id.to_string() });
        }
    }

    fn react_trigger_clicked(&mut self, id: &str, cx: &mut Context<Self>) {
        {
            let mut s = self.shared.borrow_mut();
            s.reaction_bar_id = if s.reaction_bar_id.as_deref() == Some(id) {
                None
            } else {
                Some(id.to_string())
            };
        }
        cx.notify();
    }

    fn reaction_picked(&mut self, id: &str, emoji: &str, cx: &mut Context<Self>) {
        self.shared.borrow_mut().reaction_bar_id = None;
        cx.emit(MessageListEvent::React { id: id.to_string(), emoji: emoji.to_string() });
        cx.notify();
    }

    fn reply_option_picked(&mut self, id: &str, index: usize, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(MessageListEvent::ReplyOption { id: id.to_string(), index });
    }

    fn audio_toggled(&mut self, id: &str, cx: &mut Context<Self>) {
        cx.emit(MessageListEvent::AudioToggle { id: id.to_string() });
    }

    fn audio_seeked(&mut self, id: &str, fraction: f32, cx: &mut Context<Self>) {
        cx.emit(MessageListEvent::AudioSeek { id: id.to_string(), fraction });
    }

    fn audio_rate_cycled(&mut self, cx: &mut Context<Self>) {
        cx.emit(MessageListEvent::AudioCycleRate);
    }

    fn row_context_menu(&mut self, id: &str, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        self.set_active(Some(id.to_string()), false, cx);
        cx.emit(MessageListEvent::ContextMenu {
            id: id.to_string(),
            position,
        });
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(command) = nav_command(&event.keystroke.key, &event.keystroke.modifiers) else {
            return;
        };
        let items = self.shared.borrow().items.clone();
        let current = self.active_index();
        let page = f32::from(self.list.viewport_bounds().size.height) * PAGE_FRACTION;
        match command {
            NavCommand::Prev => match step_message(&items, current, false) {
                Some(ix) => self.set_active(Some(items[ix].id().to_string()), true, cx),
                None => cx.emit(MessageListEvent::LoadOlder),
            },
            NavCommand::Next => {
                if let Some(ix) = step_message(&items, current, true) {
                    self.set_active(Some(items[ix].id().to_string()), true, cx);
                }
            }
            NavCommand::PagePrev | NavCommand::PageNext => {
                let sign = if command == NavCommand::PagePrev { -1.0 } else { 1.0 };
                self.list.scroll_by(px(sign * page));
                let top = self.list.logical_scroll_top().item_ix;
                let ix = if command == NavCommand::PageNext && top >= items.len() {
                    step_message(&items, None, false)
                } else {
                    message_at_or_after(&items, top)
                };
                if let Some(ix) = ix {
                    self.set_active(Some(items[ix].id().to_string()), false, cx);
                }
                cx.notify();
            }
            NavCommand::First => {
                self.list.scroll_to(ListOffset::default());
                if let Some(ix) = step_message(&items, None, true) {
                    self.set_active(Some(items[ix].id().to_string()), false, cx);
                }
                cx.emit(MessageListEvent::LoadOlder);
                cx.notify();
            }
            NavCommand::Last => {
                self.list.scroll_to_end();
                if let Some(ix) = step_message(&items, None, false) {
                    self.set_active(Some(items[ix].id().to_string()), false, cx);
                }
                cx.notify();
            }
            NavCommand::Activate | NavCommand::Toggle | NavCommand::Menu => {
                let Some(id) = current.map(|ix| items[ix].id().to_string()) else {
                    return;
                };
                let select_mode = self.shared.borrow().select_mode;
                match command {
                    NavCommand::Menu => {
                        let position = self
                            .list
                            .bounds_for_item(current.unwrap_or_default())
                            .map(|b| b.center())
                            .unwrap_or_default();
                        cx.emit(MessageListEvent::ContextMenu { id, position });
                    }
                    NavCommand::Toggle if select_mode => self.toggle_selected(&id, cx),
                    NavCommand::Toggle | NavCommand::Activate => {
                        if select_mode {
                            self.toggle_selected(&id, cx);
                        } else {
                            cx.emit(MessageListEvent::Activate { id });
                        }
                    }
                    _ => {}
                }
            }
            NavCommand::Escape => {
                if self.shared.borrow().select_mode {
                    self.set_select_mode(false, cx);
                }
            }
        }
        let _ = window;
        cx.stop_propagation();
    }
}

pub fn accessible_label(vm: &MessageVm) -> String {
    if vm.kind() == MessageKind::System {
        return vm.plain_text();
    }
    if vm.flags.deleted {
        let who = if vm.from_me {
            tr("reactions.you")
        } else {
            vm.sender.as_ref().map(|s| s.name.clone()).unwrap_or_default()
        };
        return tr_args("accessibility.message", &[&who, &tr("msg.deleted"), &vm.time]);
    }
    vm.accessible_label()
}

struct RowEnv {
    palette: MessagePalette,
    select_mode: bool,
    focused: bool,
    message_count: usize,
    reaction_bar_open: bool,
}

fn render_row(
    ix: usize,
    item: &TimelineItem,
    ordinal: Option<usize>,
    selected: bool,
    active: bool,
    unread: bool,
    env: &RowEnv,
    view: &WeakEntity<MessageList>,
) -> AnyElement {
    let p = &env.palette;
    match item {
        TimelineItem::Day { id, label } => div()
            .id(SharedString::from(format!("row-{id}")))
            .role(Role::Heading)
            .aria_label(label.clone())
            .w_full()
            .flex()
            .justify_center()
            .pt(px(8.))
            .pb(px(4.))
            .child(day_pill(label, p))
            .into_any_element(),
        TimelineItem::Message(vm) => {
            let id = vm.id.clone();
            let group_indent = !vm.from_me && vm.sender.is_some() && vm.kind() != MessageKind::System;
            let top = if vm.flags.first_of_run { 10.0 } else { 3.0 };
            let is_system = vm.kind() == MessageKind::System;
            let click_view = view.clone();
            let menu_view = view.clone();
            let click_id = id.clone();
            let menu_id = id.clone();
            let pick_view = view.clone();
            let pick_id = id.clone();
            let reply_pick: Option<ReplyPick> = Some(Rc::new(move |index, window, cx| {
                pick_view
                    .update(cx, |this, cx| this.reply_option_picked(&pick_id, index, window, cx))
                    .ok();
            }));
            let audio_controls: Option<AudioControls> = matches!(vm.payload, MessagePayload::Audio(_)).then(|| {
                let toggle_view = view.clone();
                let toggle_id = id.clone();
                let seek_view = view.clone();
                let seek_id = id.clone();
                let rate_view = view.clone();
                AudioControls {
                    toggle: Rc::new(move |_, cx| {
                        toggle_view.update(cx, |this, cx| this.audio_toggled(&toggle_id, cx)).ok();
                    }),
                    seek: Rc::new(move |fraction, _, cx| {
                        seek_view.update(cx, |this, cx| this.audio_seeked(&seek_id, fraction, cx)).ok();
                    }),
                    cycle_rate: Rc::new(move |_, cx| {
                        rate_view.update(cx, |this, cx| this.audio_rate_cycled(cx)).ok();
                    }),
                }
            });
            let react_view = view.clone();
            let react_id = id.clone();
            let show_actions = !env.select_mode && !is_system && !vm.flags.deleted;

            let content = if is_system {
                div()
                    .flex_1()
                    .flex()
                    .justify_center()
                    .child(system_notice(&vm.plain_text(), p))
            } else {
                let bubble = message_bubble(vm, reply_pick.clone(), audio_controls, p);
                let actions = show_actions.then(|| {
                    ReactionTrigger::new(
                        SharedString::from(format!("react-trigger-{id}")),
                        tr("message.menu.react"),
                    )
                    .on_click(move |_, cx| {
                        react_view
                            .update(cx, |this, cx| this.react_trigger_clicked(&react_id, cx))
                            .ok();
                    })
                });
                let (leading, trailing) = if vm.from_me { (actions, None) } else { (None, actions) };
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .when(vm.from_me, |d| d.justify_end())
                    .children(leading)
                    .child(bubble)
                    .children(trailing)
                    .when(env.reaction_bar_open && show_actions, |d| {
                        d.child(
                            ReactionBar::new(SharedString::from(format!("reaction-bar-{id}")))
                                .on_react({
                                    let view = view.clone();
                                    let id = id.clone();
                                    move |emoji, _window, cx| {
                                        let emoji = emoji.to_string();
                                        view.update(cx, |this, cx| this.reaction_picked(&id, &emoji, cx))
                                            .ok();
                                    }
                                }),
                        )
                    })
            };

            let row = h_flex()
                .w_full()
                .px(px(12.))
                .pt(px(top))
                .pb(px(3.))
                .gap(px(8.))
                .items_start()
                .when(env.select_mode && !is_system, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .w(px(SELECT_COLUMN - 8.))
                            .h(px(AVATAR_SIZE))
                            .flex()
                            .items_center()
                            .child(selection_mark(selected, p)),
                    )
                })
                .when(group_indent, |d| {
                    d.child(match (&vm.sender, vm.flags.first_of_run) {
                        (Some(sender), true) => avatar(sender, p),
                        _ => div().flex_none().w(px(AVATAR_SIZE)),
                    })
                })
                .child(content);

            let mut wrapper = div()
                .id(SharedString::from(format!("row-{id}")))
                .role(Role::ListItem)
                .aria_label(accessible_label(vm))
                .aria_selected(selected)
                .aria_position_in_set(ordinal.unwrap_or(ix + 1))
                .aria_size_of_set(env.message_count)
                .w_full()
                .when(active && env.focused, |d| d.bg(p.selection.opacity(0.10)))
                .when(selected, |d| d.bg(p.selection.opacity(0.18)))
                .when(active, |d| d.aria_active_descendant())
                .on_click(move |event, window, cx| {
                    click_view
                        .update(cx, |this, cx| this.row_clicked(&click_id, event.click_count(), window, cx))
                        .ok();
                })
                .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                    let position = event.position;
                    menu_view
                        .update(cx, |this, cx| this.row_context_menu(&menu_id, position, window, cx))
                        .ok();
                });
            if unread {
                wrapper = wrapper.child(unread_separator(p));
            }
            wrapper.child(row).into_any_element()
        }
    }
}

impl Render for MessageList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.track_width(cx);
        let focused = self.focus.contains_focused(window, cx);
        {
            let mut s = self.shared.borrow_mut();
            s.palette = MessagePalette::new(cx.theme().is_dark(), self.glass);
            s.focused = focused;
        }

        let shared = self.shared.clone();
        let view = cx.weak_entity();
        let list = list(self.list.clone(), move |ix, _window, _cx| {
            let (items, ordinals, env, selected, active, unread) = {
                let s = shared.borrow();
                let Some(item) = s.items.get(ix) else {
                    return div().into_any_element();
                };
                let id = item.id();
                (
                    s.items.clone(),
                    s.ordinals.clone(),
                    RowEnv {
                        palette: s.palette,
                        select_mode: s.select_mode,
                        focused: s.focused,
                        message_count: s.message_count,
                        reaction_bar_open: s.reaction_bar_id.as_deref() == Some(item.id()),
                    },
                    s.selected.contains(id),
                    s.active_id.as_deref() == Some(id),
                    s.unread_before.as_deref() == Some(id),
                )
            };
            render_row(ix, &items[ix], ordinals[ix], selected, active, unread, &env, &view)
        })
        .size_full();

        div()
            .id("message-list")
            .role(Role::List)
            .aria_label(tr("accessibility.messages"))
            .key_context("MessageList")
            .track_focus(&self.focus)
            .tab_stop(true)
            .size_full()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.key_down(event, window, cx)))
            .child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontend::conversation::{
        DeliveryStatus, MessageFlags, MessagePayload, TextRun, timeline,
    };

    fn msg(id: &str, text: &str) -> MessageVm {
        MessageVm {
            id: id.to_string(),
            from_me: false,
            sender: None,
            show_sender: false,
            payload: MessagePayload::Text(vec![TextRun {
                text: text.to_string(),
                ..Default::default()
            }]),
            quote: None,
            time: "09:41".to_string(),
            timestamp: 0,
            day_label: String::new(),
            status: DeliveryStatus::None,
            reactions: None,
            flags: MessageFlags::default(),
        }
    }

    fn items(ids: &[&str]) -> Vec<TimelineItem> {
        ids.iter().map(|id| TimelineItem::Message(msg(id, id))).collect()
    }

    fn day(id: &str) -> TimelineItem {
        TimelineItem::Day {
            id: id.to_string(),
            label: id.to_string(),
        }
    }

    #[test]
    fn diff_detects_prepend_append_edit_and_rebuild() {
        let base = items(&["a", "b", "c"]);
        assert_eq!(diff_timeline(&base, &base), TimelineChange::Unchanged);
        assert_eq!(diff_timeline(&base, &items(&["x", "y", "a", "b", "c"])), TimelineChange::Prepended(2));
        assert_eq!(diff_timeline(&base, &items(&["a", "b", "c", "d"])), TimelineChange::Appended(1));
        let mut edited = base.clone();
        edited[1] = TimelineItem::Message(msg("b", "changed"));
        assert_eq!(diff_timeline(&base, &edited), TimelineChange::Edited(vec![1]));
        assert_eq!(diff_timeline(&base, &items(&["a", "c"])), TimelineChange::Rebuilt);
        assert_eq!(diff_timeline(&[], &base), TimelineChange::Rebuilt);
    }

    #[test]
    fn prepending_a_day_marker_falls_back_to_rebuild() {
        let old = timeline(vec![("Today".into(), msg("a", "a")), ("Today".into(), msg("b", "b"))]);
        let new = timeline(vec![
            ("Yesterday".into(), msg("z", "z")),
            ("Today".into(), msg("a", "a")),
            ("Today".into(), msg("b", "b")),
        ]);
        assert_eq!(diff_timeline(&old, &new), TimelineChange::Rebuilt);
        let anchor_ix = index_of_id(&new, "a").unwrap();
        assert_eq!(anchor_ix, 3);
    }

    #[test]
    fn stepping_skips_day_markers() {
        let list = vec![day("day:0"), items(&["a"]).remove(0), day("day:1"), items(&["b"]).remove(0)];
        assert_eq!(step_message(&list, None, true), Some(1));
        assert_eq!(step_message(&list, None, false), Some(3));
        assert_eq!(step_message(&list, Some(1), true), Some(3));
        assert_eq!(step_message(&list, Some(3), true), None);
        assert_eq!(step_message(&list, Some(3), false), Some(1));
        assert_eq!(step_message(&list, Some(1), false), None);
        assert_eq!(message_at_or_after(&list, 0), Some(1));
        assert_eq!(message_at_or_after(&list, 2), Some(3));
        assert_eq!(message_at_or_after(&list, 4), Some(3));
        assert_eq!(step_message(&[], None, true), None);
    }

    #[test]
    fn ordinals_count_only_messages() {
        let list = vec![day("day:0"), items(&["a"]).remove(0), items(&["b"]).remove(0)];
        let (ords, n) = ordinals_of(&list);
        assert_eq!(ords, vec![None, Some(1), Some(2)]);
        assert_eq!(n, 2);
    }

    #[test]
    fn keys_map_to_navigation_without_modifiers() {
        let none = Modifiers::default();
        assert_eq!(nav_command("up", &none), Some(NavCommand::Prev));
        assert_eq!(nav_command("pagedown", &none), Some(NavCommand::PageNext));
        assert_eq!(nav_command("space", &none), Some(NavCommand::Toggle));
        assert_eq!(nav_command("escape", &none), Some(NavCommand::Escape));
        assert_eq!(nav_command("x", &none), None);
        let ctrl = Modifiers {
            control: true,
            ..Default::default()
        };
        assert_eq!(nav_command("up", &ctrl), None);
        let shift = Modifiers {
            shift: true,
            ..Default::default()
        };
        assert_eq!(nav_command("f10", &shift), Some(NavCommand::Menu));
        assert_eq!(nav_command("f2", &none), Some(NavCommand::Menu));
        assert_eq!(nav_command("up", &shift), None);
    }

    #[test]
    fn deleted_and_system_labels_do_not_leak_the_body() {
        let mut deleted = msg("d", "secret body");
        deleted.flags.deleted = true;
        let label = accessible_label(&deleted);
        assert!(!label.contains("secret body"));
        assert!(label.contains("09:41"));
        let system = MessageVm {
            payload: MessagePayload::System("Alice joined".into()),
            ..msg("s", "")
        };
        assert_eq!(accessible_label(&system), "Alice joined");
    }
}
