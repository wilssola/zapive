//! Status/stories viewer overlay (`ui/components/status-viewer.slint`, `SvLayer`).
//!
//! It shows the updates of one author, one at a time, over the modal scrim:
//! a progress bar with one segment per update, the author header with the
//! `time · i/n` counter and the close button, the media stage (picture, accent
//! text card, or a play button over a video), previous/next buttons on the
//! stage edges and the caption under a picture. Clicking anywhere that is not a
//! control steps forward, like the Slint `TouchArea` behind the layout; stepping
//! past either end closes the viewer (`Bridge::step_status`).
//!
//! Data comes from `frontend::status::StatusVm`. The view never decodes or
//! downloads: decoded pictures are pushed with [`StatusViewer::set_image`] and
//! the host reacts to [`StatusViewerEvent`] (close, play a video, mark an update
//! as seen). Without a picture the stage draws the generated art used by the
//! media demo.
//!
//! The Slint layer has no pause control, auto-advance timer or reply field, so
//! none is drawn here (see the delivery notes).

use std::collections::HashMap;
use std::time::Duration;

use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::frontend::i18n::tr;
use crate::frontend::status::{SegmentState, StatusVm};
use crate::gpui_ui::components::modal::OPEN_MS;
use crate::gpui_ui::components::{Avatar, IconButton};
use crate::gpui_ui::icons::AppIcon;
use crate::gpui_ui::media::art;
use crate::gpui_ui::theme::{self, Color};

pub const PAGE_PADDING: f32 = 20.0;
pub const SECTION_GAP: f32 = 12.0;
pub const HEADER_GAP: f32 = 10.0;
pub const HEADER_HEIGHT: f32 = 64.0;
pub const HEADER_SIDE_PADDING: f32 = 12.0;
pub const HEADER_CONTROL_WIDTH: f32 = 40.0;
pub const AVATAR_SIZE: f32 = 32.0;
pub const PLAY_SIZE: f32 = 72.0;
pub const PLAY_ICON_SIZE: f32 = 34.0;
pub const NAV_EDGE: f32 = 4.0;
pub const NAV_SIZE: f32 = 40.0;
pub const CARD_RADIUS: f32 = 14.0;
pub const CARD_TEXT_SIZE: f32 = 24.0;
pub const CARD_PADDING: f32 = 30.0;
pub const IMAGE_WIDTH: f32 = 0.9;
pub const IMAGE_HEIGHT: f32 = 0.94;
pub const CARD_FRACTION: f32 = 0.7;
pub const SEGMENT_HEIGHT: f32 = 3.0;
pub const SEGMENT_GAP: f32 = 4.0;
pub const PENDING_SEGMENT_ALPHA: f32 = 0.35;

const TEXT_DIM: Color = Color(0xb0b8_bdff);

/// What the host has to do; the viewer never touches the bridge itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StatusViewerEvent {
    /// Closed by the button, Esc, or stepping past either end.
    Close,
    /// The play button of the current video (only emitted when downloaded);
    /// carries the update id.
    Play(String),
    /// An update was shown for the first time and should get its view receipt.
    Viewed(String),
}

impl EventEmitter<StatusViewerEvent> for StatusViewer {}

/// What a key press asks for (split out so it is testable without a window).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusKey {
    Next,
    Prev,
    Close,
    Ignored,
}

pub fn key_action(key: &str) -> StatusKey {
    match key {
        "right" | "space" => StatusKey::Next,
        "left" => StatusKey::Prev,
        "escape" => StatusKey::Close,
        _ => StatusKey::Ignored,
    }
}

/// Hue of the generated art shown while no decoded picture is available.
pub fn placeholder_hue(color_idx: usize, index: usize) -> f32 {
    (color_idx as f32 * 0.137 + index as f32 * 0.11).fract()
}

/// Fill of one progress segment: reached segments are solid, the rest dimmed.
pub fn segment_color(state: SegmentState) -> Color {
    match state {
        SegmentState::Done | SegmentState::Current => Color::WHITE,
        SegmentState::Pending => Color::WHITE.with_alpha(PENDING_SEGMENT_ALPHA),
    }
}

pub struct StatusViewer {
    vm: StatusVm,
    images: HashMap<String, ImageSource>,
    focus: FocusHandle,
}

impl Focusable for StatusViewer {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl StatusViewer {
    pub fn new(vm: StatusVm, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        StatusViewer { vm, images: HashMap::new(), focus }
    }

    pub fn status(&self) -> &StatusVm {
        &self.vm
    }

    /// Replaces the whole series (another author, or a refreshed list).
    pub fn set_status(&mut self, vm: StatusVm, cx: &mut Context<Self>) {
        self.vm = vm;
        cx.notify();
    }

    /// Decoded picture (or video poster) of one update, by update id.
    pub fn set_image(&mut self, id: impl Into<String>, source: ImageSource, cx: &mut Context<Self>) {
        self.images.insert(id.into(), source);
        cx.notify();
    }

    #[allow(dead_code)]
    pub fn set_video_ready(&mut self, id: &str, ready: bool, cx: &mut Context<Self>) {
        if let Some(item) = self.vm.items.iter_mut().find(|item| item.id == id)
            && item.video_ready != ready
        {
            item.video_ready = ready;
            cx.notify();
        }
    }

    /// Emits `Viewed` for the current update. The host calls it once after it
    /// subscribed, because events fired inside `new` have no listener yet.
    pub fn announce_current(&mut self, cx: &mut Context<Self>) {
        if self.vm.mark_current_seen()
            && let Some(item) = self.vm.current()
        {
            cx.emit(StatusViewerEvent::Viewed(item.id.clone()));
        }
    }

    fn step(&mut self, delta: i32, cx: &mut Context<Self>) {
        use crate::frontend::status::StatusStep;
        match self.vm.step(delta) {
            StatusStep::Close => cx.emit(StatusViewerEvent::Close),
            StatusStep::Moved => {
                self.announce_current(cx);
                cx.notify();
            }
        }
    }

    fn play(&mut self, cx: &mut Context<Self>) {
        if self.vm.can_play()
            && let Some(item) = self.vm.current()
        {
            cx.emit(StatusViewerEvent::Play(item.id.clone()));
        }
    }

    fn render_progress(&self, label: String) -> Option<impl IntoElement> {
        if self.vm.count() < 2 {
            return None;
        }
        let segments = self.vm.segments();
        Some(
            h_flex()
                .id("status-progress")
                .role(Role::ProgressIndicator)
                .aria_label(label)
                .aria_numeric_value(self.vm.position() as f64)
                .w_full()
                .gap(px(SEGMENT_GAP))
                .children(segments.into_iter().enumerate().map(|(i, state)| {
                    div()
                        .id(("status-segment", i))
                        .flex_1()
                        .h(px(SEGMENT_HEIGHT))
                        .rounded_full()
                        .bg(segment_color(state))
                })),
        )
    }

    fn render_header(&self, counter: String, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self.vm.author_name.clone();
        h_flex()
            .h(px(HEADER_HEIGHT))
            .w_full()
            .items_center()
            .gap(px(HEADER_GAP))
            .child(Avatar::new(px(AVATAR_SIZE), self.vm.initial.clone(), self.vm.color_idx))
            .child(
                div()
                    .id("status-author")
                    .role(Role::Heading)
                    .aria_label(name.clone())
                    .flex_1()
                    .min_w_0()
                    .text_size(px(16.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(Color::WHITE)
                    .truncate()
                    .child(name),
            )
            .child(
                div()
                    .id("status-counter")
                    .flex_none()
                    .max_w(relative(0.4))
                    .min_w_0()
                    .text_size(px(13.0))
                    .text_color(TEXT_DIM)
                    .truncate()
                    .child(counter),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(HEADER_CONTROL_WIDTH))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        IconButton::app_icon("status-close", AppIcon::X, tr("common.action.close"))
                            .tint(Color::WHITE)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                cx.emit(StatusViewerEvent::Close);
                            })),
                    ),
            )
    }

    fn render_stage(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let index = self.vm.index;
        let item = self.vm.current().cloned();
        let has_image = item.as_ref().is_some_and(|i| i.has_image());
        let card = item.as_ref().is_some_and(|i| i.shows_text_card());
        let is_video = item.as_ref().is_some_and(|i| i.is_video());
        let can_play = self.vm.can_play();
        let text = item.as_ref().map(|i| i.text.clone()).unwrap_or_default();
        let source = item.as_ref().and_then(|i| self.images.get(&i.id).cloned());
        let hue = placeholder_hue(self.vm.color_idx, index);

        div()
            .id("status-stage")
            .relative()
            .flex_1()
            .w_full()
            .min_h_0()
            .when(has_image, |d| {
                let picture = match source {
                    Some(source) => img(source)
                        .size_full()
                        .object_fit(ObjectFit::Contain)
                        .into_any_element(),
                    None => art(hue).into_any_element(),
                };
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .id("status-image")
                                .role(Role::Image)
                                .when(!text.is_empty(), |d| d.aria_label(text.clone()))
                                .w(relative(IMAGE_WIDTH))
                                .h(relative(IMAGE_HEIGHT))
                                .child(picture),
                        ),
                )
            })
            .when(card, |d| {
                d.child(
                    div().absolute().inset_0().flex().items_center().justify_center().child(
                        div()
                            .id("status-card")
                            .w(relative(CARD_FRACTION))
                            .h(relative(CARD_FRACTION))
                            .rounded(px(CARD_RADIUS))
                            .bg(p.accent)
                            .flex()
                            .items_center()
                            .justify_center()
                            .px(px(CARD_PADDING))
                            .text_center()
                            .text_size(px(CARD_TEXT_SIZE))
                            .text_color(Color::WHITE)
                            .child(text.clone()),
                    ),
                )
            })
            .when(is_video, |d| {
                let button = div()
                    .id("status-play")
                    .role(Role::Button)
                    .aria_label(tr("accessibility.play"))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(PLAY_SIZE))
                    .rounded_full()
                    .bg(if can_play { p.media_chip } else { p.media_chip_soft })
                    .when(!can_play, |d| d.opacity(0.7))
                    .when(can_play, |d| {
                        d.cursor_pointer()
                            .focusable()
                            .tab_stop(true)
                            .focus_visible(|s| s.shadow(p.focus_ring()))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.play(cx);
                            }))
                    })
                    .child(AppIcon::PlayerPlay.icon().with_size(px(PLAY_ICON_SIZE)).text_color(Color::WHITE));
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(button),
                )
            })
            .child(
                div().absolute().left(px(NAV_EDGE)).top(relative(0.5)).mt(px(-NAV_SIZE / 2.0)).child(
                    IconButton::app_icon("status-prev", AppIcon::ChevronLeft, tr("accessibility.previous"))
                        .tint(Color::WHITE)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.step(-1, cx);
                        })),
                ),
            )
            .child(
                div().absolute().right(px(NAV_EDGE)).top(relative(0.5)).mt(px(-NAV_SIZE / 2.0)).child(
                    IconButton::app_icon("status-next", AppIcon::ChevronRight, tr("accessibility.next"))
                        .tint(Color::WHITE)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.step(1, cx);
                        })),
                ),
            )
    }
}

impl Render for StatusViewer {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let counter = self.vm.counter_label();
        let caption = self
            .vm
            .current()
            .filter(|item| item.shows_caption())
            .map(|item| item.text.clone());
        let progress = self.render_progress(counter.clone());

        let column = v_flex()
            .size_full()
            .pt(px(0.0))
            .px(px(HEADER_SIDE_PADDING))
            .pb(px(PAGE_PADDING))
            .gap(px(SECTION_GAP))
            .when_some(progress, |d, bar| d.child(bar))
            .child(self.render_header(counter, cx))
            .child(self.render_stage(cx))
            .when_some(caption, |d, text| {
                d.child(
                    div()
                        .id("status-caption")
                        .w_full()
                        .text_center()
                        .text_size(px(14.0))
                        .text_color(Color::WHITE)
                        .child(text),
                )
            });

        div()
            .id("status-viewer")
            .key_context("StatusViewer")
            .track_focus(&self.focus)
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(p.scrim)
            .occlude()
            .role(Role::Dialog)
            .aria_label(tr("navigation.status"))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                match key_action(ev.keystroke.key.as_str()) {
                    StatusKey::Next => this.step(1, cx),
                    StatusKey::Prev => this.step(-1, cx),
                    StatusKey::Close => cx.emit(StatusViewerEvent::Close),
                    StatusKey::Ignored => return,
                }
                cx.stop_propagation();
            }))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.step(1, cx)))
            .child(column)
            .with_animation(
                "status-viewer-open",
                Animation::new(Duration::from_millis(OPEN_MS)).with_easing(ease_out_quint()),
                |layer, progress| layer.opacity(progress),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_follow_the_media_viewer_map() {
        assert_eq!(key_action("right"), StatusKey::Next);
        assert_eq!(key_action("space"), StatusKey::Next);
        assert_eq!(key_action("left"), StatusKey::Prev);
        assert_eq!(key_action("escape"), StatusKey::Close);
        assert_eq!(key_action("a"), StatusKey::Ignored);
    }

    #[test]
    fn placeholder_hue_stays_in_range() {
        for color in 0..8 {
            for index in 0..6 {
                let hue = placeholder_hue(color, index);
                assert!((0.0..1.0).contains(&hue));
            }
        }
    }

    #[test]
    fn pending_segments_are_dimmed() {
        assert_eq!(segment_color(SegmentState::Done), Color::WHITE);
        assert_eq!(segment_color(SegmentState::Current), Color::WHITE);
        assert!(segment_color(SegmentState::Pending).alpha_u8() < 0xff);
    }
}
