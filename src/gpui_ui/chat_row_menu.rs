//! Right-click menu of a conversation-list row (`ui/components/chat-row-menu.slint`
//! with `rows/menu.slint`). It acts on `jid`, which is not necessarily the open
//! chat. The menu is a view shown through the shell's overlay layer as an
//! `OverlayAnchor::Point` (press outside or Esc dismisses it; the shell owns
//! focus and the dismissal); see [`open`].
//!
//! Slint actions: info, pin, mute (arg = hours; 0 unmutes, -1 for good),
//! archive, favorite, unread, delete. [`RowMenuAction::name`] and
//! [`RowMenuAction::arg`] give the same `(action, arg)` pair that
//! `Bridge::row_menu_action(jid, action, arg)` takes.

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::components::MenuRow;
use super::icons::AppIcon;
use super::shell::{OverlayAnchor, OverlayHandle, OverlayOptions};
use super::theme::{self, Color, Palette};
use crate::frontend::i18n::tr;

/// Overlay id of the row menu (one at a time, like Slint's `row-menu-open`).
pub const OVERLAY_ID: &str = "chat-row-menu";
pub const WIDTH: f32 = 250.0;
const RADIUS: f32 = 12.0;
const PADDING: f32 = 6.0;

/// Mute lengths in hours of the mute submenu (`chat.mute.duration_*`).
pub const MUTE_8H: i32 = 8;
pub const MUTE_1W: i32 = 168;
pub const MUTE_ALWAYS: i32 = -1;
pub const UNMUTE: i32 = 0;

/// What the user picked (Slint `act(jid, action, arg)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowMenuAction {
    Info,
    Pin,
    /// Hours; [`UNMUTE`] unmutes, [`MUTE_ALWAYS`] mutes for good.
    Mute(i32),
    Archive,
    Favorite,
    Unread,
    Delete,
}

impl RowMenuAction {
    pub fn name(self) -> &'static str {
        match self {
            RowMenuAction::Info => "info",
            RowMenuAction::Pin => "pin",
            RowMenuAction::Mute(_) => "mute",
            RowMenuAction::Archive => "archive",
            RowMenuAction::Favorite => "favorite",
            RowMenuAction::Unread => "unread",
            RowMenuAction::Delete => "delete",
        }
    }

    pub fn arg(self) -> i32 {
        match self {
            RowMenuAction::Mute(hours) => hours,
            _ => 0,
        }
    }
}

/// Flags the bridge fills from the store before showing the menu (Slint
/// `row-menu-pinned/-muted/-archived/-favorite/-unread`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RowMenuState {
    pub jid: String,
    pub pinned: bool,
    pub muted: bool,
    pub archived: bool,
    pub favorite: bool,
    pub unread: bool,
}

/// Which page of the menu is showing (Slint `row-menu-sub`: "" or "mute").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Root,
    Mute,
}

/// Rows of the root page, in order, for the given flags (the unread row is
/// hidden while the chat is already unread). Pure so the layout is testable.
pub fn root_rows(state: &RowMenuState) -> Vec<RowMenuAction> {
    let mut rows = vec![
        RowMenuAction::Info,
        RowMenuAction::Pin,
        if state.muted { RowMenuAction::Mute(UNMUTE) } else { RowMenuAction::Mute(MUTE_ALWAYS) },
        RowMenuAction::Archive,
        RowMenuAction::Favorite,
    ];
    if !state.unread {
        rows.push(RowMenuAction::Unread);
    }
    rows.push(RowMenuAction::Delete);
    rows
}

/// Shared surface of the row menu, the chat header menu and the composer
/// popovers: panel colour, 1px rim, optional glass sheen and drop shadow.
/// `border_always` is the row menu's border (rim on glass, soft white / divider
/// otherwise); popovers draw a border only on glass.
pub fn menu_panel(p: &Palette, width: f32, radius: f32, padding: f32, blur: f32, border_always: bool) -> Div {
    let border = if p.glass {
        Some(p.glass_rim)
    } else if border_always {
        Some(if p.dark { Color(0xffff_ff18) } else { p.border })
    } else {
        None
    };
    div()
        .relative()
        .flex()
        .flex_col()
        .w(px(width))
        .p(px(padding))
        .gap(px(1.))
        .rounded(px(radius))
        .bg(p.panel)
        .when_some(border, |d, color| d.border_1().border_color(color))
        .shadow(vec![BoxShadow::new(px(0.), px(blur / 3.), p.glass_shadow.hsla()).blur_radius(px(blur))])
        .when(p.glass, |d| {
            d.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .rounded(px(radius))
                    .bg(p.glass_sheen()),
            )
        })
}

/// 1px divider between menu groups.
pub fn divider(p: &Palette) -> Div {
    div().w_full().h(px(1.)).flex_shrink_0().bg(p.border)
}

/// A [`MenuRow`] whose click runs `on_click` against the owning view entity.
/// Shared by the row menu, the chat header menu and the attach menu.
pub fn menu_item<T: 'static>(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    icon: AppIcon,
    cx: &mut Context<T>,
    on_click: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> MenuRow {
    let view = cx.weak_entity();
    MenuRow::new(id, label).app_icon(icon).on_click(move |_, window, cx| {
        if let Some(view) = view.upgrade() {
            view.update(cx, |this, cx| on_click(this, window, cx));
        }
    })
}

pub type ActionHandler = Rc<dyn Fn(&str, RowMenuAction, &mut App)>;

/// The menu view. Build with [`ChatRowMenu::new`], then show with [`open`].
pub struct ChatRowMenu {
    state: RowMenuState,
    page: Page,
    overlay: OverlayHandle,
    on_action: ActionHandler,
}

impl ChatRowMenu {
    pub fn new(state: RowMenuState, overlay: OverlayHandle, on_action: ActionHandler) -> Self {
        Self { state, page: Page::Root, overlay, on_action }
    }

    pub fn state(&self) -> &RowMenuState {
        &self.state
    }

    fn pick(&mut self, action: RowMenuAction, window: &mut Window, cx: &mut Context<Self>) {
        let jid = self.state.jid.clone();
        let handler = self.on_action.clone();
        let overlay = self.overlay.clone();
        // Close first, outside this entity's update, then report: the bridge
        // may reopen the menu or change focus.
        window.defer(cx, move |_, cx| {
            overlay.close(OVERLAY_ID, cx);
            handler(&jid, action, cx);
        });
    }

    fn root_page(&self, p: &Palette, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let s = &self.state;
        let mut out = Vec::new();
        for action in root_rows(s) {
            let row = match action {
                RowMenuAction::Info => menu_item("row-menu-info", tr("info.panel.contact_title"), AppIcon::InfoCircle, cx, |this, window, cx| {
                    this.pick(RowMenuAction::Info, window, cx)
                }),
                RowMenuAction::Pin => {
                    let label = if s.pinned { tr("chat.row_menu.unpin") } else { tr("chat.row_menu.pin") };
                    menu_item("row-menu-pin", label, AppIcon::Pin, cx, |this, window, cx| {
                        this.pick(RowMenuAction::Pin, window, cx)
                    })
                }
                RowMenuAction::Mute(_) if s.muted => {
                    menu_item("row-menu-unmute", tr("info.action.unmute"), AppIcon::Bell, cx, |this, window, cx| {
                        this.pick(RowMenuAction::Mute(UNMUTE), window, cx)
                    })
                }
                RowMenuAction::Mute(_) => menu_item("row-menu-mute", tr("info.action.mute"), AppIcon::BellOff, cx, |this, _, cx| {
                    this.page = Page::Mute;
                    cx.notify();
                })
                .submenu(true),
                RowMenuAction::Archive => {
                    let label = if s.archived { tr("info.action.unarchive") } else { tr("info.action.archive") };
                    menu_item("row-menu-archive", label, AppIcon::Archive, cx, |this, window, cx| {
                        this.pick(RowMenuAction::Archive, window, cx)
                    })
                }
                RowMenuAction::Favorite => {
                    let (label, icon) = if s.favorite {
                        (tr("chat.menu.favorite_remove"), AppIcon::HeartFilled)
                    } else {
                        (tr("chat.menu.favorite_add"), AppIcon::Heart)
                    };
                    menu_item("row-menu-favorite", label, icon, cx, |this, window, cx| {
                        this.pick(RowMenuAction::Favorite, window, cx)
                    })
                }
                RowMenuAction::Unread => {
                    menu_item("row-menu-unread", tr("message.menu.mark_unread"), AppIcon::Eye, cx, |this, window, cx| {
                        this.pick(RowMenuAction::Unread, window, cx)
                    })
                }
                RowMenuAction::Delete => {
                    out.push(divider(p).into_any_element());
                    menu_item("row-menu-delete", tr("chat.menu.delete"), AppIcon::Trash, cx, |this, window, cx| {
                        this.pick(RowMenuAction::Delete, window, cx)
                    })
                    .tint(p.danger_solid)
                }
            };
            out.push(row.into_any_element());
        }
        out
    }

    fn mute_page(&self, p: &Palette, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let back = menu_item("row-menu-mute-back", tr("info.action.mute"), AppIcon::ArrowLeft, cx, |this, _, cx| {
            this.page = Page::Root;
            cx.notify();
        })
        .into_any_element();
        let mut out = vec![back, divider(p).into_any_element()];
        let lengths: [(&'static str, &str, i32); 3] = [
            ("row-menu-mute-8h", "chat.mute.duration_8h", MUTE_8H),
            ("row-menu-mute-1w", "chat.mute.duration_1w", MUTE_1W),
            ("row-menu-mute-always", "chat.mute.duration_always", MUTE_ALWAYS),
        ];
        for (id, key, hours) in lengths {
            out.push(
                menu_item(id, tr(key), AppIcon::BellOff, cx, move |this, window, cx| {
                    this.pick(RowMenuAction::Mute(hours), window, cx)
                })
                .into_any_element(),
            );
        }
        out
    }
}

impl Render for ChatRowMenu {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let rows = match self.page {
            Page::Root => self.root_page(&p, cx),
            Page::Mute => self.mute_page(&p, cx),
        };
        menu_panel(&p, WIDTH, RADIUS, PADDING, 24., true)
            .id("chat-row-menu-panel")
            .role(Role::Menu)
            .aria_label(tr("accessibility.chat_menu"))
            .children(rows)
    }
}

/// Opens the row menu at `position` (window coordinates of the right-click)
/// through the shell's overlay layer. The shell clamps it inside the window and
/// dismisses it on Esc or a press outside. Replaces an open row menu.
pub fn open(
    overlay: &OverlayHandle,
    position: Point<Pixels>,
    state: RowMenuState,
    on_action: impl Fn(&str, RowMenuAction, &mut App) + 'static,
    cx: &mut App,
) {
    let view = cx.new(|_| ChatRowMenu::new(state, overlay.clone(), Rc::new(on_action)));
    overlay.open(
        OVERLAY_ID,
        OverlayAnchor::Point { position, corner: Anchor::TopLeft },
        view,
        OverlayOptions::default(),
        cx,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_rows_hide_unread_when_already_unread() {
        let mut state = RowMenuState::default();
        assert!(root_rows(&state).contains(&RowMenuAction::Unread));
        state.unread = true;
        assert!(!root_rows(&state).contains(&RowMenuAction::Unread));
    }

    #[test]
    fn mute_row_unmutes_when_muted_else_opens_the_submenu() {
        let mut state = RowMenuState::default();
        assert!(root_rows(&state).contains(&RowMenuAction::Mute(MUTE_ALWAYS)));
        state.muted = true;
        assert!(root_rows(&state).contains(&RowMenuAction::Mute(UNMUTE)));
    }

    #[test]
    fn delete_is_last_and_actions_map_to_slint_pairs() {
        let rows = root_rows(&RowMenuState::default());
        assert_eq!(rows.last(), Some(&RowMenuAction::Delete));
        assert_eq!((RowMenuAction::Mute(168).name(), RowMenuAction::Mute(168).arg()), ("mute", 168));
        assert_eq!((RowMenuAction::Pin.name(), RowMenuAction::Pin.arg()), ("pin", 0));
    }
}
