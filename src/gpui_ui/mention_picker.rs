#![allow(dead_code)]

//! "@" mention list shown above the composer (`ui/components/mention-picker.slint`).
//!
//! [`MentionPicker`] is a stateless element: the composer owns the rows, the
//! selection and the text field focus (typing keeps going to the field), and
//! routes keys through [`key_action`]. The picker reports pointer picks via
//! `on_pick`. The owner positions it: Slint placed it at x = 12, directly
//! above the composer dock (8px gap), width `min(460, window - 24)` and height
//! `min(420, preferred_height, available)`.

use std::rc::Rc;

use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::frontend::i18n::tr;
use crate::frontend::info::InfoMemberVm;
use crate::gpui_ui::components::avatar::Avatar;
use crate::gpui_ui::icons::AppIcon;
use crate::gpui_ui::theme;

/// Row model: `MemberItem` of the Slint picker. The "mention everyone" row is
/// the one whose `jid` is [`ALL_JID`].
pub type MentionRow = InfoMemberVm;

pub const ALL_JID: &str = "all";
pub const MEMBER_ROW_HEIGHT: f32 = 60.0;
pub const ALL_ROW_HEIGHT: f32 = 76.0;
pub const SECTION_HEIGHT: f32 = 34.0;
pub const PADDING: f32 = 10.0;
pub const RADIUS: f32 = 18.0;
pub const MAX_HEIGHT: f32 = 420.0;
pub const MAX_WIDTH: f32 = 460.0;
pub const EDGE_MARGIN: f32 = 12.0;

pub fn has_all(rows: &[MentionRow]) -> bool {
    rows.first().is_some_and(|r| r.jid == ALL_JID)
}

fn member_count_rows(rows: &[MentionRow]) -> usize {
    rows.len() - usize::from(has_all(rows))
}

/// Height of the scrolled content (Slint `list-height`).
pub fn list_height(rows: &[MentionRow]) -> f32 {
    let members = member_count_rows(rows);
    let all = if has_all(rows) { ALL_ROW_HEIGHT } else { 0.0 };
    let section = if members > 0 { SECTION_HEIGHT } else { 0.0 };
    all + section + members as f32 * MEMBER_ROW_HEIGHT
}

/// Slint `preferred-height`: the list plus the vertical padding.
pub fn preferred_height(rows: &[MentionRow]) -> f32 {
    list_height(rows) + PADDING * 2.0
}

/// Height to give the picker: `min(420, preferred, available)`.
pub fn height_for(rows: &[MentionRow], available: f32) -> f32 {
    MAX_HEIGHT.min(preferred_height(rows)).min(available.max(0.0))
}

/// Width to give the picker: `min(460, window - 24)`.
pub fn width_for(window_width: f32) -> f32 {
    MAX_WIDTH.min((window_width - EDGE_MARGIN * 2.0).max(0.0))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MentionKey {
    Pick(usize),
    Select(usize),
    Dismiss,
}

/// Keyboard handling shared by the composer (focus stays in the text field)
/// and the picker itself. `include_space` is true only when a picker row has
/// focus; in the text field a space must keep typing.
pub fn key_action(key: &str, shift: bool, selected: usize, len: usize, include_space: bool) -> Option<MentionKey> {
    if len == 0 {
        return None;
    }
    let selected = selected.min(len - 1);
    match key {
        "down" => Some(MentionKey::Select((selected + 1) % len)),
        "up" => Some(MentionKey::Select((selected + len - 1) % len)),
        "enter" if !shift => Some(MentionKey::Pick(selected)),
        "tab" if !shift => Some(MentionKey::Pick(selected)),
        "space" if include_space => Some(MentionKey::Pick(selected)),
        "escape" => Some(MentionKey::Dismiss),
        _ => None,
    }
}

fn fill(template: String, arg: &str) -> String {
    template.replacen("{}", arg, 1).replace("{0}", arg)
}

/// Slint `accessible-label` of a row.
pub fn row_label(row: &MentionRow, member_count: usize) -> String {
    if row.jid == ALL_JID {
        let detail = if member_count > 0 {
            fill(tr("mention.picker.all_count"), &member_count.to_string())
        } else {
            tr("mention.picker.all_hint")
        };
        return format!("{}, {}", tr("mention.picker.all_members"), detail);
    }
    let mut label = row.name.clone();
    if !row.number.is_empty() {
        label.push_str(", ");
        label.push_str(&row.number);
    }
    if row.admin {
        label.push_str(", ");
        label.push_str(&tr("mention.picker.admin"));
    }
    label
}

type PickHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct MentionPicker {
    rows: Vec<MentionRow>,
    selected: usize,
    member_count: usize,
    width: f32,
    height: Option<f32>,
    on_pick: Option<PickHandler>,
}

impl MentionPicker {
    pub fn new(rows: Vec<MentionRow>, selected: usize) -> Self {
        Self { rows, selected, member_count: 0, width: MAX_WIDTH, height: None, on_pick: None }
    }

    /// Group size shown on the "mention everyone" row (0 shows the hint).
    pub fn member_count(mut self, count: usize) -> Self {
        self.member_count = count;
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Fixed height (see [`height_for`]); defaults to the preferred height.
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    pub fn on_pick(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for MentionPicker {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let rows = self.rows;
        let len = rows.len();
        let selected = self.selected;
        let member_count = self.member_count;
        let height = self.height.unwrap_or_else(|| MAX_HEIGHT.min(preferred_height(&rows)));
        let section_after = if has_all(&rows) { 1 } else { 0 };

        let scroll = window
            .use_keyed_state("mention-picker-scroll", cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone();
        if selected < len {
            let section_before = len > section_after && selected >= section_after;
            scroll.scroll_to_item(selected + usize::from(section_before));
        }

        let mut children: Vec<AnyElement> = Vec::with_capacity(len + 1);
        for (i, row) in rows.iter().enumerate() {
            if i == section_after && len > section_after {
                children.push(
                    div()
                        .id("mention-section")
                        .flex_shrink_0()
                        .h(px(SECTION_HEIGHT))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text_dim)
                        .child(div().truncate().child(tr("mention.picker.participants")))
                        .into_any_element(),
                );
            }
            let is_all = row.jid == ALL_JID;
            let is_selected = selected == i;
            let on_pick = self.on_pick.clone();

            let background = if is_all {
                Some(p.accent.with_alpha(if is_selected { 0.24 } else { 0.14 }))
            } else if is_selected {
                Some(p.accent.with_alpha(0.12))
            } else {
                None
            };
            let border = if is_all || is_selected {
                Some(p.accent.with_alpha(if is_selected { 0.45 } else { 0.22 }))
            } else {
                None
            };

            let leading = if is_all {
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(40.))
                    .rounded(px(20.))
                    .bg(p.accent.with_alpha(0.2))
                    .border_1()
                    .border_color(p.accent.with_alpha(0.65))
                    .child(AppIcon::Users.icon().with_size(px(22.)).text_color(p.accent_text))
                    .into_any_element()
            } else {
                Avatar::new(px(38.), row.initial.clone(), row.color_idx).into_any_element()
            };

            let title = if is_all { tr("mention.picker.all_members") } else { row.name.clone() };
            let subtitle = if is_all {
                if member_count > 0 {
                    fill(tr("mention.picker.all_count"), &member_count.to_string())
                } else {
                    tr("mention.picker.all_hint")
                }
            } else {
                row.number.clone()
            };

            let trailing = if is_all || row.admin {
                let text = if is_all { tr("mention.picker.all_tag") } else { tr("mention.picker.admin") };
                Some(
                    h_flex()
                        .flex_shrink_0()
                        .h(px(24.))
                        .px(px(8.))
                        .gap(px(4.))
                        .items_center()
                        .rounded(px(8.))
                        .bg(p.accent.with_alpha(0.12))
                        .border_1()
                        .border_color(p.accent.with_alpha(0.75))
                        .when(row.admin && !is_all, |d| {
                            d.child(AppIcon::Crown.icon().with_size(px(14.)).text_color(p.accent_text))
                        })
                        .child(
                            div()
                                .text_size(px(11.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text_dim)
                                .child(text),
                        ),
                )
            } else {
                None
            };

            let mut element = h_flex()
                .id(("mention-row", i))
                .relative()
                .flex_shrink_0()
                .w_full()
                .h(px(if is_all { ALL_ROW_HEIGHT } else { MEMBER_ROW_HEIGHT }))
                .px(px(10.))
                .gap(px(10.))
                .items_center()
                .rounded(px(if is_all { 12. } else { 9. }))
                .cursor_pointer()
                .focusable()
                .role(Role::ListBoxOption)
                .aria_label(row_label(row, member_count))
                .aria_selected(is_selected)
                .aria_position_in_set(i + 1)
                .aria_size_of_set(len)
                .when_some(background, |d, c| d.bg(c))
                .when_some(border, |d, c| d.border_1().border_color(c))
                .when(!is_all && !is_selected, |d| d.hover(move |s| s.bg(p.hover)))
                .focus_visible(move |s| s.shadow(p.focus_ring()))
                .when(is_selected, |d| d.aria_active_descendant())
                .child(leading)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .justify_center()
                        .gap(px(4.))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(14.))
                                .font_weight(if is_all { FontWeight::BOLD } else { FontWeight::MEDIUM })
                                .text_color(p.text)
                                .child(title),
                        )
                        .when(!subtitle.is_empty(), |d| {
                            d.child(div().truncate().text_size(px(12.)).text_color(p.accent_text).child(subtitle))
                        }),
                )
                .when_some(trailing, |d, badge| d.child(badge))
                .when(!is_all && i + 1 < len, |d| {
                    d.child(
                        div()
                            .absolute()
                            .left(px(58.))
                            .right(px(10.))
                            .bottom_0()
                            .h(px(1.))
                            .bg(p.glass_divider),
                    )
                });
            if let Some(handler) = on_pick {
                element = element.on_click(move |_, window, cx| handler(i, window, cx));
            }
            children.push(element.into_any_element());
        }

        div()
            .id("mention-picker")
            .role(Role::ListBox)
            .aria_label(tr("accessibility.mention_suggestions"))
            .w(px(self.width))
            .h(px(height))
            .overflow_hidden()
            .rounded(px(RADIUS))
            .bg(p.glass_fill_strong)
            .border_1()
            .border_color(p.glass_rim_soft)
            .shadow(vec![BoxShadow::new(px(0.), px(4.), p.glass_shadow.hsla()).blur_radius(px(16.))])
            .occlude()
            .child(
                v_flex()
                    .id("mention-list")
                    .size_full()
                    .p(px(PADDING))
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .children(children),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(jid: &str, admin: bool) -> MentionRow {
        InfoMemberVm::new(jid, "Ana", "+1 555 0100", admin, false)
    }

    #[test]
    fn heights_follow_slint() {
        let rows = vec![row("all", false), row("a", false), row("b", true)];
        assert_eq!(list_height(&rows), 76.0 + 34.0 + 120.0);
        assert_eq!(preferred_height(&rows), 76.0 + 34.0 + 120.0 + 20.0);
        let no_all = vec![row("a", false), row("b", false)];
        assert_eq!(list_height(&no_all), 34.0 + 120.0);
        assert_eq!(list_height(&[row("all", false)]), 76.0);
        assert_eq!(list_height(&[]), 0.0);
    }

    #[test]
    fn height_and_width_are_capped() {
        let many: Vec<_> = (0..20).map(|i| row(&format!("j{i}"), false)).collect();
        assert_eq!(height_for(&many, 1000.0), 420.0);
        assert_eq!(height_for(&many, 200.0), 200.0);
        assert_eq!(width_for(1000.0), 460.0);
        assert_eq!(width_for(300.0), 276.0);
    }

    #[test]
    fn keys_wrap_pick_and_dismiss() {
        assert_eq!(key_action("down", false, 2, 3, false), Some(MentionKey::Select(0)));
        assert_eq!(key_action("up", false, 0, 3, false), Some(MentionKey::Select(2)));
        assert_eq!(key_action("enter", false, 1, 3, false), Some(MentionKey::Pick(1)));
        assert_eq!(key_action("enter", true, 1, 3, false), None);
        assert_eq!(key_action("tab", false, 1, 3, false), Some(MentionKey::Pick(1)));
        assert_eq!(key_action("tab", true, 1, 3, false), None);
        assert_eq!(key_action("space", false, 1, 3, false), None);
        assert_eq!(key_action("space", false, 1, 3, true), Some(MentionKey::Pick(1)));
        assert_eq!(key_action("escape", false, 0, 3, false), Some(MentionKey::Dismiss));
        assert_eq!(key_action("down", false, 0, 0, false), None);
    }

    #[test]
    fn labels_include_number_and_admin() {
        let plain = row("a", false);
        assert!(row_label(&plain, 0).starts_with("Ana, +1 555 0100"));
        let admin = row("b", true);
        assert!(row_label(&admin, 0).matches(", ").count() >= 2);
    }
}
