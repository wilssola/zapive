//! Self-update banner (`ui/components/update-banner.slint`): a card in the
//! sidebar, and on the lock and login screens, so a new release is never missed
//! behind the PIN. Stateless: the owner passes the update state and handlers.
//! State codes follow Slint: 1 available, 2 downloading, 3 installed (restart),
//! 4 failed.

use std::rc::Rc;

use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::frontend::i18n::{tr, tr_args};
use crate::frontend::updates::{BannerAction, UpdateBannerVm, UpdatePhase, UpdateVm};
use crate::gpui_ui::icons::AppIcon;
use crate::gpui_ui::theme::{self, Color, Palette};

/// Outer height while visible (Slint `height: state > 0 ? 94px : 0`).
pub const HEIGHT: f32 = 94.0;
/// Side margin in the sidebar; the lock and login screens pass 0.
pub const DEFAULT_INSET: f32 = 12.0;
const CARD_TOP: f32 = 4.0;
const CARD_HEIGHT: f32 = HEIGHT - 12.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpdateState {
    #[default]
    Idle,
    Available,
    Downloading,
    Installed,
    Failed,
}

impl UpdateState {
    /// Slint `update-state` integer (0 idle, 1..=4 as documented above).
    pub fn from_code(code: i32) -> Self {
        match code {
            1 => Self::Available,
            2 => Self::Downloading,
            3 => Self::Installed,
            4 => Self::Failed,
            _ => Self::Idle,
        }
    }

    pub fn code(self) -> i32 {
        match self {
            Self::Idle => 0,
            Self::Available => 1,
            Self::Downloading => 2,
            Self::Installed => 3,
            Self::Failed => 4,
        }
    }

    pub fn is_visible(self) -> bool {
        self != Self::Idle
    }

    /// The action downloads/retries the update; otherwise it restarts the app.
    pub fn applies_update(self) -> bool {
        matches!(self, Self::Available | Self::Failed)
    }
}

impl From<UpdatePhase> for UpdateState {
    fn from(phase: UpdatePhase) -> Self {
        match phase {
            UpdatePhase::Idle => Self::Idle,
            UpdatePhase::Available => Self::Available,
            UpdatePhase::Downloading => Self::Downloading,
            UpdatePhase::Installed => Self::Installed,
            UpdatePhase::Failed => Self::Failed,
        }
    }
}

impl From<&UpdateVm> for UpdateState {
    fn from(update: &UpdateVm) -> Self {
        Self::from(update.phase)
    }
}

/// `UpdateBannerVm` is `None` when idle, so `Idle` cannot be recovered from it;
/// callers map a missing banner to `UpdateState::Idle`.
impl From<&UpdateBannerVm> for UpdateState {
    fn from(banner: &UpdateBannerVm) -> Self {
        match (banner.failed, banner.action) {
            (true, _) | (false, Some(BannerAction::Retry)) => Self::Failed,
            (false, Some(BannerAction::Install)) => Self::Available,
            (false, Some(BannerAction::Restart)) => Self::Installed,
            (false, None) => Self::Downloading,
        }
    }
}

/// One-argument message. Several catalog ids still use Slint's anonymous `{}`
/// placeholder, which `frontend::i18n::tr_args` leaves untouched, so it is
/// filled here; once the catalog (or `tr_args`) uses `{0}` this is a no-op.
pub fn tr_arg(id: &str, arg: &str) -> String {
    tr_args(id, &[arg]).replacen("{}", arg, 1)
}

pub fn status_text(state: UpdateState) -> String {
    match state {
        UpdateState::Idle => String::new(),
        UpdateState::Available => tr("update.status.available"),
        UpdateState::Downloading => tr("update.status.downloading"),
        UpdateState::Failed => tr("update.status.failed"),
        UpdateState::Installed => tr("update.status.installed"),
    }
}

pub fn detail_text(state: UpdateState, version: &str, error: &str) -> String {
    match state {
        UpdateState::Idle => String::new(),
        UpdateState::Available => tr_arg("update.version.available", version),
        UpdateState::Downloading => tr_arg("update.version.downloading", version),
        UpdateState::Failed => error.to_string(),
        UpdateState::Installed => tr_arg("update.version.restart_required", version),
    }
}

pub fn action_label(state: UpdateState) -> Option<String> {
    match state {
        UpdateState::Available => Some(tr("update.action.install")),
        UpdateState::Failed => Some(tr("update.action.retry")),
        UpdateState::Installed => Some(tr("update.action.restart")),
        UpdateState::Idle | UpdateState::Downloading => None,
    }
}

pub fn card_background(p: &Palette) -> Color {
    if p.glass { p.accent.with_alpha(0.22) } else { p.accent.with_alpha(0.12) }
}

pub fn card_border(p: &Palette) -> Color {
    if p.glass { p.glass_rim } else { p.accent.with_alpha(0.35) }
}

type Handler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct UpdateBanner {
    state: UpdateState,
    version: SharedString,
    error: SharedString,
    inset: f32,
    on_apply: Option<Handler>,
    on_restart: Option<Handler>,
    on_view_news: Option<Handler>,
}

impl UpdateBanner {
    pub fn new(state: UpdateState) -> Self {
        Self {
            state,
            version: SharedString::default(),
            error: SharedString::default(),
            inset: DEFAULT_INSET,
            on_apply: None,
            on_restart: None,
            on_view_news: None,
        }
    }

    pub fn version(mut self, version: impl Into<SharedString>) -> Self {
        self.version = version.into();
        self
    }

    /// Why the last attempt failed (shown in the failed state).
    pub fn error(mut self, error: impl Into<SharedString>) -> Self {
        self.error = error.into();
        self
    }

    pub fn inset(mut self, inset: f32) -> Self {
        self.inset = inset;
        self
    }

    /// Slint `apply-update` (available and failed states).
    pub fn on_apply(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_apply = Some(Rc::new(handler));
        self
    }

    /// Slint `restart` (installed state).
    pub fn on_restart(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_restart = Some(Rc::new(handler));
        self
    }

    /// Slint `view-news`: opens the "What's new" dialog.
    pub fn on_view_news(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_view_news = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for UpdateBanner {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        if !self.state.is_visible() {
            return div().into_any_element();
        }
        let p = theme::palette(cx);
        let state = self.state;
        let icon_tint = if state == UpdateState::Failed { p.danger } else { p.accent };

        let mut text_column = v_flex()
            .flex_1()
            .min_w_0()
            .justify_center()
            .gap(px(2.))
            .child(
                div()
                    .truncate()
                    .text_size(px(13.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.text)
                    .child(status_text(state)),
            )
            .child(
                div()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(p.text_dim)
                    .child(detail_text(state, &self.version, &self.error)),
            );

        let news_label = tr("update.whats_new.title");
        let ring = p.focus_ring();
        let mut news = div()
            .id("update-banner-news")
            .flex()
            .items_center()
            .h(px(24.))
            .text_size(px(12.))
            .text_color(p.accent)
            .cursor_pointer()
            .focusable()
            .tab_stop(true)
            .role(Role::Button)
            .aria_label(news_label.clone())
            .focus_visible(move |s| s.shadow(ring))
            .child(news_label);
        if let Some(handler) = self.on_view_news {
            news = news.on_click(move |_, window, cx| handler(window, cx));
        }
        text_column = text_column.child(news);

        let action = action_label(state).map(|label| {
            let applies = state.applies_update();
            let handler = if applies { self.on_apply.clone() } else { self.on_restart.clone() };
            let ring = p.focus_ring();
            let hover = p.accent.brighter(0.1);
            let mut button = div()
                .id("update-banner-action")
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .h(px(30.))
                .px(px(12.))
                .rounded(px(15.))
                .bg(p.accent)
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .text_color(Color::WHITE)
                .cursor_pointer()
                .focusable()
                .tab_stop(true)
                .role(Role::Button)
                .aria_label(label.clone())
                .hover(move |s| s.bg(hover))
                .focus_visible(move |s| s.shadow(ring))
                .child(label);
            if let Some(handler) = handler {
                button = button.on_click(move |_, window, cx| handler(window, cx));
            }
            button
        });

        div()
            .w_full()
            .h(px(HEIGHT))
            .flex_shrink_0()
            .px(px(self.inset))
            .pt(px(CARD_TOP))
            .child(
                h_flex()
                    .w_full()
                    .h(px(CARD_HEIGHT))
                    .items_center()
                    .pl(px(12.))
                    .pr(px(10.))
                    .gap(px(10.))
                    .rounded(px(14.))
                    .border_1()
                    .border_color(card_border(&p))
                    .bg(card_background(&p))
                    .child(
                        div()
                            .flex_shrink_0()
                            .child(AppIcon::Refresh.icon().with_size(px(20.)).text_color(icon_tint)),
                    )
                    .child(text_column)
                    .when_some(action, |d, button| d.child(button)),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_codes_round_trip() {
        for code in 0..=4 {
            assert_eq!(UpdateState::from_code(code).code(), code);
        }
        assert_eq!(UpdateState::from_code(9), UpdateState::Idle);
    }

    #[test]
    fn anonymous_placeholder_is_filled() {
        assert_eq!(
            "Version {} is available".replacen("{}", "1.2.3", 1),
            "Version 1.2.3 is available"
        );
    }

    #[test]
    fn action_follows_state() {
        assert!(!UpdateState::Idle.is_visible());
        assert!(UpdateState::Available.applies_update());
        assert!(UpdateState::Failed.applies_update());
        assert!(!UpdateState::Installed.applies_update());
    }

    #[test]
    fn card_colours_follow_slint() {
        let opaque = Palette::resolve(true, false);
        assert_eq!(card_background(&opaque), opaque.accent.with_alpha(0.12));
        assert_eq!(card_border(&opaque), opaque.accent.with_alpha(0.35));
        let glass = Palette::resolve(true, true);
        assert_eq!(card_background(&glass), glass.accent.with_alpha(0.22));
        assert_eq!(card_border(&glass), glass.glass_rim);
    }
}
