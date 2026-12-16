//! Right-hand panels and the group/forward dialogs of the GPUI frontend.
//! Ports, one section each:
//! - `ui/components/info-panel.slint`   -> [`InfoPanel`]
//! - `ui/components/info-action.slint`  -> [`InfoAction`]
//! - `ui/components/rows/member.slint`  -> [`MemberRow`]
//! - `ui/components/starred-panel.slint` -> [`StarredPanel`]
//! - `ui/components/group-dialogs.slint` -> [`ShareDialog`], [`NewListDialog`],
//!   [`MemberPickDialog`], [`ForwardDialog`]
//!
//! Data comes from the toolkit-neutral view-models in `frontend::info`
//! (`InfoVm`, `InfoMemberVm`, `MediaCell`, `StarredVm`, `ShareHistoryVm`,
//! `NewListVm`, `MemberPickVm`, `ForwardVm`); all copy and accessible labels
//! come from their methods (catalog ids live there). Pictures are not part of the
//! view-models: the host passes an [`ImageLookup`] keyed by JID (avatars) or
//! media id (media grid). Every action is an event the host maps to the same
//! bridge call the Slint callback made; nothing here talks to the store.

use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::components::{Avatar, DialogButton, IconButton, Modal};
use super::icons::AppIcon;
use super::theme::{self, Color, Palette};
use crate::frontend::info::{
    ForwardRow, ForwardVm, InfoAction as InfoActionVm, InfoActionId, InfoMemberVm, InfoVm, MemberPickVm,
    NewListVm, PANEL_MAX_WIDTH, ShareHistoryVm, StarredItemVm, StarredVm, media_cell_size,
};

/// Picture for a JID (avatar) or a media id (info media grid); `None` shows the
/// initial / an empty tile, like Slint's `has-image: false` / `ready: false`.
pub type ImageLookup = Rc<dyn Fn(&str) -> Option<ImageSource>>;

pub const INFO_PANEL_WIDTH: f32 = PANEL_MAX_WIDTH;
pub const STARRED_PANEL_WIDTH: f32 = 380.0;
const SIDE_MARGIN: f32 = 8.0;
const SIDE_RADIUS: f32 = 18.0;
const HEADER_H: f32 = 56.0;
const MEDIA_GAP: f32 = 6.0;
const OPEN_MS: u64 = 180;
const STAR_GOLD: Color = Color(0xe5a5_2aff);
const FORWARD_ROW_H: f32 = 56.0;

/// `min(preferred, parent.width - 16px)` of the side panels.
pub fn side_panel_width(preferred: f32, window_width: f32) -> f32 {
    preferred.min(window_width - SIDE_MARGIN * 2.0).max(0.0)
}

/// `frontend::info` names icons by Tabler stem; unknown stems fall back to
/// the "more" glyph so a typo is visible instead of silently blank.
pub fn action_icon(stem: &str) -> AppIcon {
    AppIcon::from_tabler_name(stem).unwrap_or(AppIcon::DotsVertical)
}

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

fn divider(p: &Palette) -> Div {
    div().h(px(1.)).w_full().flex_shrink_0().bg(p.border)
}

fn side_border(p: &Palette) -> Color {
    if p.glass {
        p.glass_rim
    } else if p.dark {
        Color(0x1c30_38ff)
    } else {
        p.border
    }
}

fn side_background(p: &Palette, info: bool) -> Background {
    if p.glass {
        p.glass_fill_cover.into()
    } else if p.dark && info {
        linear_gradient(
            155.0,
            linear_color_stop(Color(0x0e1c_22ff).hsla(), 0.0),
            linear_color_stop(Color(0x0c17_1cff).hsla(), 1.0),
        )
    } else {
        p.panel.into()
    }
}

/// Scrim + right-anchored glass panel (`ModalLayer` + the panel `Rectangle`
/// of `info-panel.slint` / `starred-panel.slint`). Clicking the scrim or
/// pressing Esc calls `on_dismiss`; the panel swallows pointer events.
fn side_layer(
    id: &'static str,
    label: SharedString,
    width: f32,
    info_style: bool,
    focus: &FocusHandle,
    on_dismiss: Rc<dyn Fn(&mut Window, &mut App)>,
    p: Palette,
    content: impl IntoElement,
) -> impl IntoElement {
    let on_key = on_dismiss.clone();
    let on_scrim = on_dismiss;
    let border = if info_style { side_border(&p) } else if p.glass { p.glass_rim } else { p.border };
    let panel = div()
        .id(SharedString::from(format!("{id}-panel")))
        .absolute()
        .top(px(SIDE_MARGIN))
        .bottom(px(SIDE_MARGIN))
        .right(px(SIDE_MARGIN))
        .w(px(width))
        .flex()
        .flex_col()
        .rounded(px(SIDE_RADIUS))
        .border_1()
        .border_color(border)
        .overflow_hidden()
        .bg(side_background(&p, info_style))
        .when(p.glass, |d| {
            d.shadow(vec![BoxShadow::new(px(0.), px(0.), p.glass_shadow.hsla()).blur_radius(px(28.))])
        })
        .occlude()
        .on_click(|_, _, cx| cx.stop_propagation())
        .when(p.glass, |d| {
            d.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .rounded(px(SIDE_RADIUS))
                    .bg(p.glass_sheen()),
            )
        })
        .child(div().relative().flex().flex_col().size_full().min_h_0().child(content))
        .with_animation(
            SharedString::from(format!("{id}-open")),
            Animation::new(Duration::from_millis(OPEN_MS)).with_easing(ease_out_quint()),
            move |panel, progress| {
                panel
                    .opacity(progress)
                    .right(px(SIDE_MARGIN - (1.0 - progress) * width))
            },
        );

    div()
        .id(id)
        .track_focus(focus)
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .bg(p.scrim)
        .occlude()
        .role(Role::Dialog)
        .aria_label(label)
        .on_key_down(move |event, window, cx| {
            if event.keystroke.key == "escape" {
                on_key(window, cx);
                cx.stop_propagation();
            }
        })
        .on_click(move |_, window, cx| on_scrim(window, cx))
        .child(panel)
}

fn panel_header(
    p: &Palette,
    title: SharedString,
    close_label: SharedString,
    on_close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    div()
        .relative()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(8.))
        .h(px(HEADER_H))
        .pl(px(20.))
        .pr(px(12.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text)
                .child(title),
        )
        .child(
            IconButton::app_icon("panel-close", AppIcon::X, close_label)
                .size(px(32.))
                .icon_size(px(18.))
                .on_click(on_close),
        )
}

/// `rows/menu.slint` subset used by the info panel (icon, label, optional
/// chevron). Kept private: the shared `MenuRow` port is not in this module.
fn menu_row(
    id: impl Into<ElementId>,
    p: &Palette,
    icon: AppIcon,
    label: SharedString,
    submenu: bool,
    expanded: Option<bool>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let hover = p.hover;
    let ring = p.focus_ring();
    div()
        .id(id.into())
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(10.))
        .h(px(40.))
        .px(px(12.))
        .rounded(px(6.))
        .cursor_pointer()
        .focusable()
        .role(Role::Button)
        .aria_label(label.clone())
        .when_some(expanded, |d, open| d.aria_expanded(open))
        .hover(move |s| s.bg(hover))
        .focus_visible(move |s| s.shadow(ring.clone()))
        .child(icon.icon().with_size(px(18.)).text_color(p.icon))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(14.))
                .text_color(p.text)
                .child(label),
        )
        .when(submenu, |d| {
            d.child(AppIcon::ChevronRight.icon().with_size(px(14.)).text_color(p.text_dim))
        })
        .on_click(on_click)
}

fn search_field(p: &Palette, input: &Entity<InputState>, label: SharedString) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(10.))
        .h(px(38.))
        .px(px(14.))
        .rounded(px(19.))
        .bg(p.pill)
        .child(AppIcon::Search.icon().with_size(px(16.)).text_color(p.text_dim))
        .child(
            div()
                .id("search-field")
                .flex_1()
                .min_w_0()
                .aria_label(label)
                .child(Input::new(input).appearance(false)),
        )
}

fn dialog_title(p: &Palette, text: SharedString) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .text_size(px(17.))
        .font_weight(FontWeight::BOLD)
        .text_color(p.text)
        .child(text)
}

/// 62px tile with an icon over a small label; one of the four quick actions.
#[derive(IntoElement)]
pub struct InfoActionTile {
    id: ElementId,
    icon: AppIcon,
    label: SharedString,
    disabled: bool,
    on_click: Option<ClickHandler>,
}

impl InfoActionTile {
    pub fn new(id: impl Into<ElementId>, icon: AppIcon, label: impl Into<SharedString>) -> Self {
        Self { id: id.into(), icon, label: label.into(), disabled: false, on_click: None }
    }

    /// Tile for one `frontend::info::InfoAction` (icon by Tabler stem).
    pub fn from_vm(id: impl Into<ElementId>, action: &InfoActionVm) -> Self {
        Self::new(id, action_icon(action.icon), action.label.clone()).disabled(!action.enabled)
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for InfoActionTile {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let disabled = self.disabled;
        let selected = p.selected;
        let ring = p.focus_ring();
        let mut tile = div()
            .id(self.id)
            .flex()
            .flex_col()
            .items_center()
            .flex_1()
            .min_w_0()
            .h(px(62.))
            .pt(px(11.))
            .gap(px(6.))
            .rounded(px(12.))
            .bg(p.tile)
            .role(Role::Button)
            .aria_label(self.label.clone())
            .when(disabled, |d| d.opacity(0.4))
            .when(!disabled, |d| {
                d.cursor_pointer()
                    .focusable()
                    .hover(move |s| s.bg(selected))
                    .focus_visible(move |s| s.shadow(ring.clone()))
            })
            .child(self.icon.icon().with_size(px(20.)).text_color(p.icon))
            .child(
                div()
                    .w_full()
                    .h(px(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .truncate()
                    .text_size(px(11.))
                    .text_color(p.text_dim)
                    .child(self.label),
            );
        if !disabled && let Some(handler) = self.on_click {
            tile = tile.on_click(move |event, window, cx| handler(event, window, cx));
        }
        tile
    }
}

/// One row of a people list (member picker, group members, common groups).
#[derive(IntoElement)]
pub struct MemberRow {
    id: ElementId,
    item: InfoMemberVm,
    image: Option<ImageSource>,
    pickable: bool,
    compact: bool,
    on_click: Option<ClickHandler>,
}

impl MemberRow {
    pub fn new(id: impl Into<ElementId>, item: InfoMemberVm) -> Self {
        Self { id: id.into(), item, image: None, pickable: false, compact: false, on_click: None }
    }

    pub fn image(mut self, image: Option<ImageSource>) -> Self {
        self.image = image;
        self
    }

    pub fn pickable(mut self, pickable: bool) -> Self {
        self.pickable = pickable;
        self
    }

    pub fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for MemberRow {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let compact = self.compact;
        let item = self.item;
        let label = item.accessible_label();
        let hover = p.hover;
        let ring = p.focus_ring();
        let avatar_size = if compact { 34. } else { 36. };
        let mut avatar = Avatar::new(px(avatar_size), item.initial.clone(), item.color_idx);
        if let Some(src) = self.image {
            avatar = avatar.image(src);
        }

        let names = div()
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(2.))
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .truncate()
                    .text_size(px(if compact { 13. } else { 14. }))
                    .text_color(p.text)
                    .child(item.name.clone()),
            )
            .when(!item.number.is_empty(), |d| {
                d.child(
                    div()
                        .truncate()
                        .text_size(px(if compact { 11. } else { 12. }))
                        .text_color(p.text_dim)
                        .child(item.number.clone()),
                )
            });

        let admin = item.admin.then(|| {
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .h(px(20.))
                .px(px(6.))
                .rounded(px(if compact { 7. } else { 4. }))
                .when(!compact, |d| d.border_1().border_color(p.accent))
                .when(compact, |d| d.bg(p.tile))
                .text_size(px(10.))
                .text_color(if compact { p.text_dim } else { p.accent })
                .child(item.admin_label())
        });

        let check = self.pickable.then(|| {
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .size(px(20.))
                .rounded(px(4.))
                .border_2()
                .border_color(if item.checked { p.accent } else { p.text_dim })
                .when(item.checked, |d| {
                    d.bg(p.accent)
                        .child(AppIcon::Check.icon().with_size(px(14.)).text_color(Color::WHITE))
                })
        });

        let mut row = div()
            .id(self.id)
            .flex()
            .flex_shrink_0()
            .items_center()
            .h(px(if compact { 50. } else { 52. }))
            .pl(px(if compact { 4. } else { 10. }))
            .pr(px(if compact { 4. } else { 12. }))
            .gap(px(if compact { 10. } else { 12. }))
            .rounded(px(6.))
            .cursor_pointer()
            .focusable()
            .aria_label(label)
            .hover(move |s| s.bg(hover))
            .focus_visible(move |s| s.shadow(ring.clone()))
            .map(|d| {
                if self.pickable {
                    d.role(Role::CheckBox).aria_toggled(if item.checked {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                } else {
                    d.role(Role::Button)
                }
            })
            .child(avatar)
            .child(names)
            .children(admin)
            .children(check);
        if let Some(handler) = self.on_click {
            row = row.on_click(move |event, window, cx| handler(event, window, cx));
        }
        row
    }
}

/// What the info panel asks the host to do. Each variant is one Slint
/// callback of `InfoLayer`; ordered sequences (`close-info(); menu-search();`)
/// are emitted as two events in the same order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InfoPanelEvent {
    /// `close-info()`: also the scrim click and Esc (`dismiss`).
    Close,
    StartCall(String),
    StartVideoCall(String),
    /// `menu-search()` (preceded by `Close`).
    Search,
    /// `menu-add-member()` (preceded by `Close`).
    AddMember,
    /// `menu-mute(int)`: `InfoVm::mute_request`.
    Mute(i32),
    ToggleArchive,
    ClearChat,
    OpenStarredHere,
    /// `open-member(jid)` from the group member list.
    OpenMember(String),
    /// `open-chat(jid)` from the common-groups list (preceded by `Close`).
    OpenChat(String),
}

/// Events for one `InfoActionId`; `More` is handled locally (empty).
pub fn info_action_events(vm: &InfoVm, id: InfoActionId) -> Vec<InfoPanelEvent> {
    match id {
        InfoActionId::Call => vec![InfoPanelEvent::StartCall(vm.jid.clone())],
        InfoActionId::Video => vec![InfoPanelEvent::StartVideoCall(vm.jid.clone())],
        InfoActionId::Search => vec![InfoPanelEvent::Close, InfoPanelEvent::Search],
        InfoActionId::More => Vec::new(),
        InfoActionId::Mute => vec![InfoPanelEvent::Mute(vm.mute_request())],
        InfoActionId::Archive => vec![InfoPanelEvent::ToggleArchive],
        InfoActionId::ClearLocal => vec![InfoPanelEvent::ClearChat],
    }
}

pub struct InfoPanel {
    vm: InfoVm,
    images: ImageLookup,
    focus: FocusHandle,
    scroll: ScrollHandle,
}

impl EventEmitter<InfoPanelEvent> for InfoPanel {}

impl InfoPanel {
    pub fn new(vm: InfoVm, images: ImageLookup, cx: &mut Context<Self>) -> Self {
        Self { vm, images, focus: cx.focus_handle(), scroll: ScrollHandle::new() }
    }

    /// Replaces the data. For the same chat the local disclosure state
    /// (`actions_expanded`, `media_expanded`) survives the refresh; another
    /// chat starts collapsed and scrolled to the top.
    pub fn set_vm(&mut self, mut vm: InfoVm, cx: &mut Context<Self>) {
        if vm.jid == self.vm.jid {
            vm.actions_expanded = self.vm.actions_expanded;
            vm.media_expanded = self.vm.media_expanded;
        } else {
            self.scroll.set_offset(point(px(0.), px(0.)));
        }
        self.vm = vm;
        cx.notify();
    }

    #[allow(dead_code)]
    pub fn set_images(&mut self, images: ImageLookup, cx: &mut Context<Self>) {
        self.images = images;
        cx.notify();
    }

    pub fn vm(&self) -> &InfoVm {
        &self.vm
    }

    fn avatar(&self, size: f32) -> Avatar {
        let vm = &self.vm;
        let mut avatar = Avatar::new(px(size), vm.initial.clone(), vm.color_idx);
        if let Some(src) = (self.images)(&vm.jid) {
            avatar = avatar.image(src);
        }
        avatar
    }

    fn action_handler(
        &self,
        id: InfoActionId,
        cx: &mut Context<Self>,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this, _: &ClickEvent, _, cx| {
            if id == InfoActionId::More {
                this.vm.toggle_actions();
                cx.notify();
                return;
            }
            for event in info_action_events(&this.vm, id) {
                cx.emit(event);
            }
        })
    }

    fn render_identity(&self, p: &Palette) -> Div {
        let vm = &self.vm;
        let members = vm.members_label();
        div()
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(84.))
                    .rounded_full()
                    .border_2()
                    .border_color(if p.dark { Color(0x1740_39ff) } else { p.border })
                    .child(self.avatar(74.)),
            )
            .child(div().h(px(14.)))
            .child(
                div()
                    .w_full()
                    .text_center()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text)
                    .child(vm.name.clone()),
            )
            .child(div().h(px(5.)))
            .when(vm.shows_id(), |d| {
                d.child(
                    div()
                        .w_full()
                        .text_center()
                        .text_size(px(12.))
                        .text_color(p.text_dim)
                        .child(vm.id.clone()),
                )
            })
            .when(!members.is_empty(), |d| {
                d.child(
                    div()
                        .w_full()
                        .text_center()
                        .text_size(px(12.))
                        .text_color(p.text_dim)
                        .child(members),
                )
            })
    }

    fn render_actions(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let mut quick = div().flex().gap(px(10.));
        for action in self.vm.primary_actions() {
            let handler = self.action_handler(action.id, cx);
            quick = quick.child(
                InfoActionTile::from_vm(("info-action", action.id as usize), &action).on_click(handler),
            );
        }
        let mut more = div().flex().flex_col();
        let rows = self.vm.more_actions();
        let expanded = !rows.is_empty();
        for action in rows {
            let handler = self.action_handler(action.id, cx);
            more = more.child(menu_row(
                ("info-more-row", action.id as usize),
                p,
                action_icon(action.icon),
                action.label.clone().into(),
                false,
                None,
                handler,
            ));
        }
        div()
            .flex()
            .flex_col()
            .child(quick)
            .child(div().h(px(16.)))
            .when(expanded, |d| d.child(more).child(div().h(px(12.))))
    }

    fn render_media(&self, p: &Palette, panel_width: f32) -> Div {
        let cell = media_cell_size(panel_width).max(0.0);
        let rows = self.vm.media_rows();
        let mut grid = div().flex().flex_col().gap(px(MEDIA_GAP)).pt(px(8.)).pb(px(12.));
        if rows.is_empty() {
            return grid.child(
                div()
                    .text_size(px(12.))
                    .text_color(p.text_dim)
                    .child(self.vm.media_empty_label()),
            );
        }
        for row in rows {
            let tiles = row.into_iter().map(|c| {
                let pic = if c.ready { (self.images)(&c.id) } else { None };
                div()
                    .size(px(cell))
                    .flex_shrink_0()
                    .rounded(px(8.))
                    .overflow_hidden()
                    .bg(p.hover)
                    .when_some(pic, |d, src| d.child(img(src).size_full().object_fit(ObjectFit::Cover)))
            });
            grid = grid.child(div().flex().gap(px(MEDIA_GAP)).children(tiles));
        }
        grid
    }

    fn member_rows(
        &self,
        prefix: &'static str,
        rows: &[InfoMemberVm],
        cx: &mut Context<Self>,
        event: fn(String) -> Vec<InfoPanelEvent>,
    ) -> Div {
        let mut list = div().flex().flex_col();
        for (ix, m) in rows.iter().enumerate() {
            let jid = m.jid.clone();
            list = list.child(
                MemberRow::new((prefix, ix), m.clone())
                    .image((self.images)(&m.jid))
                    .compact(true)
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        for e in event(jid.clone()) {
                            cx.emit(e);
                        }
                    })),
            );
        }
        list
    }

    fn render_group_members(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let vm = &self.vm;
        let accent = p.accent;
        let ring = p.focus_ring();
        let add_label: SharedString = vm.add_member_label().into();
        let add = vm.can_add_member().then(|| {
            div()
                .id("info-add-member")
                .flex()
                .items_center()
                .h(px(24.))
                .rounded(px(4.))
                .cursor_pointer()
                .focusable()
                .role(Role::Button)
                .aria_label(add_label.clone())
                .focus_visible(move |s| s.shadow(ring.clone()))
                .text_size(px(12.))
                .text_color(accent)
                .child(add_label.clone())
                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                    cx.emit(InfoPanelEvent::Close);
                    cx.emit(InfoPanelEvent::AddMember);
                }))
        });
        let rows = self.member_rows("info-member", &vm.members, cx, |jid| {
            vec![InfoPanelEvent::OpenMember(jid)]
        });
        div()
            .flex()
            .flex_col()
            .pt(px(16.))
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(p.text_dim)
                            .child(vm.participants_heading()),
                    )
                    .children(add),
            )
            .child(rows)
    }

    fn render_common_groups(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let vm = &self.vm;
        let hint = vm.common_groups_hint();
        let rows = if hint.is_none() {
            Some(self.member_rows("info-common", &vm.common_groups, cx, |jid| {
                vec![InfoPanelEvent::Close, InfoPanelEvent::OpenChat(jid)]
            }))
        } else {
            None
        };
        div()
            .flex()
            .flex_col()
            .pt(px(16.))
            .pb(px(10.))
            .gap(px(8.))
            .child(div().text_size(px(12.)).text_color(p.text_dim).child(vm.common_groups_title()))
            .when_some(hint, |d, hint| d.child(div().text_size(px(12.)).text_color(p.text_dim).child(hint)))
            .children(rows)
    }
}

impl Focusable for InfoPanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for InfoPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let width = side_panel_width(INFO_PANEL_WIDTH, f32::from(window.viewport_size().width));
        if !self.focus.contains_focused(window, cx) {
            self.focus.focus(window, cx);
        }
        let title: SharedString = self.vm.title().into();
        let close_label: SharedString = self.vm.close_label().into();
        let media_expanded = self.vm.media_expanded;

        let mut body = div()
            .flex()
            .flex_col()
            .px(px(18.))
            .pt(px(10.))
            .pb(px(18.))
            .child(self.render_identity(&p))
            .child(div().h(px(18.)))
            .child(self.render_actions(&p, cx))
            .child(divider(&p));
        if self.vm.shows_about_block() {
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .pt(px(14.))
                    .child(div().text_size(px(13.)).text_color(p.text).child(self.vm.about_text().to_string()))
                    .child(div().h(px(14.)))
                    .child(divider(&p)),
            );
        }
        body = body
            .child(menu_row(
                "info-starred",
                &p,
                AppIcon::Star,
                self.vm.starred_row_label().into(),
                false,
                None,
                cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(InfoPanelEvent::OpenStarredHere)),
            ))
            .child(menu_row(
                "info-media",
                &p,
                AppIcon::Photo,
                self.vm.media_row_label().into(),
                true,
                Some(media_expanded),
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.vm.toggle_media();
                    cx.notify();
                }),
            ))
            .when(media_expanded, |d| d.child(self.render_media(&p, width)))
            .child(divider(&p));
        body = if self.vm.shows_common_groups() {
            body.child(self.render_common_groups(&p, cx))
        } else {
            body.child(self.render_group_members(&p, cx))
        };

        let content = div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .child(panel_header(
                &p,
                title.clone(),
                close_label,
                cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(InfoPanelEvent::Close)),
            ))
            .child(
                div()
                    .id("info-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(body),
            );

        let entity = cx.entity().downgrade();
        side_layer(
            "info-layer",
            title,
            width,
            true,
            &self.focus,
            Rc::new(move |_, cx| {
                if let Some(this) = entity.upgrade() {
                    this.update(cx, |_, cx| cx.emit(InfoPanelEvent::Close));
                }
            }),
            p,
            content,
        )
    }
}

pub const STARRED_ROW_H: f32 = 78.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StarredPanelEvent {
    /// `starred-open = false` (close button, scrim, Esc).
    Close,
    /// `open-starred-item(jid, msg-id)`.
    OpenItem { jid: String, msg_id: String },
}

pub struct StarredPanel {
    vm: StarredVm,
    images: ImageLookup,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
}

impl EventEmitter<StarredPanelEvent> for StarredPanel {}

impl StarredPanel {
    pub fn new(vm: StarredVm, images: ImageLookup, cx: &mut Context<Self>) -> Self {
        Self { vm, images, focus: cx.focus_handle(), scroll: UniformListScrollHandle::new() }
    }

    pub fn set_vm(&mut self, vm: StarredVm, cx: &mut Context<Self>) {
        self.vm = vm;
        cx.notify();
    }

    fn render_empty(&self, p: &Palette) -> Div {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .p(px(28.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(64.))
                    .rounded_full()
                    .bg(p.tile)
                    .child(AppIcon::Star.icon().with_size(px(28.)).text_color(p.icon)),
            )
            .child(
                div()
                    .text_center()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text)
                    .child(self.vm.empty_title()),
            )
            .child(
                div()
                    .text_center()
                    .text_size(px(12.5))
                    .text_color(p.text_dim)
                    .child(self.vm.empty_hint()),
            )
    }
}

fn starred_row(
    ix: usize,
    item: &StarredItemVm,
    image: Option<ImageSource>,
    p: Palette,
    entity: WeakEntity<StarredPanel>,
) -> Stateful<Div> {
    let jid = item.jid.clone();
    let msg_id = item.msg_id.clone();
    let mut avatar = Avatar::new(px(40.), item.initial.clone(), item.color_idx);
    if let Some(src) = image {
        avatar = avatar.image(src);
    }
    let hover = p.hover;
    let ring = p.focus_ring();
    div()
        .id(("starred-row", ix))
        .relative()
        .flex()
        .gap(px(12.))
        .h(px(STARRED_ROW_H))
        .px(px(16.))
        .py(px(10.))
        .cursor_pointer()
        .focusable()
        .role(Role::Button)
        .aria_label(item.accessible_label())
        .hover(move |s| s.bg(hover))
        .focus_visible(move |s| s.shadow(ring.clone()))
        .on_click(move |_, _, cx| {
            if let Some(this) = entity.upgrade() {
                let (jid, msg_id) = (jid.clone(), msg_id.clone());
                this.update(cx, |_, cx| cx.emit(StarredPanelEvent::OpenItem { jid, msg_id }));
            }
        })
        .child(div().pt(px(4.)).child(avatar))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text)
                                .child(item.chat_name.clone()),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(11.5))
                                .text_color(p.text_dim)
                                .child(item.time.clone()),
                        ),
                )
                .child(div().truncate().text_size(px(12.)).text_color(p.accent_text).child(item.sender.clone()))
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(4.))
                        .child(div().pt(px(3.)).child(AppIcon::Star.icon().with_size(px(12.)).text_color(STAR_GOLD)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.))
                                .text_color(p.text_dim)
                                .child(item.text.clone()),
                        ),
                ),
        )
        .child(div().absolute().bottom_0().left(px(68.)).right_0().h(px(1.)).bg(p.border))
}

impl Focusable for StarredPanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for StarredPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let width = side_panel_width(STARRED_PANEL_WIDTH, f32::from(window.viewport_size().width));
        if !self.focus.contains_focused(window, cx) {
            self.focus.focus(window, cx);
        }
        let title: SharedString = self.vm.title().into();

        let body: AnyElement = if self.vm.is_empty() {
            self.render_empty(&p).into_any_element()
        } else {
            let items = Rc::new(self.vm.items.clone());
            let images = self.images.clone();
            let entity = cx.entity().downgrade();
            uniform_list("starred-list", items.len(), move |range: Range<usize>, _, _| {
                range
                    .filter_map(|ix| {
                        let item = items.get(ix)?;
                        Some(starred_row(ix, item, images(&item.face_jid), p, entity.clone()))
                    })
                    .collect::<Vec<_>>()
            })
            .track_scroll(&self.scroll)
            .flex_1()
            .min_h_0()
            .into_any_element()
        };

        let content = div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .child(
                panel_header(
                    &p,
                    title.clone(),
                    self.vm.close_label().into(),
                    cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(StarredPanelEvent::Close)),
                )
                .child(div().absolute().bottom_0().left_0().right_0().h(px(1.)).bg(p.border)),
            )
            .child(body);

        let entity = cx.entity().downgrade();
        side_layer(
            "starred-layer",
            title,
            width,
            false,
            &self.focus,
            Rc::new(move |_, cx| {
                if let Some(this) = entity.upgrade() {
                    this.update(cx, |_, cx| cx.emit(StarredPanelEvent::Close));
                }
            }),
            p,
            content,
        )
    }
}

/// "Send message history to <name>?" confirmation. Stateless: the host owns
/// the `ShareHistoryVm` and maps `on_accept` / `on_cancel` (also scrim/Esc)
/// to `share-accept()` / `share-cancel()`.
#[derive(IntoElement)]
pub struct ShareDialog {
    vm: ShareHistoryVm,
    image: Option<ImageSource>,
    on_accept: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    on_cancel: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
}

impl ShareDialog {
    pub fn new(vm: ShareHistoryVm) -> Self {
        Self { vm, image: None, on_accept: None, on_cancel: None }
    }

    pub fn image(mut self, image: Option<ImageSource>) -> Self {
        self.image = image;
        self
    }

    pub fn on_accept(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_accept = Some(Rc::new(handler));
        self
    }

    pub fn on_cancel(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_cancel = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ShareDialog {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let vm = self.vm;
        let title = vm.title();
        let (lead, highlight, tail) = vm.body_parts();
        let mut avatar = Avatar::new(px(66.), vm.initial.clone(), vm.color_idx);
        if let Some(src) = self.image {
            avatar = avatar.image(src);
        }
        let enabled = vm.send_enabled();

        let mut send = DialogButton::new("share-send", vm.send_label()).primary(true);
        if enabled && let Some(accept) = self.on_accept {
            send = send.on_click(move |_, window, cx| accept(window, cx));
        }
        let mut cancel_button = DialogButton::new("share-cancel", vm.cancel_label());
        let mut modal = Modal::new("share-layer").width(500.0).label(title.clone());
        if let Some(cancel) = self.on_cancel {
            let dismiss = cancel.clone();
            cancel_button = cancel_button.on_click(move |_, window, cx| cancel(window, cx));
            modal = modal.on_dismiss(move |window, cx| dismiss(window, cx));
        }
        modal.child(
            div()
                .flex()
                .flex_col()
                .gap(px(14.))
                .p(px(24.))
                .child(div().flex().justify_center().child(avatar))
                .child(div().text_size(px(18.)).text_color(p.text).child(title))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(4.))
                        .text_size(px(14.))
                        .child(div().text_color(p.text).child(lead))
                        .child(div().text_color(p.accent).child(highlight))
                        .child(div().text_color(p.text).child(tail)),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .child(cancel_button)
                        .child(div().when(!enabled, |d| d.opacity(0.5)).child(send)),
                ),
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NewListEvent {
    /// `new-list-open = false` (cancel, scrim, Esc, after create).
    Close,
    /// `menu-new-list(name)`, trimmed (`NewListVm::submitted`).
    Create(String),
}

pub struct NewListDialog {
    vm: NewListVm,
    name: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<NewListEvent> for NewListDialog {}

impl NewListDialog {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let vm = NewListVm::default();
        let placeholder = vm.placeholder();
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let sub = cx.subscribe_in(&name, window, |this, state, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                this.vm.name = state.read(cx).value().to_string();
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.create(window, cx),
            _ => {}
        });
        name.update(cx, |state, cx| state.focus(window, cx));
        Self { vm, name, _subscriptions: vec![sub] }
    }

    /// Slint always sends and closes; a blank name is dropped like
    /// `Bridge::create_list` does, but the dialog still closes.
    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let submitted = self.vm.submitted();
        self.vm.name.clear();
        self.name.update(cx, |state, cx| state.set_value("", window, cx));
        if let Some(name) = submitted {
            cx.emit(NewListEvent::Create(name));
        }
        cx.emit(NewListEvent::Close);
    }
}

impl Render for NewListDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let entity = cx.entity().downgrade();
        let can_create = self.vm.can_create();
        Modal::new("new-list-layer")
            .width(380.0)
            .label(self.vm.title())
            .on_dismiss(move |_, cx| {
                if let Some(this) = entity.upgrade() {
                    this.update(cx, |_, cx| cx.emit(NewListEvent::Close));
                }
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .p(px(22.))
                    .child(dialog_title(&p, self.vm.title().into()))
                    .child(div().text_size(px(13.)).text_color(p.text_dim).child(self.vm.hint()))
                    .child(div().id("new-list-name").aria_label(self.vm.placeholder()).child(Input::new(&self.name)))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.))
                            .child(DialogButton::new("new-list-cancel", self.vm.cancel_label()).on_click(
                                cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(NewListEvent::Close)),
                            ))
                            .child(
                                div().when(!can_create, |d| d.opacity(0.5)).child(
                                    DialogButton::new("new-list-create", self.vm.create_label())
                                        .primary(true)
                                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                            this.create(window, cx)
                                        })),
                                ),
                            ),
                    ),
            )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemberPickEvent {
    /// `member-pick-open = false`.
    Close,
    /// `member-search(query)` on every edit; the host answers with `set_rows`.
    Search(String),
    /// `member-toggle(jid)`; already applied to the local `MemberPickVm`.
    Toggled { jid: String, on: bool },
    /// `member-confirm()` with `MemberPickVm::picked_jids`.
    Confirm(Vec<String>),
}

/// Contact picker for "add participant". Ticks live in the `MemberPickVm`
/// owned here, so they survive new search results.
pub struct MemberPickDialog {
    vm: MemberPickVm,
    images: ImageLookup,
    search: Entity<InputState>,
    scroll: UniformListScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<MemberPickEvent> for MemberPickDialog {}

impl MemberPickDialog {
    pub fn new(vm: MemberPickVm, images: ImageLookup, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = vm.search_placeholder();
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let sub = cx.subscribe_in(&search, window, |_, state, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                let query = state.read(cx).value().to_string();
                cx.emit(MemberPickEvent::Search(query));
            }
        });
        search.update(cx, |state, cx| state.focus(window, cx));
        Self { vm, images, search, scroll: UniformListScrollHandle::new(), _subscriptions: vec![sub] }
    }

    pub fn set_rows(&mut self, rows: Vec<InfoMemberVm>, cx: &mut Context<Self>) {
        self.vm.set_rows(rows);
        cx.notify();
    }

    fn toggle(&mut self, jid: &str, cx: &mut Context<Self>) {
        let on = self.vm.toggle(jid);
        cx.emit(MemberPickEvent::Toggled { jid: jid.to_string(), on });
        cx.notify();
    }
}

impl Render for MemberPickDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let rows = Rc::new(self.vm.rows.clone());
        let images = self.images.clone();
        let weak = cx.entity().downgrade();
        let list = uniform_list("member-pick-list", rows.len(), move |range: Range<usize>, _, _| {
            range
                .filter_map(|ix| {
                    let m = rows.get(ix)?;
                    let jid = m.jid.clone();
                    let weak = weak.clone();
                    Some(
                        MemberRow::new(("member-pick", ix), m.clone())
                            .image(images(&m.jid))
                            .pickable(true)
                            .on_click(move |_, _, cx| {
                                if let Some(this) = weak.upgrade() {
                                    this.update(cx, |this, cx| this.toggle(&jid, cx));
                                }
                            }),
                    )
                })
                .collect::<Vec<_>>()
        })
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h_0();

        let confirm_enabled = self.vm.confirm_enabled();
        let dismiss = cx.entity().downgrade();
        Modal::new("member-pick-layer")
            .width(420.0)
            .label(self.vm.title())
            .on_dismiss(move |_, cx| {
                if let Some(this) = dismiss.upgrade() {
                    this.update(cx, |_, cx| cx.emit(MemberPickEvent::Close));
                }
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .h(px(560.))
                    .gap(px(10.))
                    .p(px(18.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .child(dialog_title(&p, self.vm.title().into()))
                            .child(
                                IconButton::app_icon("member-pick-close", AppIcon::X, self.vm.close_label())
                                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(MemberPickEvent::Close))),
                            ),
                    )
                    .child(div().id("member-pick-search").aria_label(self.vm.search_placeholder()).child(Input::new(&self.search)))
                    .child(
                        div()
                            .id("member-pick-rows")
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h_0()
                            .role(Role::List)
                            .aria_label(self.vm.title())
                            .child(list),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(px(13.))
                                    .text_color(p.text_dim)
                                    .child(self.vm.selected_label()),
                            )
                            .child(
                                div().when(!confirm_enabled, |d| d.opacity(0.5)).child(
                                    DialogButton::new("member-pick-confirm", self.vm.confirm_label())
                                        .primary(true)
                                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                            if this.vm.confirm_enabled() {
                                                cx.emit(MemberPickEvent::Confirm(this.vm.picked_jids()));
                                            }
                                        })),
                                ),
                            ),
                    ),
            )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForwardEvent {
    /// `forward-open = false`.
    Close,
    /// `forward-search(query)` on every edit; the host answers with
    /// `set_rows(ForwardVm::filtered(..))`.
    Search(String),
    /// `forward-to(jid)`.
    ForwardTo(String),
}

pub struct ForwardDialog {
    vm: ForwardVm,
    /// Thumbnail of what is forwarded; shown when `preview_has_image`.
    preview_image: Option<ImageSource>,
    images: ImageLookup,
    search: Entity<InputState>,
    scroll: UniformListScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ForwardEvent> for ForwardDialog {}

impl ForwardDialog {
    pub fn new(
        vm: ForwardVm,
        preview_image: Option<ImageSource>,
        images: ImageLookup,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = vm.search_placeholder();
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let sub = cx.subscribe_in(&search, window, |_, state, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                let query = state.read(cx).value().to_string();
                cx.emit(ForwardEvent::Search(query));
            }
        });
        search.update(cx, |state, cx| state.focus(window, cx));
        Self { vm, preview_image, images, search, scroll: UniformListScrollHandle::new(), _subscriptions: vec![sub] }
    }

    pub fn set_rows(&mut self, rows: Vec<ForwardRow>, cx: &mut Context<Self>) {
        self.vm.rows = rows;
        cx.notify();
    }
}

fn forward_row(
    ix: usize,
    count: usize,
    chat: &ForwardRow,
    image: Option<ImageSource>,
    p: Palette,
    entity: WeakEntity<ForwardDialog>,
) -> Stateful<Div> {
    let jid = chat.jid.clone();
    let mut avatar = Avatar::new(px(40.), chat.initial.clone(), chat.color_idx);
    if let Some(src) = image {
        avatar = avatar.image(src);
    }
    let hover = p.hover;
    let ring = p.focus_ring();
    div()
        .id(("forward-row", ix))
        .flex()
        .items_center()
        .gap(px(12.))
        .h(px(FORWARD_ROW_H))
        .px(px(10.))
        .rounded(px(8.))
        .cursor_pointer()
        .focusable()
        .role(Role::ListItem)
        .aria_label(chat.name.clone())
        .aria_position_in_set(ix + 1)
        .aria_size_of_set(count)
        .hover(move |s| s.bg(hover))
        .focus_visible(move |s| s.shadow(ring.clone()))
        .on_click(move |_, _, cx| {
            if let Some(this) = entity.upgrade() {
                let jid = jid.clone();
                this.update(cx, |_, cx| cx.emit(ForwardEvent::ForwardTo(jid)));
            }
        })
        .child(avatar)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(14.))
                .text_color(p.text)
                .child(chat.name.clone()),
        )
}

impl Render for ForwardDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let rows = Rc::new(self.vm.rows.clone());
        let count = rows.len();
        let images = self.images.clone();
        let weak = cx.entity().downgrade();
        let list = uniform_list("forward-list", count, move |range: Range<usize>, _, _| {
            range
                .filter_map(|ix| {
                    let chat = rows.get(ix)?;
                    Some(forward_row(ix, count, chat, images(&chat.jid), p, weak.clone()))
                })
                .collect::<Vec<_>>()
        })
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h_0();

        let thumb = if self.vm.preview_has_image { self.preview_image.clone() } else { None };
        let preview = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(10.))
            .h(px(56.))
            .p(px(8.))
            .rounded(px(8.))
            .bg(p.pill)
            .when_some(thumb, |d, src| d.child(img(src).size(px(40.)).flex_shrink_0().object_fit(ObjectFit::Cover)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.))
                    .text_color(p.text_dim)
                    .child(self.vm.preview_text.clone()),
            );

        let title = self.vm.title();
        let dismiss = cx.entity().downgrade();
        Modal::new("forward-layer")
            .width(420.0)
            .label(title.clone())
            .on_dismiss(move |_, cx| {
                if let Some(this) = dismiss.upgrade() {
                    this.update(cx, |_, cx| cx.emit(ForwardEvent::Close));
                }
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .h(px(540.))
                    .gap(px(10.))
                    .p(px(18.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .child(dialog_title(&p, title.clone().into()))
                            .child(
                                IconButton::app_icon("forward-close", AppIcon::X, self.vm.close_label())
                                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(ForwardEvent::Close))),
                            ),
                    )
                    .child(search_field(&p, &self.search, self.vm.search_placeholder().into()))
                    .child(
                        div()
                            .id("forward-rows")
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h_0()
                            .role(Role::List)
                            .aria_label(title)
                            .child(list),
                    )
                    .child(preview),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn side_panel_width_is_capped_by_the_window() {
        assert_eq!(side_panel_width(360.0, 1200.0), 360.0);
        assert_eq!(side_panel_width(360.0, 300.0), 284.0);
        assert_eq!(side_panel_width(380.0, 4.0), 0.0);
    }

    #[test]
    fn every_info_action_icon_is_mapped() {
        let mut vm = InfoVm::open("5511999999999@s.whatsapp.net", "Ana", true, false, false);
        vm.actions_expanded = true;
        for action in vm.primary_actions().into_iter().chain(vm.more_actions()) {
            assert!(AppIcon::from_tabler_name(action.icon).is_some(), "{}", action.icon);
        }
    }

    #[test]
    fn info_actions_map_to_slint_callbacks() {
        let vm = InfoVm::open("5511999999999@s.whatsapp.net", "Ana", true, false, true);
        assert_eq!(
            info_action_events(&vm, InfoActionId::Search),
            vec![InfoPanelEvent::Close, InfoPanelEvent::Search]
        );
        assert_eq!(info_action_events(&vm, InfoActionId::Mute), vec![InfoPanelEvent::Mute(0)]);
        assert!(info_action_events(&vm, InfoActionId::More).is_empty());
        assert_eq!(
            info_action_events(&vm, InfoActionId::Call),
            vec![InfoPanelEvent::StartCall(vm.jid.clone())]
        );
    }
}
