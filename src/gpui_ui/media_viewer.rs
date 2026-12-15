use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::media::*;
use crate::frontend::i18n::{tr, tr_args};
use crate::frontend::privacy::{PrivacySettings, Reveal, Surface};

const TICK_MS: u32 = 100;
const VIEWER_HEADER_HEIGHT: f32 = 64.0;
const VIEWER_CHROME_INSET: f32 = 12.0;

#[derive(Clone, Debug, PartialEq)]
pub enum ViewerContent {
    Image { hue: f32, w: u32, h: u32, load: MediaLoad },
    Video(VideoState, MediaLoad),
    Pdf(PdfState),
    Status(StatusState),
}

impl ViewerContent {
    #[allow(dead_code)]
    pub fn kind(&self) -> MediaKind {
        match self {
            ViewerContent::Image { .. } => MediaKind::Image,
            ViewerContent::Video(..) => MediaKind::Video,
            ViewerContent::Pdf(_) => MediaKind::Pdf,
            ViewerContent::Status(_) => MediaKind::Status,
        }
    }

    pub fn handle_key(&mut self, key: &str, view: (f32, f32)) -> KeyOutcome {
        if key == "escape" {
            return KeyOutcome::Close;
        }
        match self {
            ViewerContent::Image { .. } => KeyOutcome::Ignored,
            ViewerContent::Video(v, _) => {
                if !v.is_clip {
                    return KeyOutcome::Ignored;
                }
                match key {
                    "space" | "k" => v.toggle(),
                    "left" => v.seek_by(-SEEK_STEP),
                    "right" => v.seek_by(SEEK_STEP),
                    "up" => v.volume_by(VOLUME_STEP),
                    "down" => v.volume_by(-VOLUME_STEP),
                    "m" => v.toggle_mute(),
                    _ => return KeyOutcome::Ignored,
                }
                KeyOutcome::Handled
            }
            ViewerContent::Pdf(s) => {
                match key {
                    "pagedown" | "right" => s.goto(1, view.0, view.1),
                    "pageup" | "left" => s.goto(-1, view.0, view.1),
                    "down" => s.scroll_by(0.0, 60.0, view.0, view.1),
                    "up" => s.scroll_by(0.0, -60.0, view.0, view.1),
                    "+" | "=" => {
                        s.zoom_step(1, view.0, view.1);
                    }
                    "-" => {
                        s.zoom_step(-1, view.0, view.1);
                    }
                    "0" => {
                        s.zoom_step(0, view.0, view.1);
                    }
                    _ => return KeyOutcome::Ignored,
                }
                KeyOutcome::Handled
            }
            ViewerContent::Status(s) => {
                let step = match key {
                    "right" | "space" => 1,
                    "left" => -1,
                    _ => return KeyOutcome::Ignored,
                };
                if s.step(step) {
                    KeyOutcome::Handled
                } else {
                    KeyOutcome::Close
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MediaViewerEvent {
    Close,
    /// Video "download" / PDF "save as"; demo ignores it (no file access).
    Save,
    /// PDF "open externally"; demo ignores it.
    OpenExternal,
}

impl EventEmitter<MediaViewerEvent> for MediaViewer {}

pub struct MediaViewer {
    pub content: ViewerContent,
    pub dark: bool,
    pub glass: bool,
    idle_ms: u32,
    focus: FocusHandle,
    seek_bounds: Rc<Cell<Bounds<Pixels>>>,
    volume_bounds: Rc<Cell<Bounds<Pixels>>>,
    _tick: Task<()>,
    _load: Option<Task<()>>,
}

impl Focusable for MediaViewer {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// What a key press asks for; split out so it is testable without a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyOutcome {
    Ignored,
    Handled,
    Close,
}

impl MediaViewer {
    pub fn new(
        content: ViewerContent,
        source: Option<MediaSource>,
        dark: bool,
        glass: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let exec = cx.background_executor().clone();
        let tick = cx.spawn_in(window, async move |this, cx| {
            loop {
                exec.timer(Duration::from_millis(TICK_MS as u64)).await;
                let alive = this
                    .update(cx, |view, cx| {
                        if view.tick(TICK_MS) {
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        });
        let load = source.map(|source| {
            MediaLoader::spawn(cx, source, crate::media::FULL_PX, |this: &mut Self, load, cx| {
                this.set_load(load);
                cx.notify();
            })
        });
        MediaViewer {
            content,
            dark,
            glass,
            idle_ms: 0,
            focus,
            seek_bounds: Rc::new(Cell::new(Bounds::default())),
            volume_bounds: Rc::new(Cell::new(Bounds::default())),
            _tick: tick,
            _load: load,
        }
    }

    fn set_load(&mut self, load: MediaLoad) {
        match &mut self.content {
            ViewerContent::Image { load: slot, .. } | ViewerContent::Video(_, slot) => {
                *slot = load;
            }
            ViewerContent::Pdf(_) | ViewerContent::Status(_) => {}
        }
    }

    pub fn palette(&self) -> MediaPalette {
        MediaPalette::new(self.dark, self.glass)
    }

    /// Advances the simulated clock; true when the screen needs a repaint.
    pub fn tick(&mut self, ms: u32) -> bool {
        let before = self.chrome_visible();
        let moved = match &mut self.content {
            ViewerContent::Video(v, _) => {
                let moved = v.tick(ms);
                if v.playing {
                    self.idle_ms = self.idle_ms.saturating_add(ms);
                }
                moved
            }
            _ => false,
        };
        moved || before != self.chrome_visible()
    }

    fn chrome_visible(&self) -> bool {
        match &self.content {
            ViewerContent::Video(v, _) => v.chrome_visible(self.idle_ms),
            _ => true,
        }
    }

    fn touch(&mut self, cx: &mut Context<Self>) {
        let hidden = !self.chrome_visible();
        self.idle_ms = 0;
        if hidden {
            cx.notify();
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(MediaViewerEvent::Close);
    }

    fn with_video(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut VideoState)) {
        if let ViewerContent::Video(v, _) = &mut self.content {
            f(v);
            self.idle_ms = 0;
            cx.notify();
        }
    }

    fn pdf_zoom(&mut self, step: i32, view: (f32, f32), cx: &mut Context<Self>) {
        if let ViewerContent::Pdf(s) = &mut self.content {
            if s.zoom_step(step, view.0, view.1) {
                cx.notify();
            }
        }
    }

    fn pdf_goto(&mut self, delta: i32, view: (f32, f32), cx: &mut Context<Self>) {
        if let ViewerContent::Pdf(s) = &mut self.content {
            s.goto(delta, view.0, view.1);
            cx.notify();
        }
    }

    fn status_step(&mut self, delta: i32, cx: &mut Context<Self>) {
        let closes = match &mut self.content {
            ViewerContent::Status(s) => !s.step(delta),
            _ => false,
        };
        if closes {
            self.close(cx);
        } else {
            cx.notify();
        }
    }

    /// Keyboard map of the Slint layers (Esc, space/k, arrows, m).
    pub fn handle_key(&mut self, key: &str, view: (f32, f32)) -> KeyOutcome {
        let outcome = self.content.handle_key(key, view);
        if outcome != KeyOutcome::Ignored {
            self.idle_ms = 0;
        }
        outcome
    }

    fn view_size(window: &Window) -> (f32, f32) {
        let vp = window.viewport_size();
        (f32::from(vp.width), f32::from(vp.height))
    }


    fn render_image(
        &self,
        hue: f32,
        load: &MediaLoad,
        p: &MediaPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id("lightbox-stage")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close(cx)))
            .child(
                div()
                    .id("lightbox-image")
                    .role(Role::Image)
                    .aria_label(tr("accessibility.open_image"))
                    .w(relative(0.92))
                    .h(relative(0.92))
                    .child(picture(hue, load)),
            )
            .child(
                h_flex()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .h(px(VIEWER_HEADER_HEIGHT))
                    .px(px(VIEWER_CHROME_INSET))
                    .items_center()
                    .justify_end()
                    .bg(fade(0x000000b0, 0x00000000))
                    .occlude()
                    .child(self.close_button(p, cx)),
            )
            .into_any_element()
    }

    fn close_button(&self, p: &MediaPalette, cx: &mut Context<Self>) -> Stateful<Div> {
        icon_button(
            "viewer-close",
            IconName::X,
            tr("common.action.close"),
            p.white,
            p.hover,
            p.accent,
            cx.listener(|this, _: &ClickEvent, _, cx| this.close(cx)),
        )
    }


    fn render_video(
        &self,
        v: &VideoState,
        load: &MediaLoad,
        win: (f32, f32),
        p: &MediaPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let chrome = self.chrome_visible();
        let (fw, fh) = v.fit(win.0, win.1);
        let is_clip = v.is_clip;
        let me = cx.entity().downgrade();
        let seek_cb: Rc<dyn Fn(f32, &mut Window, &mut App)> = {
            let me = me.clone();
            Rc::new(move |f, _, cx| {
                me.update(cx, |this, cx| this.with_video(cx, |v| v.seek_fraction(f)))
                    .ok();
            })
        };
        let vol_cb: Rc<dyn Fn(f32, &mut Window, &mut App)> = {
            let me = me.clone();
            Rc::new(move |f, _, cx| {
                me.update(cx, |this, cx| this.with_video(cx, |v| v.set_volume(f)))
                    .ok();
            })
        };
        let silent = v.is_silent();
        let (play_icon, play_label) = if v.ended {
            (IconName::RotateCw, tr("accessibility.replay"))
        } else if v.playing {
            (IconName::Pause, tr("accessibility.pause"))
        } else {
            (IconName::Play, tr("accessibility.play"))
        };
        let (mute_icon, mute_label) = if silent {
            (IconName::VolumeX, tr("call.controls.unmute"))
        } else {
            (IconName::Volume2, tr("call.controls.mute"))
        };

        let mut stage = div()
            .id("video-stage")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .cursor_default()
            .on_mouse_move(cx.listener(|this, _: &MouseMoveEvent, _, cx| this.touch(cx)))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                let clip = matches!(&this.content, ViewerContent::Video(v, _) if v.is_clip);
                if clip {
                    this.with_video(cx, |v| v.toggle());
                } else {
                    this.close(cx);
                }
            }))
            .child(
                div()
                    .id("video-frame")
                    .role(Role::Image)
                    .aria_label(tr("accessibility.open_video"))
                    .w(px(fw))
                    .h(px(fh))
                    .child(picture(v.hue, load)),
            );

        if is_clip && v.loading {
            stage = stage.child(
                div()
                    .absolute()
                    .px(px(14.0))
                    .h(px(34.0))
                    .flex()
                    .items_center()
                    .rounded(px(17.0))
                    .bg(hexa_black())
                    .text_sm()
                    .text_color(p.white)
                    .child(tr("pdf.loading")),
            );
        }
        if is_clip && !v.playing && !v.loading {
            stage = stage.child(
                div()
                    .absolute()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(76.0))
                    .rounded_full()
                    .bg(play_badge())
                    .child(Icon::new(play_icon).size(px(36.0)).text_color(p.white)),
            );
        }

        let mut root = div().absolute().inset_0().child(stage);
        if chrome {
            root = root.child(
                h_flex()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .h(px(64.0))
                    .px(px(16.0))
                    .gap(px(6.0))
                    .items_center()
                    .justify_end()
                    .bg(fade(0x000000b0, 0x00000000))
                    .occlude()
                    .when(is_clip, |d| {
                        d.child(icon_button(
                            "video-save",
                            IconName::Download,
                            tr("media.action.download"),
                            p.white,
                            p.hover,
                            p.accent,
                            cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(MediaViewerEvent::Save)),
                        ))
                    })
                    .child(self.close_button(p, cx)),
            );
        }
        if chrome && is_clip {
            root = root.child(
                v_flex()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .w_full()
                    .h(px(84.0))
                    .px(px(12.0))
                    .gap(px(4.0))
                    .justify_end()
                    .pb(px(8.0))
                    .bg(fade(0x00000000, 0x000000d0))
                    .occlude()
                    .child(div().px(px(8.0)).child(slider(
                        "video-seek",
                        self.seek_bounds.clone(),
                        v.progress(),
                        tr("accessibility.playback_position"),
                        hexa_white(0x40),
                        p.accent,
                        Some(p.white),
                        None,
                        seek_cb,
                    )))
                    .child(
                        h_flex()
                            .h(px(36.0))
                            .gap(px(10.0))
                            .items_center()
                            .child(icon_button(
                                "video-toggle",
                                play_icon,
                                play_label,
                                p.white,
                                p.hover,
                                p.accent,
                                cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.with_video(cx, |v| v.toggle())
                                }),
                            ))
                            .child(div().text_sm().text_color(p.white).child(format!(
                                "{} / {}",
                                v.pos_label(),
                                v.duration_label()
                            )))
                            .child(div().flex_1())
                            .child(icon_button(
                                "video-mute",
                                mute_icon,
                                mute_label,
                                p.white,
                                p.hover,
                                p.accent,
                                cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.with_video(cx, |v| v.toggle_mute())
                                }),
                            ))
                            .child(slider(
                                "video-volume",
                                self.volume_bounds.clone(),
                                if v.muted { 0.0 } else { v.volume },
                                tr("call.controls.mute"),
                                hexa_white(0x40),
                                p.white,
                                None,
                                Some(90.0),
                                vol_cb,
                            )),
                    ),
            );
        }
        root.into_any_element()
    }


    fn render_pdf(
        &self,
        s: &PdfState,
        win: (f32, f32),
        p: &MediaPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = (win.0, (win.1 - PDF_HEADER_H).max(100.0));
        let page_w = s.page_w(view.0);
        let page_h = s.page_h(view.0);
        let total_w = s.total_w(view.0);
        let page_x = (total_w - page_w) / 2.0 - s.scroll_x;
        let current = s.current_page(view.0, view.1);
        let ready = s.status == PdfStatus::Ready;

        let mut pages = div().absolute().inset_0();
        if ready {
            for i in 0..s.count {
                let top = s.page_top(view.0, i) - s.scroll_y;
                if top + page_h < -64.0 || top > view.1 + 64.0 {
                    continue;
                }
                pages = pages.child(pdf_page(i, page_x, top, page_w, page_h));
            }
        }

        let mut header = h_flex()
            .h(px(PDF_HEADER_H))
            .px(px(10.0))
            .gap(px(6.0))
            .items_center()
            .bg(p.header)
            .child(self.close_button_with(p, cx, p.icon))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.text)
                    .child(s.title.clone()),
            );
        if s.count > 0 && ready {
            header = header
                .child(icon_button(
                    "pdf-prev",
                    IconName::ChevronUp,
                    tr("accessibility.previous_page"),
                    p.icon,
                    p.hover,
                    p.accent,
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.pdf_goto(-1, view, cx)),
                ))
                .child(
                    div()
                        .text_sm()
                        .text_color(p.text)
                        .child(format!("{current} / {}", s.count)),
                )
                .child(icon_button(
                    "pdf-next",
                    IconName::ChevronDown,
                    tr("accessibility.next_page"),
                    p.icon,
                    p.hover,
                    p.accent,
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.pdf_goto(1, view, cx)),
                ))
                .child(icon_button(
                    "pdf-zoom-out",
                    IconName::ZoomOut,
                    tr("accessibility.zoom_out"),
                    p.icon,
                    p.hover,
                    p.accent,
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.pdf_zoom(-1, view, cx)),
                ))
                .child(
                    div()
                        .id("pdf-zoom-reset")
                        .role(Role::Button)
                        .aria_label(tr_args(
                            "accessibility.reset_zoom",
                            &[s.zoom_label().as_str()],
                        ))
                        .flex()
                        .items_center()
                        .justify_center()
                        .h(px(40.0))
                        .px(px(8.0))
                        .rounded(px(8.0))
                        .cursor_pointer()
                        .text_sm()
                        .text_color(p.text)
                        .hover({
                            let hover = p.hover;
                            move |st| st.bg(hover)
                        })
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.pdf_zoom(0, view, cx)
                        }))
                        .child(s.zoom_label()),
                )
                .child(icon_button(
                    "pdf-zoom-in",
                    IconName::ZoomIn,
                    tr("accessibility.zoom_in"),
                    p.icon,
                    p.hover,
                    p.accent,
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.pdf_zoom(1, view, cx)),
                ));
        }
        header = header
            .child(icon_button(
                "pdf-save",
                IconName::Download,
                tr("file.action.save_as"),
                p.icon,
                p.hover,
                p.accent,
                cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(MediaViewerEvent::Save)),
            ))
            .child(icon_button(
                "pdf-external",
                IconName::ExternalLink,
                tr("pdf.engine.open_external"),
                p.icon,
                p.hover,
                p.accent,
                cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(MediaViewerEvent::OpenExternal)),
            ));

        let mut body = div()
            .id("pdf-body")
            .relative()
            .flex_1()
            .w_full()
            .overflow_hidden()
            .on_scroll(cx.listener(move |this, ev: &ScrollEvent, _, cx| {
                let d = ev.delta.pixel_delta(px(20.0));
                if ev.modifiers.control {
                    let step = if f32::from(d.y) > 0.0 { 1 } else { -1 };
                    this.pdf_zoom(step, view, cx);
                } else if let ViewerContent::Pdf(s) = &mut this.content {
                    s.scroll_by(-f32::from(d.x), -f32::from(d.y), view.0, view.1);
                    cx.notify();
                }
            }))
            .child(pages);
        if let Some(msg) = s.status.message() {
            let engine_missing = s.status == PdfStatus::EngineMissing;
            body = body.child(
                v_flex()
                    .absolute()
                    .inset_0()
                    .items_center()
                    .justify_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .max_w(px(420.0))
                            .text_center()
                            .text_color(p.text_dim)
                            .child(msg),
                    )
                    .when(engine_missing, |d| {
                        d.child(
                            div()
                                .id("pdf-install")
                                .role(Role::Button)
                                .aria_label(tr("pdf.engine.install"))
                                .px(px(16.0))
                                .h(px(36.0))
                                .flex()
                                .items_center()
                                .rounded(px(8.0))
                                .bg(p.accent)
                                .text_color(p.white)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    if let ViewerContent::Pdf(s) = &mut this.content {
                                        s.status = PdfStatus::Installing;
                                        cx.notify();
                                    }
                                }))
                                .child(tr("pdf.engine.install")),
                        )
                    }),
            );
        }
        v_flex()
            .id("pdf-viewer")
            .absolute()
            .inset_0()
            .bg(p.viewer)
            .occlude()
            .child(header)
            .child(body)
            .into_any_element()
    }

    fn close_button_with(
        &self,
        p: &MediaPalette,
        cx: &mut Context<Self>,
        tint: Hsla,
    ) -> Stateful<Div> {
        icon_button(
            "viewer-close",
            IconName::X,
            tr("common.action.close"),
            tint,
            p.hover,
            p.accent,
            cx.listener(|this, _: &ClickEvent, _, cx| this.close(cx)),
        )
    }


    fn render_status(
        &self,
        s: &StatusState,
        p: &MediaPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(item) = s.current() else {
            return div().into_any_element();
        };
        let caption = item.has_image && !item.text.is_empty();
        let counter = s.counter_label();
        let stage = div()
            .id("status-stage")
            .relative()
            .flex_1()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .child(if item.has_image {
                div()
                    .id("status-image")
                    .role(Role::Image)
                    .w(relative(0.9))
                    .h(relative(0.94))
                    .child(art(item.hue))
                    .into_any_element()
            } else {
                div()
                    .w(relative(0.7))
                    .h(relative(0.7))
                    .rounded(px(14.0))
                    .bg(p.accent)
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(px(30.0))
                    .text_center()
                    .text_size(px(24.0))
                    .text_color(p.white)
                    .child(item.text.clone())
                    .into_any_element()
            })
            .when(item.is_video, |d| {
                let ready = item.video_ready;
                d.child(
                    div()
                        .id("status-play")
                        .role(Role::Button)
                        .aria_label(tr("accessibility.play"))
                        .absolute()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(72.0))
                        .rounded_full()
                        .bg(if ready { p.chip } else { p.chip_soft })
                        .when(ready, |d| d.cursor_pointer().focusable().tab_stop(true))
                        .child(Icon::new(IconName::Play).size(px(34.0)).text_color(p.white)),
                )
            })
            .child(
                icon_button(
                    "status-prev",
                    IconName::ChevronLeft,
                    tr("accessibility.previous"),
                    p.white,
                    p.hover,
                    p.accent,
                    cx.listener(|this, _: &ClickEvent, _, cx| this.status_step(-1, cx)),
                )
                .absolute()
                .left(px(4.0)),
            )
            .child(
                icon_button(
                    "status-next",
                    IconName::ChevronRight,
                    tr("accessibility.next"),
                    p.white,
                    p.hover,
                    p.accent,
                    cx.listener(|this, _: &ClickEvent, _, cx| this.status_step(1, cx)),
                )
                .absolute()
                .right(px(4.0)),
            );
        v_flex()
            .id("status-viewer")
            .absolute()
            .inset_0()
            .p(px(20.0))
            .gap(px(12.0))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.status_step(1, cx)))
            .child(
                h_flex()
                    .gap(px(10.0))
                    .items_center()
                    .child(
                        div()
                            .text_size(px(16.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.white)
                            .child(item.name.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(13.0))
                            .text_color(status_dim())
                            .child(counter),
                    )
                    .child(self.close_button(p, cx)),
            )
            .child(stage)
            .when(caption, |d| {
                d.child(
                    div()
                        .text_sm()
                        .text_center()
                        .text_color(p.white)
                        .child(item.text.clone()),
                )
            })
            .into_any_element()
    }
}

fn pdf_page(index: usize, x: f32, y: f32, w: f32, h: f32) -> impl IntoElement {
    let line = |wf: f32| {
        div()
            .h(px((h * 0.012).max(3.0)))
            .w(relative(wf))
            .rounded(px(2.0))
            .bg(rgb(0xd9dde0))
    };
    v_flex()
        .id(("pdf-page", index))
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(w))
        .h(px(h))
        .bg(rgb(0xffffff))
        .shadow_md()
        .p(px(w * 0.09))
        .gap(px((h * 0.02).max(4.0)))
        .child(
            div()
                .h(px((h * 0.03).max(6.0)))
                .w(relative(0.5))
                .rounded(px(2.0))
                .bg(rgb(0xb8bec2)),
        )
        .children((0..14).map(|n| line(if n % 5 == 4 { 0.6 } else { 1.0 })))
        .child(div().flex_1())
        .child(
            div()
                .w_full()
                .text_center()
                .text_xs()
                .text_color(rgb(0x667781))
                .child((index + 1).to_string()),
        )
}

fn hexa_black() -> Hsla {
    rgba(0x000000b0).into()
}

fn play_badge() -> Hsla {
    rgba(0x000000a8).into()
}

fn hexa_white(alpha: u32) -> Hsla {
    rgba(0xffffff00 | alpha).into()
}

fn status_dim() -> Hsla {
    rgb(0xb0b8bd).into()
}

impl Render for MediaViewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let win = Self::view_size(window);
        let p = self.palette();
        let pdf_view = (win.0, (win.1 - PDF_HEADER_H).max(100.0));
        let content = self.content.clone();
        let (scrim, body) = match &content {
            ViewerContent::Image { hue, load, .. } => {
                (p.scrim, self.render_image(*hue, load, &p, cx))
            }
            ViewerContent::Video(v, load) => {
                (p.video_scrim, self.render_video(v, load, win, &p, cx))
            }
            ViewerContent::Pdf(s) => (p.viewer, self.render_pdf(s, win, &p, cx)),
            ViewerContent::Status(s) => (p.scrim, self.render_status(s, &p, cx)),
        };
        div()
            .id("media-viewer")
            .key_context("MediaViewer")
            .track_focus(&self.focus)
            .absolute()
            .inset_0()
            .size_full()
            .bg(scrim)
            .occlude()
            .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| {
                match this.handle_key(ev.keystroke.key.as_str(), pdf_view) {
                    KeyOutcome::Ignored => {}
                    KeyOutcome::Handled => {
                        cx.stop_propagation();
                        cx.notify();
                    }
                    KeyOutcome::Close => {
                        cx.stop_propagation();
                        this.close(cx);
                    }
                }
            }))
            .child(body)
    }
}


#[allow(dead_code)]
pub struct MediaDemo {
    pub dark: bool,
    pub glass: bool,
    pub privacy: PrivacySettings,
    viewer: Option<Entity<MediaViewer>>,
    audio_playing: bool,
    audio_pos: f64,
    audio_bounds: Rc<Cell<Bounds<Pixels>>>,
    items: Vec<DemoMedia>,
    _tick: Task<()>,
}

#[allow(dead_code)]
impl MediaDemo {
    pub fn new(dark: bool, glass: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let exec = cx.background_executor().clone();
        let tick = cx.spawn_in(window, async move |this, cx| {
            loop {
                exec.timer(Duration::from_millis(TICK_MS as u64)).await;
                let alive = this
                    .update(cx, |demo, cx| {
                        if demo.tick(TICK_MS) {
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        });
        MediaDemo {
            dark,
            glass,
            privacy: PrivacySettings::default(),
            viewer: None,
            audio_playing: false,
            audio_pos: 0.0,
            audio_bounds: Rc::new(Cell::new(Bounds::default())),
            items: demo_media(),
            _tick: tick,
        }
    }

    fn audio_duration(&self) -> f64 {
        self.items
            .iter()
            .find(|m| m.kind == MediaKind::Audio)
            .map(|m| m.duration)
            .unwrap_or(0.0)
    }

    pub fn tick(&mut self, ms: u32) -> bool {
        if !self.audio_playing {
            return false;
        }
        self.audio_pos += ms as f64 / 1000.0;
        if self.audio_pos >= self.audio_duration() {
            self.audio_pos = 0.0;
            self.audio_playing = false;
        }
        true
    }

    /// Opens the viewer for `kind` without any pointer or keyboard input, so a
    /// demo hook can exercise each one.
    pub fn open(&mut self, kind: MediaKind, window: &mut Window, cx: &mut Context<Self>) {
        let content = match kind {
            MediaKind::Image | MediaKind::Sticker => ViewerContent::Image {
                hue: 0.06,
                w: 1600,
                h: 1200,
                load: MediaLoad::Loading,
            },
            MediaKind::Video => ViewerContent::Video(
                VideoState::clip(42.0, 1280, 720, 0.58),
                MediaLoad::Loading,
            ),
            MediaKind::Pdf | MediaKind::Document => {
                ViewerContent::Pdf(PdfState::new("Report.pdf", 5))
            }
            MediaKind::Status => ViewerContent::Status(StatusState::new(demo_status_items())),
            MediaKind::Audio => return,
        };
        let (dark, glass) = (self.dark, self.glass);
        let viewer = cx.new(|cx| MediaViewer::new(content, None, dark, glass, window, cx));
        cx.subscribe(&viewer, |this, _, ev: &MediaViewerEvent, cx| {
            if *ev == MediaViewerEvent::Close {
                this.viewer = None;
                cx.notify();
            }
        })
        .detach();
        self.viewer = Some(viewer);
        cx.notify();
    }

    fn hidden(&self) -> bool {
        self.privacy.hides(Surface::MediaThumbnail, Reveal::NONE)
    }
}

impl Render for MediaDemo {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = MediaPalette::new(self.dark, self.glass);
        let hidden = self.hidden();
        let me = cx.entity().downgrade();
        let seek_cb: Rc<dyn Fn(f32, &mut Window, &mut App)> = Rc::new(move |f, _, cx| {
            me.update(cx, |this, cx| {
                this.audio_pos = f as f64 * this.audio_duration();
                cx.notify();
            })
            .ok();
        });

        let mut thumbs = h_flex().flex_wrap().gap(px(12.0));
        let mut rows = v_flex().gap(px(12.0));
        for item in self.items.clone() {
            let kind = item.kind;
            match kind {
                MediaKind::Image | MediaKind::Video | MediaKind::Sticker | MediaKind::Status => {
                    let (w, h) = match kind {
                        MediaKind::Sticker => (140.0, 140.0),
                        MediaKind::Status => (112.0, 200.0),
                        _ => (220.0, 160.0),
                    };
                    let mut spec = ThumbSpec::new(kind, item.hue, w, h);
                    spec.hidden = hidden;
                    spec.file_size = item.detail.clone();
                    thumbs = thumbs.child(media_thumb(
                        ("thumb", kind as usize),
                        "media-thumb",
                        &spec,
                        &p,
                        cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.open(kind, window, cx)
                        }),
                    ));
                }
                MediaKind::Audio => {
                    let dur = self.audio_duration();
                    let progress = (self.audio_pos / dur.max(0.001)) as f32;
                    rows = rows.child(audio_row(
                        "audio",
                        tr("audio.fallback_name"),
                        item.detail.clone(),
                        // Simulated viewer: no backend metadata yet, so no format,
                        // voice-note flag, listened state, or waveform seed.
                        String::new(),
                        false,
                        false,
                        0,
                        self.audio_playing,
                        progress,
                        format_clock(self.audio_pos),
                        self.audio_bounds.clone(),
                        &p,
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.audio_playing = !this.audio_playing;
                            cx.notify();
                        }),
                        seek_cb.clone(),
                    ));
                }
                MediaKind::Document | MediaKind::Pdf => {
                    let name = if kind == MediaKind::Pdf {
                        item.title.clone()
                    } else {
                        tr("doc.fallback_name")
                    };
                    let detail = if kind == MediaKind::Pdf {
                        item.detail.clone()
                    } else {
                        "12.0 KB".to_string()
                    };
                    rows = rows.child(document_row(
                        ("doc", kind as usize),
                        kind,
                        name,
                        detail,
                        &p,
                        cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.open(kind, window, cx)
                        }),
                    ));
                }
            }
        }

        let toggle = div()
            .id("media-privacy-toggle")
            .role(Role::Switch)
            .aria_label(tr("settings.privacy.blur_media"))
            .aria_toggled(if hidden {
                Toggled::True
            } else {
                Toggled::False
            })
            .flex()
            .items_center()
            .gap(px(8.0))
            .px(px(12.0))
            .h(px(36.0))
            .rounded(px(8.0))
            .cursor_pointer()
            .hover({
                let hover = p.hover;
                move |s| s.bg(hover)
            })
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                let on = !this.privacy.media;
                this.privacy
                    .set(crate::frontend::privacy::PrivacyCategory::Media, on);
                cx.notify();
            }))
            .child(
                Icon::new(if hidden {
                    IconName::EyeOff
                } else {
                    IconName::Eye
                })
                .size(px(18.0))
                .text_color(p.icon),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(p.text)
                    .child(tr("settings.privacy.blur_media")),
            );

        div()
            .size_full()
            .relative()
            .bg(p.viewer)
            .child(
                v_flex()
                    .size_full()
                    .p(px(24.0))
                    .gap(px(16.0))
                    .child(toggle)
                    .child(thumbs)
                    .child(rows),
            )
            .when_some(self.viewer.clone(), |d, viewer| d.child(viewer))
    }
}

fn format_clock(secs: f64) -> String {
    crate::store::format_duration(secs as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    const V: (f32, f32) = (800.0, 500.0);

    #[test]
    fn content_reports_its_kind() {
        let c = ViewerContent::Pdf(PdfState::new("a", 1));
        assert_eq!(c.kind(), MediaKind::Pdf);
        assert_eq!(
            ViewerContent::Image {
                hue: 0.0,
                w: 1,
                h: 1,
                load: MediaLoad::Failed,
            }
            .kind(),
            MediaKind::Image
        );
    }

    #[test]
    fn video_keys_drive_state() {
        let mut c = ViewerContent::Video(VideoState::clip(60.0, 16, 9, 0.0), MediaLoad::Loading);
        assert_eq!(c.handle_key("k", V), KeyOutcome::Handled);
        assert_eq!(c.handle_key("right", V), KeyOutcome::Handled);
        assert_eq!(c.handle_key("x", V), KeyOutcome::Ignored);
        assert_eq!(c.handle_key("escape", V), KeyOutcome::Close);
        let ViewerContent::Video(v, _) = c else {
            unreachable!()
        };
        assert!(v.playing);
        assert_eq!(v.pos, 5.0);
    }
}
