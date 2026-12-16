use std::rc::Rc;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::components::dialog_button::DialogButton;
use super::components::icon_button::IconButton;
use super::components::settings::{SettingsCard, SettingsRow};
use super::components::toggle::Toggle;
use super::icons::AppIcon;
use super::theme::{self, Color};
use super::translation::{self, Emit as TranslationEmit, TranslationAction, TranslationSettingsState};
use crate::frontend::i18n::{tr, tr_args};
use crate::frontend::privacy::PrivacyCategory;
use crate::frontend::settings::{AppSettings, LanguageSetting, ThemeMode, ThemeStyle};

pub const SECTION_GENERAL: &str = "general";
pub const SECTION_APPEARANCE: &str = "appearance";
pub const SECTION_MCP: &str = "mcp";
pub const SECTION_CALLS: &str = "calls";
pub const SECTION_NOTIFICATIONS: &str = "notifications";
pub const SECTION_PRIVACY: &str = "privacy";
pub const SECTION_DOWNLOADS: &str = "downloads";
pub const SECTION_SECURITY: &str = "security";
pub const SECTION_UPDATES: &str = "updates";
pub const SECTION_TRANSLATION: &str = "translation";
pub const SECTION_ACCOUNT: &str = "account";

pub const SECTIONS: [&str; 11] = [
    SECTION_ACCOUNT,
    SECTION_GENERAL,
    SECTION_APPEARANCE,
    SECTION_NOTIFICATIONS,
    SECTION_PRIVACY,
    SECTION_CALLS,
    SECTION_DOWNLOADS,
    SECTION_SECURITY,
    SECTION_UPDATES,
    SECTION_TRANSLATION,
    SECTION_MCP,
];

pub const WALLPAPER_SCALE_MIN: f32 = 0.5;
pub const WALLPAPER_SCALE_MAX: f32 = 2.0;

pub const SILENCE_MINUTES: [i32; 4] = [2, 5, 10, 30];

#[derive(Clone, Debug, Default)]
pub struct SettingsPaneState {
    pub section: Option<&'static str>,
    pub query: String,
    pub app: AppSettings,
    pub autostart: bool,
    pub mcp_enabled: bool,
    pub mcp_url: String,
    pub mcp_token: String,
    pub mcp_token_visible: bool,
    pub update_ready: bool,
    pub mcp_status: String,
    pub graphics_labels: Vec<String>,
    pub graphics_index: usize,
    pub graphics_active: String,
    pub graphics_restart_needed: bool,
    pub wallpaper_scale: f32,
    pub wallpaper_custom: bool,
    pub wallpaper_background: Option<Color>,
    pub wallpaper_foreground: Option<Color>,
    pub mic_devices: Vec<String>,
    pub speaker_devices: Vec<String>,
    pub camera_devices: Vec<String>,
    pub mic_device: String,
    pub speaker_device: String,
    pub camera_device: String,
    pub call_silence_repeat: bool,
    pub call_silence_minutes: i32,
    pub pin_set: bool,
    pub accounts: Vec<AccountEntry>,
    pub can_add_account: bool,
    pub send_receipts: bool,
    pub apply_deletions: bool,
    pub auto_download: AutoDownload,
    pub update_version: String,
    pub update_error: String,
    pub app_version: String,
    pub update_busy: bool,
    pub changelog: ChangelogState,
    pub settings_status: String,
    pub translation: TranslationSettingsState,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AccountEntry {
    pub id: String,
    pub title: String,
    pub detail: String,
    pub active: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AutoDownload {
    pub photos: bool,
    pub audio: bool,
    pub video: bool,
    pub documents: bool,
    pub stickers: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangelogState {
    pub releases: Vec<ReleaseEntry>,
    pub loading: bool,
    pub loaded: bool,
    pub has_more: bool,
    pub error: String,
    pub has_new: bool,
    pub verified: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReleaseEntry {
    pub version: String,
    pub date: String,
    pub notes: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    Mic,
    Speaker,
    Camera,
}

impl DeviceKind {
    pub fn id(self) -> &'static str {
        match self {
            Self::Mic => "mic",
            Self::Speaker => "speaker",
            Self::Camera => "camera",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SettingsEvent {
    Closed,
    Section(&'static str),
    Query(String),
    Setting { key: &'static str, value: &'static str },
    ThemeMode(ThemeMode),
    ThemeStyle(ThemeStyle),
    Language(LanguageSetting),
    GraphicsRenderer(usize),
    WallpaperScale(f32),
    WallpaperReset,
    WallpaperColors { background: Color, foreground: Color },
    WallpaperHex { background: bool, value: String },
    Privacy { category: PrivacyCategory, blurred: bool },
    Notifications(bool),
    NotifyPreviews(bool),
    MessageSound(bool),
    CallSilenceRepeat(bool),
    CallSilenceMinutes(i32),
    Device { kind: DeviceKind, name: String },
    Autostart(bool),
    ShowShortcuts,
    McpEnabled(bool),
    McpCopyConfig,
    McpRegenerateToken,
    McpToggleTokenVisible,
    SavePin { current: String, new: String },
    RemovePin { current: String },
    Logout,
    SwitchAccount(String),
    AddAccount,
    RemoveAccount(String),
    SendReceipts(bool),
    ApplyDeletions(bool),
    AutoDownload { kind: &'static str, enabled: bool },
    ShowWhatsNew,
    ChangelogLoad { more: bool },
    UpdateCheck,
    UpdateApply,
    UpdateRestart,
    Translation(TranslationAction),
}

pub struct SettingsPane {
    state: SettingsPaneState,
    pin_current: String,
    pin_new: String,
    search: Option<Entity<InputState>>,
    hex_input: Option<Entity<InputState>>,
    hex_background: bool,
    token_visible: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SettingsEvent> for SettingsPane {}

impl SettingsPaneState {
    fn wallpaper_bg_color(&self) -> Color {
        self.wallpaper_background.unwrap_or(Color(0x0b1a_20ff))
    }

    fn wallpaper_fg_color(&self) -> Color {
        self.wallpaper_foreground.unwrap_or(Color(0x111b_21ff))
    }
}

impl SettingsPane {
    pub fn new(state: SettingsPaneState) -> Self {
        Self {
            state,
            pin_current: String::new(),
            pin_new: String::new(),
            search: None,
            hex_input: None,
            hex_background: true,
            token_visible: false,
            _subscriptions: Vec::new(),
        }
    }

    pub fn set_state(&mut self, state: SettingsPaneState, cx: &mut Context<Self>) {
        self.state = state;
        cx.notify();
    }

    pub fn state(&self) -> &SettingsPaneState {
        &self.state
    }

    fn emit(&self, event: SettingsEvent, cx: &mut Context<Self>) {
        cx.emit(event);
    }

    fn section(&self) -> &'static str {
        self.state.section.unwrap_or(SECTION_ACCOUNT)
    }

    fn query_matches(&self, haystack: &str) -> bool {
        let query = self.state.query.trim().to_lowercase();
        query.is_empty() || haystack.to_lowercase().contains(&query)
    }

    fn shows(&self, section: &'static str, haystack: impl FnOnce() -> String) -> bool {
        if self.state.query.trim().is_empty() {
            self.section() == section
        } else {
            self.query_matches(&haystack())
        }
    }
}

#[derive(IntoElement)]
pub struct Dropdown {
    id: ElementId,
    options: Vec<SharedString>,
    current: SharedString,
    enabled: bool,
    width: f32,
    label: Option<SharedString>,
    on_select: Option<Rc<dyn Fn(usize, &mut Window, &mut App)>>,
}

impl Dropdown {
    pub fn new(id: impl Into<ElementId>, options: Vec<SharedString>, current: String) -> Self {
        Self {
            id: id.into(),
            options,
            current: current.into(),
            enabled: true,
            width: 210.,
            label: None,
            on_select: None,
        }
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn on_select(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }
}

fn set_dropdown_open(open: &Entity<bool>, value: bool, cx: &mut App) {
    open.update(cx, |state, cx| {
        *state = value;
        cx.notify();
    });
}

impl RenderOnce for Dropdown {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let enabled = self.enabled;
        let open = window.use_keyed_state(
            ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "open".into()),
            cx,
            |_, _| false,
        );
        let is_open = enabled && !self.options.is_empty() && *open.read(cx);
        let display = self.current.clone();
        let cell_open = open.clone();
        let mut cell = div()
            .id(self.id.clone())
            .role(Role::Button)
            .w_full()
            .h(px(34.))
            .px(px(10.))
            .flex()
            .items_center()
            .justify_between()
            .rounded(px(8.))
            .border_1()
            .border_color(p.field_border)
            .bg(p.field)
            .text_color(if enabled { p.text } else { p.text_dim })
            .text_size(px(13.))
            .when(enabled, |d| d.cursor_pointer().hover(move |s| s.bg(p.hover)))
            .when_some(self.label.clone(), |d, label| d.aria_label(label))
            .child(div().truncate().child(display))
            .child(AppIcon::ChevronDown.icon().size(px(14.)).text_color(p.text_dim));
        if enabled && !self.options.is_empty() {
            let next = !is_open;
            cell = cell.on_click(move |_, _, cx| set_dropdown_open(&cell_open, next, cx));
        }

        let mut menu = div()
            .absolute()
            .top(px(38.))
            .left_0()
            .w_full()
            .p(px(4.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .rounded(px(8.))
            .border_1()
            .border_color(p.field_border)
            .bg(p.field)
            .occlude()
            .id(ElementId::NamedChild(
                std::sync::Arc::new(self.id.clone()),
                "menu".into(),
            ))
            .role(Role::ListBox)
            .when_some(self.label.clone(), |d, label| d.aria_label(label))
            .on_mouse_down_out({
                let open = open.clone();
                move |_, _, cx| set_dropdown_open(&open, false, cx)
            });
        for (index, option) in self.options.iter().enumerate() {
            let selected = *option == self.current;
            let pick = self.on_select.clone();
            let option_open = open.clone();
            menu = menu.child(
                div()
                    .id(ElementId::NamedChild(
                        std::sync::Arc::new(self.id.clone()),
                        format!("option-{index}").into(),
                    ))
                    .role(Role::ListBoxOption)
                    .w_full()
                    .h(px(30.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded(px(6.))
                    .text_color(p.text)
                    .text_size(px(13.))
                    .cursor_pointer()
                    .when(selected, |d| d.bg(p.selected))
                    .when(!selected, |d| d.hover(move |s| s.bg(p.hover)))
                    .child(div().truncate().child(option.clone()))
                    .on_click(move |_, window, cx| {
                        set_dropdown_open(&option_open, false, cx);
                        if let Some(handler) = &pick {
                            handler(index, window, cx);
                        }
                    }),
            );
        }

        div()
            .relative()
            .w(px(self.width))
            .h(px(34.))
            .child(cell)
            .when(is_open, |d| d.child(deferred(menu).with_priority(10)))
    }
}

pub fn action_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    enabled: bool,
    primary: bool,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    DialogButton::new(id, label)
        .primary(primary)
        .disabled(!enabled)
        .on_click(move |_, window, cx| on_click(window, cx))
}

fn header(title: SharedString, back: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> impl IntoElement {
    h_flex()
        .h(px(78.))
        .px(px(20.))
        .gap(px(12.))
        .items_center()
        .child(IconButton::app_icon("settings-back", AppIcon::ArrowLeft, tr("accessibility.back")).on_click(back))
        .child(div().text_size(px(20.)).font_weight(FontWeight::BOLD).child(title))
}

impl Render for SettingsPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.search.is_none() {
            let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("settings.search.placeholder")));
            let subscription = cx.subscribe_in(&search, window, |this, state, event: &InputEvent, _window, cx| {
                if let InputEvent::Change = event {
                    let query = state.read(cx).value().to_string();
                    this.state.query = query.clone();
                    this.emit(SettingsEvent::Query(query), cx);
                    cx.notify();
                }
            });
            self._subscriptions.push(subscription);
            self.search = Some(search);
        }
        if self.hex_input.is_none() {
            let hex = cx.new(|cx| InputState::new(window, cx).placeholder(tr("settings.wallpaper.hex_placeholder")));
            self.hex_input = Some(hex);
        }
        let p = theme::palette(cx);
        let width = window.bounds().size.width;
        let sidebar = h_flex()
            .w(px(280.))
            .h_full()
            .bg(p.sidebar)
            .border_r_1()
            .border_color(p.border)
            .child(self.render_sidebar(cx));
        let content = v_flex()
            .flex_1()
            .h_full()
            .min_w(px(0.))
            .child(self.render_content(width, cx));
        h_flex()
            .size_full()
            .bg(p.panel)
            .text_color(p.text)
            .child(sidebar)
            .child(content)
    }
}

impl SettingsPane {
    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let active = self.section();
        let mut list = v_flex().gap(px(4.)).p(px(8.));
        for key in SECTIONS {
            let (title, icon) = category(key);
            let selected = active == key && self.state.query.trim().is_empty();
            let row = h_flex()
                .id(SharedString::from(format!("settings-cat-{key}")))
                .role(Role::Button)
                .aria_label(SharedString::from(title.clone()))
                .h(px(62.))
                .px(px(8.))
                .gap(px(12.))
                .rounded(px(8.))
                .items_center()
                .when(selected, |d| d.bg(p.selected))
                .when(!selected, |d| d.hover(move |s| s.bg(p.hover)))
                .cursor_pointer()
                .child(
                    div()
                        .size(px(38.))
                        .rounded(px(19.))
                        .bg(p.hover)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon.icon().size(px(18.)).text_color(if selected { p.accent } else { p.text })),
                )
                .child(
                    v_flex()
                        .min_w(px(0.))
                        .child(div().text_size(px(14.)).font_weight(FontWeight::MEDIUM).truncate().child(title)),
                )
                .on_click(self.bind_click(cx, move |this, cx| {
                    this.state.section = Some(key);
                    this.state.query.clear();
                    this.emit(SettingsEvent::Section(key), cx);
                    cx.notify();
                }));
            list = list.child(row);
        }
        v_flex()
            .size_full()
            .child(header(
                SharedString::from(tr("settings.title")),
                self.bind_click(cx, |this, cx| this.emit(SettingsEvent::Closed, cx)),
            ))
            .child(
                div()
                    .px(px(12.))
                    .py(px(8.))
                    .child(match &self.search {
                        Some(search) => div().child(Input::new(search)),
                        None => div(),
                    }),
            )
            .child(div().id("settings-categories").flex_1().overflow_y_scroll().child(list))
    }

    fn render_content(&self, width: Pixels, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let margin = (f32::from(width) - 280. - 760.).max(20.) / 2.;
        let body = v_flex()
            .id("settings-body")
            .flex_1()
            .overflow_y_scroll()
            .px(px(margin.max(20.)))
            .py(px(16.))
            .gap(px(20.))
            .max_w(px(760.))
            .child(self.render_cards(cx));
        v_flex()
            .size_full()
            .bg(p.panel)
            .child(body)
    }

    fn render_cards(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut cards = v_flex().gap(px(20.));
        let app = &self.state.app;
        let shows = |s: &'static str| self.shows(s, || tr(&format!("settings.{s}.title")));
        if shows(SECTION_GENERAL) {
            cards = cards.child(self.card_general(cx));
        }
        if shows(SECTION_MCP) {
            cards = cards.child(self.card_mcp(cx));
        }
        if shows(SECTION_APPEARANCE) {
            cards = cards.child(self.card_appearance(cx));
            cards = cards.child(self.card_wallpaper(cx));
        }
        if shows(SECTION_CALLS) {
            cards = cards.child(self.card_calls(cx));
        }
        if shows(SECTION_NOTIFICATIONS) {
            cards = cards.child(self.card_notifications(app, cx));
        }
        if shows(SECTION_PRIVACY) {
            cards = cards.child(self.card_privacy(app, cx));
        }
        if shows(SECTION_DOWNLOADS) {
            cards = cards.child(self.card_downloads(cx));
        }
        if shows(SECTION_SECURITY) {
            cards = cards.child(self.card_security(cx));
        }
        if shows(SECTION_UPDATES) {
            cards = cards.child(self.card_updates(cx));
        }
        if shows(SECTION_TRANSLATION) {
            cards = cards.child(translation::settings_card(
                &self.state.translation,
                self.translation_emit(cx),
                210.,
            ));
        }
        if shows(SECTION_ACCOUNT) {
            cards = cards.child(self.card_account(cx));
        }
        cards
    }

    fn translation_emit(&self, cx: &mut Context<Self>) -> TranslationEmit {
        let entity = cx.entity().downgrade();
        Rc::new(move |action, _window, cx| {
            if let Some(this) = entity.upgrade() {
                this.update(cx, |this, cx| this.emit(SettingsEvent::Translation(action), cx));
            }
        })
    }

    fn card_general(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let on = self.state.autostart;
        SettingsCard::new(tr("settings.general.startup.title")).row(
            SettingsRow::new("settings-autostart", tr("settings.general.launch_at_login"))
                .icon(AppIcon::Settings)
                .control(Toggle::new("settings-autostart-toggle", on, tr("settings.general.launch_at_login")).on_change(
                    self.bind_value(cx, move |this, value: bool, cx| {
                        this.emit(SettingsEvent::Autostart(value), cx);
                    }),
                )),
        )
        .row(
            SettingsRow::new("settings-shortcuts", tr("settings.shortcuts.title"))
                .detail(tr("settings.shortcuts.description"))
                .icon(AppIcon::Settings)
                .on_click(self.bind_click(cx, |this, cx| this.emit(SettingsEvent::ShowShortcuts, cx))),
        )
    }

    fn card_mcp(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let s = &self.state;
        let token_shown = self.token_visible || s.mcp_token_visible;
        let token = if token_shown { s.mcp_token.clone() } else { "•".repeat(s.mcp_token.chars().count()) };
        let toggle_token_label = if token_shown { tr("settings.mcp.hide_token") } else { tr("settings.mcp.show_token") };
        SettingsCard::new(tr("settings.mcp.title"))
            .hint(tr("settings.mcp.warning"))
            .row(
                SettingsRow::new("settings-mcp-enable", tr("settings.mcp.enable"))
                    .detail(tr("settings.mcp.description"))
                    .icon(AppIcon::MessageCircle)
                    .control(Toggle::new("settings-mcp-toggle", s.mcp_enabled, tr("settings.mcp.enable")).on_change(
                        self.bind_value(cx, |this, value: bool, cx| this.emit(SettingsEvent::McpEnabled(value), cx)),
                    )),
            )
            .row(
                v_flex()
                    .px(px(14.))
                    .py(px(8.))
                    .gap(px(6.))
                    .child(div().text_size(px(12.)).text_color(theme::palette(cx).text_dim).child(tr("settings.mcp.url")))
                    .child(
                        div()
                            .id("settings-mcp-url")
                            .role(Role::TextInput)
                            .aria_label(tr("settings.mcp.url"))
                            .h(px(36.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .rounded(px(8.))
                            .child(s.mcp_url.clone()),
                    )
                    .child(div().text_size(px(12.)).child(tr("settings.mcp.token")))
                    .child(
                        div()
                            .id("settings-mcp-token")
                            .role(Role::TextInput)
                            .aria_label(tr("settings.mcp.token"))
                            .h(px(36.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .rounded(px(8.))
                            .child(token),
                    )
                    .child(
                        h_flex()
                            .gap(px(10.))
                            .child(action_button(
                                "settings-mcp-token-toggle",
                                toggle_token_label,
                                true,
                                false,
                                self.bind_action(cx, |this, cx| {
                                    this.token_visible = !this.token_visible;
                                    this.emit(SettingsEvent::McpToggleTokenVisible, cx);
                                    cx.notify();
                                }),
                            ))
                            .child(action_button(
                                "settings-mcp-copy",
                                tr("settings.mcp.copy_config"),
                                s.mcp_enabled,
                                false,
                                self.bind_action(cx, |this, cx| this.emit(SettingsEvent::McpCopyConfig, cx)),
                            ))
                            .child(action_button(
                                "settings-mcp-regen",
                                tr("settings.mcp.regenerate_token"),
                                s.mcp_enabled,
                                false,
                                self.bind_action(cx, |this, cx| this.emit(SettingsEvent::McpRegenerateToken, cx)),
                            )),
                    )
                    .when(!s.mcp_status.is_empty(), |d| {
                        d.child(div().text_size(px(12.)).text_color(theme::palette(cx).text_dim).child(s.mcp_status.clone()))
                    }),
            )
    }

    fn card_appearance(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let s = &self.state;
        let theme_options = vec![
            SharedString::from(tr("settings.appearance.theme_dark")),
            SharedString::from(tr("settings.appearance.theme_light")),
            SharedString::from(tr("settings.appearance.theme_system")),
        ];
        let theme_index = match s.app.theme {
            ThemeMode::Dark => 0,
            ThemeMode::Light => 1,
            ThemeMode::System => 2,
        };
        let style_options = vec![
            SharedString::from(tr("settings.appearance.style_glass")),
            SharedString::from(tr("settings.appearance.style_opaque")),
        ];
        let style_index = match s.app.style {
            ThemeStyle::Glass => 0,
            ThemeStyle::Opaque => 1,
        };
        let language_options = vec![
            SharedString::from(tr("settings.language.system")),
            SharedString::from(tr("translation.language.en")),
            SharedString::from(tr("translation.language.pt")),
        ];
        let language_index = match s.app.language {
            LanguageSetting::System => 0,
            LanguageSetting::En => 1,
            LanguageSetting::Pt => 2,
        };
        let graphics_index = s.graphics_index;
        let graphics_detail = if s.graphics_restart_needed {
            tr("settings.graphics.restart")
        } else if !s.graphics_active.is_empty() {
            tr_args("settings.graphics.active", &[&s.graphics_active])
        } else {
            tr("settings.graphics.renderer.description")
        };
        let mut card = SettingsCard::new(tr("settings.appearance.title"))
            .row(
                SettingsRow::new("settings-theme", tr("settings.appearance.theme"))
                    .detail(tr("settings.appearance.theme.description"))
                    .icon(AppIcon::Eye)
                    .control(
                        Dropdown::new("settings-theme-dropdown", theme_options, theme_options_label(theme_index))
                            .width(210.)
                            .label(tr("settings.appearance.theme"))
                            .on_select(self.bind_value(cx, |this, index: usize, cx| {
                                let mode = [ThemeMode::Dark, ThemeMode::Light, ThemeMode::System]
                                    .get(index)
                                    .copied()
                                    .unwrap_or(ThemeMode::System);
                                let (key, value) = this.state.app.set_theme(mode);
                                this.emit(SettingsEvent::Setting { key, value }, cx);
                                this.emit(SettingsEvent::ThemeMode(mode), cx);
                            })),
                    ),
            )
            .row(
                SettingsRow::new("settings-style", tr("settings.appearance.style"))
                    .detail(tr("settings.appearance.style.description"))
                    .icon(AppIcon::ListDetails)
                    .control(
                        Dropdown::new("settings-style-dropdown", style_options, style_label(style_index))
                            .width(210.)
                            .label(tr("settings.appearance.style"))
                            .on_select(self.bind_value(cx, |this, index: usize, cx| {
                                let style = if index == 0 { ThemeStyle::Glass } else { ThemeStyle::Opaque };
                                let (key, value) = this.state.app.set_style(style);
                                this.emit(SettingsEvent::Setting { key, value }, cx);
                                this.emit(SettingsEvent::ThemeStyle(style), cx);
                            })),
                    ),
            )
            .row(
                SettingsRow::new("settings-language", tr("settings.language.title"))
                    .detail(tr("settings.language.description"))
                    .icon(AppIcon::Users)
                    .control(
                        Dropdown::new("settings-language-dropdown", language_options, language_label(language_index))
                            .width(210.)
                            .label(tr("settings.language.title"))
                            .on_select(self.bind_value(cx, |this, index: usize, cx| {
                                let language = match index {
                                    0 => LanguageSetting::System,
                                    1 => LanguageSetting::En,
                                    _ => LanguageSetting::Pt,
                                };
                                let (key, value) = this.state.app.set_language(language);
                                this.emit(SettingsEvent::Setting { key, value }, cx);
                                this.emit(SettingsEvent::Language(language), cx);
                            })),
                    ),
            );
        if s.graphics_labels.len() > 1 {
            card = card.row(
                SettingsRow::new("settings-graphics", tr("settings.graphics.renderer"))
                    .detail(graphics_detail)
                    .icon(AppIcon::Eye)
                    .control(
                        Dropdown::new(
                            "settings-graphics-dropdown",
                            s.graphics_labels.iter().map(|l| SharedString::from(l.clone())).collect(),
                            s.graphics_labels.get(graphics_index).cloned().unwrap_or_default(),
                        )
                        .width(210.)
                        .label(tr("settings.graphics.renderer"))
                        .on_select(self.bind_value(cx, |this, index: usize, cx| {
                            this.state.graphics_index = index;
                            this.emit(SettingsEvent::GraphicsRenderer(index), cx);
                            cx.notify();
                        })),
                    ),
            );
        }
        card
    }

    fn card_wallpaper(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let s = &self.state;
        let p = theme::palette(cx);
        let reset_enabled = s.wallpaper_custom || (s.wallpaper_scale - 1.0).abs() > f32::EPSILON;
        let scale_pct = (s.wallpaper_scale * 100.0).round() as i32;
        SettingsCard::new(tr("settings.wallpaper.title"))
            .row(
                v_flex()
                    .px(px(14.))
                    .py(px(8.))
                    .gap(px(6.))
                    .child(div().text_size(px(12.)).text_color(p.text_dim).child(tr("settings.wallpaper.scale")))
                    .child(
                        h_flex()
                            .gap(px(10.))
                            .items_center()
                            .child(
                                div()
                                    .id("settings-wallpaper-scale")
                                    .role(Role::Slider)
                                    .aria_label(tr("settings.wallpaper.scale"))
                                    .w(px(150.))
                                    .h(px(6.))
                                    .rounded(px(3.))
                                    .bg(p.hover)
                                    .child(
                                        div()
                                            .h_full()
                                            .rounded(px(3.))
                                            .bg(p.accent)
                                            .w(relative(
                                                ((s.wallpaper_scale - WALLPAPER_SCALE_MIN)
                                                    / (WALLPAPER_SCALE_MAX - WALLPAPER_SCALE_MIN))
                                                    .clamp(0.0, 1.0),
                                            )),
                                    ),
                            )
                            .child(div().text_size(px(12.)).child(format!("{scale_pct}%"))),
                    ),
            )
            .row(
                SettingsRow::new("settings-wallpaper-reset", tr("settings.wallpaper.reset")).control(
                    DialogButton::new("settings-wallpaper-reset-btn", tr("settings.wallpaper.reset_button"))
                        .disabled(!reset_enabled)
                        .on_click(self.bind_click(cx, |this, cx| {
                            this.emit(SettingsEvent::WallpaperReset, cx);
                            this.emit(SettingsEvent::WallpaperScale(1.0), cx);
                        })),
                ),
            )
            .row(self.swatch_row(tr("settings.wallpaper.background"), &WP_BG_PRESETS, true, cx))
            .row(self.swatch_row(tr("settings.wallpaper.foreground"), &WP_FG_PRESETS, false, cx))
            .row(self.hex_row(cx))
    }

    fn swatch_row(&self, label: String, presets: &[u32; 10], background: bool, cx: &mut Context<Self>) -> SettingsRow {
        let mut strip = h_flex().gap(px(6.)).flex_wrap();
        for (index, rgb) in presets.iter().copied().enumerate() {
            let id = SharedString::from(format!("settings-swatch-{}-{index}", if background { "bg" } else { "fg" }));
            let entity = cx.entity().downgrade();
            strip = strip.child(
                div()
                    .id(id)
                    .role(Role::Button)
                    .aria_label(SharedString::from(format!("#{rgb:06x}")))
                    .size(px(22.))
                    .rounded(px(11.))
                    .bg(rgb_color(rgb).rgba())
                    .border_1()
                    .border_color(theme::palette(cx).border)
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        if let Some(this) = entity.upgrade() {
                            this.update(cx, |this, cx| {
                                let (background_color, foreground_color) = if background {
                                    (rgb_color(rgb), this.state.wallpaper_fg_color())
                                } else {
                                    (this.state.wallpaper_bg_color(), rgb_color(rgb))
                                };
                                this.emit(
                                    SettingsEvent::WallpaperColors { background: background_color, foreground: foreground_color },
                                    cx,
                                );
                            });
                        }
                    }),
            );
        }
        SettingsRow::new(SharedString::from(format!("settings-swatches-{}", if background { "bg" } else { "fg" })), label)
            .control(strip)
    }

    fn hex_row(&self, cx: &mut Context<Self>) -> SettingsRow {
        let mut row = h_flex().gap(px(8.)).items_center();
        let target_bg = self.hex_background;
        row = row.child(action_button(
            "settings-hex-target-bg",
            tr("settings.wallpaper.background"),
            true,
            target_bg,
            self.bind_action(cx, |this, cx| {
                this.hex_background = true;
                cx.notify();
            }),
        ));
        row = row.child(action_button(
            "settings-hex-target-fg",
            tr("settings.wallpaper.foreground"),
            true,
            !target_bg,
            self.bind_action(cx, |this, cx| {
                this.hex_background = false;
                cx.notify();
            }),
        ));
        if let Some(input) = &self.hex_input {
            row = row.child(div().w(px(140.)).child(Input::new(input)));
        }
        let entity = cx.entity().downgrade();
        let apply = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            if let Some(this) = entity.upgrade() {
                this.update(cx, |this, cx| {
                    let value = this
                        .hex_input
                        .as_ref()
                        .map(|input| input.read(cx).value().to_string())
                        .unwrap_or_default();
                    let trimmed = value.trim().to_string();
                    if is_hex_color(&trimmed) {
                        let background = this.hex_background;
                        this.emit(SettingsEvent::WallpaperHex { background, value: trimmed }, cx);
                    }
                });
            }
        };
        row = row.child(
            DialogButton::new("settings-hex-apply", tr("settings.wallpaper.hex_apply"))
                .on_click(apply),
        );
        SettingsRow::new("settings-hex", tr("settings.wallpaper.hex")).control(row)
    }

    fn card_calls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let s = &self.state;
        let mut device_row = |id: &'static str,
                          label: String,
                          icon: AppIcon,
                          kind: DeviceKind,
                          devices: &Vec<String>,
                          current: &String| {
            let options: Vec<SharedString> = devices.iter().map(|d| SharedString::from(d.clone())).collect();
            SettingsRow::new(id, label.clone()).icon(icon).control(
                Dropdown::new(id, options, current.clone()).width(200.).label(label).on_select(self.bind_value(
                    cx,
                    move |this, index: usize, cx| {
                        let name = match kind {
                            DeviceKind::Mic => this.state.mic_devices.get(index),
                            DeviceKind::Speaker => this.state.speaker_devices.get(index),
                            DeviceKind::Camera => this.state.camera_devices.get(index),
                        };
                        if let Some(name) = name.cloned() {
                            this.emit(SettingsEvent::Device { kind, name }, cx);
                        }
                    },
                )),
            )
        };
        let minutes_options: Vec<SharedString> =
            SILENCE_MINUTES.iter().map(|m| SharedString::from(tr_args("settings.calls.silence_minutes_option", &[&m.to_string()]))).collect();
        let minutes_current = SILENCE_MINUTES.iter().find(|m| **m == s.call_silence_minutes).map(|m| tr_args("settings.calls.silence_minutes_option", &[&m.to_string()])).unwrap_or_default();
        SettingsCard::new(tr("settings.calls.title"))
            .row(device_row(
                "settings-mic",
                tr("settings.calls.microphone"),
                AppIcon::Microphone,
                DeviceKind::Mic,
                &s.mic_devices,
                &s.mic_device,
            ))
            .row(device_row(
                "settings-speaker",
                tr("settings.calls.speaker"),
                AppIcon::Volume,
                DeviceKind::Speaker,
                &s.speaker_devices,
                &s.speaker_device,
            ))
            .row(device_row(
                "settings-camera",
                tr("settings.calls.camera"),
                AppIcon::Video,
                DeviceKind::Camera,
                &s.camera_devices,
                &s.camera_device,
            ))
            .row(
                SettingsRow::new("settings-silence-repeat", tr("settings.calls.silence_repeat"))
                    .detail(tr("settings.calls.silence_repeat_desc"))
                    .icon(AppIcon::BellOff)
                    .control(
                        Toggle::new("settings-silence-repeat-toggle", s.call_silence_repeat, tr("settings.calls.silence_repeat"))
                            .on_change(self.bind_value(cx, |this, value: bool, cx| {
                                this.emit(SettingsEvent::CallSilenceRepeat(value), cx)
                            })),
                    ),
            )
            .row(
                div().opacity(if s.call_silence_repeat { 1.0 } else { 0.45 }).child(
                SettingsRow::new("settings-silence-minutes", tr("settings.calls.silence_minutes"))
                    .icon(AppIcon::Bell)
                    .control(
                        Dropdown::new("settings-silence-minutes-dropdown", minutes_options, minutes_current)
                            .enabled(s.call_silence_repeat)
                            .width(200.)
                            .label(tr("settings.calls.silence_minutes"))
                            .on_select(self.bind_value(cx, move |this, index: usize, cx| {
                                if let Some(minutes) = SILENCE_MINUTES.get(index) {
                                    this.emit(SettingsEvent::CallSilenceMinutes(*minutes), cx);
                                }
                            })),
                    )
                ),
            )
    }

    fn card_notifications(&self, app: &AppSettings, cx: &mut Context<Self>) -> impl IntoElement {
        SettingsCard::new(tr("settings.notifications.enabled"))
            .row(toggle_row(
                "settings-notifications",
                tr("settings.notifications.enabled"),
                tr("settings.notifications.enabled.description"),
                AppIcon::Bell,
                app.notifications,
                cx,
                |this, value: bool, cx| {
                    let (key, v) = this.state.app.set_notifications(value);
                    this.emit(SettingsEvent::Setting { key, value: v }, cx);
                    this.emit(SettingsEvent::Notifications(value), cx);
                },
            ))
            .row(toggle_row(
                "settings-notify-previews",
                tr("settings.notifications.previews"),
                tr("settings.notifications.previews.description"),
                AppIcon::MessageCircle,
                app.notify_previews,
                cx,
                |this, value: bool, cx| {
                    let (key, v) = this.state.app.set_notify_previews(value);
                    this.emit(SettingsEvent::Setting { key, value: v }, cx);
                    this.emit(SettingsEvent::NotifyPreviews(value), cx);
                },
            ))
            .row(toggle_row(
                "settings-message-sound",
                tr("settings.notifications.sound"),
                tr("settings.notifications.sound_desc"),
                AppIcon::Music,
                app.message_sound,
                cx,
                |this, value: bool, cx| {
                    let (key, v) = this.state.app.set_message_sound(value);
                    this.emit(SettingsEvent::Setting { key, value: v }, cx);
                    this.emit(SettingsEvent::MessageSound(value), cx);
                },
            ))
    }

    fn card_privacy(&self, app: &AppSettings, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = [
            (PrivacyCategory::Names, tr("settings.privacy.blur_names"), AppIcon::Users, app.privacy.names),
            (PrivacyCategory::Photos, tr("settings.privacy.blur_photos"), AppIcon::Photo, app.privacy.photos),
            (PrivacyCategory::Messages, tr("settings.privacy.blur_messages"), AppIcon::MessageCircle, app.privacy.messages),
            (PrivacyCategory::Media, tr("settings.privacy.blur_media"), AppIcon::FileText, app.privacy.media),
        ];
        let mut card = SettingsCard::new(tr("settings.privacy.title")).hint(tr("settings.privacy.hint"));
        for (category, label, icon, blurred) in rows {
            let id: &'static str = category.id();
            card = card.row(
                SettingsRow::new(SharedString::from(format!("settings-privacy-{id}")), label.clone())
                    .icon(icon)
                    .control(Toggle::new(
                        SharedString::from(format!("settings-privacy-{id}-toggle")),
                        blurred,
                        label,
                    )
                    .on_change(self.bind_value(cx, move |this, value: bool, cx| {
                        this.emit(SettingsEvent::Privacy { category, blurred: value }, cx)
                    }))),
            );
        }
        card
    }

    fn card_downloads(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let d = self.state.auto_download;
        let rows: [(&'static str, String, AppIcon, bool); 5] = [
            ("photos", tr("settings.downloads.photos"), AppIcon::Photo, d.photos),
            ("audio", tr("settings.downloads.audio"), AppIcon::Music, d.audio),
            ("video", tr("settings.downloads.videos"), AppIcon::Video, d.video),
            ("documents", tr("settings.downloads.documents"), AppIcon::FileText, d.documents),
            ("stickers", tr("settings.downloads.stickers"), AppIcon::Sticker2, d.stickers),
        ];
        let mut card = SettingsCard::new(tr("settings.downloads.title"));
        for (kind, label, icon, on) in rows {
            card = card.row(
                SettingsRow::new(SharedString::from(format!("settings-download-{kind}")), label.clone())
                    .icon(icon)
                    .control(Toggle::new(
                        SharedString::from(format!("settings-download-{kind}-toggle")),
                        on,
                        label,
                    )
                    .on_change(self.bind_value(cx, move |this, value: bool, cx| {
                        this.emit(SettingsEvent::AutoDownload { kind, enabled: value }, cx)
                    }))),
            );
        }
        card
    }

    fn card_security(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let s = &self.state;
        let p = theme::palette(cx);
        let current = self.pin_current.clone();
        let next = self.pin_new.clone();
        let mut controls = v_flex().px(px(14.)).py(px(8.)).gap(px(8.)).child(
            div().text_size(px(12.)).text_color(p.text_dim).child(if s.pin_set {
                tr("settings.security.pin_enabled_hint")
            } else {
                tr("settings.security.pin_disabled_hint")
            }),
        );
        controls = controls.child(
            div()
                .id("settings-pin-current")
                .role(Role::TextInput)
                .aria_label(tr("settings.security.current_pin"))
                .h(px(36.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(8.))
                .child(if current.is_empty() {
                    div().text_color(p.text_dim).child(tr("settings.security.current_pin"))
                } else {
                    div().child("•".repeat(current.chars().count()))
                }),
        );
        controls = controls.child(
            div()
                .id("settings-pin-new")
                .role(Role::TextInput)
                .aria_label(tr("settings.security.new_pin"))
                .h(px(36.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(8.))
                .child(if next.is_empty() {
                    div().text_color(p.text_dim).child(tr("settings.security.new_pin"))
                } else {
                    div().child("•".repeat(next.chars().count()))
                }),
        );
        controls = controls.child(
            h_flex()
                .gap(px(10.))
                .child(action_button(
                    "settings-pin-save",
                    if s.pin_set { tr("settings.security.change_pin") } else { tr("settings.security.set_pin") },
                    true,
                    true,
                    self.bind_action(cx, |this, cx| {
                        let current = std::mem::take(&mut this.pin_current);
                        let new = std::mem::take(&mut this.pin_new);
                        this.emit(SettingsEvent::SavePin { current, new }, cx);
                        cx.notify();
                    }),
                ))
                .when(s.pin_set, |row| {
                    row.child(action_button(
                        "settings-pin-remove",
                        tr("settings.security.remove_pin"),
                        true,
                        false,
                        self.bind_action(cx, |this, cx| {
                            let current = std::mem::take(&mut this.pin_current);
                            this.emit(SettingsEvent::RemovePin { current }, cx);
                            cx.notify();
                        }),
                    ))
                }),
        );
        SettingsCard::new(tr("settings.security.title")).row(controls)
    }

    fn card_updates(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let s = &self.state;
        let p = theme::palette(cx);
        let status = if !s.update_error.is_empty() {
            s.update_error.clone()
        } else if !s.update_version.is_empty() {
            tr_args("update.version.available", &[&s.update_version])
        } else {
            tr_args("settings.updates.current", &[&s.app_version])
        };
        let mut card = SettingsCard::new(tr("settings.updates.current")).row(
            SettingsRow::new("settings-update-status", status)
                .detail(s.settings_status.clone())
                .icon(AppIcon::Settings)
                .control(action_button(
                    "settings-update-check",
                    tr("settings.updates.check"),
                    !s.update_busy,
                    false,
                    self.bind_action(cx, |this, cx| this.emit(SettingsEvent::UpdateCheck, cx)),
                )),
        );
        if s.update_ready {
            card = card.row(
                SettingsRow::new("settings-update-restart", tr("update.action.restart"))
                    .detail(tr_args("settings.about.update_restart_required", &[&s.update_version]))
                    .control(action_button(
                        "settings-update-restart-btn",
                        tr("update.action.restart"),
                        !s.update_busy,
                        true,
                        self.bind_action(cx, |this, cx| this.emit(SettingsEvent::UpdateRestart, cx)),
                    )),
            );
        }
        if !s.update_version.is_empty() {
            card = card.row(
                SettingsRow::new("settings-update-apply", tr("update.action.install"))
                    .control(action_button(
                        "settings-update-apply-btn",
                        tr("update.action.install"),
                        !s.update_busy,
                        true,
                        self.bind_action(cx, |this, cx| this.emit(SettingsEvent::UpdateApply, cx)),
                    )),
            );
        }
        let log = &s.changelog;
        let mut history = v_flex().px(px(14.)).py(px(8.)).gap(px(6.));
        if log.loading {
            history = history.child(div().text_size(px(12.)).text_color(p.text_dim).child(tr("settings.changelog.loading")));
        }
        if !log.error.is_empty() {
            history = history.child(div().text_size(px(12.)).text_color(p.text_dim).child(log.error.clone()));
        }
        for release in &log.releases {
            history = history.child(
                v_flex()
                    .gap(px(2.))
                    .child(div().text_size(px(13.)).font_weight(FontWeight::BOLD).child(release.version.clone()))
                    .child(div().text_size(px(12.)).text_color(p.text_dim).child(release.date.clone()))
                    .child(div().text_size(px(12.)).child(release.notes.clone())),
            );
        }
        if log.has_more {
            history = history.child(action_button(
                "settings-changelog-more",
                tr("settings.changelog.more"),
                !log.loading,
                false,
                self.bind_action(cx, |this, cx| this.emit(SettingsEvent::ChangelogLoad { more: true }, cx)),
            ));
        }
        card.row(history)
            .row(
                SettingsRow::new("settings-whats-new", tr("update.whats_new.title"))
                    .detail(tr("update.whats_new.title"))
                    .icon(AppIcon::ListDetails)
                    .on_click(self.bind_click(cx, |this, cx| this.emit(SettingsEvent::ShowWhatsNew, cx))),
            )
    }

    fn card_account(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let s = &self.state;
        let mut card = SettingsCard::new(tr("settings.account.title"));
        for account in &s.accounts {
            let id = account.id.clone();
            let switch_id = id.clone();
            let remove_id = id.clone();
            card = card.row(
                SettingsRow::new(SharedString::from(format!("settings-account-{}", account.id)), account.title.clone())
                    .detail(account.detail.clone())
                    .icon(AppIcon::Users)
                    .control(h_flex().gap(px(8.)).when(!account.active, |row| {
                        row.child(action_button(
                            SharedString::from(format!("settings-account-switch-{}", account.id)),
                            tr("account.menu.add"),
                            true,
                            false,
                            self.bind_action(cx, move |this, cx| {
                                this.emit(SettingsEvent::SwitchAccount(switch_id.clone()), cx)
                            }),
                        ))
                    }).child(action_button(
                        SharedString::from(format!("settings-account-remove-{}", account.id)),
                        tr("settings.account.remove"),
                        true,
                        false,
                        self.bind_action(cx, move |this, cx| this.emit(SettingsEvent::RemoveAccount(remove_id.clone()), cx)),
                    ))),
            );
        }
        card = card.row(
            SettingsRow::new("settings-account-add", tr("account.menu.add"))
                .icon(AppIcon::UserPlus)
                .control(action_button(
                    "settings-account-add-btn",
                    tr("account.menu.add"),
                    s.can_add_account,
                    false,
                    self.bind_action(cx, |this, cx| this.emit(SettingsEvent::AddAccount, cx)),
                )),
        );
        card = card.row(toggle_row(
            "settings-send-receipts",
            tr("settings.privacy.read_receipts"),
            tr("settings.privacy.read_receipts"),
            AppIcon::Check,
            s.send_receipts,
            cx,
            |this, value: bool, cx| this.emit(SettingsEvent::SendReceipts(value), cx),
        ));
        card = card.row(toggle_row(
            "settings-apply-deletions",
            tr("settings.privacy.apply_deletions"),
            tr("settings.privacy.apply_deletions"),
            AppIcon::Trash,
            s.apply_deletions,
            cx,
            |this, value: bool, cx| this.emit(SettingsEvent::ApplyDeletions(value), cx),
        ));
        card.row(
            SettingsRow::new("settings-logout", tr("settings.account.logout_action"))
                .icon(AppIcon::ArrowLeft)
                .control(DialogButton::new("settings-logout-btn", tr("settings.account.logout_action")).danger(true).on_click(
                    self.bind_click(cx, |this, cx| this.emit(SettingsEvent::Logout, cx)),
                )),
        )
    }
}

impl SettingsPane {

    fn bind_action(
        &self,
        cx: &mut Context<Self>,
        handler: impl Fn(&mut SettingsPane, &mut Context<SettingsPane>) + 'static,
    ) -> impl Fn(&mut Window, &mut App) + 'static {
        let entity = cx.entity().downgrade();
        move |_, cx| {
            if let Some(this) = entity.upgrade() {
                this.update(cx, |this, cx| handler(this, cx));
            }
        }
    }

    fn bind_click(
        &self,
        cx: &mut Context<Self>,
        handler: impl Fn(&mut SettingsPane, &mut Context<SettingsPane>) + 'static,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let entity = cx.entity().downgrade();
        move |_, _, cx| {
            if let Some(this) = entity.upgrade() {
                this.update(cx, |this, cx| handler(this, cx));
            }
        }
    }

    fn bind_value<T: 'static>(
        &self,
        cx: &mut Context<Self>,
        handler: impl Fn(&mut SettingsPane, T, &mut Context<SettingsPane>) + 'static,
    ) -> impl Fn(T, &mut Window, &mut App) + 'static {
        bind_value_fn(cx, handler)
    }
}

const WP_BG_PRESETS: [u32; 10] = [0xefeae2, 0xe3f0ea, 0xe8eef9, 0xf6e9ee, 0xfff4d6, 0x0b1a20, 0x101c23, 0x1b1f2a, 0x1d2a22, 0x2a1d2a];
const WP_FG_PRESETS: [u32; 10] = [0x111b21, 0x008069, 0x1b4f9c, 0x9c1b5a, 0x7a5200, 0xffffff, 0x7be0c4, 0x9bbcf5, 0xf5a3c8, 0xffd37a];

fn is_hex_color(value: &str) -> bool {
    let digits = value.strip_prefix('#').unwrap_or(value);
    digits.len() == 6 && digits.chars().all(|c| c.is_ascii_hexdigit())
}

fn rgb_color(rgb: u32) -> Color {
    Color((rgb << 8) | 0xff)
}

fn bind_value_fn<T: 'static>(
    cx: &mut Context<SettingsPane>,
    handler: impl Fn(&mut SettingsPane, T, &mut Context<SettingsPane>) + 'static,
) -> impl Fn(T, &mut Window, &mut App) + 'static {
    let entity = cx.entity().downgrade();
    move |value, _, cx| {
        if let Some(this) = entity.upgrade() {
            this.update(cx, |this, cx| handler(this, value, cx));
        }
    }
}

fn category(key: &'static str) -> (String, AppIcon) {
    match key {
        SECTION_GENERAL => (tr("settings.general.startup.title"), AppIcon::Settings),
        SECTION_APPEARANCE => (tr("settings.appearance.title"), AppIcon::Eye),
        SECTION_MCP => (tr("settings.mcp.title"), AppIcon::MessageCircle),
        SECTION_CALLS => (tr("settings.calls.title"), AppIcon::Microphone),
        SECTION_NOTIFICATIONS => (tr("settings.notifications.enabled"), AppIcon::Bell),
        SECTION_PRIVACY => (tr("settings.privacy.title"), AppIcon::Users),
        SECTION_DOWNLOADS => (tr("settings.downloads.title"), AppIcon::Photo),
        SECTION_SECURITY => (tr("settings.security.title"), AppIcon::Settings),
        SECTION_UPDATES => (tr("settings.updates.title"), AppIcon::ListDetails),
        SECTION_TRANSLATION => (tr("translation.settings.title"), AppIcon::Translate),
        _ => (tr("settings.account.title"), AppIcon::Users),
    }
}

fn theme_options_label(index: usize) -> String {
    match index {
        0 => tr("settings.appearance.theme_dark"),
        1 => tr("settings.appearance.theme_light"),
        _ => tr("settings.appearance.theme_system"),
    }
}

fn style_label(index: usize) -> String {
    if index == 0 { tr("settings.appearance.style_glass") } else { tr("settings.appearance.style_opaque") }
}

fn language_label(index: usize) -> String {
    match index {
        0 => tr("settings.language.system"),
        1 => tr("translation.language.en"),
        _ => tr("translation.language.pt"),
    }
}

fn toggle_row(
    id: &'static str,
    label: String,
    detail: String,
    icon: AppIcon,
    on: bool,
    cx: &mut Context<SettingsPane>,
    apply: impl Fn(&mut SettingsPane, bool, &mut Context<SettingsPane>) + Clone + 'static,
) -> SettingsRow {
    let toggle_label = label.clone();
    SettingsRow::new(id, label)
        .detail(detail)
        .icon(icon)
        .control(Toggle::new(SharedString::from(format!("{id}-toggle")), on, toggle_label).on_change(bind_value_fn(
            cx,
            move |this, value: bool, cx| apply(this, value, cx),
        )))
}
