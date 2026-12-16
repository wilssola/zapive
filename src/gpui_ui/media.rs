use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use image::{Frame, RgbaImage};

use crate::frontend::i18n::tr;
use crate::store::format_duration;

pub const SEEK_STEP: f64 = 5.0;
pub const VOLUME_STEP: f32 = 0.1;
pub const CHROME_IDLE_MS: u32 = 2600;
pub const ZOOM_MIN: f32 = 0.4;
pub const ZOOM_MAX: f32 = 4.0;
pub const ZOOM_FACTOR: f32 = 1.25;
pub const PDF_MARGIN: f32 = 24.0;
pub const PDF_GAP: f32 = 16.0;
pub const PDF_ASPECT: f32 = 1.4142;
pub const PDF_HEADER_H: f32 = 56.0;


fn hex(value: u32) -> Hsla {
    rgb(value).into()
}

fn hexa(value: u32) -> Hsla {
    rgba(value).into()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MediaPalette {
    pub scrim: Hsla,
    pub video_scrim: Hsla,
    pub viewer: Hsla,
    pub header: Hsla,
    pub text: Hsla,
    pub text_dim: Hsla,
    pub well: Hsla,
    pub hover: Hsla,
    pub accent: Hsla,
    pub icon: Hsla,
    pub chip: Hsla,
    pub chip_soft: Hsla,
    pub border: Hsla,
    pub bubble_text: Hsla,
    pub white: Hsla,
}

impl MediaPalette {
    pub fn new(dark: bool, glass: bool) -> Self {
        let pick = |dg: u32, lg: u32, d: u32, l: u32| match (dark, glass) {
            (true, true) => dg,
            (false, true) => lg,
            (true, false) => d,
            (false, false) => l,
        };
        MediaPalette {
            scrim: hexa(pick(0x0000004d, 0x1b2d4033, 0x00000088, 0x00000088)),
            video_scrim: hexa(if glass { 0x000000c8 } else { 0x000000ee }),
            viewer: hexa(pick(0x1a2632d9, 0xfffffff0, 0x0b141aff, 0xe9edefff)),
            header: hexa(pick(0x121c2466, 0xffffffa6, 0x202c33ff, 0xf0f2f5ff)),
            text: hex(pick(0xe9edef, 0x0b141a, 0xe9edef, 0x111b21)),
            text_dim: hex(pick(0xb4c2ca, 0x43545e, 0x8696a0, 0x667781)),
            well: hexa(pick(0x0000002e, 0x1b2d4014, 0x172126ff, 0xdfe5e8ff)),
            hover: hexa(pick(0xffffff16, 0xffffff99, 0x202c33ff, 0xf5f6f6ff)),
            accent: hex(if dark { 0x00a884 } else { 0x008069 }),
            icon: hex(if dark { 0xaebac1 } else { 0x54656f }),
            chip: hexa(0x000000a0),
            chip_soft: hexa(0x00000050),
            border: hexa(pick(0xffffff18, 0x1b2d4026, 0x222d34ff, 0xe0e4e7ff)),
            bubble_text: hex(if dark { 0xf1f5f6 } else { 0x0b141a }),
            white: hex(0xffffff),
        }
    }
}


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Video,
    Sticker,
    Audio,
    Document,
    Pdf,
    Status,
}

impl MediaKind {
    pub fn icon(self) -> IconName {
        match self {
            MediaKind::Image => IconName::Image,
            MediaKind::Video => IconName::Video,
            MediaKind::Sticker => IconName::Sticker,
            MediaKind::Audio => IconName::Music,
            MediaKind::Document => IconName::File,
            MediaKind::Pdf => IconName::FileText,
            MediaKind::Status => IconName::CirclePlay,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MediaSource {
    Bytes(Vec<u8>),
    File(std::path::PathBuf),
}

#[derive(Clone, Debug, PartialEq)]
pub enum MediaLoad {
    Loading,
    Ready(Arc<RenderImage>),
    Failed,
}

pub struct MediaLoader;

impl MediaLoader {
    // Decode runs on the tokio blocking pool through the shared decode permits
    // and never on the UI thread; the result is delivered back on the GPUI
    // foreground through `cx.spawn`. `Failed` covers a missing runtime too.
    pub fn spawn<T: 'static>(
        cx: &mut Context<T>,
        source: MediaSource,
        max_dim: u32,
        on_done: impl FnOnce(&mut T, MediaLoad, &mut Context<T>) + 'static,
    ) -> Task<()> {
        let handle = crate::RT.get().map(|rt| rt.handle().clone());
        cx.spawn(async move |this, cx| {
            let decoded = match handle {
                Some(rt) => {
                    rt.spawn(async move {
                        crate::media::bounded_blocking(move || decode_source(source, max_dim)).await
                    })
                    .await
                    .ok()
                    .flatten()
                }
                None => None,
            };
            let load = match decoded {
                Some(image) => MediaLoad::Ready(Arc::new(RenderImage::new(vec![Frame::new(image)]))),
                None => MediaLoad::Failed,
            };
            let _ = this.update(cx, |view, cx| on_done(view, load, cx));
        })
    }
}

// The decoded picture once ready; the placeholder art while loading or when
// decoding failed, so the stage never goes blank.
pub fn picture(hue: f32, load: &MediaLoad) -> AnyElement {
    match load {
        MediaLoad::Ready(image) => img(ImageSource::Render(image.clone()))
            .size_full()
            .object_fit(ObjectFit::Contain)
            .into_any_element(),
        MediaLoad::Loading | MediaLoad::Failed => art(hue).into_any_element(),
    }
}

// Decrypted bytes (or a poster frame for a file) fitted into `max_dim`, then
// converted from RGBA to the BGRA layout GPUI expects for `RenderImage`.
fn decode_source(source: MediaSource, max_dim: u32) -> Option<RgbaImage> {
    let decoded = match source {
        MediaSource::Bytes(bytes) => crate::media::decode_bytes(&bytes, max_dim)?,
        MediaSource::File(path) => crate::video::poster(&path, max_dim)?,
    };
    let mut rgba = RgbaImage::from_raw(decoded.w, decoded.h, decoded.rgba)?;
    for pixel in rgba.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(rgba)
}

/// Position of a pointer along a track, clamped to 0..=1.
pub fn fraction_at(x: f32, origin: f32, width: f32) -> f32 {
    if width <= 0.0 {
        return 0.0;
    }
    ((x - origin) / width).clamp(0.0, 1.0)
}

#[derive(Clone, Debug, PartialEq)]
pub struct VideoState {
    pub duration: f64,
    pub pos: f64,
    pub playing: bool,
    pub ended: bool,
    pub loading: bool,
    pub volume: f32,
    pub muted: bool,
    /// `false` is the still frame viewer (a click closes it), `true` a clip.
    pub is_clip: bool,
    pub w: u32,
    pub h: u32,
    pub hue: f32,
}

impl VideoState {
    pub fn clip(duration: f64, w: u32, h: u32, hue: f32) -> Self {
        VideoState {
            duration,
            pos: 0.0,
            playing: false,
            ended: false,
            loading: false,
            volume: 1.0,
            muted: false,
            is_clip: true,
            w,
            h,
            hue,
        }
    }

    pub fn frame(w: u32, h: u32, hue: f32) -> Self {
        VideoState {
            is_clip: false,
            ..VideoState::clip(0.0, w, h, hue)
        }
    }

    pub fn progress(&self) -> f32 {
        (self.pos / self.duration.max(0.001)).clamp(0.0, 1.0) as f32
    }

    pub fn pos_label(&self) -> String {
        format_duration(self.pos as u32)
    }

    pub fn duration_label(&self) -> String {
        format_duration(self.duration as u32)
    }

    pub fn is_silent(&self) -> bool {
        self.muted || self.volume <= 0.0
    }

    pub fn toggle(&mut self) {
        if self.ended {
            self.pos = 0.0;
            self.ended = false;
            self.playing = true;
        } else {
            self.playing = !self.playing;
        }
    }

    pub fn seek(&mut self, secs: f64) {
        self.pos = secs.clamp(0.0, self.duration);
        self.ended = false;
    }

    pub fn seek_by(&mut self, delta: f64) {
        self.seek(self.pos + delta);
    }

    pub fn seek_fraction(&mut self, fraction: f32) {
        self.seek(fraction as f64 * self.duration);
    }

    /// Dragging the slider to zero mutes, like the bridge (`volume <= 0`).
    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        self.muted = self.volume <= 0.0;
    }

    pub fn volume_by(&mut self, delta: f32) {
        self.set_volume(self.volume + delta);
    }

    /// Unmuting a slider left at zero would stay silent, so it jumps to full.
    pub fn toggle_mute(&mut self) {
        let muted = !self.muted;
        if !muted && self.volume <= 0.0 {
            self.volume = 1.0;
        }
        self.muted = muted;
    }

    /// Advances the demo clock; returns whether anything visible changed.
    pub fn tick(&mut self, ms: u32) -> bool {
        if !(self.is_clip && self.playing && !self.loading) {
            return false;
        }
        self.pos += ms as f64 / 1000.0;
        if self.pos >= self.duration {
            self.pos = self.duration;
            self.playing = false;
            self.ended = true;
        }
        true
    }

    /// Size of the picture: fits the window both ways, never past 3x.
    pub fn fit(&self, win_w: f32, win_h: f32) -> (f32, f32) {
        let ratio = self.w as f32 / (self.h as f32).max(1.0);
        let w = (win_w - 32.0)
            .min((win_h - 32.0) * ratio)
            .min(self.w as f32 * 3.0)
            .max(1.0);
        (w, w / ratio.max(0.01))
    }

    /// Chrome fades after 2.6s of an untouched, playing clip.
    pub fn chrome_visible(&self, idle_ms: u32) -> bool {
        !self.is_clip || !self.playing || idle_ms < CHROME_IDLE_MS
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PdfStatus {
    Ready,
    Opening,
    EngineMissing,
    Installing,
    Failed(String),
}

impl PdfStatus {
    pub fn message(&self) -> Option<String> {
        use crate::frontend::i18n::tr_args;
        match self {
            PdfStatus::Ready => None,
            PdfStatus::Opening => Some(tr("pdf.opening")),
            PdfStatus::EngineMissing => Some(tr("pdf.engine_missing")),
            PdfStatus::Installing => Some(tr("pdf.installing")),
            PdfStatus::Failed(why) => Some(tr_args("pdf.failed", &[why.as_str()])),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PdfState {
    pub title: String,
    pub count: usize,
    pub zoom: f32,
    pub scroll_y: f32,
    pub scroll_x: f32,
    pub status: PdfStatus,
}

impl PdfState {
    pub fn new(title: impl Into<String>, count: usize) -> Self {
        PdfState {
            title: title.into(),
            count,
            zoom: 1.0,
            scroll_y: 0.0,
            scroll_x: 0.0,
            status: PdfStatus::Ready,
        }
    }

    pub fn page_w(&self, view_w: f32) -> f32 {
        ((view_w - 2.0 * PDF_MARGIN) * self.zoom).max(120.0)
    }

    pub fn page_h(&self, view_w: f32) -> f32 {
        self.page_w(view_w) * PDF_ASPECT
    }

    pub fn page_top(&self, view_w: f32, index: usize) -> f32 {
        PDF_GAP + index as f32 * (self.page_h(view_w) + PDF_GAP)
    }

    pub fn total_h(&self, view_w: f32) -> f32 {
        PDF_GAP + self.count as f32 * (self.page_h(view_w) + PDF_GAP)
    }

    pub fn total_w(&self, view_w: f32) -> f32 {
        (self.page_w(view_w) + 2.0 * PDF_MARGIN).max(view_w)
    }

    fn clamp_scroll(&mut self, view_w: f32, view_h: f32) {
        let max_y = (self.total_h(view_w) - view_h).max(0.0);
        let max_x = (self.total_w(view_w) - view_w).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, max_y);
        self.scroll_x = self.scroll_x.clamp(0.0, max_x);
    }

    pub fn scroll_by(&mut self, dx: f32, dy: f32, view_w: f32, view_h: f32) {
        self.scroll_y += dy;
        self.scroll_x += dx;
        self.clamp_scroll(view_w, view_h);
    }

    /// 1-based page nearest the top third of the viewport (as the bridge).
    pub fn current_page(&self, view_w: f32, view_h: f32) -> usize {
        let mut current = 0;
        for i in 0..self.count {
            if self.page_top(view_w, i) <= self.scroll_y + view_h * 0.35 {
                current = i;
            }
        }
        current + 1
    }

    pub fn goto(&mut self, delta: i32, view_w: f32, view_h: f32) {
        if self.count == 0 {
            return;
        }
        let from = self.current_page(view_w, view_h) as i32 - 1;
        let target = (from + delta).clamp(0, self.count as i32 - 1) as usize;
        self.scroll_y = (self.page_top(view_w, target) - PDF_GAP).max(0.0);
        self.clamp_scroll(view_w, view_h);
    }

    /// `0` resets, positive zooms in, negative out. Returns whether it moved.
    pub fn zoom_step(&mut self, step: i32, view_w: f32, view_h: f32) -> bool {
        let next = match step {
            0 => 1.0,
            s if s > 0 => (self.zoom * ZOOM_FACTOR).min(ZOOM_MAX),
            _ => (self.zoom / ZOOM_FACTOR).max(ZOOM_MIN),
        };
        if (next - self.zoom).abs() < 0.001 {
            return false;
        }
        let old_w = self.page_w(view_w);
        self.zoom = next;
        let ratio = self.page_w(view_w) / old_w.max(1.0);
        self.scroll_y *= ratio;
        self.scroll_x *= ratio;
        self.clamp_scroll(view_w, view_h);
        true
    }

    pub fn zoom_label(&self) -> String {
        format!("{}%", (self.zoom * 100.0).round() as i32)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StatusItem {
    pub name: String,
    pub time: String,
    pub text: String,
    pub has_image: bool,
    pub is_video: bool,
    pub video_ready: bool,
    pub hue: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StatusState {
    pub items: Vec<StatusItem>,
    pub index: usize,
}

impl StatusState {
    pub fn new(items: Vec<StatusItem>) -> Self {
        StatusState { items, index: 0 }
    }

    pub fn current(&self) -> Option<&StatusItem> {
        self.items.get(self.index)
    }

    /// Steps like `Bridge::step_status`; `false` means the viewer closes.
    pub fn step(&mut self, delta: i32) -> bool {
        let next = self.index as i32 + delta;
        if next < 0 || next >= self.items.len() as i32 {
            return false;
        }
        self.index = next as usize;
        true
    }

    /// `"time  ·  i/n"`, the same header text as the Slint viewer.
    pub fn counter_label(&self) -> String {
        let time = self.current().map(|i| i.time.as_str()).unwrap_or("");
        format!("{time}  ·  {}/{}", self.index + 1, self.items.len())
    }
}


#[derive(Clone, Debug, PartialEq)]
pub struct DemoMedia {
    pub kind: MediaKind,
    pub id: &'static str,
    pub title: String,
    pub detail: String,
    pub hue: f32,
    pub w: u32,
    pub h: u32,
    pub duration: f64,
}

#[allow(dead_code)]
pub fn demo_media() -> Vec<DemoMedia> {
    let item = |kind, id, title: &str, detail: &str, hue, w, h, duration| DemoMedia {
        kind,
        id,
        title: title.to_string(),
        detail: detail.to_string(),
        hue,
        w,
        h,
        duration,
    };
    vec![
        item(
            MediaKind::Image,
            "image",
            "Sunset.jpg",
            "1.2 MB",
            0.06,
            1600,
            1200,
            0.0,
        ),
        item(
            MediaKind::Video,
            "video",
            "Clip.mp4",
            "8.4 MB",
            0.58,
            1280,
            720,
            42.0,
        ),
        item(
            MediaKind::Sticker,
            "sticker",
            "Sticker",
            "34.0 KB",
            0.14,
            512,
            512,
            0.0,
        ),
        item(MediaKind::Audio, "audio", "", "0:42", 0.33, 0, 0, 42.0),
        item(MediaKind::Document, "document", "", "", 0.0, 0, 0, 0.0),
        item(
            MediaKind::Pdf,
            "pdf",
            "Report.pdf",
            "2.3 MB",
            0.0,
            0,
            0,
            0.0,
        ),
        item(
            MediaKind::Status,
            "status",
            "Maria",
            "",
            0.82,
            1080,
            1920,
            0.0,
        ),
    ]
}

#[allow(dead_code)]
pub fn demo_status_items() -> Vec<StatusItem> {
    let item = |name: &str, time: &str, text: &str, has_image, is_video, hue| StatusItem {
        name: name.to_string(),
        time: time.to_string(),
        text: text.to_string(),
        has_image,
        is_video,
        video_ready: is_video,
        hue,
    };
    vec![
        item("Maria", "09:12", "Good morning!", true, false, 0.82),
        item("Maria", "09:40", "Text-only update", false, false, 0.5),
        item("Maria", "11:03", "", true, true, 0.62),
    ]
}


/// Generated stand-in for a decoded picture.
pub fn art(hue: f32) -> Div {
    div().size_full().bg(linear_gradient(
        135.0,
        linear_color_stop(hsla(hue, 0.55, 0.42, 1.0), 0.0),
        linear_color_stop(hsla((hue + 0.12).fract(), 0.55, 0.20, 1.0), 1.0),
    ))
}

pub fn fade(from: u32, to: u32) -> Background {
    linear_gradient(
        180.0,
        linear_color_stop(rgba(from), 0.0),
        linear_color_stop(rgba(to), 1.0),
    )
}

/// Round icon-only button (40px, 8px radius, hover wash, focus ring).
pub fn icon_button(
    id: impl Into<ElementId>,
    icon: IconName,
    label: impl Into<SharedString>,
    tint: Hsla,
    hover: Hsla,
    ring: Hsla,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(40.0))
        .rounded(px(8.0))
        .cursor_pointer()
        .occlude()
        .focusable()
        .tab_stop(true)
        .hover(move |s| s.bg(hover))
        .focus_visible(move |s| s.border_2().border_color(ring))
        .on_click(on_click)
        .child(Icon::new(icon).size(px(20.0)).text_color(tint))
}

/// Horizontal slider: probes its own bounds so clicks and drags map to 0..=1.
#[allow(clippy::too_many_arguments)]
pub fn slider(
    id: &'static str,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    fraction: f32,
    label: String,
    track: Hsla,
    fill: Hsla,
    knob: Option<Hsla>,
    width: Option<f32>,
    on_change: Rc<dyn Fn(f32, &mut Window, &mut App)>,
) -> Stateful<Div> {
    let fraction = fraction.clamp(0.0, 1.0);
    let probe = bounds.clone();
    let down = (bounds.clone(), on_change.clone());
    let keys = on_change.clone();
    let drag = (bounds.clone(), on_change);
    let track_w = f32::from(bounds.get().size.width);
    div()
        .id(id)
        .role(Role::Slider)
        .aria_label(label)
        .aria_numeric_value((fraction * 100.0).round() as f64)
        .relative()
        .h(px(20.0))
        .cursor_pointer()
        .occlude()
        .focusable()
        .tab_stop(true)
        .focus_visible(move |s| s.border_2().border_color(fill))
        .on_key_down(move |ev: &KeyDownEvent, window, cx| {
            let step = match ev.keystroke.key.as_str() {
                "left" | "down" => fraction - 0.05,
                "right" | "up" => fraction + 0.05,
                "home" => 0.0,
                "end" => 1.0,
                _ => return,
            };
            (keys)(step.clamp(0.0, 1.0), window, cx);
            cx.stop_propagation();
        })
        .map(|d| match width {
            Some(w) => d.w(px(w)).flex_none(),
            None => d.w_full(),
        })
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
                .top(px(8.0))
                .left_0()
                .w_full()
                .h(px(4.0))
                .rounded(px(2.0))
                .bg(track)
                .child(
                    div()
                        .h_full()
                        .w(relative(fraction))
                        .rounded(px(2.0))
                        .bg(fill),
                ),
        )
        .when_some(knob, |d, color| {
            d.child(
                div()
                    .absolute()
                    .top(px(3.0))
                    .left(px((fraction * track_w - 7.0).max(0.0)))
                    .size(px(14.0))
                    .rounded_full()
                    .bg(color),
            )
        })
        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
            let b = down.0.get();
            let f = fraction_at(
                f32::from(ev.position.x),
                f32::from(b.origin.x),
                f32::from(b.size.width),
            );
            (down.1)(f, window, cx);
        })
        .on_mouse_move(move |ev, window, cx| {
            if ev.pressed_button == Some(MouseButton::Left) {
                let b = drag.0.get();
                let f = fraction_at(
                    f32::from(ev.position.x),
                    f32::from(b.origin.x),
                    f32::from(b.size.width),
                );
                (drag.1)(f, window, cx);
            }
        })
}

/// Inputs of a media thumbnail; `hidden` is the privacy-veil state decided by
/// the caller from `PrivacySettings::hides(Surface::MediaThumbnail, ..)`.
#[derive(Clone, Debug)]
pub struct ThumbSpec {
    pub kind: MediaKind,
    pub hue: f32,
    pub width: f32,
    pub height: f32,
    pub file_size: String,
    pub loading: bool,
    /// Download progress in percent; negative means indeterminate.
    pub progress: f32,
    pub hidden: bool,
}

impl ThumbSpec {
    pub fn new(kind: MediaKind, hue: f32, width: f32, height: f32) -> Self {
        ThumbSpec {
            kind,
            hue,
            width,
            height,
            file_size: String::new(),
            loading: false,
            progress: -1.0,
            hidden: false,
        }
    }

    pub fn loading_label(&self) -> String {
        if self.progress < 0.0 {
            tr("media.download.downloading")
        } else {
            format!("{}%", self.progress.clamp(0.0, 100.0).round() as i32)
        }
    }
}

/// `MediaPlaceholder` of message-parts.slint: art, dim wash, 50px glyph
/// circle, loading label and size chip. A privacy veil covers the art until
/// the pointer is over the thumbnail.
#[allow(dead_code)]
pub fn media_thumb(
    id: impl Into<ElementId>,
    group: &'static str,
    spec: &ThumbSpec,
    p: &MediaPalette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let (veil, well, wash, accent) = (spec.hidden, p.well, hexa(0x00000050), p.accent);
    let circle_bg = hexa(0xffffff18);
    let circle_hover = hexa(0xffffff28);
    let mut root = div()
        .id(id)
        .group(group)
        .role(Role::Button)
        .aria_label(tr(match spec.kind {
            MediaKind::Video | MediaKind::Status => "accessibility.open_video",
            MediaKind::Image | MediaKind::Sticker | MediaKind::Audio | MediaKind::Document | MediaKind::Pdf => "accessibility.open_image",
        }))
        .relative()
        .w(px(spec.width))
        .h(px(spec.height))
        .rounded(px(6.0))
        .overflow_hidden()
        .bg(p.well)
        .map(|d| {
            if spec.loading {
                d
            } else {
                d.cursor_pointer()
                    .focusable()
                    .tab_stop(true)
                    .focus_visible(move |s| s.border_2().border_color(accent))
                    .on_click(on_click)
            }
        })
        .child(art(spec.hue));
    if veil {
        root = root.child(
            div()
                .absolute()
                .inset_0()
                .bg(well)
                .group_hover(group, |s| s.opacity(0.0)),
        );
    }
    root.child(div().absolute().inset_0().bg(wash).when(veil, |d| {
        d.opacity(0.0).group_hover(group, |s| s.opacity(1.0))
    }))
    .child(
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(50.0))
                    .rounded_full()
                    .bg(circle_bg)
                    .hover(move |s| s.bg(circle_hover))
                    .child(
                        Icon::new(spec.kind.icon())
                            .size(px(28.0))
                            .text_color(p.white),
                    ),
            ),
    )
    .when(spec.loading, |d| {
        d.child(
            div()
                .absolute()
                .left_0()
                .w_full()
                .top(px(spec.height / 2.0 + 30.0))
                .text_center()
                .text_xs()
                .text_color(p.white)
                .child(spec.loading_label()),
        )
    })
    .when(!spec.file_size.is_empty(), |d| {
        d.child(
            div()
                .absolute()
                .right(px(8.0))
                .bottom(px(6.0))
                .text_xs()
                .text_color(p.white)
                .child(spec.file_size.clone()),
        )
    })
}

/// Voice-note / audio row: play button, seek track, position label.
#[allow(clippy::too_many_arguments)]
#[allow(dead_code)]
pub fn audio_row(
    id: &'static str,
    name: String,
    detail: String,
    format: String,
    voice_note: bool,
    listened: bool,
    waveform_seed: u32,
    playing: bool,
    progress: f32,
    pos_label: String,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    p: &MediaPalette,
    on_toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_seek: Rc<dyn Fn(f32, &mut Window, &mut App)>,
) -> Div {
    let (icon, label) = if playing {
        (IconName::Pause, tr("accessibility.pause"))
    } else {
        (IconName::Play, tr("accessibility.play"))
    };
    let listened_label = if listened {
        tr("audio.listened")
    } else {
        tr("audio.unlistened")
    };
    let bars = crate::gpui_ui::message_parts::waveform_bars(waveform_seed, 28);
    let played = (progress.clamp(0.0, 1.0) * bars.len() as f32).round() as usize;
    let detail = if format.is_empty() {
        detail
    } else {
        format!("{detail} · {format}")
    };
    let header = h_flex()
        .gap(px(10.0))
        .items_center()
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(36.0))
                .rounded(px(10.0))
                .bg(hexa(0x00000018))
                .child(
                    Icon::new(if voice_note { IconName::Mic } else { IconName::Music })
                        .size(px(20.0))
                        .text_color(p.icon),
                ),
        )
        .child(
            v_flex()
                .gap(px(3.0))
                .min_w_0()
                .child(
                    div()
                        .w(px(230.0))
                        .truncate()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.bubble_text)
                        .child(name),
                )
                .child(div().text_xs().text_color(p.text_dim).child(format!(
                    "{} · {}",
                    tr("media.type.audio"),
                    detail
                ))),
        );
    v_flex()
        .gap(px(10.0))
        .w(px(300.0))
        .when(!voice_note, |d| d.child(header))
        .child(
            h_flex()
                .gap(px(10.0))
                .items_center()
                .child(icon_button(
                    (id, 0usize),
                    icon,
                    label,
                    p.icon,
                    p.hover,
                    p.accent,
                    on_toggle,
                ))
                .child(
                    div()
                        .relative()
                        .h(px(30.0))
                        .flex_1()
                        .child(
                            h_flex()
                                .absolute()
                                .inset_0()
                                .gap(px(2.0))
                                .items_center()
                                .children(bars.into_iter().enumerate().map(|(i, height)| {
                                    div()
                                        .flex_1()
                                        .h(px(height))
                                        .min_h(px(3.0))
                                        .rounded(px(2.0))
                                        .bg(if i < played { p.accent } else { p.text_dim })
                                })),
                        )
                        .child(
                            slider(
                                id,
                                bounds,
                                progress,
                                format!("{} · {}", tr("accessibility.playback_position"), listened_label),
                                transparent_black(),
                                transparent_black(),
                                None,
                                None,
                                on_seek,
                            )
                            .absolute()
                            .inset_0()
                            .h(px(30.0)),
                        ),
                )
                .child(
                    div()
                        .w(px(38.0))
                        .text_xs()
                        .text_color(p.text_dim)
                        .child(pos_label),
                ),
        )
}

/// Document / PDF attachment row: icon tile, file name, size and type.
#[allow(dead_code)]
pub fn document_row(
    id: impl Into<ElementId>,
    kind: MediaKind,
    name: String,
    detail: String,
    p: &MediaPalette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    h_flex()
        .id(id)
        .role(Role::Button)
        .aria_label(crate::frontend::i18n::tr_args(
            "accessibility.open_document",
            &[name.as_str()],
        ))
        .gap(px(10.0))
        .items_center()
        .w(px(300.0))
        .p(px(8.0))
        .rounded(px(8.0))
        .cursor_pointer()
        .focusable()
        .tab_stop(true)
        .focus_visible({
            let accent = p.accent;
            move |s| s.border_2().border_color(accent)
        })
        .hover({
            let hover = p.hover;
            move |s| s.bg(hover)
        })
        .on_click(on_click)
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(40.0))
                .rounded(px(8.0))
                .bg(p.accent)
                .child(Icon::new(kind.icon()).size(px(22.0)).text_color(p.white)),
        )
        .child(
            v_flex()
                .gap(px(2.0))
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.bubble_text)
                        .child(name),
                )
                .child(div().text_xs().text_color(p.text_dim).child(detail)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fraction_clamps_and_survives_empty_track() {
        assert_eq!(fraction_at(50.0, 0.0, 100.0), 0.5);
        assert_eq!(fraction_at(-10.0, 0.0, 100.0), 0.0);
        assert_eq!(fraction_at(500.0, 100.0, 100.0), 1.0);
        assert_eq!(fraction_at(5.0, 0.0, 0.0), 0.0);
    }

    #[test]
    fn video_seek_clamps_and_replays_from_the_end() {
        let mut v = VideoState::clip(10.0, 1280, 720, 0.5);
        v.seek_by(-5.0);
        assert_eq!(v.pos, 0.0);
        v.seek_by(50.0);
        assert_eq!(v.pos, 10.0);
        v.playing = true;
        assert!(v.tick(250));
        assert!(v.ended && !v.playing);
        v.toggle();
        assert!(v.playing && !v.ended && v.pos == 0.0);
        assert_eq!(v.pos_label(), "0:00");
        assert_eq!(v.duration_label(), "0:10");
    }

    #[test]
    fn video_volume_mirrors_bridge_rules() {
        let mut v = VideoState::clip(10.0, 16, 9, 0.0);
        v.set_volume(0.0);
        assert!(v.muted && v.is_silent());
        v.toggle_mute();
        assert!(!v.muted && v.volume == 1.0);
        v.volume_by(-0.4);
        assert!((v.volume - 0.6).abs() < 1e-6);
        v.toggle_mute();
        assert!(v.is_silent());
    }

    #[test]
    fn video_fit_stays_inside_window_and_under_3x() {
        let v = VideoState::clip(1.0, 1920, 1080, 0.0);
        let (w, h) = v.fit(1000.0, 400.0);
        assert!(w <= 968.0 && h <= 368.0 + 0.5);
        let small = VideoState::frame(100, 100, 0.0);
        assert_eq!(small.fit(2000.0, 2000.0), (300.0, 300.0));
    }

    #[test]
    fn video_chrome_hides_only_for_a_playing_idle_clip() {
        let mut v = VideoState::clip(10.0, 16, 9, 0.0);
        assert!(v.chrome_visible(10_000));
        v.playing = true;
        assert!(v.chrome_visible(CHROME_IDLE_MS - 1));
        assert!(!v.chrome_visible(CHROME_IDLE_MS));
        v.is_clip = false;
        assert!(v.chrome_visible(10_000));
    }

    #[test]
    fn pdf_zoom_follows_bridge_limits() {
        let mut s = PdfState::new("a.pdf", 3);
        assert!(s.zoom_step(1, 800.0, 500.0));
        assert!((s.zoom - 1.25).abs() < 1e-6);
        assert_eq!(s.zoom_label(), "125%");
        for _ in 0..20 {
            s.zoom_step(1, 800.0, 500.0);
        }
        assert_eq!(s.zoom, ZOOM_MAX);
        assert!(!s.zoom_step(1, 800.0, 500.0));
        for _ in 0..30 {
            s.zoom_step(-1, 800.0, 500.0);
        }
        assert!((s.zoom - ZOOM_MIN).abs() < 1e-6);
        assert!(s.zoom_step(0, 800.0, 500.0));
        assert_eq!(s.zoom, 1.0);
    }

    #[test]
    fn pdf_goto_and_current_page_agree() {
        let mut s = PdfState::new("a.pdf", 4);
        assert_eq!(s.current_page(800.0, 500.0), 1);
        s.goto(1, 800.0, 500.0);
        assert_eq!(s.current_page(800.0, 500.0), 2);
        s.goto(10, 800.0, 500.0);
        assert_eq!(s.current_page(800.0, 500.0), 4);
        s.goto(-10, 800.0, 500.0);
        assert_eq!(s.current_page(800.0, 500.0), 1);
        assert_eq!(s.scroll_y, 0.0);
    }

    #[test]
    fn pdf_scroll_is_clamped() {
        let mut s = PdfState::new("a.pdf", 2);
        s.scroll_by(0.0, -50.0, 800.0, 500.0);
        assert_eq!(s.scroll_y, 0.0);
        s.scroll_by(0.0, 1e9, 800.0, 500.0);
        assert_eq!(s.scroll_y, s.total_h(800.0) - 500.0);
        s.scroll_by(1e9, 0.0, 800.0, 500.0);
        assert_eq!(s.scroll_x, 0.0);
    }

    #[test]
    fn status_steps_and_closes_past_the_ends() {
        let mut s = StatusState::new(demo_status_items());
        assert!(!s.step(-1));
        assert!(s.step(1) && s.index == 1);
        assert!(s.step(1) && s.index == 2);
        assert!(!s.step(1));
        assert_eq!(s.index, 2);
        assert_eq!(s.counter_label(), "11:03  ·  3/3");
    }

    #[test]
    fn demo_fixtures_cover_every_kind() {
        let kinds: Vec<_> = demo_media().iter().map(|m| m.kind).collect();
        for k in [
            MediaKind::Image,
            MediaKind::Video,
            MediaKind::Sticker,
            MediaKind::Audio,
            MediaKind::Document,
            MediaKind::Pdf,
            MediaKind::Status,
        ] {
            assert!(kinds.contains(&k));
        }
    }

    #[test]
    fn thumb_loading_label_is_percent_or_indeterminate() {
        let mut t = ThumbSpec::new(MediaKind::Image, 0.0, 10.0, 10.0);
        t.progress = 42.4;
        assert_eq!(t.loading_label(), "42%");
        t.progress = 400.0;
        assert_eq!(t.loading_label(), "100%");
    }
}
