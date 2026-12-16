//! Account switcher, sync-progress dialog and connection alert, ported from
//! `ui/components/account-dialogs.slint` (`AccountLayer`, `SyncLayer`,
//! `AlertLayer`) and `ui/components/rows/account.slint` (`AccountRow`). The
//! rows come from `frontend::accounts::AccountsVm`; every string from
//! `frontend::i18n`.
//!
//! Placement contract (host / shell): `AccountSwitcher` draws only the 300px
//! panel. Slint puts it at `x: 64px`, bottom-left above the rail with a 10px
//! margin and a transparent scrim; see [`switcher_origin`]. Open it as a
//! non-`Fill` overlay whose scrim is transparent and dismiss it on a press
//! outside. `SyncDialog` and `AlertDialog` are `components::Modal` panels and
//! use the `Fill` anchor.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::frontend::accounts::{AccountItem, AccountsVm};
use crate::frontend::i18n::{tr, tr_args};
use crate::gpui_ui::components::{Avatar, DialogButton, Modal};
use crate::gpui_ui::icons::AppIcon;
use crate::gpui_ui::theme::{self, Color};

pub const SWITCHER_WIDTH: f32 = 300.0;
pub const SWITCHER_LEFT: f32 = 64.0;
pub const SWITCHER_BOTTOM_MARGIN: f32 = 10.0;
pub const SWITCHER_RADIUS: f32 = 16.0;
pub const SWITCHER_PADDING: f32 = 6.0;
pub const ROW_HEIGHT: f32 = 52.0;
pub const MENU_ROW_HEIGHT: f32 = 40.0;
pub const LIMIT_HINT_HEIGHT: f32 = 32.0;
pub const AVATAR_SIZE: f32 = 36.0;
pub const REMOVE_BUTTON_SIZE: f32 = 30.0;
pub const SYNC_WIDTH: f32 = 400.0;
pub const ALERT_WIDTH: f32 = 380.0;

// Hover colour of the remove button (`#f05d4d` in `account.slint`).
const REMOVE_HOVER: Color = Color(0xf05d_4dff);

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;
type IdHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;

fn child_id(base: &'static str, key: &str) -> ElementId {
    ElementId::NamedChild(Arc::new(ElementId::from(base)), SharedString::from(key.to_string()))
}

/// Height of the switcher panel: padding, one row per account, the divider,
/// the "add account" row (or the limit hint) and "log out", with the 1px gap
/// Slint puts between children.
pub fn switcher_height(account_count: usize, can_add: bool) -> f32 {
    let children = account_count + 3;
    let gaps = (children - 1) as f32;
    let add = if can_add { MENU_ROW_HEIGHT } else { LIMIT_HINT_HEIGHT };
    SWITCHER_PADDING * 2.0
        + ROW_HEIGHT * account_count as f32
        + 1.0
        + add
        + MENU_ROW_HEIGHT
        + gaps
}

/// Top-left corner of the switcher inside a window of `window_height`
/// (`x: 64px`, `y: parent.height - self.height - 10px`).
pub fn switcher_origin(window_height: f32, account_count: usize, can_add: bool) -> (f32, f32) {
    (
        SWITCHER_LEFT,
        window_height - switcher_height(account_count, can_add) - SWITCHER_BOTTOM_MARGIN,
    )
}

/// What a click on a row does: the loaded account only closes the menu, any
/// other switches to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowAction {
    Close,
    Switch,
}

pub fn row_action(item: &AccountItem) -> RowAction {
    if item.active { RowAction::Close } else { RowAction::Switch }
}

/// `AccountRow.accessible-label`: "name, detail" or just the name.
pub fn row_label(item: &AccountItem) -> String {
    if item.detail.is_empty() {
        item.name.clone()
    } else {
        format!("{}, {}", item.name, item.detail)
    }
}

/// `accessibility.remove_account` for one account.
pub fn remove_label(item: &AccountItem) -> String {
    tr_args("accessibility.remove_account", &[&item.name])
}

// ---------------------------------------------------------------------------
// One account row
// ---------------------------------------------------------------------------

/// One account of the switcher. The loaded one carries a check, the others a
/// button that removes them from this computer.
#[derive(IntoElement)]
pub struct AccountRow {
    item: AccountItem,
    image: Option<ImageSource>,
    privacy_blurred: bool,
    privacy_reveal: bool,
    on_click: Option<Handler>,
    on_remove: Option<Handler>,
}

impl AccountRow {
    pub fn new(item: AccountItem) -> Self {
        Self {
            item,
            image: None,
            privacy_blurred: false,
            privacy_reveal: false,
            on_click: None,
            on_remove: None,
        }
    }

    pub fn image(mut self, source: impl Into<ImageSource>) -> Self {
        self.image = Some(source.into());
        self
    }

    pub fn privacy(mut self, blurred: bool, reveal: bool) -> Self {
        self.privacy_blurred = blurred;
        self.privacy_reveal = reveal;
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    pub fn on_remove(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_remove = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for AccountRow {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let item = self.item;
        let active = item.active;
        let label = row_label(&item);
        let remove_name = remove_label(&item);

        let mut avatar = Avatar::new(px(AVATAR_SIZE), item.initial.clone(), item.color_idx)
            .privacy(self.privacy_blurred, self.privacy_reveal);
        if let Some(source) = self.image {
            avatar = avatar.image(source);
        }

        let mut row = div()
            .id(child_id("account-row", &item.id))
            .relative()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .h(px(ROW_HEIGHT))
            .w_full()
            .rounded(px(6.))
            .role(Role::Button)
            .aria_label(label)
            .aria_toggled(if active { Toggled::True } else { Toggled::False })
            .cursor_pointer()
            .focusable()
            .focus_visible(|s| s.shadow(p.focus_ring()))
            .hover(move |s| s.bg(p.hover))
            .child(avatar)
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
                            .text_size(px(14.))
                            .text_color(p.text)
                            .child(item.name.clone()),
                    )
                    .when(!item.detail.is_empty(), |d| {
                        d.child(
                            div()
                                .truncate()
                                .text_size(px(11.))
                                .text_color(p.text_dim)
                                .child(item.detail.clone()),
                        )
                    }),
            )
            .child(div().w(px(24.)).flex_shrink_0());

        if let Some(handler) = self.on_click {
            row = row.on_click(move |_, window, cx| handler(window, cx));
        }

        if active {
            row.child(
                div()
                    .absolute()
                    .right(px(14.))
                    .top(px((ROW_HEIGHT - 18.0) / 2.0))
                    .size(px(18.))
                    .text_color(p.accent)
                    .child(AppIcon::Check.icon().with_size(px(18.)).text_color(p.accent)),
            )
        } else {
            let on_remove = self.on_remove;
            let mut remove = div()
                .id(child_id("account-remove", &item.id))
                .absolute()
                .right(px(8.))
                .top(px((ROW_HEIGHT - REMOVE_BUTTON_SIZE) / 2.0))
                .size(px(REMOVE_BUTTON_SIZE))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .text_color(p.text_dim)
                .role(Role::Button)
                .aria_label(remove_name)
                .cursor_pointer()
                .focusable()
                .focus_visible(|s| s.shadow(p.focus_ring()))
                .hover(|s| s.text_color(REMOVE_HOVER.hsla()))
                .child(AppIcon::Trash.icon().with_size(px(16.)));
            if let Some(handler) = on_remove {
                remove = remove.on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    handler(window, cx);
                });
            }
            row.child(remove)
        }
    }
}

// ---------------------------------------------------------------------------
// Switcher menu
// ---------------------------------------------------------------------------

/// Icon + label row of the switcher (`MenuRow`), 40px high.
#[derive(IntoElement)]
struct MenuRow {
    id: ElementId,
    icon: AppIcon,
    label: SharedString,
    tint: Option<Color>,
    on_click: Option<Handler>,
}

impl RenderOnce for MenuRow {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let text = self.tint.unwrap_or(p.text);
        let icon = self.tint.unwrap_or(p.icon);
        let mut row = div()
            .id(self.id)
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(12.))
            .h(px(MENU_ROW_HEIGHT))
            .w_full()
            .rounded(px(6.))
            .role(Role::Button)
            .aria_label(self.label.clone())
            .cursor_pointer()
            .focusable()
            .focus_visible(|s| s.shadow(p.focus_ring()))
            .hover(move |s| s.bg(p.hover))
            .child(self.icon.icon().with_size(px(18.)).text_color(icon))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(14.))
                    .text_color(text)
                    .child(self.label),
            );
        if let Some(handler) = self.on_click {
            row = row.on_click(move |_, window, cx| handler(window, cx));
        }
        row
    }
}

/// The account switcher panel (`AccountLayer`).
#[derive(IntoElement)]
pub struct AccountSwitcher {
    vm: AccountsVm,
    images: HashMap<String, ImageSource>,
    privacy_blurred: bool,
    privacy_reveal: bool,
    on_switch: Option<IdHandler>,
    on_remove: Option<IdHandler>,
    on_add: Option<Handler>,
    on_logout: Option<Handler>,
    on_close: Option<Handler>,
}

impl AccountSwitcher {
    pub fn new(vm: AccountsVm) -> Self {
        Self {
            vm,
            images: HashMap::new(),
            privacy_blurred: false,
            privacy_reveal: false,
            on_switch: None,
            on_remove: None,
            on_add: None,
            on_logout: None,
            on_close: None,
        }
    }

    /// Picture of the account `id` (rows without one show the initial).
    pub fn image(mut self, id: impl Into<String>, source: impl Into<ImageSource>) -> Self {
        self.images.insert(id.into(), source.into());
        self
    }

    pub fn privacy(mut self, blurred: bool, reveal: bool) -> Self {
        self.privacy_blurred = blurred;
        self.privacy_reveal = reveal;
        self
    }

    /// `switch-account(id)`.
    pub fn on_switch(mut self, handler: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_switch = Some(Rc::new(handler));
        self
    }

    /// `remove-account(id)`.
    pub fn on_remove(mut self, handler: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_remove = Some(Rc::new(handler));
        self
    }

    /// `add-account()`.
    pub fn on_add(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_add = Some(Rc::new(handler));
        self
    }

    /// `logout()`; the host also closes the menu, like Slint does.
    pub fn on_logout(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_logout = Some(Rc::new(handler));
        self
    }

    /// `account-menu-open = false`: a click on the loaded account.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for AccountSwitcher {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let can_add = self.vm.can_add;
        let mut images = self.images;
        let mut rows: Vec<AnyElement> = Vec::with_capacity(self.vm.rows.len());
        for item in self.vm.rows {
            let id = item.id.clone();
            let action = row_action(&item);
            let on_switch = self.on_switch.clone();
            let on_close = self.on_close.clone();
            let on_remove = self.on_remove.clone();
            let remove_id = id.clone();
            let picture = images.remove(&id);
            let mut row = AccountRow::new(item)
                .privacy(self.privacy_blurred, self.privacy_reveal)
                .on_click(move |window, cx| match action {
                    RowAction::Close => {
                        if let Some(handler) = &on_close {
                            handler(window, cx);
                        }
                    }
                    RowAction::Switch => {
                        if let Some(handler) = &on_switch {
                            handler(&id, window, cx);
                        }
                    }
                })
                .on_remove(move |window, cx| {
                    if let Some(handler) = &on_remove {
                        handler(&remove_id, window, cx);
                    }
                });
            if let Some(source) = picture {
                row = row.image(source);
            }
            rows.push(row.into_any_element());
        }

        let add: AnyElement = if can_add {
            MenuRow {
                id: ElementId::from("account-add"),
                icon: AppIcon::UserPlus,
                label: tr("account.menu.add").into(),
                tint: None,
                on_click: self.on_add,
            }
            .into_any_element()
        } else {
            div()
                .flex()
                .items_center()
                .justify_center()
                .h(px(LIMIT_HINT_HEIGHT))
                .text_size(px(12.))
                .text_color(p.text_dim)
                .child(tr("account.menu.limit_hint"))
                .into_any_element()
        };

        let logout = MenuRow {
            id: ElementId::from("account-logout"),
            icon: AppIcon::Logout,
            label: tr("account.menu.logout").into(),
            tint: Some(p.danger_solid),
            on_click: self.on_logout,
        };

        div()
            .id("account-switcher")
            .relative()
            .flex()
            .flex_col()
            .w(px(SWITCHER_WIDTH))
            .p(px(SWITCHER_PADDING))
            .gap(px(1.))
            .rounded(px(SWITCHER_RADIUS))
            .bg(p.panel)
            .when(p.glass, |d| d.border_1().border_color(p.glass_rim))
            .shadow(vec![
                BoxShadow::new(px(0.), px(2.), p.glass_shadow.hsla()).blur_radius(px(10.)),
            ])
            .occlude()
            .when(p.glass, |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .rounded(px(SWITCHER_RADIUS))
                        .bg(p.glass_sheen()),
                )
            })
            .children(rows)
            .child(div().h(px(1.)).w_full().bg(p.border))
            .child(add)
            .child(logout)
    }
}

// ---------------------------------------------------------------------------
// Sync progress dialog
// ---------------------------------------------------------------------------

/// "Syncing older messages" with the progress summary and an OK button
/// (`SyncLayer`).
#[derive(IntoElement)]
pub struct SyncDialog {
    detail: SharedString,
    on_close: Option<Handler>,
}

impl SyncDialog {
    pub fn new(detail: impl Into<SharedString>) -> Self {
        Self { detail: detail.into(), on_close: None }
    }

    /// OK, Esc or a click on the scrim (`sync-open = false`).
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for SyncDialog {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let title = tr("chat.history.syncing");
        let ok = {
            let handler = self.on_close.clone();
            DialogButton::new("sync-ok", tr("common.action.ok"))
                .primary(true)
                .on_click(move |_, window, cx| {
                    if let Some(handler) = &handler {
                        handler(window, cx);
                    }
                })
        };
        let mut modal = Modal::new("sync-dialog").width(SYNC_WIDTH).label(title.clone());
        if let Some(handler) = self.on_close {
            modal = modal.on_dismiss(move |window, cx| handler(window, cx));
        }
        modal.child(
            div()
                .flex()
                .flex_col()
                .gap(px(14.))
                .p(px(22.))
                .child(
                    div()
                        .text_size(px(18.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.text)
                        .child(title),
                )
                .child(div().h(px(1.)).w_full().bg(p.border))
                .child(div().text_size(px(14.)).text_color(p.text_dim).child(self.detail))
                .child(div().flex().justify_end().child(ok)),
        )
    }
}

// ---------------------------------------------------------------------------
// Connection alert
// ---------------------------------------------------------------------------

/// Blocking alert with a retry action and a dismiss button (`AlertLayer`).
/// Neither Esc nor the scrim dismiss it, like `dismissible: false` in Slint.
#[derive(IntoElement)]
pub struct AlertDialog {
    title: SharedString,
    text: SharedString,
    action: SharedString,
    on_retry: Option<Handler>,
    on_dismiss: Option<Handler>,
}

impl AlertDialog {
    pub fn new(
        title: impl Into<SharedString>,
        text: impl Into<SharedString>,
        action: impl Into<SharedString>,
    ) -> Self {
        Self {
            title: title.into(),
            text: text.into(),
            action: action.into(),
            on_retry: None,
            on_dismiss: None,
        }
    }

    /// `alert-retry()`.
    pub fn on_retry(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_retry = Some(Rc::new(handler));
        self
    }

    /// `alert-dismiss()`.
    pub fn on_dismiss(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for AlertDialog {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let dismiss = {
            let handler = self.on_dismiss;
            DialogButton::new("alert-dismiss", tr("common.action.close")).on_click(
                move |_, window, cx| {
                    if let Some(handler) = &handler {
                        handler(window, cx);
                    }
                },
            )
        };
        let retry = {
            let handler = self.on_retry;
            DialogButton::new("alert-retry", self.action)
                .primary(true)
                .on_click(move |_, window, cx| {
                    if let Some(handler) = &handler {
                        handler(window, cx);
                    }
                })
        };
        Modal::new("alert-dialog")
            .width(ALERT_WIDTH)
            .dismissible(false)
            .label(self.title.clone())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .p(px(22.))
                    .child(
                        div()
                            .text_size(px(17.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.text)
                            .child(self.title),
                    )
                    .child(div().text_size(px(14.)).text_color(p.text_dim).child(self.text))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(10.))
                            .child(dismiss)
                            .child(retry),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, name: &str, detail: &str, active: bool) -> AccountItem {
        AccountItem {
            id: id.into(),
            name: name.into(),
            detail: detail.into(),
            initial: name.chars().next().map(String::from).unwrap_or_default(),
            color_idx: 0,
            active,
        }
    }

    #[test]
    fn label_adds_the_number_only_when_present() {
        assert_eq!(row_label(&item("a", "Ana", "+55 38 92000-6927", false)), "Ana, +55 38 92000-6927");
        assert_eq!(row_label(&item("a", "+55 38 92000-6927", "", false)), "+55 38 92000-6927");
    }

    #[test]
    fn loaded_account_only_closes_the_menu() {
        assert_eq!(row_action(&item("a", "Ana", "", true)), RowAction::Close);
        assert_eq!(row_action(&item("b", "Bia", "", false)), RowAction::Switch);
    }

    #[test]
    fn panel_height_adds_rows_divider_and_gaps() {
        // 1 account, can add: 12 padding + 52 + 1 divider + 40 + 40 + 3 gaps.
        assert_eq!(switcher_height(1, true), 148.0);
        // Limit hint replaces the 40px row with a 32px line.
        assert_eq!(switcher_height(5, false), 12.0 + 260.0 + 1.0 + 32.0 + 40.0 + 7.0);
        assert!(switcher_height(2, true) > switcher_height(1, true));
    }

    #[test]
    fn origin_sits_above_the_bottom_margin() {
        let (x, y) = switcher_origin(700.0, 1, true);
        assert_eq!(x, 64.0);
        assert_eq!(y, 700.0 - 148.0 - 10.0);
    }

    #[test]
    fn remove_label_names_the_account() {
        let _guard = crate::i18n::LOCALE_TEST_LOCK
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        crate::i18n::set_locale(crate::i18n::Locale::En);
        assert_eq!(remove_label(&item("a", "Ana", "", false)), "Remove Ana from this computer");
    }
}
