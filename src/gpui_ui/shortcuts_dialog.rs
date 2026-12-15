//! Keyboard shortcuts dialog (`ui/components/shortcuts-dialog.slint`): a modal
//! listing every shortcut, toggled with Ctrl+/ (Cmd+/ on macOS). Stateless: the
//! owner keeps the open flag, renders this element on top of the window while
//! open, and handles Esc / scrim / close button through `on_close`.

use std::rc::Rc;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;

use crate::frontend::i18n::tr;
use crate::gpui_ui::components::icon_button::IconButton;
use crate::gpui_ui::components::modal::Modal;
use crate::gpui_ui::icons::AppIcon;
use crate::gpui_ui::theme::{self, Palette};

pub const PANEL_WIDTH: f32 = 520.0;
pub const PANEL_MAX_HEIGHT: f32 = 660.0;
const WINDOW_MARGIN_V: f32 = 40.0;
const PADDING: f32 = 18.0;
const ROW_HEIGHT: f32 = 36.0;
const SECTION_HEIGHT: f32 = 30.0;

/// Panel height: `min(window height - 40px, 660px)`.
pub fn panel_height(window_height: f32) -> f32 {
    (window_height - WINDOW_MARGIN_V).min(PANEL_MAX_HEIGHT).max(0.0)
}

/// One shortcut: a translated action id and the key caps to draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub action_id: &'static str,
    pub keys: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub title_id: &'static str,
    pub shortcuts: Vec<Shortcut>,
}

/// "Ctrl" becomes "Cmd" on macOS.
pub fn modifier_name(is_macos: bool) -> &'static str {
    if is_macos { "Cmd" } else { "Ctrl" }
}

fn shortcut(action_id: &'static str, keys: &[&str]) -> Shortcut {
    Shortcut { action_id, keys: keys.iter().map(|k| (*k).to_string()).collect() }
}

/// Same sections, order and key caps as the Slint dialog.
pub fn sections(is_macos: bool) -> Vec<Section> {
    let m = modifier_name(is_macos);
    vec![
        Section {
            title_id: "shortcuts.section.chats",
            shortcuts: vec![
                shortcut("shortcuts.open_chat_n", &[m, "1…9"]),
                shortcut("shortcuts.next_chat", &[m, "Tab"]),
                shortcut("shortcuts.prev_chat", &[m, "Shift", "Tab"]),
                shortcut("shortcuts.next_chat_alt", &["Alt", "↓"]),
                shortcut("shortcuts.prev_chat_alt", &["Alt", "↑"]),
                shortcut("shortcuts.archive", &[m, "E"]),
                shortcut("shortcuts.mute", &[m, "Shift", "M"]),
            ],
        },
        Section {
            title_id: "shortcuts.section.search",
            shortcuts: vec![
                shortcut("shortcuts.search_chats", &[m, "F"]),
                shortcut("shortcuts.search_in_chat", &[m, "Shift", "F"]),
            ],
        },
        Section {
            title_id: "shortcuts.section.messages",
            shortcuts: vec![
                shortcut("shortcuts.edit_last", &["↑"]),
                shortcut("shortcuts.paste_image", &[m, "V"]),
                shortcut("shortcuts.copy_selection", &[m, "C"]),
            ],
        },
        Section {
            title_id: "shortcuts.section.general",
            shortcuts: vec![
                shortcut("shortcuts.close_overlay", &["Esc"]),
                shortcut("shortcuts.show_shortcuts", &[m, "/"]),
            ],
        },
    ]
}

fn key_cap(label: String, p: &Palette) -> Div {
    let (bg, border) =
        if p.glass { (p.glass_fill_soft, p.glass_rim_soft) } else { (p.tile, p.border) };
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .h(px(24.))
        .min_w(px(24.))
        .px(px(7.))
        .rounded(px(7.))
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.text)
        .child(label)
}

fn shortcut_row(item: &Shortcut, p: &Palette) -> Div {
    h_flex()
        .w_full()
        .h(px(ROW_HEIGHT))
        .flex_shrink_0()
        .items_center()
        .px(px(4.))
        .gap(px(12.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(13.5))
                .text_color(p.text)
                .child(tr(item.action_id)),
        )
        .child(
            h_flex()
                .flex_shrink_0()
                .gap(px(4.))
                .justify_end()
                .children(item.keys.iter().map(|k| key_cap(k.clone(), p))),
        )
}

fn section_title(title_id: &'static str, p: &Palette) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_end()
        .h(px(SECTION_HEIGHT))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(p.accent_text)
        .child(tr(title_id))
}

type CloseHandler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct ShortcutsDialog {
    is_macos: bool,
    on_close: Option<CloseHandler>,
}

impl ShortcutsDialog {
    pub fn new() -> Self {
        Self { is_macos: cfg!(target_os = "macos"), on_close: None }
    }

    pub fn is_macos(mut self, is_macos: bool) -> Self {
        self.is_macos = is_macos;
        self
    }

    /// Esc, a click on the scrim and the close button all call this.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }
}

impl Default for ShortcutsDialog {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderOnce for ShortcutsDialog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let height = panel_height(f32::from(window.viewport_size().height));
        let title = tr("shortcuts.title");

        let mut close = IconButton::app_icon("shortcuts-close", AppIcon::X, tr("starred.close"))
            .tip(tr("common.action.close"));
        if let Some(handler) = self.on_close.clone() {
            close = close.on_click(move |_, window, cx| handler(window, cx));
        }

        let mut rows = v_flex().w_full();
        for section in sections(self.is_macos) {
            rows = rows.child(section_title(section.title_id, &p));
            for item in &section.shortcuts {
                rows = rows.child(shortcut_row(item, &p));
            }
        }

        let content = v_flex()
            .w_full()
            .h(px(height))
            .p(px(PADDING))
            .gap(px(8.))
            .child(
                h_flex()
                    .w_full()
                    .flex_shrink_0()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(17.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.text)
                            .child(title.clone()),
                    )
                    .child(close),
            )
            .child(div().w_full().h(px(1.)).flex_shrink_0().bg(p.border))
            .child(
                div()
                    .id("shortcuts-scroll")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .focusable()
                    .tab_stop(true)
                    .child(rows),
            );

        let mut modal = Modal::new("shortcuts-dialog").width(PANEL_WIDTH).label(title);
        if let Some(handler) = self.on_close {
            modal = modal.on_dismiss(move |window, cx| handler(window, cx));
        }
        modal.child(content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifier_is_cmd_on_macos() {
        assert_eq!(modifier_name(true), "Cmd");
        assert_eq!(modifier_name(false), "Ctrl");
        let mac = sections(true);
        assert_eq!(mac[0].shortcuts[0].keys, vec!["Cmd".to_string(), "1…9".to_string()]);
    }

    #[test]
    fn sections_match_slint() {
        let all = sections(false);
        let titles: Vec<_> = all.iter().map(|s| s.title_id).collect();
        assert_eq!(
            titles,
            [
                "shortcuts.section.chats",
                "shortcuts.section.search",
                "shortcuts.section.messages",
                "shortcuts.section.general"
            ]
        );
        let counts: Vec<_> = all.iter().map(|s| s.shortcuts.len()).collect();
        assert_eq!(counts, [7, 2, 3, 2]);
        assert_eq!(all[3].shortcuts[1].keys, vec!["Ctrl".to_string(), "/".to_string()]);
    }

    #[test]
    fn every_id_is_translated() {
        for section in sections(false) {
            assert!(crate::frontend::i18n::has_key(section.title_id), "{}", section.title_id);
            for item in section.shortcuts {
                assert!(crate::frontend::i18n::has_key(item.action_id), "{}", item.action_id);
            }
        }
    }

    #[test]
    fn height_is_capped() {
        assert_eq!(panel_height(1000.0), 660.0);
        assert_eq!(panel_height(500.0), 460.0);
        assert_eq!(panel_height(20.0), 0.0);
    }
}
