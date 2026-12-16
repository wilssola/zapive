use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    ActiveTheme, Icon, Theme, ThemeMode, TitleBar, VirtualListScrollHandle, WindowExt, h_flex,
    v_flex, v_virtual_list,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

pub const CHATS: usize = 10_000;
const ROW_H: f32 = 64.0;

const PT_PO: &str = include_str!("../../../i18n/pt/LC_MESSAGES/zapive.po");
const EN_PO: &str = include_str!("../../../i18n/en_US/LC_MESSAGES/zapive.po");

#[derive(Clone)]
pub struct Opts {
    pub dark: bool,
    pub bg: WindowBackgroundAppearance,
    pub lang: String,
    pub native_titlebar: bool,
    pub bench: bool,
    pub exit_after: Option<u64>,
    pub open_dialog: bool,
    pub s0b: bool,
    pub s0b_script: bool,
    pub noto: bool,
    pub step_secs: u64,
}

impl Opts {
    pub fn parse() -> Self {
        let mut o = Opts {
            dark: false,
            bg: WindowBackgroundAppearance::Opaque,
            lang: "pt".into(),
            native_titlebar: false,
            bench: false,
            exit_after: None,
            open_dialog: false,
            s0b: false,
            s0b_script: false,
            noto: false,
            step_secs: 3,
        };
        for a in std::env::args().skip(1) {
            match a.as_str() {
                "--dark" => o.dark = true,
                "--bench" => o.bench = true,
                "--native-titlebar" => o.native_titlebar = true,
                "--open-dialog" => o.open_dialog = true,
                "--s0b" => o.s0b = true,
                "--s0b-script" => {
                    o.s0b = true;
                    o.s0b_script = true;
                }
                "--noto" => o.noto = true,
                _ => {
                    if let Some(v) = a.strip_prefix("--bg=") {
                        o.bg = parse_bg(v);
                    } else if let Some(v) = a.strip_prefix("--lang=") {
                        o.lang = v.into();
                    } else if let Some(v) = a.strip_prefix("--step=") {
                        o.step_secs = v.parse().unwrap_or(3);
                    } else if let Some(v) = a.strip_prefix("--exit-after=") {
                        o.exit_after = v.parse().ok();
                    }
                }
            }
        }
        o
    }
}

pub fn parse_bg(v: &str) -> WindowBackgroundAppearance {
    match v {
        "mica" => WindowBackgroundAppearance::MicaBackdrop,
        "mica-alt" => WindowBackgroundAppearance::MicaAltBackdrop,
        "acrylic" | "blurred" => WindowBackgroundAppearance::Blurred,
        "transparent" => WindowBackgroundAppearance::Transparent,
        _ => WindowBackgroundAppearance::Opaque,
    }
}

fn next_bg(b: WindowBackgroundAppearance) -> WindowBackgroundAppearance {
    use WindowBackgroundAppearance::*;
    match b {
        Opaque => MicaBackdrop,
        MicaBackdrop => MicaAltBackdrop,
        MicaAltBackdrop => Blurred,
        Blurred => Transparent,
        Transparent => Opaque,
    }
}

/// Runtime gettext-style catalog read from the app's own .po files.
pub struct Catalog(HashMap<String, String>);

impl Catalog {
    pub fn load(lang: &str) -> Self {
        let src = if lang.starts_with("en") { EN_PO } else { PT_PO };
        let mut map = HashMap::new();
        let (mut id, mut val): (Option<String>, String) = (None, String::new());
        let mut target = 0u8; // 1 = msgid, 2 = msgstr
        let unq = |s: &str| -> String {
            let s = s.trim();
            let s = s.strip_prefix('"').unwrap_or(s);
            let s = s.strip_suffix('"').unwrap_or(s);
            s.replace("\\n", "\n").replace("\\\"", "\"").replace("\\\\", "\\")
        };
        let mut cur_id = String::new();
        let flush = |id: &mut Option<String>, val: &mut String, map: &mut HashMap<String, String>| {
            if let Some(k) = id.take() {
                if !k.is_empty() && !val.is_empty() {
                    map.insert(k, std::mem::take(val));
                }
            }
            val.clear();
        };
        for line in src.lines() {
            if let Some(r) = line.strip_prefix("msgid ") {
                flush(&mut id, &mut val, &mut map);
                cur_id = unq(r);
                id = Some(cur_id.clone());
                target = 1;
            } else if let Some(r) = line.strip_prefix("msgstr ") {
                val = unq(r);
                target = 2;
            } else if line.starts_with("msgid_plural") || line.starts_with("msgstr[") {
                target = 0;
            } else if line.starts_with('"') {
                match target {
                    1 => {
                        cur_id.push_str(&unq(line));
                        id = Some(cur_id.clone());
                    }
                    2 => val.push_str(&unq(line)),
                    _ => {}
                }
            }
        }
        flush(&mut id, &mut val, &mut map);
        Catalog(map)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn t(&self, key: &str) -> SharedString {
        self.0
            .get(key)
            .cloned()
            .unwrap_or_else(|| key.to_string())
            .into()
    }
}

struct Chat {
    name: String,
    preview: String,
    time: String,
    unread: u32,
}

fn make_chats() -> Vec<Chat> {
    let names = [
        "Ana Souza", "Grupo Família 👨‍👩‍👧", "山田 太郎", "Дмитрий", "مرحبا أحمد", "João Pedro", "Equipe Zapive 🚀",
    ];
    let previews = [
        "Bom dia! Tudo certo para hoje? 😀",
        "Foto 📷 enviada às 12:40",
        "Reunião remarcada para as 15h 🎉",
        "ok 👍",
        "こんにちは、元気ですか？",
        "Áudio 0:42 🎤",
    ];
    (0..CHATS)
        .map(|i| Chat {
            name: format!("{} #{}", names[i % names.len()], i),
            preview: previews[(i * 3) % previews.len()].to_string(),
            time: format!("{:02}:{:02}", (i / 60) % 24, i % 60),
            unread: if i % 7 == 0 { (i % 12) as u32 + 1 } else { 0 },
        })
        .collect()
}

#[derive(Clone, Copy)]
struct Palette {
    bg: Hsla,
    fg: Hsla,
    muted_fg: Hsla,
    border: Hsla,
    panel: Hsla,
    hover: Hsla,
    active: Hsla,
    primary: Hsla,
    primary_fg: Hsla,
    danger: Hsla,
    success: Hsla,
}

fn palette(cx: &App) -> Palette {
    let t = cx.theme();
    Palette {
        bg: t.background,
        fg: t.foreground,
        muted_fg: t.muted_foreground,
        border: t.border,
        panel: t.sidebar,
        hover: t.list_hover,
        active: t.list_active,
        primary: t.primary,
        primary_fg: t.primary_foreground,
        danger: t.danger,
        success: t.success,
    }
}

pub struct Spike {
    opts: Opts,
    cat: Catalog,
    chats: Vec<Chat>,
    sizes: Rc<Vec<Size<Pixels>>>,
    scroll: VirtualListScrollHandle,
    scroll_ix: usize,
    selected: usize,
    dark: bool,
    bg: WindowBackgroundAppearance,
    input: Entity<TextareaState>,
    notifications: bool,
    renders: u64,
    #[cfg(target_os = "macos")]
    native_panes: Vec<gpui_s0::glass::NativePane>,
    last_render: Option<Instant>,
    render_intervals_ms: Vec<f32>,
    started: Instant,
    last_renders: u64,
    ticks: u64,
}

impl Spike {
    #[cfg(target_os = "macos")]
    pub fn retain_native_pane(&mut self, pane: gpui_s0::glass::NativePane) {
        self.native_panes.push(pane);
    }

    pub fn new(opts: Opts, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let cat = Catalog::load(&opts.lang);
        println!("[s0] i18n lang={} keys={} settings.title={:?} logout.title={:?}", opts.lang, cat.len(), cat.t("settings.title"), cat.t("logout.title"));
        println!(
            "[s0] window scale_factor={} viewport={:?} appearance={:?} maximized={}",
            window.scale_factor(),
            window.viewport_size(),
            window.appearance(),
            window.is_maximized()
        );
        cx.observe_window_bounds(window, |_, window, _| {
            println!(
                "[s0] bounds-changed viewport={:?} scale_factor={}",
                window.viewport_size(),
                window.scale_factor()
            );
        })
        .detach();

        let text = "Olá! 😀🎉👨‍👩‍👧 emoji ZWJ\nمرحبا بالعالم (RTL)\n日本語のテキスト 🇧🇷\nLinha 4 com acentuação: ção, ã, é";
        let placeholder = cat.t("search.none");
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(3, 8)
                .placeholder(placeholder)
                .default_value(text)
        });

        let sizes = Rc::new((0..CHATS).map(|_| size(px(340.), px(ROW_H))).collect::<Vec<_>>());
        let exec = cx.background_executor().clone();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                exec.timer(Duration::from_secs(1)).await;
                let done = this
                    .update_in(cx, |this, window, cx| this.tick(window, cx))
                    .unwrap_or(true);
                if done {
                    break;
                }
            }
        })
        .detach();

        if opts.open_dialog {
            let cat2 = Catalog::load(&opts.lang);
            window.defer(cx, move |window, cx| open_modal(&cat2, window, cx));
        }

        Spike {
            dark: opts.dark,
            bg: opts.bg,
            opts,
            cat,
            chats: make_chats(),
            sizes,
            scroll: VirtualListScrollHandle::new(),
            scroll_ix: 0,
            selected: 0,
            input,
            notifications: true,
            renders: 0,
            #[cfg(target_os = "macos")]
            native_panes: Vec::new(),
            last_render: None,
            render_intervals_ms: Vec::new(),
            started: Instant::now(),
            last_renders: 0,
            ticks: 0,
        }
    }

    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.ticks += 1;
        let renders = self.renders - self.last_renders;
        self.last_renders = self.renders;
        println!(
            "[s0] t={}s renders_per_sec={} total_renders={} scroll_ix={}",
            self.ticks, renders, self.renders, self.scroll_ix
        );
        if self.opts.bench && self.ticks == 3 {
            window.resize(size(px(900.), px(600.)));
            println!("[s0] resize -> 900x600 requested");
        }
        if self.opts.bench && self.ticks == 5 {
            window.resize(size(px(1100.), px(720.)));
            println!("[s0] resize -> 1100x720 requested");
        }
        if self.ticks == 2 || self.ticks == 6 {
            rss("rss");
        }
        if let Some(n) = self.opts.exit_after {
            if self.ticks >= n {
                self.summary();
                cx.quit();
                return true;
            }
        }
        false
    }

    fn summary(&self) {
        let mut v = self.render_intervals_ms.clone();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        if v.is_empty() {
            println!("[s0] summary: no render intervals recorded");
            return;
        }
        let avg = v.iter().sum::<f32>() / v.len() as f32;
        let p95 = v[(v.len() as f32 * 0.95) as usize % v.len()];
        let p99 = v[(v.len() as f32 * 0.99) as usize % v.len()];
        let max = *v.last().unwrap();
        let secs = self.started.elapsed().as_secs_f32();
        println!(
            "[s0] summary: renders={} secs={:.1} renders_per_sec_avg={:.1} render_interval_ms avg={:.2} p95={:.2} p99={:.2} max={:.2} (render-call cadence, NOT presented FPS)",
            self.renders,
            secs,
            self.renders as f32 / secs,
            avg,
            p95,
            p99,
            max
        );
    }

    fn row(&self, ix: usize, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let chat = &self.chats[ix];
        let selected = ix == self.selected;
        let hue = ((ix * 37) % 360) as f32 / 360.0;
        let initial: String = chat.name.chars().next().map(|c| c.to_string()).unwrap_or_default();
        let label = format!("{}, {}", chat.name, chat.preview);
        let unread = chat.unread;
        h_flex()
            .id(("chat", ix))
            .role(Role::ListItem)
            .aria_label(label)
            .h(px(ROW_H))
            .w_full()
            .px_3()
            .gap_3()
            .items_center()
            .when(selected, |d| d.bg(p.active))
            .hover(|s| s.bg(p.hover))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selected = ix;
                cx.notify();
            }))
            .child(
                div()
                    .flex_none()
                    .size_10()
                    .rounded_full()
                    .bg(hsla(hue, 0.5, 0.45, 1.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(white())
                    .child(initial),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        h_flex()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(chat.name.clone()),
                            )
                            .child(div().flex_none().text_xs().text_color(p.muted_fg).child(chat.time.clone())),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .truncate()
                                    .text_sm()
                                    .text_color(p.muted_fg)
                                    .child(chat.preview.clone()),
                            )
                            .when(unread > 0, |d| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .px_1p5()
                                        .rounded_full()
                                        .bg(p.primary)
                                        .text_color(p.primary_fg)
                                        .text_xs()
                                        .child(format!("{unread}")),
                                )
                            }),
                    ),
            )
            .into_any_element()
    }
}

fn rss(tag: &str) {
    let pid = std::process::id();
    let out = std::process::Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
        .output();
    if let Ok(o) = out {
        println!("[s0] {tag} pid={pid} tasklist={}", String::from_utf8_lossy(&o.stdout).trim());
    }
}

fn open_modal(cat: &Catalog, window: &mut Window, cx: &mut App) {
    let title = cat.t("logout.title");
    let body = cat.t("logout.body");
    window.open_dialog(cx, move |dialog, _, _| {
        let body = body.clone();
        dialog
            .title(title.clone())
            .content(move |c, _, _| c.child(body.clone()))
            .on_ok(|_, _, _| true)
    });
}

const GALLERY: &[(IconName, &str)] = &[
    (IconName::Send, "send"),
    (IconName::Phone, "phone"),
    (IconName::Video, "video"),
    (IconName::Search, "search"),
    (IconName::Settings, "settings"),
    (IconName::Bell, "bell"),
    (IconName::BellOff, "bell-off"),
    (IconName::Pin, "pin"),
    (IconName::Star, "star"),
    (IconName::Trash, "trash"),
    (IconName::Archive, "archive"),
    (IconName::Check, "check"),
    (IconName::X, "x"),
    (IconName::Users, "users"),
    (IconName::FaceSlightlySmiling, "smile*"),
    (IconName::Hourglass, "clock-pause*"),
    (IconName::EllipsisVertical, "ellipsis-v"),
    (IconName::Megaphone, "megaphone"),
    (IconName::Mic, "mic"),
    (IconName::Languages, "languages"),
    (IconName::LogOut, "log-out"),
    (IconName::Sticker, "sticker"),
    (IconName::SquarePen, "square-pen"),
    (IconName::Heart, "heart"),
];

impl Render for Spike {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        if let Some(prev) = self.last_render {
            self.render_intervals_ms.push((now - prev).as_secs_f32() * 1000.0);
        }
        self.last_render = Some(now);
        self.renders += 1;
        if self.opts.bench {
            self.scroll_ix = (self.scroll_ix + 3) % (CHATS - 40);
            self.scroll.scroll_to_item(self.scroll_ix, ScrollStrategy::Top);
            window.request_animation_frame();
        }

        let p = palette(cx);
        let translucent = self.bg != WindowBackgroundAppearance::Opaque;
        let root_bg = if translucent { transparent_black() } else { p.bg };
        let panel_bg = if translucent { p.panel.opacity(0.55) } else { p.panel };
        let cat = &self.cat;
        let selected_name = self.chats[self.selected].name.clone();

        let info = format!(
            "scale={:.2}  viewport={:.0}x{:.0}  bg={:?}  theme={}  renders={}",
            window.scale_factor(),
            f32::from(window.viewport_size().width),
            f32::from(window.viewport_size().height),
            self.bg,
            if self.dark { "dark" } else { "light" },
            self.renders
        );

        let list = v_virtual_list(cx.entity(), "chats", self.sizes.clone(), move |this, range, _w, cx| {
            let p = palette(cx);
            range.map(|ix| this.row(ix, p, cx)).collect::<Vec<_>>()
        })
        .track_scroll(&self.scroll);

        let mut gallery = h_flex().flex_wrap().gap_3();
        for (i, (name, label)) in GALLERY.iter().enumerate() {
            let color = [p.fg, p.primary, p.danger, p.success, p.muted_fg][i % 5];
            let sz = [px(16.), px(20.), px(24.), px(32.)][i % 4];
            gallery = gallery.child(
                v_flex()
                    .items_center()
                    .w(px(72.))
                    .gap_1()
                    .child(Icon::new(*name).size(sz).text_color(color))
                    .child(div().text_xs().text_color(p.muted_fg).child(*label)),
            );
        }

        let title = cat.t("settings.title");
        let theme_label = if self.dark { cat.t("settings.appearance.theme_dark") } else { cat.t("settings.appearance.theme_light") };
        let style_label = if translucent { cat.t("settings.appearance.style_glass") } else { cat.t("settings.appearance.style_opaque") };
        let ok = cat.t("common.action.ok");
        let close = cat.t("common.action.close");
        let convs = cat.t("accessibility.conversations");

        let cat_for_modal = Catalog::load(&self.opts.lang);

        v_flex()
            .size_full()
            .bg(root_bg)
            .text_color(p.fg)
            .when(!self.opts.native_titlebar, |d| {
                d.child(
                    TitleBar::new().child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(Icon::new(IconName::MessageCircle).size_4().text_color(p.primary))
                            .child("Zapive GPUI S0"),
                    ),
                )
            })
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        v_flex()
                            .w(px(360.))
                            .flex_none()
                            .h_full()
                            .bg(panel_bg)
                            .border_r_1()
                            .border_color(p.border)
                            .child(
                                div()
                                    .px_3()
                                    .py_2()
                                    .font_weight(FontWeight::BOLD)
                                    .child(format!("{convs} ({CHATS})")),
                            )
                            .child(
                                div()
                                    .id("chat-list")
                                    .role(Role::List)
                                    .aria_label(convs.clone())
                                    .relative()
                                    .flex_1()
                                    .min_h_0()
                                    .child(list),
                            ),
                    )
                    .child(
                        v_flex()
                            .id("detail")
                            .flex_1()
                            .min_w_0()
                            .p_4()
                            .gap_4()
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(FontWeight::BOLD)
                                    .child(format!("{title} — {selected_name}")),
                            )
                            .child(
                                h_flex()
                                    .gap_6()
                                    .items_center()
                                    .child(
                                        Switch::new("dark")
                                            .checked(self.dark)
                                            .label(theme_label)
                                            .on_click(cx.listener(|this, v: &bool, window, cx| {
                                                this.dark = *v;
                                                Theme::change(
                                                    if *v { ThemeMode::Dark } else { ThemeMode::Light },
                                                    Some(window),
                                                    cx,
                                                );
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Switch::new("glass")
                                            .checked(translucent)
                                            .label(style_label)
                                            .on_click(cx.listener(|this, v: &bool, window, cx| {
                                                this.bg = if *v {
                                                    WindowBackgroundAppearance::MicaBackdrop
                                                } else {
                                                    WindowBackgroundAppearance::Opaque
                                                };
                                                window.set_background_appearance(this.bg);
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Switch::new("notif")
                                            .checked(self.notifications)
                                            .label("notifications")
                                            .on_click(cx.listener(|this, v: &bool, _, cx| {
                                                this.notifications = *v;
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(
                                        Button::new("ok")
                                            .primary()
                                            .label(ok)
                                            .icon(IconName::Check)
                                            .on_click(cx.listener(|_, _, _, cx| cx.notify())),
                                    )
                                    .child(
                                        Button::new("modal")
                                            .outline()
                                            .label("Modal")
                                            .icon(IconName::LogOut)
                                            .on_click(move |_, window, cx| open_modal(&cat_for_modal, window, cx)),
                                    )
                                    .child(
                                        Button::new("cycle-bg")
                                            .outline()
                                            .label("Cycle backdrop")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.bg = next_bg(this.bg);
                                                window.set_background_appearance(this.bg);
                                                println!("[s0] background -> {:?}", this.bg);
                                                cx.notify();
                                            })),
                                    )
                                    .child(Button::new("icon-only").icon(IconName::Send).tooltip(close.clone()).aria_label_hack()),
                            )
                            .child(div().text_sm().text_color(p.muted_fg).child(info))
                            .child(Textarea::new(&self.input).aria_label("composer"))
                            .child(gallery),
                    ),
            )
    }
}

trait AriaHack {
    fn aria_label_hack(self) -> Self;
}
impl AriaHack for Button {
    fn aria_label_hack(self) -> Self {
        self.accessibility_label("send")
    }
}
