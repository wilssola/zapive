use std::rc::Rc;

use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::components::icon_button::IconButton;
use super::components::settings::{SettingsCard, SettingsRow};
use super::icons::AppIcon;
use super::settings_pane::{Dropdown, action_button};
use super::theme;
use crate::frontend::i18n::{tr, tr_args};

#[allow(dead_code)]
pub const MSG_TRANSLATE: &str = "translate";
#[allow(dead_code)]
pub const MSG_HIDE: &str = "translation-hide";
#[allow(dead_code)]
pub const MSG_ALWAYS: &str = "translation-always";
#[allow(dead_code)]
pub const MSG_NEVER: &str = "translation-never";
#[allow(dead_code)]
pub const MSG_COPY: &str = "translation-copy";

#[allow(dead_code)]
pub const STATUS_STOPPED: &str = "Stopped";

#[allow(dead_code)]
pub const SOURCE_LANGUAGES: [&str; 11] =
    ["auto", "en", "pt", "es", "fr", "de", "zh", "ja", "ru", "it", "ar"];
#[allow(dead_code)]
pub const TARGET_LANGUAGES: [&str; 10] = ["en", "pt", "es", "fr", "de", "zh", "ja", "ru", "it", "ar"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum ServiceAction {
    Start,
    Restart,
    Stop,
    Cancel,
    Refresh,
}

impl ServiceAction {
    pub fn id(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Restart => "restart",
            Self::Stop => "stop",
            Self::Cancel => "cancel",
            Self::Refresh => "refresh",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum LanguageRole {
    Source,
    Target,
}

impl LanguageRole {
    pub fn id(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Target => "target",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TranslationAction {
    Service(ServiceAction),
    Install { source: String },
    Remove { source: String, target: String },
    ModelSource(String),
    Language { role: LanguageRole, code: String },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(dead_code)]
pub enum PairState {
    #[default]
    Unknown,
    Available,
    Installed,
    Unavailable,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[allow(dead_code)]
pub struct InstalledModel {
    pub source: String,
    pub target: String,
    pub label: String,
    pub size: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TranslationSettingsState {
    pub status: String,
    pub detail: String,
    pub busy: bool,
    pub running: bool,
    pub target: String,
    pub source: String,
    pub installed: Vec<InstalledModel>,
    pub pairs: String,
    pub installing: bool,
    pub progress: f32,
    pub progress_text: String,
    pub pair_state: PairState,
    pub pair_detail: String,
    pub model_source: String,
}

impl Default for TranslationSettingsState {
    fn default() -> Self {
        Self {
            status: STATUS_STOPPED.into(),
            detail: String::new(),
            busy: false,
            running: false,
            target: "pt".into(),
            source: "auto".into(),
            installed: Vec::new(),
            pairs: String::new(),
            installing: false,
            progress: -1.0,
            progress_text: String::new(),
            pair_state: PairState::Unknown,
            pair_detail: String::new(),
            model_source: "en".into(),
        }
    }
}

pub type Emit = Rc<dyn Fn(TranslationAction, &mut Window, &mut App)>;

#[allow(dead_code)]
pub fn search_keys() -> [&'static str; 5] {
    [
        "translation.settings.title",
        "translation.settings.category_description",
        "translation.settings.source_language",
        "translation.settings.target_language",
        "translation.models.title",
    ]
}

fn index_of(options: &[&str], code: &str) -> Option<usize> {
    options.iter().position(|c| *c == code)
}

fn language_dropdown(
    id: &'static str,
    options: &'static [&'static str],
    current: &str,
    enabled: bool,
    width: f32,
    label: String,
    on_select: impl Fn(&'static str, &mut Window, &mut App) + 'static,
) -> Dropdown {
    Dropdown::new(id, options.iter().map(|c| SharedString::from(*c)).collect(), current.to_string())
        .enabled(enabled)
        .width(width)
        .label(label)
        .on_select(move |index, window, cx| {
            if let Some(code) = options.get(index) {
                on_select(*code, window, cx);
            }
        })
}

fn progress_bar(progress: f32) -> impl IntoElement {
    div()
        .id("translation-progress")
        .role(Role::ProgressIndicator)
        .h(px(6.))
        .w_full()
        .rounded(px(3.))
        .overflow_hidden()
        .child(ProgressFill { progress })
}

#[derive(IntoElement)]
struct ProgressFill {
    progress: f32,
}

impl RenderOnce for ProgressFill {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let fraction = if self.progress < 0.0 { 0.3 } else { self.progress.clamp(0.0, 1.0) };
        div()
            .size_full()
            .bg(p.hover)
            .child(div().h_full().w(relative(fraction)).rounded(px(3.)).bg(p.accent))
    }
}

pub fn settings_card(state: &TranslationSettingsState, emit: Emit, dropdown_width: f32) -> SettingsCard {
    let busy = state.busy;
    let installing = state.installing;
    let same_pair = state.model_source == state.target;

    let status = if state.status == STATUS_STOPPED {
        tr("translation.service.stopped")
    } else {
        state.status.clone()
    };
    let service_detail = if state.detail.is_empty() {
        status
    } else {
        format!("{status} · {}", state.detail)
    };
    let service_label = if busy {
        tr("translation.service.working")
    } else if state.running {
        tr("update.action.restart")
    } else {
        tr("translation.service.start")
    };
    let service_action = if state.running { ServiceAction::Restart } else { ServiceAction::Start };

    let model_detail = if !state.detail.is_empty() {
        state.detail.clone()
    } else if same_pair {
        tr("translation.models.choose_different_languages")
    } else {
        let mut text = tr_args(
            "translation.models.install_pair",
            &[state.model_source.as_str(), state.target.as_str()],
        );
        if !state.pair_detail.is_empty() {
            text.push_str(" · ");
            text.push_str(&state.pair_detail);
        }
        text
    };
    let install_label = if installing {
        tr("translation.models.installing_button")
    } else if busy {
        tr("translation.service.working")
    } else if state.pair_state == PairState::Installed {
        tr("translation.models.installed")
    } else {
        tr("translation.models.install")
    };
    let install_enabled = !busy
        && !same_pair
        && state.pair_state != PairState::Installed
        && state.pair_state != PairState::Unavailable;

    let e = emit.clone();
    let service_row = SettingsRow::new("tr-service", tr("translation.service.title"))
        .detail(service_detail)
        .icon(AppIcon::Translate)
        .control(action_button("tr-service-btn", service_label, !busy, false, move |w, cx| {
            e(TranslationAction::Service(service_action), w, cx)
        }));

    let e = emit.clone();
    let stop_row = SettingsRow::new("tr-stop", tr("translation.service.stop_title"))
        .detail(tr("translation.service.stop_description"))
        .control(action_button(
            "tr-stop-btn",
            tr("translation.service.stop"),
            state.running || busy,
            false,
            move |w, cx| e(TranslationAction::Service(ServiceAction::Stop), w, cx),
        ));

    let e = emit.clone();
    let source_row = SettingsRow::new("tr-source", tr("translation.settings.source_language"))
        .detail(tr("translation.settings.source_language_description"))
        .control(language_dropdown(
            "tr-source-dd",
            &SOURCE_LANGUAGES,
            &state.source,
            !busy,
            dropdown_width,
            tr("translation.settings.source_language"),
            move |code, w, cx| {
                e(TranslationAction::Language { role: LanguageRole::Source, code: code.into() }, w, cx)
            },
        ));

    let e = emit.clone();
    let target_row = SettingsRow::new("tr-target", tr("translation.settings.target_language"))
        .detail(tr("translation.settings.target_language_description"))
        .control(language_dropdown(
            "tr-target-dd",
            &TARGET_LANGUAGES,
            &state.target,
            !busy,
            dropdown_width,
            tr("translation.settings.target_language"),
            move |code, w, cx| {
                e(TranslationAction::Language { role: LanguageRole::Target, code: code.into() }, w, cx)
            },
        ));

    let e = emit.clone();
    let model_source_row = SettingsRow::new("tr-model-source", tr("translation.models.source_language"))
        .detail(tr("translation.models.source_language_description"))
        .control(language_dropdown(
            "tr-model-source-dd",
            &TARGET_LANGUAGES,
            &state.model_source,
            !busy,
            dropdown_width,
            tr("translation.models.source_language"),
            move |code, w, cx| e(TranslationAction::ModelSource(code.into()), w, cx),
        ));

    let cancel_emit = emit.clone();
    let install_emit = emit.clone();
    let install_source = state.model_source.clone();
    let install_row = SettingsRow::new("tr-models", tr("translation.models.title"))
        .detail(model_detail)
        .control(
            h_flex()
                .gap(px(8.))
                .when(installing, |d| {
                    d.child(action_button(
                        "tr-cancel-btn",
                        tr("translation.models.cancel"),
                        true,
                        false,
                        move |w, cx| cancel_emit(TranslationAction::Service(ServiceAction::Cancel), w, cx),
                    ))
                })
                .child(action_button(
                    "tr-install-btn",
                    install_label,
                    install_enabled,
                    false,
                    move |w, cx| {
                        install_emit(TranslationAction::Install { source: install_source.clone() }, w, cx)
                    },
                )),
        );

    let refresh_emit = emit.clone();
    let installed_row = SettingsRow::new("tr-installed", tr("translation.models.installed_title"))
        .detail(if state.installed.is_empty() { tr("translation.models.none_installed") } else { String::new() })
        .control(action_button(
            "tr-refresh-btn",
            tr("translation.models.refresh"),
            !busy,
            false,
            move |w, cx| refresh_emit(TranslationAction::Service(ServiceAction::Refresh), w, cx),
        ));

    let pairs_row = SettingsRow::new("tr-pairs", tr("translation.pairs.title")).detail(if state.pairs.is_empty() {
        tr("translation.pairs.refresh_hint")
    } else {
        state.pairs.clone()
    });

    let mut card = SettingsCard::new(tr("translation.settings.title"))
        .hint(tr("translation.settings.hint"))
        .row(service_row)
        .row(stop_row)
        .row(source_row)
        .row(target_row)
        .row(model_source_row)
        .row(install_row);

    if installing {
        let mut text = String::new();
        if state.progress >= 0.0 {
            text.push_str(&tr_args(
                "translation.models.progress_percent",
                &[&format!("{}", (state.progress * 100.0).round() as i32)],
            ));
            text.push_str(" · ");
        }
        text.push_str(&state.progress_text);
        card = card.row(
            v_flex()
                .gap(px(6.))
                .px(px(14.))
                .py(px(8.))
                .child(progress_bar(state.progress))
                .child(ProgressText { text }),
        );
    }

    card = card.row(installed_row);
    for (index, model) in state.installed.iter().enumerate() {
        let remove_emit = emit.clone();
        let (source, target) = (model.source.clone(), model.target.clone());
        card = card.row(
            SettingsRow::new(format!("tr-installed-{index}"), model.label.clone())
                .detail(model.size.clone())
                .control(action_button(
                    format!("tr-remove-{index}"),
                    tr("translation.models.remove"),
                    !busy,
                    false,
                    move |w, cx| {
                        remove_emit(
                            TranslationAction::Remove { source: source.clone(), target: target.clone() },
                            w,
                            cx,
                        )
                    },
                )),
        );
    }
    card.row(pairs_row)
}

#[derive(IntoElement)]
struct ProgressText {
    text: String,
}

impl RenderOnce for ProgressText {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        div().text_size(px(12.)).text_color(p.text_dim).child(self.text)
    }
}


#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuEntry {
    pub action: &'static str,
    pub label: String,
    pub icon: AppIcon,
    pub enabled: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[allow(dead_code)]
pub struct MessageTranslationFacts {
    pub can_translate: bool,
    pub busy: bool,
    pub has_text: bool,
    pub source: String,
}

#[allow(dead_code)]
pub fn menu_entries(facts: &MessageTranslationFacts) -> Vec<MenuEntry> {
    let mut entries = Vec::new();
    if !facts.can_translate {
        return entries;
    }
    entries.push(MenuEntry {
        action: MSG_TRANSLATE,
        label: if facts.busy { tr("chat.message.translating") } else { tr("chat.message.translate") },
        icon: AppIcon::Translate,
        enabled: !facts.busy,
    });
    if facts.has_text {
        entries.push(MenuEntry {
            action: MSG_HIDE,
            label: tr("chat.message.hide_translation"),
            icon: AppIcon::X,
            enabled: true,
        });
    }
    if !facts.source.is_empty() {
        entries.push(MenuEntry {
            action: MSG_ALWAYS,
            label: tr_args("chat.message.always_translate_from", &[facts.source.as_str()]),
            icon: AppIcon::Translate,
            enabled: true,
        });
        entries.push(MenuEntry {
            action: MSG_NEVER,
            label: tr_args("chat.message.never_translate_from", &[facts.source.as_str()]),
            icon: AppIcon::CircleMinus,
            enabled: true,
        });
    }
    entries
}


#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[allow(dead_code)]
pub struct TranslationBubbleState {
    pub from_me: bool,
    pub text: String,
    pub label: String,
    pub busy: bool,
    pub error: String,
    pub select_mode: bool,
}

impl TranslationBubbleState {
    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && !self.busy && self.error.is_empty()
    }
}

type CopyHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
#[allow(dead_code)]
pub struct TranslationBubble {
    id: ElementId,
    state: TranslationBubbleState,
    on_copy: Option<CopyHandler>,
}

impl TranslationBubble {
    pub fn new(id: impl Into<ElementId>, state: TranslationBubbleState) -> Self {
        Self { id: id.into(), state, on_copy: None }
    }

    pub fn on_copy(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_copy = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for TranslationBubble {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let s = self.state;
        let header = if s.label.is_empty() {
            tr("chat.message.translated")
        } else {
            tr_args("chat.message.translated_from", &[s.label.as_str()])
        };
        let has_text = !s.text.is_empty();
        let bg = if s.from_me { p.bubble_out } else { p.bubble_in };
        let mut copy = None;
        if has_text {
            let mut button = IconButton::app_icon("translation-copy", AppIcon::Copy, tr("chat.message.copy_translation"))
                .size(px(26.))
                .icon_size(px(14.))
                .tint(p.text_dim)
                .disabled(s.select_mode);
            if let Some(handler) = self.on_copy {
                button = button.on_click(handler);
            }
            copy = Some(button);
        }
        div()
            .id(self.id)
            .relative()
            .flex()
            .gap(px(8.))
            .min_h(px(if has_text { 94. } else { 54. }))
            .pl(px(18.))
            .pr(px(10.))
            .pt(px(8.))
            .pb(px(14.))
            .rounded(px(11.))
            .bg(bg)
            .border_1()
            .border_color(p.text_dim.with_alpha(0.18))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(6.))
                    .child(
                        h_flex()
                            .gap(px(5.))
                            .items_center()
                            .child(AppIcon::Translate.icon().with_size(px(10.)).text_color(p.text_dim))
                            .child(div().text_size(px(10.)).text_color(p.text_dim).child(header)),
                    )
                    .when(has_text, |d| {
                        d.child(div().text_size(px(14.)).text_color(p.bubble_text).child(s.text.clone()))
                    })
                    .when(s.busy, |d| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(p.text_dim)
                                .child(tr("chat.message.translating")),
                        )
                    })
                    .when(!s.error.is_empty(), |d| {
                        d.child(div().text_size(px(12.)).text_color(p.danger).child(s.error.clone()))
                    }),
            )
            .children(copy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_is_empty_without_can_translate() {
        assert!(menu_entries(&MessageTranslationFacts::default()).is_empty());
    }

    #[test]
    fn menu_rows_follow_slint_conditions() {
        let facts = MessageTranslationFacts {
            can_translate: true,
            busy: false,
            has_text: true,
            source: "en".into(),
        };
        let actions: Vec<_> = menu_entries(&facts).iter().map(|e| e.action).collect();
        assert_eq!(actions, [MSG_TRANSLATE, MSG_HIDE, MSG_ALWAYS, MSG_NEVER]);
        let only = MessageTranslationFacts { can_translate: true, ..Default::default() };
        assert_eq!(menu_entries(&only).len(), 1);
    }

    #[test]
    fn language_roles_use_slint_ids() {
        assert_eq!(LanguageRole::Source.id(), "source");
        assert_eq!(ServiceAction::Restart.id(), "restart");
        assert_eq!(index_of(&SOURCE_LANGUAGES, "pt"), Some(2));
    }
}
