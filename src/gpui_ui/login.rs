//! Signed-out and loading surfaces of the GPUI frontend:
//!
//! - [`LoginScreen`]: QR / phone-number pairing card, the "saved conversations"
//!   row and the other-accounts list (`screen == "login"` block of
//!   `ui/components/app-window.slint`).
//! - [`HomeScreen`]: the empty-conversation landing page with the three quick
//!   tiles (`ui/components/home-screen.slint`).
//! - [`Splash`]: the loading card (`ui/components/splash.slint`).
//! - [`SyncScreen`]: the first-history download page
//!   (`ui/components/sync-screen.slint`).
//!
//! All text goes through `frontend::i18n`. None of these views touches the
//! bridge: they hold plain view state, and user intent leaves as events
//! ([`LoginEvent`], [`SyncEvent`], [`HomeScreen`] handlers) for the owner of
//! the window to route.
//!
//! Known deviations from Slint (GPUI has no equivalent primitive):
//! - radial corner washes of the sync page are not drawn;
//! - three-stop gradients are reduced to two stops (GPUI's `linear_gradient`);
//! - the bar fill and the percentage do not animate between values;
//! - the splash has no backdrop blur (the Slint one was `0px` anyway).

use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use qrcode::{EcLevel, QrCode};

use super::accounts::AccountRow;
use super::components::DialogButton;
use super::icons::AppIcon;
use super::theme::{self, Color, Palette};
use crate::frontend::accounts::AccountsVm;
use crate::frontend::i18n::{Locale, current_locale, tr, tr_args};
use crate::frontend::live::QrVm;

pub const LOGIN_CARD_WIDTH: f32 = 820.0;
pub const LOGIN_CARD_HEIGHT: f32 = 420.0;
pub const LOGIN_CARD_RADIUS: f32 = 20.0;
pub const QR_BOX: f32 = 264.0;
pub const QR_IMAGE: f32 = 240.0;
pub const QR_QUIET_ZONE: usize = 4;

pub const PAIRING_FAILURE_KEYS: [&str; 5] = [
    "pairing.failed",
    "pairing.throttled",
    "pairing.unavailable",
    "pairing.qr_expired",
    "pairing.outdated",
];

/// Only known message ids reach the screen; anything else is the generic failure.
pub fn pairing_failure_key(key: &str) -> &'static str {
    PAIRING_FAILURE_KEYS
        .iter()
        .copied()
        .find(|known| *known == key)
        .unwrap_or("pairing.failed")
}

pub const SPLASH_DOT_MS: u64 = 320;
pub const SPLASH_FADE_MS: u64 = theme::MOTION_SLOW_MS;
pub const SYNC_TICK_MS: u64 = 1000;
pub const SYNC_CARD_WIDTH: f32 = 560.0;
pub const SYNC_CARD_HEIGHT: f32 = 218.0;

static LOGO: OnceLock<Arc<Image>> = OnceLock::new();
static ILLUSTRATION: OnceLock<Arc<Image>> = OnceLock::new();

fn logo_source() -> ImageSource {
    LOGO.get_or_init(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Png,
            include_bytes!("../../ui/zapive.png").to_vec(),
        ))
    })
    .clone()
    .into()
}

fn illustration_source() -> ImageSource {
    ILLUSTRATION
        .get_or_init(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Svg,
                include_bytes!("../../ui/icons/home-illustration.svg").to_vec(),
            ))
        })
        .clone()
        .into()
}

fn logo(size: f32, radius: f32) -> Div {
    div()
        .flex_shrink_0()
        .size(px(size))
        .rounded(px(radius))
        .overflow_hidden()
        .child(img(logo_source()).size_full().object_fit(ObjectFit::Contain))
}

fn label(text: impl Into<SharedString>, size: f32, color: Color) -> Div {
    div().text_size(px(size)).text_color(color).child(text.into())
}

/// Card surface shared by the login blocks: panel fill, glass rim, shadow and
/// sheen only while the glass style is live.
fn card_surface(p: &Palette, background: Color) -> Div {
    div()
        .relative()
        .w(px(LOGIN_CARD_WIDTH))
        .max_w_full()
        .rounded(px(LOGIN_CARD_RADIUS))
        .bg(background)
        .when(p.glass, |d| {
            d.border_1().border_color(p.glass_rim).shadow(vec![
                BoxShadow::new(px(0.), px(0.), p.glass_shadow.hsla()).blur_radius(px(40.)),
            ])
        })
        .when(p.glass, |d| {
            d.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .rounded(px(LOGIN_CARD_RADIUS))
                    .bg(p.glass_sheen()),
            )
        })
}

/// `GreenLink`: bold accent text button with a keyboard focus ring.
fn green_link(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    p: &Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let text: SharedString = text.into();
    let ring = p.focus_ring();
    div()
        .id(id)
        .flex_shrink_0()
        .rounded(px(4.))
        .text_size(px(14.))
        .font_weight(FontWeight::BOLD)
        .text_color(p.accent)
        .cursor_pointer()
        .focusable()
        .role(Role::Button)
        .aria_label(text.clone())
        .focus_visible(move |s| s.shadow(ring))
        .active(|s| s.opacity(0.84))
        .on_click(move |event, window, cx| on_click(event, window, cx))
        .child(text)
}

/// Groups digits with the locale's thousands separator (`bridge::history::grouped`).
pub fn group_thousands(n: usize, locale: Locale) -> String {
    let sep = match locale {
        Locale::Pt => '.',
        Locale::En => ',',
    };
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(sep);
        }
        out.push(c);
    }
    out
}

/// `mm:ss`, minutes growing past 99 (`SyncScreen.elapsed`).
pub fn format_elapsed(seconds: u32) -> String {
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

/// A QR code as modules, painted straight with quads (no bitmap, so edges stay
/// crisp at any scale; Slint scaled a 1px-per-module image with
/// `image-rendering: pixelated`). The encoded text is a pairing secret: it is
/// never stored, and `Debug` prints only the size.
#[derive(Clone, PartialEq, Eq)]
pub struct QrMatrix {
    size: usize,
    dark: Vec<bool>,
}

impl std::fmt::Debug for QrMatrix {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "QrMatrix({}x{})", self.size, self.size)
    }
}

impl QrMatrix {
    /// Error correction level M, like `qr::qr_image`. `None` when the text
    /// does not fit (the Slint side showed an empty image).
    pub fn encode(text: &str) -> Option<Self> {
        let code = QrCode::with_error_correction_level(text, EcLevel::M).ok()?;
        let size = code.width();
        let dark = code
            .to_colors()
            .into_iter()
            .map(|c| c == qrcode::Color::Dark)
            .collect();
        Some(Self { size, dark })
    }

    pub fn size(&self) -> usize {
        self.size
    }

    pub fn is_dark(&self, x: usize, y: usize) -> bool {
        x < self.size && y < self.size && self.dark[y * self.size + x]
    }

    /// Edge of one module for a square of `extent` px holding the code plus
    /// the quiet zone on every side.
    pub fn module_edge(&self, extent: f32) -> f32 {
        extent / (self.size + QR_QUIET_ZONE * 2) as f32
    }

    /// Horizontal runs of dark modules as `(row, first, len)`; fewer quads to
    /// paint than one per module.
    pub fn runs(&self) -> Vec<(usize, usize, usize)> {
        let mut runs = Vec::new();
        for y in 0..self.size {
            let mut x = 0;
            while x < self.size {
                if self.is_dark(x, y) {
                    let start = x;
                    while x < self.size && self.is_dark(x, y) {
                        x += 1;
                    }
                    runs.push((y, start, x - start));
                } else {
                    x += 1;
                }
            }
        }
        runs
    }
}

fn qr_view(matrix: Option<QrMatrix>) -> impl IntoElement {
    div()
        .flex_shrink_0()
        .size(px(QR_BOX))
        .rounded(px(8.))
        .bg(Color::WHITE)
        .flex()
        .items_center()
        .justify_center()
        .id("login-qr-image")
        .role(Role::Image)
        .aria_label(tr("accessibility.qr_code"))
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let Some(matrix) = matrix else { return };
                    let edge = matrix.module_edge(f32::from(bounds.size.width));
                    let margin = QR_QUIET_ZONE as f32;
                    let ink = Color(0x0000_00ff);
                    for (row, first, len) in matrix.runs() {
                        let x0 = ((margin + first as f32) * edge).floor();
                        let x1 = ((margin + (first + len) as f32) * edge).ceil();
                        let y0 = ((margin + row as f32) * edge).floor();
                        let y1 = ((margin + row as f32 + 1.0) * edge).ceil();
                        let origin = bounds.origin + point(px(x0), px(y0));
                        window.paint_quad(fill(
                            Bounds { origin, size: size(px(x1 - x0), px(y1 - y0)) },
                            ink,
                        ));
                    }
                },
            )
            .size(px(QR_IMAGE)),
        )
}

#[derive(Clone, PartialEq, Eq)]
pub enum LoginEvent {
    /// Phone number typed by the user, untrimmed (`request-pairing-code`).
    RequestPairingCode(String),
    /// "Erase" on the saved-conversations row (`forget-conversations`).
    ForgetConversations,
    SwitchAccount(String),
    RemoveAccount(String),
}

impl EventEmitter<LoginEvent> for LoginScreen {}

impl std::fmt::Debug for LoginEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RequestPairingCode(_) => f.write_str("RequestPairingCode([redacted])"),
            Self::ForgetConversations => f.write_str("ForgetConversations"),
            Self::SwitchAccount(_) => f.write_str("SwitchAccount([redacted])"),
            Self::RemoveAccount(_) => f.write_str("RemoveAccount([redacted])"),
        }
    }
}

pub struct LoginScreen {
    status_text: SharedString,
    qr: Option<QrMatrix>,
    pairing_mode: bool,
    pairing_code: SharedString,
    pairing_failure: Option<&'static str>,
    kept_conversations: bool,
    kept_number: SharedString,
    accounts: AccountsVm,
    account_switching: bool,
    banner: Option<AnyView>,
    phone: Entity<InputState>,
    _subscription: Subscription,
}

impl LoginScreen {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = tr("account.login.phone.number_placeholder");
        let phone = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let subscription = cx.subscribe_in(
            &phone,
            window,
            |this, _input, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.request_code(cx);
                }
            },
        );
        Self {
            status_text: SharedString::default(),
            qr: None,
            pairing_mode: false,
            pairing_code: SharedString::default(),
            pairing_failure: None,
            kept_conversations: false,
            kept_number: SharedString::default(),
            accounts: AccountsVm::default(),
            account_switching: false,
            banner: None,
            phone,
            _subscription: subscription,
        }
    }

    /// `status-text`: the line under the title ("Waiting for QR code..." etc.).
    pub fn set_status(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.status_text = text.into();
        cx.notify();
    }

    /// `qr-image`. `None` clears the code (`qr::empty_image`).
    #[allow(dead_code)]
    pub fn set_qr(&mut self, qr: Option<QrMatrix>, cx: &mut Context<Self>) {
        self.qr = qr;
        cx.notify();
    }

    pub fn set_pairing_mode(&mut self, on: bool, cx: &mut Context<Self>) {
        self.pairing_mode = on;
        cx.notify();
    }

    /// `pairing-code`: the 8-character code, or a short status text.
    pub fn set_pairing_code(&mut self, code: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.pairing_code = code.into();
        self.pairing_failure = None;
        cx.notify();
    }

    /// Why linking failed (`on_pairing_failed_with`, `pairing.qr_expired`,
    /// `pairing.outdated`); `None` clears it. Unknown ids show `pairing.failed`.
    pub fn set_pairing_failure(&mut self, key: Option<&str>, cx: &mut Context<Self>) {
        self.pairing_failure = key.map(pairing_failure_key);
        if self.pairing_failure.is_some() {
            self.pairing_code = SharedString::default();
        }
        cx.notify();
    }

    /// Applies a live `QrVm`: a valid code replaces the picture and clears the
    /// failure; a failure keeps no code on screen.
    #[allow(dead_code)]
    pub fn set_qr_vm(&mut self, vm: Option<&QrVm>, cx: &mut Context<Self>) {
        match vm {
            Some(vm) if vm.failure_key.is_some() => {
                self.qr = None;
                self.set_pairing_failure(vm.failure_key, cx);
            }
            Some(vm) => {
                self.qr = QrMatrix::encode(&vm.code);
                self.pairing_failure = None;
                cx.notify();
            }
            None => {
                self.qr = None;
                self.pairing_failure = None;
                cx.notify();
            }
        }
    }

    fn failure_line(&self, p: &Palette) -> Option<impl IntoElement> {
        self.pairing_failure
            .map(|key| label(tr(key), 13.0, p.danger).id("login-pairing-failure"))
    }

    /// `kept-conversations` / `kept-number`; an empty number uses the generic text.
    #[allow(dead_code)]
    pub fn set_kept(&mut self, kept: bool, number: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.kept_conversations = kept;
        self.kept_number = number.into();
        cx.notify();
    }

    pub fn set_accounts(&mut self, accounts: AccountsVm, switching: bool, cx: &mut Context<Self>) {
        self.accounts = accounts;
        self.account_switching = switching;
        cx.notify();
    }

    /// Update banner shown above the card (`UpdateBanner`, owned by
    /// `gpui_ui::update_banner`); the view is rendered as is.
    pub fn set_banner(&mut self, banner: Option<AnyView>, cx: &mut Context<Self>) {
        self.banner = banner;
        cx.notify();
    }

    pub fn pairing_mode(&self) -> bool {
        self.pairing_mode
    }

    fn request_code(&mut self, cx: &mut Context<Self>) {
        let number = self.phone.read(cx).value().to_string();
        cx.emit(LoginEvent::RequestPairingCode(number));
    }

    fn qr_card(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let step = |key: &str| label(tr(key), 15.0, p.text);
        h_flex()
            .size_full()
            .p(px(48.))
            .gap(px(40.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(22.))
                    .child(
                        label(tr("account.login.whatsapp.title"), 24.0, p.text)
                            .font_weight(FontWeight::BOLD)
                            .id("login-whatsapp-title")
                            .role(Role::Heading),
                    )
                    .child(label(self.status_text.clone(), 13.0, p.text_dim))
                    .children(self.failure_line(p))
                    .child(step("account.login.qr.step_open_whatsapp"))
                    .child(step("account.login.qr.step_linked_devices"))
                    .child(step("account.login.qr.step_link_device"))
                    .child(step("account.login.qr.step_scan_code"))
                    .child(div().h(px(8.)))
                    .child(green_link(
                        "login-open-phone",
                        tr("account.login.phone.open"),
                        p,
                        cx.listener(|this, _: &ClickEvent, _, cx| this.set_pairing_mode(true, cx)),
                    )),
            )
            .child(
                v_flex()
                    .justify_center()
                    .flex_shrink_0()
                    .child(qr_view(self.qr.clone())),
            )
    }

    fn phone_card(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let coded = !self.pairing_code.is_empty();
        let code_label = if coded {
            tr_args("accessibility.pairing_code", &[self.pairing_code.as_ref()])
        } else {
            String::new()
        };
        v_flex()
            .size_full()
            .p(px(48.))
            .gap(px(20.))
            .child(
                label(tr("account.login.phone.title"), 24.0, p.text)
                    .font_weight(FontWeight::BOLD)
                    .id("login-phone-title")
                    .role(Role::Heading),
            )
            .child(label(tr("account.login.phone.instructions"), 13.0, p.text_dim))
            .child(
                h_flex()
                    .gap(px(12.))
                    .items_center()
                    .child(
                        div().w(px(300.)).child(
                            Input::new(&self.phone)
                                .aria_label(tr("account.login.phone.number_placeholder")),
                        ),
                    )
                    .child(
                        DialogButton::new("login-request-code", tr("account.login.phone.request_code"))
                            .primary(true)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.request_code(cx))),
                    ),
            )
            .children(self.failure_line(p))
            .child(
                label(self.pairing_code.clone(), 36.0, p.accent)
                    .font_weight(FontWeight::BOLD)
                    .id("login-pairing-code")
                    .when(coded, |d| d.role(Role::Label).aria_label(code_label)),
            )
            .child(div().flex_1())
            .child(green_link(
                "login-back-to-qr",
                tr("account.login.qr.back"),
                p,
                cx.listener(|this, _: &ClickEvent, _, cx| this.set_pairing_mode(false, cx)),
            ))
    }

    fn kept_row(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let title = if self.kept_number.is_empty() {
            tr("account.backup.saved")
        } else {
            tr("account.backup.saved_for_number").replace("{}", self.kept_number.as_ref())
        };
        card_surface(p, p.panel).child(
            h_flex()
                .relative()
                .items_center()
                .gap(px(16.))
                .py(px(16.))
                .px(px(24.))
                .child(
                    AppIcon::Archive
                        .icon()
                        .with_size(px(22.))
                        .text_color(p.accent),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .justify_center()
                        .gap(px(3.))
                        .child(label(title, 14.0, p.text).font_weight(FontWeight::SEMIBOLD))
                        .child(label(tr("account.backup.restore_explanation"), 12.0, p.text_dim)),
                )
                .child(
                    DialogButton::new("login-forget", tr("account.backup.erase_action")).on_click(
                        cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(LoginEvent::ForgetConversations)),
                    ),
                ),
        )
    }

    fn others_card(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        let enabled = !self.account_switching;
        let rows = self
            .accounts
            .rows
            .iter()
            .filter(|item| !item.active)
            .cloned()
            .map(|item| {
                let switch_id = item.id.clone();
                let remove_id = item.id.clone();
                let on_switch = this.clone();
                let on_remove = this.clone();
                AccountRow::new(item)
                    .on_click(move |_, cx| {
                        if enabled {
                            on_switch.update(cx, |_, cx| {
                                cx.emit(LoginEvent::SwitchAccount(switch_id.clone()))
                            });
                        }
                    })
                    .on_remove(move |_, cx| {
                        if enabled {
                            on_remove.update(cx, |_, cx| {
                                cx.emit(LoginEvent::RemoveAccount(remove_id.clone()))
                            });
                        }
                    })
            });
        card_surface(p, p.panel).child(
            v_flex()
                .relative()
                .p(px(10.))
                .gap(px(2.))
                .when(!enabled, |d| d.opacity(0.5))
                .child(
                    div()
                        .h(px(24.))
                        .px(px(12.))
                        .flex()
                        .items_center()
                        .text_size(px(12.))
                        .text_color(p.text_dim)
                        .child(tr("account.menu.other_accounts")),
                )
                .children(rows),
        )
    }
}

impl Render for LoginScreen {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let card_bg = if p.glass { p.glass_fill } else { p.panel };
        let body = if self.pairing_mode {
            self.phone_card(&p, cx)
        } else {
            self.qr_card(&p, cx)
        };
        let show_others = self.accounts.count() > 1;
        v_flex()
            .id("login-screen")
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .p(px(8.))
            .when_some(self.banner.clone(), |d, banner| {
                d.child(div().w(px(LOGIN_CARD_WIDTH)).max_w_full().child(banner))
            })
            .child(
                card_surface(&p, card_bg)
                    .h(px(LOGIN_CARD_HEIGHT))
                    .child(body.relative()),
            )
            .when(self.kept_conversations, |d| d.child(self.kept_row(&p, cx)))
            .when(show_others, |d| d.child(self.others_card(&p, cx)))
    }
}

/// Sizes derived from the pane (`HomeScreen` private properties).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HomeMetrics {
    pub compact: bool,
    pub section_gap: f32,
    pub brand_height: f32,
    pub tile_height: f32,
    pub illustration_height: f32,
    pub content_width: f32,
}

pub const HOME_SUBTITLE_BLOCK: f32 = 44.0;

pub fn home_metrics(width: f32, height: f32) -> HomeMetrics {
    let compact = height < 540.0;
    let section_gap = if compact { 14.0 } else { 26.0 };
    let brand_height = if compact { 46.0 } else { 60.0 };
    let tile_height = if compact { 88.0 } else { 104.0 };
    let room = height - section_gap * 2.0 - brand_height - HOME_SUBTITLE_BLOCK - tile_height - 24.0;
    let illustration_height = 260.0f32.min(height * 0.37).min(width * 0.6).min(room).max(0.0);
    HomeMetrics {
        compact,
        section_gap,
        brand_height,
        tile_height,
        illustration_height,
        content_width: (width - 40.0).min(520.0).max(0.0),
    }
}

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct HomeScreen {
    pane: Option<(f32, f32)>,
    on_conversations: Option<Handler>,
    on_groups: Option<Handler>,
    on_settings: Option<Handler>,
}

impl HomeScreen {
    pub fn new() -> Self {
        Self { pane: None, on_conversations: None, on_groups: None, on_settings: None }
    }

    /// Size of the pane the page fills. Without it the window viewport minus
    /// the sidebar is used, which ignores the icon rail.
    #[allow(dead_code)]
    pub fn pane_size(mut self, width: f32, height: f32) -> Self {
        self.pane = Some((width, height));
        self
    }

    pub fn on_conversations(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_conversations = Some(Rc::new(handler));
        self
    }

    pub fn on_groups(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_groups = Some(Rc::new(handler));
        self
    }

    pub fn on_settings(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_settings = Some(Rc::new(handler));
        self
    }
}

fn home_background(p: &Palette) -> Background {
    let (from, to) = match (p.glass, p.dark) {
        (true, true) => (Color(0x1a3a_4440), Color(0x0b15_1b40)),
        (true, false) => (Color(0xffff_ff70), Color(0xe7f4_ee50)),
        (false, true) => (Color(0x152c_32ff), Color(0x0d19_1fff)),
        (false, false) => (Color(0xe7f4_eeff), Color(0xedf4_f3ff)),
    };
    linear_gradient(145.0, linear_color_stop(from.hsla(), 0.0), linear_color_stop(to.hsla(), 1.0))
}

/// The four faint swooshes behind the content (`Path` in home-screen.slint).
fn home_swooshes(p: &Palette) -> impl IntoElement {
    let stroke = if p.dark { Color(0x54c9_a309) } else { Color(0x0080_690c) };
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let sx = f32::from(bounds.size.width) / 650.0;
            let sy = f32::from(bounds.size.height) / 700.0;
            let at = |x: f32, y: f32| bounds.origin + point(px(x * sx), px(y * sy));
            let mut builder = PathBuilder::stroke(px(1.));
            for dy in [0.0, 30.0, 60.0, 90.0] {
                builder.move_to(at(-60.0, 490.0 + dy));
                builder.cubic_bezier_to(
                    at(720.0, 380.0 + dy),
                    at(130.0 + dy * 2.0 / 3.0, 310.0 + dy),
                    at(330.0 + dy * 2.0 / 3.0, 690.0 + dy),
                );
            }
            if let Ok(path) = builder.build() {
                window.paint_path(path, stroke.rgba());
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

fn home_tile(
    id: &'static str,
    icon: AppIcon,
    text: String,
    height: f32,
    p: &Palette,
    handler: Option<Handler>,
) -> impl IntoElement {
    let rest_bg = if p.glass {
        p.glass_fill_soft
    } else if p.dark {
        Color(0x1729_2eff)
    } else {
        Color(0xffff_ffb3)
    };
    let (hover, selected, accent, border) = (p.hover, p.selected, p.accent, p.border);
    let ring = p.focus_ring();
    let icon_gap = (height * 0.34 - 25.0).max(0.0);
    div()
        .id(id)
        .group(id)
        .flex_1()
        .min_w_0()
        .h(px(height))
        .flex()
        .flex_col()
        .items_center()
        .pt(px(height * 0.19))
        .rounded(px(14.))
        .border_1()
        .border_color(border)
        .bg(rest_bg)
        .cursor_pointer()
        .focusable()
        .role(Role::Button)
        .aria_label(text.clone())
        .hover(move |s| s.border_color(accent).bg(hover))
        .active(move |s| s.bg(selected))
        .focus_visible(move |s| s.shadow(ring))
        .child(
            div()
                .flex_shrink_0()
                .size(px(25.))
                .text_color(p.icon)
                .group_hover(id, move |s| s.text_color(accent))
                .child(icon.icon().with_size(px(25.))),
        )
        .child(
            div()
                .flex_1()
                .w_full()
                .px(px(8.))
                .mt(px(icon_gap))
                .flex()
                .items_center()
                .justify_center()
                .text_center()
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.text)
                .child(text),
        )
        .when_some(handler, |d, handler| {
            d.on_click(move |_, window, cx| handler(window, cx))
        })
}

impl RenderOnce for HomeScreen {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let (width, height) = self.pane.unwrap_or_else(|| {
            let v = window.viewport_size();
            ((f32::from(v.width) - super::shell::SIDEBAR_WIDTH).max(0.0), f32::from(v.height))
        });
        let m = home_metrics(width, height);
        let brand_size = if m.compact { 38.0 } else { 48.0 };
        let brand_green = if p.dark { Color(0x40e6_a0ff) } else { Color(0x008b_59ff) };
        let illustration_width = m.content_width.min(m.illustration_height * 1.5);
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(home_background(&p))
            .flex()
            .items_center()
            .justify_center()
            .child(home_swooshes(&p))
            .child(
                v_flex()
                    .w(px(m.content_width))
                    .items_center()
                    .child(
                        div()
                            .w(px(illustration_width))
                            .h(px(m.illustration_height))
                            .child(
                                img(illustration_source())
                                    .size_full()
                                    .object_fit(ObjectFit::Contain),
                            ),
                    )
                    .child(div().h(px(m.section_gap)))
                    .child(
                        h_flex()
                            .h(px(m.brand_height))
                            .items_center()
                            .text_size(px(brand_size))
                            .font_weight(FontWeight::BOLD)
                            .child(div().text_color(p.text).child("Zap"))
                            .child(div().text_color(brand_green).child("ive")),
                    )
                    .child(
                        div()
                            .mt(px(8.))
                            .h(px(36.))
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_center()
                            .text_size(px(if m.compact { 14.0 } else { 16.0 }))
                            .text_color(p.text_dim)
                            .child(tr("chat.empty.select_conversation")),
                    )
                    .child(div().h(px(m.section_gap)))
                    .child(
                        h_flex()
                            .w_full()
                            .h(px(m.tile_height))
                            .gap(px(12.))
                            .child(home_tile(
                                "home-conversations",
                                AppIcon::MessageCircle,
                                tr("home.stats.conversations"),
                                m.tile_height,
                                &p,
                                self.on_conversations,
                            ))
                            .child(home_tile(
                                "home-groups",
                                AppIcon::UsersGroup,
                                tr("home.stats.groups"),
                                m.tile_height,
                                &p,
                                self.on_groups,
                            ))
                            .child(home_tile(
                                "home-settings",
                                AppIcon::Settings,
                                tr("navigation.settings"),
                                m.tile_height,
                                &p,
                                self.on_settings,
                            )),
                    ),
            )
    }
}

/// Loading card. Covers the window while `loading`, fades out over
/// [`SPLASH_FADE_MS`] and then renders nothing (no timer, no animation), so an
/// idle window never redraws for it.
pub struct Splash {
    loading: bool,
    mounted: bool,
    step: usize,
    generation: u64,
    _dots: Option<Task<()>>,
    _fade: Option<Task<()>>,
}

impl Splash {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut splash = Splash {
            loading: true,
            mounted: true,
            step: 0,
            generation: 0,
            _dots: None,
            _fade: None,
        };
        splash._dots = Some(splash.spawn_dots(window, cx));
        splash
    }

    pub fn is_mounted(&self) -> bool {
        self.mounted
    }

    pub fn set_loading(&mut self, loading: bool, window: &mut Window, cx: &mut Context<Self>) {
        if loading == self.loading {
            return;
        }
        self.loading = loading;
        self.generation += 1;
        if loading {
            self.mounted = true;
            self._fade = None;
            self.step = 0;
            self._dots = Some(self.spawn_dots(window, cx));
        } else {
            self._dots = None;
            let exec = cx.background_executor().clone();
            self._fade = Some(cx.spawn_in(window, async move |this, cx| {
                exec.timer(Duration::from_millis(SPLASH_FADE_MS)).await;
                let _ = this.update(cx, |splash, cx| {
                    if !splash.loading {
                        splash.mounted = false;
                        cx.notify();
                    }
                });
            }));
        }
        cx.notify();
    }

    fn spawn_dots(&self, window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        let exec = cx.background_executor().clone();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                exec.timer(Duration::from_millis(SPLASH_DOT_MS)).await;
                let alive = this
                    .update(cx, |splash, cx| {
                        splash.step = (splash.step + 1) % 3;
                        cx.notify();
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
    }
}

impl Render for Splash {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.mounted {
            return div().into_any_element();
        }
        let p = theme::palette(cx);
        let step = self.step;
        let veil = if p.glass { p.glass_fill } else { p.bg };
        let dots = h_flex().justify_center().gap(px(8.)).children((0..3).map(|i| {
            let active = i == step && self.loading;
            div()
                .relative()
                .size(px(9.))
                .rounded_full()
                .bg(p.accent_text)
                .top(px(if active { -5. } else { 0. }))
                .opacity(if active { 1.0 } else { 0.45 })
        }));
        let card = v_flex()
            .relative()
            .w(px(220.))
            .h(px(200.))
            .rounded(px(28.))
            .justify_center()
            .items_center()
            .gap(px(14.))
            .bg(if p.glass { p.glass_fill_soft } else { p.panel })
            .border_1()
            .border_color(if p.glass { p.glass_rim } else { p.border })
            .shadow(vec![
                BoxShadow::new(px(0.), px(0.), p.glass_shadow.hsla()).blur_radius(px(32.)),
            ])
            .when(p.glass, |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .rounded(px(28.))
                        .bg(p.glass_sheen()),
                )
            })
            .child(logo(64.0, 16.0))
            .child(label("Zapive", 20.0, p.text).font_weight(FontWeight::BOLD))
            .child(dots);
        let root = div()
            .id("splash")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(veil)
            .occlude()
            .child(card);
        if self.loading {
            root.into_any_element()
        } else {
            root.with_animation(
                ElementId::named_usize("splash-fade", self.generation as usize),
                Animation::new(Duration::from_millis(SPLASH_FADE_MS)).with_easing(ease_in_out),
                |d, t| d.opacity(1.0 - t),
            )
            .into_any_element()
        }
    }
}

/// Figures shown by the sync page; counts arrive already grouped.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncVm {
    /// 0..=100 as reported by the phone.
    pub percent: i32,
    /// False until the first chunk lands.
    pub started: bool,
    /// Catching up after time away: moving bar instead of a percentage.
    pub catchup: bool,
    pub account: String,
    pub messages: String,
    pub chats: String,
    pub media: String,
    pub files: String,
}

impl SyncVm {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        percent: i32,
        started: bool,
        catchup: bool,
        account: impl Into<String>,
        messages: usize,
        chats: usize,
        media: usize,
        files: usize,
    ) -> Self {
        let locale = current_locale();
        Self {
            percent,
            started,
            catchup,
            account: account.into(),
            messages: group_thousands(messages, locale),
            chats: group_thousands(chats, locale),
            media: group_thousands(media, locale),
            files: group_thousands(files, locale),
        }
    }

    pub fn fraction(&self) -> f32 {
        self.percent.clamp(0, 100) as f32 / 100.0
    }

    pub fn title_key(&self) -> &'static str {
        if !self.started {
            "sync.screen.waiting_title"
        } else if self.percent >= 100 {
            "sync.screen.finishing_title"
        } else {
            "sync.screen.card_title"
        }
    }

    pub fn detail_key(&self) -> &'static str {
        if !self.started {
            "sync.screen.waiting_detail"
        } else if self.percent >= 100 {
            "sync.screen.finishing_detail"
        } else {
            "sync.screen.card_detail"
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncEvent {
    Disconnect,
}

impl EventEmitter<SyncEvent> for SyncScreen {}

/// Full-window page shown while the first history downloads. It swallows
/// input; the only way out is to disconnect. The one-second clock runs only
/// while the page is open.
pub struct SyncScreen {
    open: bool,
    vm: SyncVm,
    seconds: u32,
    _tick: Option<Task<()>>,
}

impl SyncScreen {
    pub fn new() -> Self {
        Self { open: false, vm: SyncVm::default(), seconds: 0, _tick: None }
    }

    pub fn set_vm(&mut self, vm: SyncVm, cx: &mut Context<Self>) {
        self.vm = vm;
        cx.notify();
    }

    pub fn set_open(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if open == self.open {
            return;
        }
        self.open = open;
        if open {
            self.seconds = 0;
            let exec = cx.background_executor().clone();
            self._tick = Some(cx.spawn_in(window, async move |this, cx| {
                loop {
                    exec.timer(Duration::from_millis(SYNC_TICK_MS)).await;
                    let alive = this
                        .update(cx, |screen, cx| {
                            screen.seconds += 1;
                            cx.notify();
                        })
                        .is_ok();
                    if !alive {
                        break;
                    }
                }
            }));
        } else {
            self._tick = None;
        }
        cx.notify();
    }

    fn stat(&self, p: &Palette, icon: AppIcon, value: &str, caption: String) -> impl IntoElement {
        h_flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .child(icon.icon().with_size(px(22.)).text_color(p.icon))
            .child(
                v_flex()
                    .justify_center()
                    .child(
                        label(value.to_owned(), 15.0, p.text).font_weight(FontWeight::BOLD),
                    )
                    .child(label(caption, 12.0, p.text_dim)),
            )
    }

    fn progress_bar(&self, p: &Palette) -> impl IntoElement {
        let track = if p.dark { Color(0xffff_ff14) } else { p.well };
        let fill = div()
            .absolute()
            .top_0()
            .h_full()
            .rounded(px(4.))
            .bg(p.accent_text);
        let bar = if self.vm.catchup {
            fill.w(relative(0.35))
                .left_0()
                .with_animation(
                    "sync-catchup",
                    Animation::new(Duration::from_secs(2))
                        .repeat()
                        .with_easing(bounce(ease_in_out)),
                    |d, t| d.left(relative(0.65 * t)),
                )
                .into_any_element()
        } else {
            fill.left_0().w(relative(self.vm.fraction())).into_any_element()
        };
        div()
            .relative()
            .h(px(8.))
            .rounded(px(4.))
            .overflow_hidden()
            .bg(track)
            .id("sync-progress")
            .role(Role::ProgressIndicator)
            .when(!self.vm.catchup, |d| d.aria_numeric_value(f64::from(self.vm.fraction() * 100.0)))
            .child(bar)
    }

    fn progress_card(&self, p: &Palette) -> impl IntoElement {
        let vm = &self.vm;
        let tile_bg = if p.dark { Color(0x1fd6_8a22) } else { p.chip_active_bg };
        let border = if p.dark { Color(0x39d9_9b44) } else { p.border };
        let divider = || div().w(px(1.)).h_full().bg(p.border);
        v_flex()
            .flex_shrink_0()
            .w(px(SYNC_CARD_WIDTH))
            .max_w_full()
            .h(px(SYNC_CARD_HEIGHT))
            .p(px(22.))
            .gap(px(16.))
            .rounded(px(20.))
            .bg(if p.dark { Color(0xffff_ff0d) } else { p.panel })
            .border_1()
            .border_color(border)
            .child(
                h_flex()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex_shrink_0()
                            .size(px(54.))
                            .rounded(px(14.))
                            .bg(tile_bg)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                AppIcon::Download
                                    .icon()
                                    .with_size(px(28.))
                                    .text_color(p.accent_text),
                            ),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .justify_center()
                            .gap(px(3.))
                            .child(
                                label(tr(vm.title_key()), 16.0, p.text)
                                    .font_weight(FontWeight::BOLD)
                                    .truncate(),
                            )
                            .child(label(tr(vm.detail_key()), 13.0, p.text_dim).truncate()),
                    )
                    .when(!vm.catchup, |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .text_size(px(24.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.accent_text)
                                .child(format!("{}%", vm.percent)),
                        )
                    }),
            )
            .child(self.progress_bar(p))
            .child(
                h_flex()
                    .h(px(44.))
                    .child(self.stat(p, AppIcon::MessageCircle, &vm.messages, tr("sync.screen.messages")))
                    .child(divider())
                    .child(self.stat(p, AppIcon::Users, &vm.chats, tr("sync.screen.chats")))
                    .child(divider())
                    .child(self.stat(p, AppIcon::Photo, &vm.media, tr("sync.screen.media")))
                    .child(divider())
                    .child(self.stat(p, AppIcon::FileText, &vm.files, tr("sync.screen.files"))),
            )
    }
}

impl Render for SyncScreen {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.open {
            return div().into_any_element();
        }
        let p = theme::palette(cx);
        let vm = self.vm.clone();
        let outline = if p.dark { Color(0x39d9_9b44) } else { p.border };
        let disconnect_label = tr("sync.screen.disconnect");
        let ring = p.focus_ring();
        let hover = p.hover;
        v_flex()
            .id("sync-screen")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .overflow_hidden()
            .items_center()
            .justify_center()
            .p(px(24.))
            .bg(if p.dark { Color(0x0412_0fff) } else { p.bg })
            .occlude()
            .child(
                logo(72.0, 20.0)
                    .border_1()
                    .border_color(p.glass_rim_soft),
            )
            .child(
                label("Zapive", 28.0, p.text)
                    .font_weight(FontWeight::BOLD),
            )
            .when(!vm.account.is_empty(), |d| {
                d.child(label(vm.account.clone(), 13.0, p.accent_text))
            })
            .child(div().h(px(28.)))
            .child(
                label(
                    tr(if vm.catchup { "sync.screen.catchup_title" } else { "sync.screen.title" }),
                    24.0,
                    p.text,
                )
                .font_weight(FontWeight::BOLD)
                .id("sync-screen-title")
                .role(Role::Heading),
            )
            .child(div().h(px(8.)))
            .child(label(
                tr(if vm.catchup { "sync.screen.catchup_subtitle" } else { "sync.screen.subtitle" }),
                15.0,
                p.text_dim,
            ))
            .child(div().h(px(26.)))
            .child(self.progress_card(&p))
            .child(div().h(px(18.)))
            .child(label(
                format!("{} {}", tr("sync.screen.elapsed"), format_elapsed(self.seconds)),
                13.0,
                p.text_dim,
            ))
            .child(div().h(px(10.)))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(8.))
                    .child(AppIcon::Lock.icon().with_size(px(16.)).text_color(p.accent_text))
                    .child(label(tr("sync.screen.encrypted"), 13.0, p.text_dim)),
            )
            .child(div().h(px(36.)))
            .child(
                h_flex()
                    .id("sync-disconnect")
                    .w(px(150.))
                    .h(px(40.))
                    .rounded(px(20.))
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .border_1()
                    .border_color(outline)
                    .text_color(p.text)
                    .cursor_pointer()
                    .focusable()
                    .role(Role::Button)
                    .aria_label(disconnect_label.clone())
                    .hover(move |s| s.bg(hover))
                    .focus_visible(move |s| s.shadow(ring))
                    .active(|s| s.opacity(0.84))
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SyncEvent::Disconnect)))
                    .child(AppIcon::Logout.icon().with_size(px(18.)).text_color(p.text))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(disconnect_label),
                    ),
            )
            .child(div().h(px(12.)))
            .child(label(tr("sync.screen.keep_open"), 13.0, p.text_dim))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thousands_follow_the_locale() {
        assert_eq!(group_thousands(0, Locale::En), "0");
        assert_eq!(group_thousands(1234, Locale::En), "1,234");
        assert_eq!(group_thousands(1234567, Locale::Pt), "1.234.567");
        assert_eq!(group_thousands(999, Locale::Pt), "999");
    }

    #[test]
    fn elapsed_is_mm_ss() {
        assert_eq!(format_elapsed(0), "00:00");
        assert_eq!(format_elapsed(65), "01:05");
        assert_eq!(format_elapsed(3600), "60:00");
    }

    #[test]
    fn sync_titles_follow_progress() {
        let mut vm = SyncVm::default();
        assert_eq!(vm.title_key(), "sync.screen.waiting_title");
        vm.started = true;
        vm.percent = 40;
        assert_eq!(vm.title_key(), "sync.screen.card_title");
        vm.percent = 100;
        assert_eq!(vm.detail_key(), "sync.screen.finishing_detail");
        vm.percent = 250;
        assert_eq!(vm.fraction(), 1.0);
        vm.percent = -3;
        assert_eq!(vm.fraction(), 0.0);
    }

    #[test]
    fn home_metrics_match_slint() {
        let m = home_metrics(900.0, 800.0);
        assert!(!m.compact);
        assert_eq!(m.section_gap, 26.0);
        assert_eq!(m.content_width, 520.0);
        assert_eq!(m.illustration_height, 260.0f32.min(800.0 * 0.37));
        let c = home_metrics(300.0, 400.0);
        assert!(c.compact);
        assert_eq!(c.content_width, 260.0);
        assert!(home_metrics(300.0, 100.0).illustration_height >= 0.0);
    }

    #[test]
    fn pairing_failure_keys_are_allowlisted() {
        for key in PAIRING_FAILURE_KEYS {
            assert_eq!(pairing_failure_key(key), key);
            assert!(crate::frontend::i18n::has_key(key));
        }
        assert_eq!(pairing_failure_key("error: raw text"), "pairing.failed");
    }

    #[test]
    fn qr_encodes_and_hides_its_text() {
        let qr = QrMatrix::encode("2@secret,payload").expect("fits");
        assert!(qr.size() >= 21);
        assert!(!format!("{qr:?}").contains("secret"));
        assert!(!qr.runs().is_empty());
        assert!(qr.is_dark(0, 0));
        assert!(!qr.is_dark(qr.size(), 0));
        assert!(qr.module_edge(240.0) > 0.0);
    }
}
