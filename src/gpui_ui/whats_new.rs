//! "What's new" dialog (`ui/components/whats-new.slint`): release notes for the
//! versions newer than the installed one, with the update action. Stateless:
//! the owner keeps the open flag and the changelog data (the Slint
//! `changelog-*` properties) and renders this element on top of the window
//! while open. Esc, the scrim and the Close button all call `on_close`.

use std::rc::Rc;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;

use crate::frontend::i18n::tr;
use crate::frontend::updates::{ChangelogVm, FooterVm, NoticesVm, ReleaseVm};
use crate::gpui_ui::components::dialog_button::DialogButton;
use crate::gpui_ui::components::modal::Modal;
use crate::gpui_ui::theme::{self, Palette};
use crate::gpui_ui::update_banner::{UpdateState, tr_arg};

pub const PANEL_WIDTH: f32 = 640.0;
pub const PANEL_MAX_HEIGHT: f32 = 640.0;
const WINDOW_MARGIN: f32 = 32.0;
const PADDING: f32 = 20.0;

/// Panel height: `min(640px, window height - 32px)`.
pub fn panel_height(window_height: f32) -> f32 {
    (window_height - WINDOW_MARGIN).min(PANEL_MAX_HEIGHT).max(0.0)
}

/// Slint `ReleaseItem`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReleaseItem {
    pub tag: String,
    pub date: String,
    pub notes: String,
    pub installed: bool,
    pub newer: bool,
}

/// The changelog state the dialog reads (Slint `changelog-*` properties).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changelog {
    pub releases: Vec<ReleaseItem>,
    pub loading: bool,
    pub more: bool,
    pub error: String,
    pub has_new: bool,
    pub verified: bool,
}

/// Which status lines the scroll area shows, in Slint order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Notices {
    pub loading: bool,
    pub error: bool,
    pub up_to_date: bool,
    pub notes_unavailable: bool,
    pub load_older: bool,
}

pub fn notices(changelog: &Changelog, update: UpdateState) -> Notices {
    Notices {
        loading: changelog.loading,
        error: !changelog.error.is_empty(),
        up_to_date: changelog.verified && !changelog.has_new && update == UpdateState::Idle,
        notes_unavailable: !changelog.loading && !changelog.has_new && update.is_visible(),
        load_older: changelog.more && changelog.has_new,
    }
}

/// Footer buttons (Slint bottom row): retry on error, update on available or
/// failed, a dim "downloading" label, restart once installed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FooterActions {
    pub retry: bool,
    pub update: bool,
    pub downloading: bool,
    pub restart: bool,
}

pub fn footer_actions(changelog: &Changelog, update: UpdateState) -> FooterActions {
    FooterActions {
        retry: !changelog.error.is_empty(),
        update: update.applies_update(),
        downloading: update == UpdateState::Downloading,
        restart: update == UpdateState::Installed,
    }
}

impl From<&ReleaseVm> for ReleaseItem {
    fn from(vm: &ReleaseVm) -> Self {
        Self {
            tag: vm.tag.clone(),
            date: vm.date.clone(),
            notes: vm.notes.clone(),
            installed: vm.installed,
            newer: vm.newer,
        }
    }
}

impl From<&ChangelogVm> for Changelog {
    fn from(vm: &ChangelogVm) -> Self {
        Self {
            releases: vm.releases.iter().map(ReleaseItem::from).collect(),
            loading: vm.loading,
            more: vm.more,
            error: vm.error.clone(),
            has_new: vm.has_new,
            verified: vm.verified,
        }
    }
}

impl From<&NoticesVm> for Notices {
    fn from(vm: &NoticesVm) -> Self {
        Self {
            loading: vm.loading,
            error: vm.error,
            up_to_date: vm.up_to_date,
            notes_unavailable: vm.notes_unavailable,
            load_older: vm.load_older,
        }
    }
}

impl From<&FooterVm> for FooterActions {
    fn from(vm: &FooterVm) -> Self {
        Self {
            retry: vm.retry,
            update: vm.update,
            downloading: vm.downloading,
            restart: vm.restart,
        }
    }
}

type Handler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;
type LoadHandler = Rc<dyn Fn(bool, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct WhatsNew {
    update_state: UpdateState,
    update_version: SharedString,
    app_version: SharedString,
    changelog: Changelog,
    on_close: Option<Handler>,
    on_load: Option<LoadHandler>,
    on_apply: Option<Handler>,
    on_restart: Option<Handler>,
}

impl WhatsNew {
    pub fn new(changelog: Changelog) -> Self {
        Self {
            update_state: UpdateState::Idle,
            update_version: SharedString::default(),
            app_version: SharedString::default(),
            changelog,
            on_close: None,
            on_load: None,
            on_apply: None,
            on_restart: None,
        }
    }

    pub fn update(mut self, state: UpdateState, version: impl Into<SharedString>) -> Self {
        self.update_state = state;
        self.update_version = version.into();
        self
    }

    pub fn app_version(mut self, version: impl Into<SharedString>) -> Self {
        self.app_version = version.into();
        self
    }

    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }

    /// Slint `changelog-load(refresh)`: `true` reloads (retry), `false` loads
    /// older releases.
    pub fn on_load(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_load = Some(Rc::new(handler));
        self
    }

    pub fn on_apply(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_apply = Some(Rc::new(handler));
        self
    }

    pub fn on_restart(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_restart = Some(Rc::new(handler));
        self
    }
}

fn dim_line(text: String, p: &Palette) -> Div {
    div().w_full().text_color(p.text_dim).child(text)
}

fn release_block(release: &ReleaseItem, p: &Palette) -> Div {
    let notes = if release.notes.is_empty() {
        tr("update.release.notes_empty")
    } else {
        release.notes.clone()
    };
    v_flex()
        .w_full()
        .gap(px(8.))
        .child(
            div()
                .w_full()
                .text_size(px(16.))
                .font_weight(FontWeight::BOLD)
                .text_color(p.accent)
                .child(tr_arg("update.release.new_in", &release.tag)),
        )
        .child(div().text_size(px(12.)).text_color(p.text_dim).child(release.date.clone()))
        .child(div().w_full().text_color(p.text).child(notes))
        .child(div().w_full().h(px(1.)).bg(p.border))
}

impl RenderOnce for WhatsNew {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let height = panel_height(f32::from(window.viewport_size().height));
        let title = tr("update.whats_new.title");
        let notice = notices(&self.changelog, self.update_state);
        let footer = footer_actions(&self.changelog, self.update_state);
        let loading = self.changelog.loading;

        let mut close = DialogButton::new("whats-new-close", tr("common.action.close"));
        if let Some(handler) = self.on_close.clone() {
            close = close.on_click(move |_, window, cx| handler(window, cx));
        }

        let mut list = v_flex().w_full().gap(px(12.));
        if notice.loading {
            list = list.child(dim_line(tr("pdf.loading"), &p));
        }
        if notice.error {
            list = list.child(dim_line(self.changelog.error.clone(), &p));
        }
        if notice.up_to_date {
            list = list.child(
                div()
                    .w_full()
                    .text_size(px(16.))
                    .text_color(p.accent)
                    .child(tr("update.release.up_to_date")),
            );
        }
        if notice.notes_unavailable {
            list = list.child(dim_line(
                tr_arg("update.release.notes_unavailable", &self.update_version),
                &p,
            ));
        }
        for release in self.changelog.releases.iter().filter(|r| r.newer) {
            list = list.child(release_block(release, &p));
        }
        if notice.load_older {
            let mut older = DialogButton::new("whats-new-older", tr("update.release.load_older"))
                .disabled(loading);
            if let Some(handler) = self.on_load.clone() {
                older = older.on_click(move |_, window, cx| handler(false, window, cx));
            }
            list = list.child(h_flex().w_full().justify_start().child(older));
        }

        let mut actions = h_flex().w_full().justify_end().items_center().gap(px(8.));
        if footer.retry {
            let mut retry = DialogButton::new("whats-new-retry", tr("settings.about.retry_action"))
                .disabled(loading);
            if let Some(handler) = self.on_load.clone() {
                retry = retry.on_click(move |_, window, cx| handler(true, window, cx));
            }
            actions = actions.child(retry);
        }
        if footer.update {
            let mut update = DialogButton::new("whats-new-update", tr("settings.about.update_action"))
                .primary(true);
            if let Some(handler) = self.on_apply.clone() {
                update = update.on_click(move |_, window, cx| handler(window, cx));
            }
            actions = actions.child(update);
        }
        if footer.downloading {
            actions = actions.child(
                div().text_color(p.text_dim).child(tr("settings.about.update_downloading_button")),
            );
        }
        if footer.restart {
            let mut restart = DialogButton::new("whats-new-restart", tr("settings.about.restart_action"))
                .primary(true);
            if let Some(handler) = self.on_restart.clone() {
                restart = restart.on_click(move |_, window, cx| handler(window, cx));
            }
            actions = actions.child(restart);
        }

        let content = v_flex()
            .w_full()
            .h(px(height))
            .p(px(PADDING))
            .gap(px(12.))
            .child(
                h_flex()
                    .w_full()
                    .flex_shrink_0()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(20.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.text)
                            .child(title.clone()),
                    )
                    .child(close),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(p.text_dim)
                    .child(tr_arg("update.release.installed_version", &self.app_version)),
            )
            .child(
                div()
                    .id("whats-new-scroll")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .focusable()
                    .tab_stop(true)
                    .child(list),
            )
            .child(
                div()
                    .w_full()
                    .flex_shrink_0()
                    .text_size(px(12.))
                    .text_color(p.text_dim)
                    .child(tr("update.release.original_language_hint")),
            )
            .child(actions);

        let mut modal = Modal::new("whats-new-dialog").width(PANEL_WIDTH).label(title);
        if let Some(handler) = self.on_close {
            modal = modal.on_dismiss(move |window, cx| handler(window, cx));
        }
        modal.child(content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changelog(has_new: bool) -> Changelog {
        Changelog { has_new, ..Changelog::default() }
    }

    #[test]
    fn height_is_capped() {
        assert_eq!(panel_height(1000.0), 640.0);
        assert_eq!(panel_height(500.0), 468.0);
        assert_eq!(panel_height(10.0), 0.0);
    }

    #[test]
    fn up_to_date_needs_verified_and_no_update() {
        let mut c = changelog(false);
        assert!(!notices(&c, UpdateState::Idle).up_to_date);
        c.verified = true;
        assert!(notices(&c, UpdateState::Idle).up_to_date);
        assert!(!notices(&c, UpdateState::Available).up_to_date);
        c.has_new = true;
        assert!(!notices(&c, UpdateState::Idle).up_to_date);
    }

    #[test]
    fn notes_unavailable_while_an_update_waits_without_notes() {
        let mut c = changelog(false);
        assert!(notices(&c, UpdateState::Available).notes_unavailable);
        assert!(!notices(&c, UpdateState::Idle).notes_unavailable);
        c.loading = true;
        assert!(!notices(&c, UpdateState::Available).notes_unavailable);
    }

    #[test]
    fn load_older_needs_more_and_new_entries() {
        let mut c = changelog(true);
        assert!(!notices(&c, UpdateState::Idle).load_older);
        c.more = true;
        assert!(notices(&c, UpdateState::Idle).load_older);
        c.has_new = false;
        assert!(!notices(&c, UpdateState::Idle).load_older);
    }

    #[test]
    fn footer_follows_update_state() {
        let mut c = changelog(true);
        assert_eq!(footer_actions(&c, UpdateState::Idle), FooterActions::default());
        assert!(footer_actions(&c, UpdateState::Available).update);
        assert!(footer_actions(&c, UpdateState::Failed).update);
        assert!(footer_actions(&c, UpdateState::Downloading).downloading);
        assert!(footer_actions(&c, UpdateState::Installed).restart);
        c.error = "offline".into();
        assert!(footer_actions(&c, UpdateState::Idle).retry);
    }
}
