//! S0b experiment: variable-height message list, menus/popover/focus/dialog via
//! GPUI-internal synthetic events (Window::dispatch_event, never OS input),
//! emoji/font coverage and DPI/a11y probes. Entry: `S0b::new` (see main.rs).

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::menu::{ContextMenuExt, DropdownMenu, PopupMenuItem};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{ActiveTheme, Icon, WindowExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::views::{Catalog, Opts};

const MSGS: usize = 2000;

struct Msg {
    id: u64,
    out: bool,
    text: String,
    image_h: Option<f32>,
}

fn make_msgs(range: std::ops::Range<usize>) -> Vec<Msg> {
    let words = [
        "bom dia", "reunião às 15h 🎉", "ok 👍", "veja a foto 📷", "こんにちは", "مرحبا", "acentuação: ção ã é",
        "👨‍👩‍👧 família", "🇧🇷 bandeira", "👍🏽 tom de pele", "1️⃣ keycap", "texto longo para quebrar linha em várias linhas",
    ];
    range
        .map(|i| {
            let n = (i * 7) % 9 + 1;
            let text = (0..n)
                .map(|k| words[(i + k * 5) % words.len()])
                .collect::<Vec<_>>()
                .join(" · ");
            Msg {
                id: i as u64,
                out: i % 3 == 0,
                text: format!("#{i} {text}"),
                image_h: if i % 5 == 0 { Some(80.0 + ((i * 13) % 160) as f32) } else { None },
            }
        })
        .collect()
}

#[derive(Clone)]
struct Rig {
    list: ListState,
    msgs: Rc<RefCell<Vec<Msg>>>,
    menu_btn: Rc<Cell<Bounds<Pixels>>>,
    pop_btn: Rc<Cell<Bounds<Pixels>>>,
    input_box: Rc<Cell<Bounds<Pixels>>>,
    input: Entity<TextareaState>,
    focus_a: FocusHandle,
    focus_b: FocusHandle,
    status: Rc<RefCell<String>>,
    lang: String,
}

fn center(b: Bounds<Pixels>) -> Point<Pixels> {
    b.origin + point(b.size.width / 2.0, b.size.height / 2.0)
}

fn mouse_move(window: &mut Window, cx: &mut App, pos: Point<Pixels>) {
    let m = Modifiers::default();
    window.dispatch_event(
        PlatformInput::MouseMove(MouseMoveEvent { position: pos, pressed_button: None, modifiers: m }),
        cx,
    );
}

fn mouse_click(window: &mut Window, cx: &mut App, pos: Point<Pixels>, button: MouseButton) {
    let m = Modifiers::default();
    window.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent { button, position: pos, modifiers: m, click_count: 1, first_mouse: false }),
        cx,
    );
    window.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent { button, position: pos, modifiers: m, click_count: 1 }),
        cx,
    );
}

fn key(window: &mut Window, cx: &mut App, k: &'static str) {
    let ks = Keystroke::parse(k).expect("keystroke");
    window.dispatch_event(
        PlatformInput::KeyDown(KeyDownEvent { keystroke: ks.clone(), is_held: false, prefer_character_input: false }),
        cx,
    );
    window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke: ks }), cx);
}

fn key_char(window: &mut Window, cx: &mut App, ch: &'static str) {
    let mut ks = Keystroke::parse(ch).expect("keystroke");
    ks.key_char = Some(ch.to_string());
    window.dispatch_event(
        PlatformInput::KeyDown(KeyDownEvent { keystroke: ks.clone(), is_held: false, prefer_character_input: true }),
        cx,
    );
    window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke: ks }), cx);
}

fn who_focused(window: &Window, cx: &App, rig: &Rig) -> &'static str {
    let Some(f) = window.focused(cx) else { return "none" };
    if f == rig.focus_a {
        "button-A"
    } else if f == rig.focus_b {
        "button-B"
    } else if f == rig.input.read(cx).focus_handle(cx) {
        "textarea"
    } else {
        "other(menu/dialog/list-item)"
    }
}

fn probe(cell: Rc<Cell<Bounds<Pixels>>>) -> impl IntoElement {
    canvas(move |b, _, _| cell.set(b), |_, _, _, _| {}).absolute().top_0().left_0().size_full()
}

fn log(rig: &Rig, line: String) {
    println!("[s0b] {line}");
    *rig.status.borrow_mut() = line;
}


struct Snap {
    ix: usize,
    id: u64,
    off: f32,
    top: Option<f32>,
    count: usize,
}

fn snap(rig: &Rig) -> Snap {
    let t = rig.list.logical_scroll_top();
    let id = rig.msgs.borrow().get(t.item_ix).map(|m| m.id).unwrap_or(u64::MAX);
    Snap {
        ix: t.item_ix,
        id,
        off: f32::from(t.offset_in_item),
        top: rig.list.bounds_for_item(t.item_ix).map(|b| f32::from(b.origin.y)),
        count: rig.list.item_count(),
    }
}

impl Snap {
    fn fmt(&self) -> String {
        format!("item_ix={} msg_id={} offset_in_item={:.1}px top_px={:?} count={}", self.ix, self.id, self.off, self.top, self.count)
    }
}

fn after_frames(window: &mut Window, cx: &mut App, n: u32, f: Box<dyn FnOnce(&mut Window, &mut App)>) {
    window.refresh();
    window.on_next_frame(move |w, cx| {
        if n <= 1 {
            f(w, cx)
        } else {
            after_frames(w, cx, n - 1, f)
        }
    });
}

fn verdict(rig: &Rig, label: &str, a: &Snap, b: &Snap) {
    let same_id = a.id == b.id;
    let dpx = match (a.top, b.top) {
        (Some(x), Some(y)) => Some(y - x),
        _ => None,
    };
    let ok = same_id && dpx.is_some_and(|d| d.abs() <= 1.0);
    log(
        rig,
        format!(
            "ANCHOR {label}: {} | before[{}] after[{}] same_msg_id={same_id} delta_top_px={dpx:?} delta_offset_px={:.1}",
            if ok { "PASS(anchored)" } else { "DRIFT(caller must compensate)" },
            a.fmt(),
            b.fmt(),
            b.off - a.off
        ),
    );
}

fn anchor_proof(window: &mut Window, cx: &mut App, rig: &Rig) {
    let r = rig.clone();
    rig.list.scroll_to(ListOffset { item_ix: 1000, offset_in_item: px(37.) });
    after_frames(window, cx, 2, Box::new(move |w, cx| {
        let s0 = snap(&r);
        log(&r, format!("anchor baseline {}", s0.fmt()));
        {
            let mut v = r.msgs.borrow_mut();
            for (i, m) in make_msgs(10_000..10_020).into_iter().enumerate() {
                v.insert(i, m);
            }
        }
        r.list.splice(0..0, 20);
        let immediate = r.list.logical_scroll_top().item_ix;
        log(&r, format!("prepend 20 via splice(0..0,20): item_ix {} -> {} immediately (before any frame); splice shifts the anchor index itself", s0.ix, immediate));
        let r2 = r.clone();
        after_frames(w, cx, 2, Box::new(move |w, cx| {
            let s1 = snap(&r2);
            verdict(&r2, "prepend20(after 2 frames)", &s0, &s1);
            anchor_resize(w, cx, r2, s1);
        }));
    }));
}

fn anchor_resize(window: &mut Window, cx: &mut App, rig: Rig, prev: Snap) {
    window.resize(size(px(900.), px(600.)));
    after_frames(window, cx, 3, Box::new(move |w, cx| {
        let s = snap(&rig);
        verdict(&rig, "resize 1100x720->900x600(after 3 frames)", &prev, &s);
        w.resize(size(px(1100.), px(720.)));
        let rig2 = rig.clone();
        after_frames(w, cx, 3, Box::new(move |w, cx| {
            let s2 = snap(&rig2);
            verdict(&rig2, "resize back 900x600->1100x720", &s, &s2);
            anchor_height(w, cx, rig2, s2);
        }));
    }));
}

fn anchor_height(window: &mut Window, cx: &mut App, rig: Rig, prev: Snap) {
    let above = prev.ix.saturating_sub(2);
    rig.msgs.borrow_mut()[above].image_h = Some(300.0);
    rig.list.remeasure_items(above..above + 1);
    after_frames(window, cx, 2, Box::new(move |w, cx| {
        let s = snap(&rig);
        verdict(&rig, &format!("height change of item {above} ABOVE anchor (+image 300px)"), &prev, &s);
        let ix = s.ix;
        rig.msgs.borrow_mut()[ix].image_h = Some(300.0);
        rig.list.remeasure_items(ix..ix + 1);
        let rig2 = rig.clone();
        after_frames(w, cx, 2, Box::new(move |_w, _cx| {
            let s2 = snap(&rig2);
            verdict(&rig2, &format!("height change OF the anchor item {ix} (remeasure_items, Absolute offset)"), &s, &s2);
            log(&rig2, "ANCHOR SUMMARY: splice() and remeasure_items() keep the logical anchor (item_ix+offset); verdicts above show real px drift per case. Caller compensation is needed only where a verdict says DRIFT; reset()/remeasure() (Proportional) are not used here.".into());
        }));
    }));
}

thread_local! { static CTX: Cell<Option<Point<Pixels>>> = const { Cell::new(None) }; }

fn step(n: u32, window: &mut Window, cx: &mut App, rig: &Rig) -> bool {
    match n {
        0 => {
            let displays = cx.displays();
            log(
                rig,
                format!(
                    "env scale_factor={} rem_size={:?} viewport={:?} displays={} appearance={:?}",
                    window.scale_factor(),
                    window.rem_size(),
                    window.viewport_size(),
                    displays.len(),
                    window.appearance()
                ),
            );
            for d in displays {
                println!("[s0b] display bounds={:?}", d.bounds());
            }
            let names = cx.text_system().all_font_names();
            let emoji: Vec<_> = names.iter().filter(|n| n.to_lowercase().contains("emoji")).cloned().collect();
            println!("[s0b] fonts total={} emoji-like={:?}", names.len(), emoji);
        }
        1 => {
            anchor_proof(window, cx, rig);
        }
        2 => {
            let top = rig.list.logical_scroll_top();
            log(rig, format!("before long reveal: top_item={} item_count={}", top.item_ix, rig.list.item_count()));
            rig.list.scroll_to_reveal_item(rig.list.item_count() - 5);
        }
        3 => {
            let top = rig.list.logical_scroll_top();
            log(rig, format!("after scroll_to_reveal_item(count-5): top_item={} (long jump needs scroll_to(ListOffset))", top.item_ix));
            rig.list.scroll_to(ListOffset { item_ix: 1200, offset_in_item: px(0.) });
        }
        4 => {
            let c = center(rig.menu_btn.get());
            mouse_move(window, cx, c);
            log(rig, format!("move to dropdown {c:?}; window_active={}", window.is_window_active()));
        }
        5 => {
            let c = center(rig.menu_btn.get());
            mouse_click(window, cx, c, MouseButton::Left);
            log(rig, format!("STATE dropdown-click at {c:?} focus={}", who_focused(window, cx, rig)));
        }
        6 => {
            log(rig, format!("dropdown after 1 frame; focus={}", who_focused(window, cx, rig)));
            key(window, cx, "escape");
        }
        7 => {
            log(rig, format!("after escape; focus={}", who_focused(window, cx, rig)));
            let c = center(rig.pop_btn.get());
            mouse_move(window, cx, c);
        }
        8 => {
            let c = center(rig.pop_btn.get());
            mouse_click(window, cx, c, MouseButton::Left);
            log(rig, format!("STATE popover-click at {c:?} focus={}", who_focused(window, cx, rig)));
        }
        9 => {
            log(rig, format!("popover after 1 frame; focus={}", who_focused(window, cx, rig)));
            key(window, cx, "escape");
        }
        10 => {
            log(rig, format!("after escape; focus={}", who_focused(window, cx, rig)));
            rig.list.scroll_to(ListOffset { item_ix: 1200, offset_in_item: px(0.) });
            rig.focus_a.focus(window, cx);
            log(rig, format!("focus A set before context menu -> {}", who_focused(window, cx, rig)));
        }
        11 => {
            let vp = rig.list.viewport_bounds();
            let top = rig.list.logical_scroll_top().item_ix;
            let found = (top..top + 8).find_map(|ix| {
                let b = rig.list.bounds_for_item(ix)?;
                let out = rig.msgs.borrow().get(ix)?.out;
                (b.origin.y >= vp.origin.y && b.size.height > px(60.)).then_some((ix, b, out))
            });
            if let Some((ix, b, out)) = found {
                let x = if out { b.origin.x + b.size.width - px(120.) } else { b.origin.x + px(120.) };
                let pos = point(x, b.origin.y + px(22.));
                mouse_move(window, cx, pos);
                log(rig, format!("move to bubble item={ix} out={out} at {pos:?}"));
                CTX.with(|c| c.set(Some(pos)));
            } else {
                log(rig, "context-menu: no fully visible item".into());
            }
        }
        12 => {
            if let Some(pos) = CTX.with(|c| c.get()) {
                mouse_click(window, cx, pos, MouseButton::Right);
                log(rig, format!("STATE context-menu right-click at {pos:?}"));
            }
        }
        13 => {
            log(rig, format!("context menu open; focus={}", who_focused(window, cx, rig)));
            key(window, cx, "escape");
            let r = rig.clone();
            after_frames(window, cx, 2, Box::new(move |w, cx| {
                let who = who_focused(w, cx, &r);
                log(&r, format!("CONTEXT-MENU ESCAPE: focus after 2 frames = {who} -> {}", if who == "button-A" { "PASS(focus returned to A)" } else { "FAIL(focus not returned)" }));
            }));
        }
        14 => {
            log(rig, format!("after escape; focus={}", who_focused(window, cx, rig)));
            rig.focus_a.focus(window, cx);
            log(rig, format!("focus A programmatic -> {}", who_focused(window, cx, rig)));
            key(window, cx, "tab");
        }
        15 => {
            log(rig, format!("Tab -> {}", who_focused(window, cx, rig)));
            key(window, cx, "tab");
        }
        16 => {
            log(rig, format!("Tab -> {}", who_focused(window, cx, rig)));
            key(window, cx, "shift-tab");
        }
        17 => {
            log(rig, format!("Shift-Tab -> {}", who_focused(window, cx, rig)));
            let c = center(rig.input_box.get());
            mouse_move(window, cx, c);
        }
        18 => {
            let c = center(rig.input_box.get());
            mouse_click(window, cx, c, MouseButton::Left);
            log(rig, format!("click textarea at {c:?} -> focus={} text_len={}", who_focused(window, cx, rig), rig.input.read(cx).text().len()));
        }
        19 => {
            let before = rig.input.read(cx).text().len();
            for k in ["x", "y", "z"] {
                key_char(window, cx, k);
            }
            log(rig, format!("typed xyz via synthetic KeyDown with key_char text_len {before}->{}", rig.input.read(cx).text().len()));
        }
        20 => {
            let cat = Catalog::load(&rig.lang);
            let (title, body) = (cat.t("logout.title"), cat.t("logout.body"));
            window.open_dialog(cx, move |d, _, _| {
                let body = body.clone();
                d.title(title.clone()).content(move |c, _, _| c.child(body.clone())).on_ok(|_, _, _| true)
            });
            log(rig, "STATE dialog-open".into());
        }
        21 => {
            log(rig, format!("dialog active={} focus={}", window.has_active_dialog(cx), who_focused(window, cx, rig)));
            key(window, cx, "escape");
        }
        22 => {
            log(rig, format!("dialog active after Escape={}; focus={}", window.has_active_dialog(cx), who_focused(window, cx, rig)));
            return true;
        }
        _ => return true,
    }
    false
}

pub struct S0b {
    rig: Rig,
    lang: String,
    exit_after_steps: bool,
    cat: Catalog,
    _task: Option<Task<()>>,
}

impl S0b {
    pub fn new(opts: Opts, window: &mut Window, cx: &mut Context<Self>) -> Self {
        if opts.noto {
            let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../ui/fonts/noto_color/NotoColorEmoji.ttf");
            match std::fs::read(path) {
                Ok(bytes) => match cx.text_system().add_fonts(vec![Cow::Owned(bytes)]) {
                    Ok(()) => println!("[s0b] noto: add_fonts OK"),
                    Err(e) => println!("[s0b] noto: add_fonts ERROR {e:?}"),
                },
                Err(e) => println!("[s0b] noto: read error {e}"),
            }
        }
        let cat = Catalog::load(&opts.lang);
        let msgs = Rc::new(RefCell::new(make_msgs(0..MSGS)));
        let list = ListState::new(MSGS, ListAlignment::Top, px(600.));
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 5)
                .placeholder(cat.t("search.none"))
                .default_value("Olá 😀 🇧🇷 👨‍👩‍👧 مرحبا 日本語")
        });
        let rig = Rig {
            list,
            msgs,
            menu_btn: Rc::new(Cell::new(Bounds::default())),
            pop_btn: Rc::new(Cell::new(Bounds::default())),
            input_box: Rc::new(Cell::new(Bounds::default())),
            input,
            focus_a: cx.focus_handle().tab_stop(true).tab_index(1),
            focus_b: cx.focus_handle().tab_stop(true).tab_index(2),
            status: Rc::new(RefCell::new(String::new())),
            lang: opts.lang.clone(),
        };

        let task_rig = rig.clone();
        let exec = cx.background_executor().clone();
        let secs = opts.step_secs.max(1);
        let task = opts.s0b_script.then(|| cx.spawn_in(window, async move |this, cx| {
            let mut n = 0u32;
            exec.timer(Duration::from_secs(2)).await;
            loop {
                let rig = task_rig.clone();
                let done = cx.update(|window, app| step(n, window, app, &rig)).unwrap_or(true);
                this.update(cx, |_, cx| cx.notify()).ok();
                if done {
                    println!("[s0b] script finished");
                    cx.update(|_, app| app.quit()).ok();
                    break;
                }
                n += 1;
                exec.timer(Duration::from_secs(secs)).await;
            }
        }));
        if task.is_none() {
            println!("[s0b] manual mode: no automation (pass --s0b-script to run the scripted checks)");
        }

        S0b { rig, lang: opts.lang, exit_after_steps: true, cat, _task: task }
    }
}

impl Render for S0b {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _ = (&self.lang, self.exit_after_steps);
        let t = cx.theme();
        let (bg, fg, muted, border, primary, primary_fg, secondary) =
            (t.background, t.foreground, t.muted_foreground, t.border, t.primary, t.primary_foreground, t.secondary);
        let msgs = self.rig.msgs.clone();
        let list = list(self.rig.list.clone(), move |ix, _w, _cx| {
            let m = msgs.borrow();
            let Some(m) = m.get(ix) else { return div().into_any_element() };
            let label = format!("{} message: {}", if m.out { "sent" } else { "received" }, m.text);
            let bubble = v_flex()
                .id(("msg", ix))
                .role(Role::ListItem)
                .aria_label(label)
                .max_w(px(420.))
                .px_3()
                .py_2()
                .gap_2()
                .rounded_lg()
                .bg(if m.out { primary } else { secondary })
                .text_color(if m.out { primary_fg } else { fg })
                .child(div().child(m.text.clone()))
                .when_some(m.image_h, |d, h| {
                    d.child(div().w(px(240.)).h(px(h)).rounded_md().bg(hsla((ix % 36) as f32 / 36.0, 0.5, 0.5, 1.0)).child(format!("image {h:.0}px")))
                })
                .context_menu(|menu, _, _| {
                    menu.item(PopupMenuItem::new("Reply").icon(IconName::CornerUpRight))
                        .item(PopupMenuItem::new("Copy").icon(IconName::Copy))
                        .separator()
                        .item(PopupMenuItem::new("Delete").icon(IconName::Trash))
                });
            div()
                .w_full()
                .px_3()
                .py_1()
                .flex()
                .when(m.out, |d| d.justify_end())
                .child(bubble)
                .into_any_element()
        })
        .size_full();

        let menu_target = div().relative().child(
            Button::new("menu")
                .outline()
                .label("Dropdown")
                .icon(IconName::EllipsisVertical)
                .dropdown_menu(|m, _, _| {
                    m.item(PopupMenuItem::new("Mute").icon(IconName::BellOff))
                        .item(PopupMenuItem::new("Archive").icon(IconName::Archive))
                        .separator()
                        .item(PopupMenuItem::new("Leave").icon(IconName::LogOut))
                }),
        )
        .child(probe(self.rig.menu_btn.clone()));

        let pop_target = div().relative().child(
            Popover::new("pop")
                .trigger(Button::new("pop-btn").outline().label("Popover").icon(IconName::Info))
                .content(|_, _, _| {
                    v_flex()
                        .p_3()
                        .gap_2()
                        .w(px(220.))
                        .child("Popover content")
                        .child(Button::new("pop-inner").primary().label("Inside"))
                }),
        )
        .child(probe(self.rig.pop_btn.clone()));

        let fa = self.rig.focus_a.clone();
        let fb = self.rig.focus_b.clone();
        let focus_a = div().id("focus-a").role(Role::Button).aria_label("Focus A").track_focus(&fa).tab_stop(true).tab_index(1)
            .px_3().py_1().rounded_md().border_1().border_color(border).focus(|s| s.border_color(primary)).child("Focus A");
        let focus_b = div().id("focus-b").role(Role::Button).aria_label("Focus B").track_focus(&fb).tab_stop(true).tab_index(2)
            .px_3().py_1().rounded_md().border_1().border_color(border).focus(|s| s.border_color(primary)).child("Focus B");

        let emoji_rows = v_flex()
            .gap_1()
            .child(div().text_sm().text_color(muted).child("Emoji (default fallback)"))
            .child(div().child("😀 🎉 👍🏽 👨‍👩‍👧 🇧🇷 🇯🇵 1️⃣ ❤️ 🧑‍💻 🏳️‍🌈"))
            .child(div().text_sm().text_color(muted).child("Emoji (font_family \"Noto Color Emoji\")"))
            .child(div().font_family("Noto Color Emoji").child("😀 🎉 👍🏽 👨‍👩‍👧 🇧🇷 🇯🇵 1️⃣ ❤️ 🧑‍💻 🏳️‍🌈"));

        let status = self.rig.status.borrow().clone();
        let _ = &self.cat;

        v_flex()
            .size_full()
            .bg(bg)
            .text_color(fg)
            .child(
                h_flex()
                    .gap_2()
                    .p_2()
                    .items_center()
                    .border_b_1()
                    .border_color(border)
                    .child(Icon::new(IconName::MessageCircle).size_4())
                    .child(div().font_weight(FontWeight::BOLD).child("S0b"))
                    .child(menu_target)
                    .child(pop_target)
                    .child(focus_a)
                    .child(focus_b)
                    .child(div().text_xs().text_color(muted).child(format!("scale={:.2}", window.scale_factor()))),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .child(div().id("messages").role(Role::List).aria_label("Messages").flex_1().min_w_0().h_full().child(list))
                    .child(
                        v_flex()
                            .w(px(340.))
                            .flex_none()
                            .p_3()
                            .gap_3()
                            .border_l_1()
                            .border_color(border)
                            .child(emoji_rows)
                            .child(
                                div()
                                    .relative()
                                    .child(Textarea::new(&self.rig.input).aria_label("composer"))
                                    .child(probe(self.rig.input_box.clone())),
                            )
                            .child(div().text_xs().text_color(muted).child(status)),
                    ),
            )
    }
}
