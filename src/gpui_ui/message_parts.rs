#![allow(dead_code)]

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::frontend::conversation::{
    AudioPayload, DeliveryStatus, DocumentPayload, ImagePayload, MessageKind, MessagePayload,
    MessageVm, PollPayload, QuoteVm, ReactionsVm, ReplyOptionsPayload, SenderVm, TextRun,
    VideoPayload, runs_text,
};
use crate::frontend::i18n::{tr, tr_args};
use crate::gpui_ui::media::fraction_at;

pub const AVATAR_COLORS: [u32; 8] = [
    0x6bcbef, 0xe17ab0, 0x91ab01, 0xf05d4d, 0xffbc38, 0x8b7add, 0x02a698, 0xee6e51,
];

pub const AVATAR_SIZE: f32 = 28.0;
pub const SELECT_COLUMN: f32 = 30.0;
pub const BUBBLE_MAX_FRACTION: f32 = 0.65;
pub const MEDIA_MIN_WIDTH: f32 = 150.0;
pub const MEDIA_MAX_WIDTH: f32 = 330.0;
pub const MEDIA_MAX_HEIGHT: f32 = 400.0;
const NBSP: char = '\u{A0}';

#[derive(Clone, Copy, Debug)]
pub struct MessagePalette {
    pub dark: bool,
    pub glass: bool,
    pub bubble_in: Hsla,
    pub bubble_out: Hsla,
    pub bubble_rim: Hsla,
    pub text: Hsla,
    pub text_dim: Hsla,
    pub time_out: Hsla,
    pub accent: Hsla,
    pub accent_text: Hsla,
    pub sender: Hsla,
    pub read: Hsla,
    pub day_bg: Hsla,
    pub day_border: Hsla,
    pub divider: Hsla,
    pub well: Hsla,
    pub media_chip: Hsla,
    pub media_track: Hsla,
    pub selection: Hsla,
}

fn c(hex: u32) -> Hsla {
    rgba((hex << 8) | 0xff).into()
}

fn ca(hex_rgba: u32) -> Hsla {
    rgba(hex_rgba).into()
}

impl MessagePalette {
    pub fn new(dark: bool, glass: bool) -> Self {
        let pick = |dark_value: Hsla, light_value: Hsla| if dark { dark_value } else { light_value };
        Self {
            dark,
            glass,
            bubble_in: if glass {
                pick(ca(0x2b3f4f88), ca(0xffffffee))
            } else {
                pick(c(0x1f2e37), c(0xffffff))
            },
            bubble_out: if glass {
                pick(ca(0x00826ad0), ca(0xd3f6cdf0))
            } else {
                pick(c(0x005c4b), c(0xd9fdd3))
            },
            bubble_rim: if glass {
                pick(ca(0xffffff2a), ca(0x1b2d4029))
            } else {
                ca(0x00000000)
            },
            text: pick(c(0xf1f5f6), c(0x0b141a)),
            text_dim: if glass {
                pick(c(0xb4c2ca), c(0x43545e))
            } else {
                pick(c(0x8696a0), c(0x667781))
            },
            time_out: if glass {
                pick(c(0xd6efe8), c(0x3d5f4f))
            } else {
                pick(c(0x99beb5), c(0x587a68))
            },
            accent: pick(c(0x00a884), c(0x008069)),
            accent_text: pick(c(0x39d99b), c(0x008069)),
            sender: pick(c(0x39c8ed), c(0x027eb5)),
            read: c(0x53bdeb),
            day_bg: if glass {
                pick(ca(0x1a2632d9), ca(0xfffffff0))
            } else {
                pick(c(0x1b2a33), c(0xffffff))
            },
            day_border: if glass {
                pick(ca(0xffffff1c), ca(0x1b2d4026))
            } else {
                pick(c(0x263741), c(0xe0e4e7))
            },
            divider: if glass {
                pick(ca(0xffffff18), ca(0x1b2d4026))
            } else {
                pick(c(0x293b45), c(0xd5dcd9))
            },
            well: if glass {
                pick(ca(0x0000002e), ca(0x1b2d4014))
            } else {
                pick(c(0x172126), c(0xdfe5e8))
            },
            media_chip: ca(0x000000a0),
            media_track: ca(0x8696a060),
            selection: c(0x3390ec),
        }
    }

    pub fn meta_color(&self, from_me: bool) -> Hsla {
        if from_me { self.time_out } else { self.text_dim }
    }
}

pub fn avatar_color(color_idx: usize) -> Hsla {
    c(AVATAR_COLORS[color_idx % AVATAR_COLORS.len()])
}

pub fn meta_pad_len(time_chars: usize) -> usize {
    match time_chars {
        12.. => 29,
        9..=11 => 26,
        6..=8 => 17,
        _ => 14,
    }
}

pub fn media_display_size(width: u32, height: u32) -> (f32, f32) {
    let (nw, nh) = if width == 0 || height == 0 {
        (MEDIA_MAX_WIDTH, MEDIA_MAX_WIDTH * 0.75)
    } else {
        (width as f32, height as f32)
    };
    let mut w = nw.clamp(MEDIA_MIN_WIDTH, MEDIA_MAX_WIDTH);
    let mut h = w * nh / nw;
    if h > MEDIA_MAX_HEIGHT {
        w *= MEDIA_MAX_HEIGHT / h;
        h = MEDIA_MAX_HEIGHT;
    }
    (w, h)
}

pub fn media_hue(key: &str) -> f32 {
    let mut h: u32 = 2166136261;
    for b in key.bytes() {
        h = (h ^ b as u32).wrapping_mul(16777619);
    }
    (h % 360) as f32 / 360.0
}

pub fn waveform_bars(seed: u32, count: usize) -> Vec<f32> {
    let mut x = seed.wrapping_mul(2654435761).wrapping_add(12345);
    (0..count)
        .map(|_| {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            4.0 + ((x >> 16) % 19) as f32
        })
        .collect()
}

pub fn mono_family() -> &'static str {
    if cfg!(target_os = "windows") {
        "Consolas"
    } else if cfg!(target_os = "macos") {
        "Menlo"
    } else {
        "monospace"
    }
}

pub fn run_ranges(runs: &[TextRun]) -> (String, Vec<(Range<usize>, &TextRun)>) {
    let mut text = String::new();
    let mut ranges = Vec::new();
    for run in runs {
        if run.text.is_empty() {
            continue;
        }
        let start = text.len();
        text.push_str(&run.text);
        ranges.push((start..text.len(), run));
    }
    (text, ranges)
}

pub fn styled_runs(runs: &[TextRun], pad: usize) -> StyledText {
    let (mut text, ranges) = run_ranges(runs);
    let mut highlights = Vec::new();
    let mut mono = Vec::new();
    for (range, run) in ranges {
        if run.bold || run.italic || run.strike {
            highlights.push((
                range.clone(),
                HighlightStyle {
                    font_weight: run.bold.then_some(FontWeight::BOLD),
                    font_style: run.italic.then_some(FontStyle::Italic),
                    strikethrough: run.strike.then(|| StrikethroughStyle {
                        thickness: px(1.),
                        color: None,
                    }),
                    ..Default::default()
                },
            ));
        }
        if run.mono {
            mono.push((range, SharedString::from(mono_family())));
        }
    }
    text.extend(std::iter::repeat_n(NBSP, pad));
    StyledText::new(text)
        .with_highlights(highlights)
        .with_font_family_overrides(mono)
}


pub fn ticks(status: DeliveryStatus, p: &MessagePalette) -> Option<AnyElement> {
    ticks_colored(status, p, None)
}

fn ticks_colored(status: DeliveryStatus, p: &MessagePalette, over: Option<Hsla>) -> Option<AnyElement> {
    let (icon, color) = match status {
        DeliveryStatus::None => return None,
        DeliveryStatus::Sent => (IconName::Check, p.time_out),
        DeliveryStatus::Delivered => (IconName::CheckCheck, p.time_out),
        DeliveryStatus::Read => (IconName::CheckCheck, p.read),
    };
    Some(Icon::new(icon).size_3p5().text_color(over.unwrap_or(color)).into_any_element())
}

pub fn bubble_meta(vm: &MessageVm, p: &MessagePalette, on_media: bool) -> Div {
    let white: Hsla = rgb(0xffffff).into();
    let color = if on_media { white } else { p.meta_color(vm.from_me) };
    let mark = |icon: IconName| Icon::new(icon).size_3().text_color(color);
    h_flex()
        .h(px(14.))
        .gap(px(4.))
        .items_center()
        .when(vm.flags.pinned, |d| d.child(mark(IconName::Pin)))
        .when(vm.flags.starred, |d| d.child(mark(IconName::Star)))
        .child(div().text_size(px(10.)).text_color(color).child(vm.time.clone()))
        .when_some(ticks_colored(vm.status, p, on_media.then_some(white)), |d, t| d.child(t))
}


pub fn day_pill(label: &str, p: &MessagePalette) -> Div {
    div()
        .h(px(24.))
        .px(px(12.))
        .flex()
        .items_center()
        .rounded(px(12.))
        .border_1()
        .border_color(p.day_border)
        .bg(p.day_bg)
        .text_size(px(11.))
        .text_color(p.text_dim)
        .child(label.to_string())
}

pub fn unread_separator(p: &MessagePalette) -> Div {
    let rule = || div().flex_1().h(px(1.)).bg(p.divider);
    h_flex()
        .w_full()
        .h(px(28.))
        .px(px(20.))
        .gap(px(12.))
        .items_center()
        .child(rule())
        .child(
            div()
                .text_size(px(11.))
                .text_color(p.text_dim)
                .child(tr("chat.unread.separator")),
        )
        .child(rule())
}

pub fn system_notice(text: &str, p: &MessagePalette) -> Div {
    div()
        .max_w(relative(0.8))
        .px(px(12.))
        .py(px(4.))
        .rounded(px(8.))
        .bg(p.day_bg)
        .text_size(px(12.))
        .text_color(p.text_dim)
        .child(text.to_string())
}

pub fn selection_mark(selected: bool, p: &MessagePalette) -> Icon {
    let (icon, color) = if selected {
        (IconName::CircleCheck, p.accent)
    } else {
        (IconName::Circle, p.text_dim)
    };
    Icon::new(icon).size_5().text_color(color)
}


pub fn avatar(sender: &SenderVm, p: &MessagePalette) -> Div {
    let _ = p;
    div()
        .flex_none()
        .size(px(AVATAR_SIZE))
        .rounded(px(AVATAR_SIZE / 2.))
        .flex()
        .items_center()
        .justify_center()
        .bg(avatar_color(sender.color_idx))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(0xffffff))
        .child(sender.initial.clone())
}

pub fn sender_label(sender: &SenderVm, p: &MessagePalette) -> Div {
    div()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(p.sender)
        .truncate()
        .child(sender.name.clone())
}

pub fn forwarded_label(p: &MessagePalette) -> Div {
    h_flex()
        .gap(px(4.))
        .items_center()
        .text_size(px(11.))
        .italic()
        .text_color(p.text_dim)
        .child(Icon::new(IconName::Forward).size_3().text_color(p.text_dim))
        .child(tr("message.forwarded.label"))
}

pub fn deleted_label(p: &MessagePalette) -> Div {
    h_flex()
        .gap(px(4.))
        .items_center()
        .italic()
        .text_color(p.text_dim)
        .child(Icon::new(IconName::Ban).size_3p5().text_color(p.text_dim))
        .child(tr("msg.deleted"))
}

pub fn quote_block(quote: &QuoteVm, p: &MessagePalette) -> Div {
    h_flex()
        .gap(px(8.))
        .rounded(px(4.))
        .bg(p.well)
        .overflow_hidden()
        .child(div().w(px(4.)).flex_none().self_stretch().bg(p.accent))
        .child(
            v_flex()
                .min_w_0()
                .py(px(4.))
                .pr(px(8.))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.accent_text)
                        .truncate()
                        .child(quote.author.clone()),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(p.text_dim)
                        .line_clamp(2)
                        .child(quote.text.clone()),
                ),
        )
}

pub fn reactions_chip(reactions: &ReactionsVm, p: &MessagePalette) -> Div {
    h_flex()
        .self_start()
        .gap(px(3.))
        .h(px(20.))
        .px(px(6.))
        .items_center()
        .rounded(px(10.))
        .bg(p.day_bg)
        .border_1()
        .border_color(p.day_border)
        .text_size(px(12.))
        .text_color(p.text_dim)
        .child(reactions.emojis.clone())
        .when(reactions.count > 0, |d| d.child(reactions.count.to_string()))
}

pub fn text_body(runs: &[TextRun], pad: usize, p: &MessagePalette) -> Div {
    div()
        .text_size(px(14.))
        .text_color(p.text)
        .whitespace_normal()
        .child(styled_runs(runs, pad))
}

pub fn image_block(payload: &ImagePayload, meta: Option<Div>, p: &MessagePalette) -> Div {
    let (w, h) = media_display_size(payload.width, payload.height);
    let hue = media_hue(&payload.media_key);
    div()
        .relative()
        .w(px(w))
        .h(px(h))
        .flex_none()
        .rounded(px(6.))
        .overflow_hidden()
        .bg(hsla(hue, 0.35, if p.dark { 0.28 } else { 0.72 }, 1.0))
        .flex()
        .items_center()
        .justify_center()
        .child(Icon::new(IconName::Image).size_8().text_color(rgb(0xffffff)))
        .when_some(meta, |d, meta| {
            d.child(
                div()
                    .absolute()
                    .right(px(6.))
                    .bottom(px(6.))
                    .px(px(6.))
                    .rounded(px(8.))
                    .bg(p.media_chip)
                    .child(meta),
            )
        })
}

pub fn audio_block(payload: &AudioPayload, controls: Option<AudioControls>, p: &MessagePalette) -> Div {
    let bars = waveform_bars(payload.waveform_seed, 28);
    let progress = payload.progress.clamp(0.0, 1.0);
    let played = (progress * bars.len() as f32).round() as usize;
    let icon = if payload.voice_note { IconName::Mic } else { IconName::Play };
    let (play_icon, play_label) = if payload.playing {
        (IconName::Pause, tr("accessibility.pause"))
    } else {
        (IconName::Play, tr("accessibility.play"))
    };
    let toggle = controls.as_ref().map(|c| c.toggle.clone());
    let play_button = div()
        .id("audio-play")
        .relative()
        .flex_none()
        .size(px(34.))
        .rounded(px(17.))
        .flex()
        .items_center()
        .justify_center()
        .bg(p.media_track)
        .role(Role::Button)
        .aria_label(play_label)
        .when_some(toggle, |d, toggle| {
            d.cursor_pointer().on_mouse_down(MouseButton::Left, move |_, window, cx| toggle(window, cx))
        })
        .child(Icon::new(play_icon).size_4().text_color(p.text));
    let listened_badge = payload.voice_note.then(|| {
        let (bg, label) = if payload.listened {
            (rgb(0x657875), tr("audio.listened"))
        } else {
            (rgb(0x00b978), tr("audio.unlistened"))
        };
        div()
            .id("audio-listened-badge")
            .absolute()
            .right(px(-3.))
            .bottom(px(-2.))
            .size(px(21.))
            .rounded(px(10.5))
            .border_2()
            .border_color(if p.dark { rgb(0x1b2a33) } else { rgb(0xffffff) })
            .bg(bg)
            .flex()
            .items_center()
            .justify_center()
            .child(Icon::new(IconName::Mic).size_3().text_color(rgb(0xffffff)))
            .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
    });
    let seek = controls.as_ref().map(|c| c.seek.clone());
    let wave = h_flex()
        .size_full()
        .gap(px(2.))
        .items_center()
        .children(bars.into_iter().enumerate().map(|(i, height)| {
            div()
                .flex_1()
                .min_w(px(2.))
                .h(px(height))
                .rounded(px(1.))
                .bg(if i < played { p.read } else { p.media_track })
        }));
    let bounds: Rc<Cell<Bounds<Pixels>>> = Rc::new(Cell::new(Bounds::default()));
    let probe = bounds.clone();
    let track = div()
        .id("audio-wave")
        .relative()
        .h(px(26.))
        .role(Role::Slider)
        .aria_label(tr("accessibility.playback_position"))
        .child(wave)
        .child(
            canvas(move |b, _, _| probe.set(b), |_, _, _, _| {})
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
        )
        .child(
            div()
                .absolute()
                .top(px(6.5))
                .left(relative(progress))
                .ml(px(-6.5))
                .size(px(13.))
                .rounded(px(6.5))
                .border_2()
                .border_color(if p.dark { rgb(0xffffff) } else { rgb(0x163b45) })
                .bg(p.read),
        )
        .when_some(seek, |d, seek| {
            let down = bounds.clone();
            let seek_down = seek.clone();
            d.cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                    let b = down.get();
                    let f = fraction_at(f32::from(ev.position.x), f32::from(b.origin.x), f32::from(b.size.width));
                    seek_down(f, window, cx);
                })
                .on_mouse_move(move |ev, window, cx| {
                    if ev.pressed_button == Some(MouseButton::Left) {
                        let b = bounds.get();
                        let f = fraction_at(f32::from(ev.position.x), f32::from(b.origin.x), f32::from(b.size.width));
                        seek(f, window, cx);
                    }
                })
        });
    let header = (!payload.voice_note && !payload.file_name.is_empty()).then(|| {
        h_flex()
            .gap(px(6.))
            .items_center()
            .min_w_0()
            .text_size(px(13.))
            .text_color(p.text)
            .child(div().truncate().child(payload.file_name.clone()))
            .when(!payload.format.is_empty(), |d| {
                d.child(
                    div()
                        .flex_none()
                        .px(px(4.))
                        .rounded(px(4.))
                        .bg(p.well)
                        .text_size(px(10.))
                        .text_color(p.text_dim)
                        .child(payload.format.clone()),
                )
            })
    });
    h_flex()
        .gap(px(14.))
        .items_center()
        .min_w(px(220.))
        .child(play_button.children(listened_badge))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(6.))
                .children(header)
                .child(track)
                .child(
                    h_flex()
                        .gap(px(6.))
                        .items_center()
                        .text_size(px(11.))
                        .text_color(p.text_dim)
                        .child(Icon::new(icon).size_3().text_color(p.text_dim))
                        .child(if payload.position_label.is_empty() {
                            payload.duration.clone()
                        } else {
                            payload.position_label.clone()
                        })
                        .when(payload.playing && !payload.rate_label.is_empty(), |d| {
                            let rate = payload.rate_label.clone();
                            let cycle = controls.as_ref().map(|c| c.cycle_rate.clone());
                            d.child(
                                div()
                                    .id("audio-rate")
                                    .flex_none()
                                    .px(px(6.))
                                    .h(px(18.))
                                    .rounded(px(9.))
                                    .flex()
                                    .items_center()
                                    .bg(p.well)
                                    .text_color(p.text)
                                    .role(Role::Button)
                                    .aria_label(tr_args("accessibility.playback_rate", &[&rate]))
                                    .when_some(cycle, |d, cycle| {
                                        d.cursor_pointer().on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                            cycle(window, cx)
                                        })
                                    })
                                    .child(rate),
                            )
                        }),
                ),
        )
}

pub fn document_block(payload: &DocumentPayload, p: &MessagePalette) -> Div {
    let is_video = payload.file_type == "video";
    let icon = if is_video { IconName::Video } else { IconName::FileText };
    let kind_label = if is_video {
        tr("preview.video")
    } else {
        payload.file_type.clone()
    };
    h_flex()
        .gap(px(10.))
        .items_center()
        .min_w(px(220.))
        .p(px(8.))
        .rounded(px(6.))
        .bg(p.well)
        .child(Icon::new(icon).size_8().text_color(p.accent_text))
        .child(
            v_flex()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(p.text)
                        .truncate()
                        .child(payload.file_name.clone()),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(p.text_dim)
                        .child(format!("{} · {}", kind_label, payload.size_label)),
                ),
        )
}

pub fn video_block(payload: &VideoPayload, meta: Option<Div>, p: &MessagePalette) -> Div {
    let (w, h) = media_display_size(payload.width, payload.height);
    let hue = media_hue(&payload.media_key);
    div()
        .relative()
        .w(px(w))
        .h(px(h))
        .flex_none()
        .rounded(px(6.))
        .overflow_hidden()
        .bg(hsla(hue, 0.35, if p.dark { 0.28 } else { 0.72 }, 1.0))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(50.))
                .rounded_full()
                .bg(ca(0xffffff30))
                .child(Icon::new(IconName::Play).size_6().text_color(rgb(0xffffff))),
        )
        .when_some(meta, |d, meta| {
            d.child(
                div()
                    .absolute()
                    .right(px(6.))
                    .bottom(px(6.))
                    .px(px(6.))
                    .rounded(px(8.))
                    .bg(p.media_chip)
                    .child(meta),
            )
        })
}

pub type ReplyPick = Rc<dyn Fn(usize, &mut Window, &mut App) + 'static>;

#[derive(Clone)]
pub struct AudioControls {
    pub toggle: Rc<dyn Fn(&mut Window, &mut App) + 'static>,
    pub seek: Rc<dyn Fn(f32, &mut Window, &mut App) + 'static>,
    pub cycle_rate: Rc<dyn Fn(&mut Window, &mut App) + 'static>,
}

pub fn reply_options_block(payload: &ReplyOptionsPayload, pick: Option<ReplyPick>, p: &MessagePalette) -> Div {
    let title = div()
        .text_size(px(14.))
        .font_weight(FontWeight::BOLD)
        .text_color(p.text)
        .child(payload.title.clone());
    let interactive = payload.can_reply && !payload.options.is_empty();
    if !interactive {
        return v_flex().gap(px(6.)).min_w(px(240.)).child(title).child(
            div()
                .text_size(px(11.5))
                .text_color(p.text_dim)
                .child(tr("card.reply_unavailable")),
        );
    }
    v_flex().gap(px(6.)).min_w(px(240.)).child(title).children(payload.options.iter().enumerate().map(|(ix, option)| {
        let pick = pick.clone();
        div()
            .id(("reply-option", ix))
            .w_full()
            .px(px(14.))
            .py(px(10.))
            .rounded(px(8.))
            .border_1()
            .border_color(p.bubble_rim)
            .text_size(px(14.))
            .text_color(p.text)
            .role(Role::Button)
            .aria_label(option.clone())
            .cursor_pointer()
            .focusable()
            .tab_stop(true)
            .hover(move |s| s.bg(p.bubble_rim))
            .focus_visible(move |s| s.border_2().border_color(p.accent))
            .on_click(move |_, window, cx| {
                if let Some(pick) = &pick {
                    pick(ix, window, cx);
                }
            })
            .child(option.clone())
    }))
}


pub fn poll_block(payload: &PollPayload, p: &MessagePalette) -> Div {
    let total = payload.total_votes.max(1) as f32;
    let (on, off) = if payload.multiple {
        (IconName::SquareCheck, IconName::Square)
    } else {
        (IconName::CircleCheck, IconName::Circle)
    };
    v_flex()
        .gap(px(6.))
        .min_w(px(240.))
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::BOLD)
                .text_color(p.text)
                .child(payload.question.clone()),
        )
        .children(payload.options.iter().map(|option| {
            let (icon, color) = if option.voted { (on, p.accent) } else { (off, p.text_dim) };
            v_flex()
                .gap(px(3.))
                .child(
                    h_flex()
                        .gap(px(8.))
                        .items_center()
                        .text_size(px(13.))
                        .text_color(p.text)
                        .child(Icon::new(icon).size_4().text_color(color))
                        .child(div().flex_1().child(option.name.clone()))
                        .child(div().text_color(p.text_dim).child(option.votes.to_string())),
                )
                .child(
                    div().h(px(4.)).w_full().rounded(px(2.)).bg(p.media_track).child(
                        div()
                            .h_full()
                            .w(relative((option.votes as f32 / total).clamp(0.0, 1.0)))
                            .rounded(px(2.))
                            .bg(p.accent),
                    ),
                )
        }))
}


pub fn meta_inline(vm: &MessageVm) -> bool {
    if vm.flags.deleted {
        return true;
    }
    match &vm.payload {
        MessagePayload::Text(runs) => !runs_text(runs).is_empty(),
        MessagePayload::Image(p) => !runs_text(&p.caption).is_empty(),
        MessagePayload::Document(p) => !runs_text(&p.caption).is_empty(),
        _ => false,
    }
}

pub fn message_bubble(
    vm: &MessageVm,
    pick: Option<ReplyPick>,
    audio_controls: Option<AudioControls>,
    p: &MessagePalette,
) -> Div {
    let inline = meta_inline(vm);
    let pad = if inline { meta_pad_len(vm.time.chars().count()) } else { 0 };
    let image_chip = matches!(&vm.payload, MessagePayload::Image(i) if runs_text(&i.caption).is_empty())
        && !vm.flags.deleted;

    let body: Option<AnyElement> = if vm.flags.deleted {
        Some(deleted_label(p).into_any_element())
    } else {
        match &vm.payload {
            MessagePayload::Text(runs) => Some(text_body(runs, pad, p).into_any_element()),
            MessagePayload::Image(image) => {
                let chip = image_chip.then(|| bubble_meta(vm, p, true));
                let mut column = v_flex().gap(px(4.)).child(image_block(image, chip, p));
                if inline {
                    column = column.child(text_body(&image.caption, pad, p));
                }
                Some(column.into_any_element())
            }
            MessagePayload::Audio(audio) => Some(audio_block(audio, audio_controls.clone(), p).into_any_element()),
            MessagePayload::Document(doc) => {
                let mut column = v_flex().gap(px(4.)).child(document_block(doc, p));
                if inline {
                    column = column.child(text_body(&doc.caption, pad, p));
                }
                Some(column.into_any_element())
            }
            MessagePayload::Video(video) => {
                let chip = bubble_meta(vm, p, true);
                let mut column = v_flex().gap(px(4.)).child(video_block(video, Some(chip), p));
                if inline {
                    column = column.child(text_body(&video.caption, pad, p));
                }
                Some(column.into_any_element())
            }
            MessagePayload::ReplyOptions(options) => {
                Some(reply_options_block(options, pick.clone(), p).into_any_element())
            }
            MessagePayload::Poll(poll) => Some(poll_block(poll, p).into_any_element()),
            MessagePayload::System(text) => Some(system_notice(text, p).into_any_element()),
        }
    };

    let bg = if vm.from_me { p.bubble_out } else { p.bubble_in };
    let sender = vm.sender.as_ref().filter(|_| vm.show_sender && !vm.from_me);
    v_flex()
        .relative()
        .gap(px(2.))
        .min_w(px(72.))
        .max_w(relative(BUBBLE_MAX_FRACTION))
        .px(px(12.))
        .py(px(7.))
        .rounded(px(10.))
        .border_1()
        .border_color(p.bubble_rim)
        .bg(bg)
        .text_color(p.text)
        .when_some(sender, |d, s| d.child(sender_label(s, p)))
        .when(vm.flags.forwarded && !vm.flags.deleted, |d| d.child(forwarded_label(p)))
        .when_some(vm.quote.as_ref().filter(|_| !vm.flags.deleted), |d, q| {
            d.child(quote_block(q, p))
        })
        .when_some(body, |d, body| d.child(body))
        .when_some(vm.reactions.as_ref().filter(|_| !vm.flags.deleted), |d, r| {
            d.child(reactions_chip(r, p))
        })
        .when(inline, |d| {
            d.child(div().absolute().right(px(9.)).bottom(px(5.)).child(bubble_meta(vm, p, false)))
        })
        .when(!inline && !image_chip && vm.kind() != MessageKind::System, |d| {
            d.child(h_flex().justify_end().child(bubble_meta(vm, p, false)))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, bold: bool, mono: bool) -> TextRun {
        TextRun {
            text: text.to_string(),
            bold,
            mono,
            ..Default::default()
        }
    }

    #[test]
    fn meta_pad_matches_slint_buckets() {
        assert_eq!(meta_pad_len(5), 14);
        assert_eq!(meta_pad_len(6), 17);
        assert_eq!(meta_pad_len(8), 17);
        assert_eq!(meta_pad_len(9), 26);
        assert_eq!(meta_pad_len(11), 26);
        assert_eq!(meta_pad_len(12), 29);
    }

    #[test]
    fn run_ranges_skip_empty_and_stay_contiguous() {
        let runs = [run("ab", false, false), run("", true, false), run("cd", true, true)];
        let (text, ranges) = run_ranges(&runs);
        assert_eq!(text, "abcd");
        assert_eq!(ranges.len(), 2);
        assert_eq!(ranges[0].0, 0..2);
        assert_eq!(ranges[1].0, 2..4);
    }

    #[test]
    fn run_ranges_use_byte_offsets_for_multibyte_text() {
        let runs = [run("ção ", false, false), run("👍", true, false)];
        let (text, ranges) = run_ranges(&runs);
        assert!(text.is_char_boundary(ranges[1].0.start));
        assert_eq!(ranges[1].0.end, text.len());
    }

    #[test]
    fn media_size_is_clamped_and_keeps_aspect() {
        let (w, h) = media_display_size(1000, 500);
        assert_eq!(w, MEDIA_MAX_WIDTH);
        assert!((h - 165.0).abs() < 0.01);
        let (w, _) = media_display_size(40, 40);
        assert_eq!(w, MEDIA_MIN_WIDTH);
        let (w, h) = media_display_size(200, 4000);
        assert!(h <= MEDIA_MAX_HEIGHT + 0.01);
        assert!(w <= MEDIA_MAX_WIDTH);
        let (w, h) = media_display_size(0, 0);
        assert!(w > 0.0 && h > 0.0);
    }

    #[test]
    fn media_hue_and_waveform_are_deterministic() {
        assert_eq!(media_hue("demo-photo:1"), media_hue("demo-photo:1"));
        assert!((0.0..1.0).contains(&media_hue("x")));
        let a = waveform_bars(7, 28);
        assert_eq!(a, waveform_bars(7, 28));
        assert_eq!(a.len(), 28);
        assert!(a.iter().all(|h| (4.0..=22.0).contains(h)));
    }

    #[test]
    fn palette_follows_theme_mode() {
        let dark = MessagePalette::new(true, false);
        let light = MessagePalette::new(false, false);
        assert_ne!(dark.bubble_out, light.bubble_out);
        assert_eq!(dark.read, light.read);
        assert_eq!(avatar_color(9), avatar_color(1));
    }
}
