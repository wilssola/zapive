//! Emoji support for the GPUI frontend (`ui/components/emoji.slint` and the
//! emoji tab of `chat-popovers.slint`).
//!
//! - [`install_font`] registers the bundled Noto Color Emoji with GPUI's text
//!   system (Slint does this in `src/fonts.rs`); call it once at start-up,
//!   before the first window renders.
//! - [`emoji_text`] is `EmojiText`: a text element that leads with the colour
//!   font, for places that show only emoji (picker, reactions).
//! - [`EmojiPicker`] is the virtualized palette, built from the same
//!   `ui/emoji/emoji.txt` data and `emoji.*` section ids as `src/emoji.rs`.
//!
//! Data from Unicode `emoji-test.txt` (latest version), (c) 2026 Unicode, Inc.
//! https://www.unicode.org/terms_of_use.html. Fully-qualified default
//! sequences only; skin-tone variants are excluded.

use std::borrow::Cow;
use std::rc::Rc;

use gpui_kit::*;

use crate::frontend::i18n::tr;
use crate::gpui_ui::theme;

pub const FONT_FAMILY: &str = "Noto Color Emoji";
pub const CELLS_PER_ROW: usize = 8;
pub const HEADER_HEIGHT: f32 = 28.0;
pub const ROW_HEIGHT: f32 = 44.0;
pub const CELL_SIZE: f32 = 42.0;
pub const CELL_GAP: f32 = 2.0;
pub const CELL_RADIUS: f32 = 6.0;
pub const GLYPH_SIZE: f32 = 24.0;
const OVERDRAW: f32 = 300.0;

static NOTO_EMOJI: &[u8] = include_bytes!("../../ui/fonts/noto_color/NotoColorEmoji.ttf");
const DATA: &str = include_str!("../../ui/emoji/emoji.txt");

/// Canonical Unicode group name -> i18n id, in canonical order (mirrors
/// `src/emoji.rs`).
pub static GROUP_KEYS: &[(&str, &str)] = &[
    ("Smileys & Emotion", "emoji.smileys"),
    ("People & Body", "emoji.people"),
    ("Animals & Nature", "emoji.animals"),
    ("Food & Drink", "emoji.food"),
    ("Travel & Places", "emoji.travel"),
    ("Activities", "emoji.activities"),
    ("Objects", "emoji.objects"),
    ("Symbols", "emoji.symbols"),
    ("Flags", "emoji.flags"),
];

/// Registers the bundled colour emoji font. Returns false (and logs) when the
/// text system rejects it; emoji then fall back to the system font.
pub fn install_font(cx: &App) -> bool {
    match cx.text_system().add_fonts(vec![Cow::Borrowed(NOTO_EMOJI)]) {
        Ok(()) => true,
        Err(error) => {
            log::warn!("[emoji] the bundled emoji font did not register: {error}");
            false
        }
    }
}

/// Slint `EmojiText`: text drawn with Noto Color Emoji first, so even symbols
/// the UI font also has (heart, airplane) come out in colour. Callers set size
/// and layout on the returned `Div`.
pub fn emoji_text(text: impl Into<SharedString>) -> Div {
    let text: SharedString = text.into();
    div().font_family(FONT_FAMILY).child(text)
}

/// One picker row: a section header or up to [`CELLS_PER_ROW`] emoji.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickerRow {
    Header(String),
    Cells(Vec<SharedString>),
}

impl PickerRow {
    pub fn height(&self) -> f32 {
        match self {
            PickerRow::Header(_) => HEADER_HEIGHT,
            PickerRow::Cells(_) => ROW_HEIGHT,
        }
    }
}

/// Parses `emoji.txt` into picker rows: translated section headers followed by
/// the section's emoji chunked into rows of [`CELLS_PER_ROW`].
pub fn rows() -> Vec<PickerRow> {
    parse_rows(DATA, &|id| tr(id))
}

pub fn parse_rows(data: &str, translate: &dyn Fn(&str) -> String) -> Vec<PickerRow> {
    let mut out = Vec::new();
    for line in data.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        if let Some(header) = line.strip_prefix("# ") {
            if let Some((_, id)) = GROUP_KEYS.iter().find(|(name, _)| *name == header) {
                out.push(PickerRow::Header(translate(id)));
            }
            continue;
        }
        let cells: Vec<SharedString> =
            line.split_whitespace().map(|cell| SharedString::from(cell.to_string())).collect();
        for chunk in cells.chunks(CELLS_PER_ROW) {
            out.push(PickerRow::Cells(chunk.to_vec()));
        }
    }
    out
}

/// Emitted by [`EmojiPicker`] (Slint `emoji-pick(string)`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EmojiPickerEvent {
    Picked(String),
}

/// Virtualized emoji palette: only the visible rows are built.
pub struct EmojiPicker {
    rows: Rc<Vec<PickerRow>>,
    list: ListState,
}

impl EventEmitter<EmojiPickerEvent> for EmojiPicker {}

impl EmojiPicker {
    pub fn new(_cx: &mut Context<Self>) -> Self {
        let rows = rows();
        let list = ListState::new(rows.len(), ListAlignment::Top, px(OVERDRAW));
        Self { rows: Rc::new(rows), list }
    }

    /// Rebuilds the rows, e.g. after a language change (section headers are
    /// translated).
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let rows = rows();
        self.list.reset(rows.len());
        self.rows = Rc::new(rows);
        cx.notify();
    }
}

fn cell(
    ix: usize,
    emoji: SharedString,
    palette: &theme::Palette,
    view: WeakEntity<EmojiPicker>,
) -> impl IntoElement {
    let picked = emoji.to_string();
    let hover = palette.hover;
    let ring = palette.focus_ring();
    div()
        .id(("emoji-cell", ix))
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .size(px(CELL_SIZE))
        .rounded(px(CELL_RADIUS))
        .cursor_pointer()
        .focusable()
        .tab_stop(true)
        .role(Role::Button)
        .aria_label(emoji.clone())
        .focus_visible(move |s| s.shadow(ring))
        .hover(move |s| s.bg(hover))
        .on_click(move |_, _, cx| {
            let picked = picked.clone();
            view.update(cx, |_, cx| cx.emit(EmojiPickerEvent::Picked(picked))).ok();
        })
        .child(emoji_text(emoji).text_size(px(GLYPH_SIZE)))
}

impl Render for EmojiPicker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::palette(cx);
        let rows = self.rows.clone();
        let view = cx.weak_entity();
        let list = list(self.list.clone(), move |ix, _window, _cx| {
            let Some(row) = rows.get(ix) else {
                return div().into_any_element();
            };
            match row {
                PickerRow::Header(label) => div()
                    .w_full()
                    .h(px(HEADER_HEIGHT))
                    .flex()
                    .items_center()
                    .pl(px(6.))
                    .text_size(px(12.))
                    .text_color(p.text_dim)
                    .child(label.clone())
                    .into_any_element(),
                PickerRow::Cells(cells) => div()
                    .w_full()
                    .h(px(ROW_HEIGHT))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(CELL_GAP))
                    .children(
                        cells
                            .iter()
                            .enumerate()
                            .map(|(i, e)| cell(ix * CELLS_PER_ROW + i, e.clone(), &p, view.clone())),
                    )
                    .into_any_element(),
            }
        })
        .size_full();
        div().id("emoji-picker").size_full().role(Role::List).aria_label(tr("accessibility.emoji")).child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(id: &str) -> String {
        id.to_string()
    }

    #[test]
    fn sections_in_canonical_order() {
        let headers: Vec<String> = parse_rows(DATA, &identity)
            .into_iter()
            .filter_map(|row| match row {
                PickerRow::Header(h) => Some(h),
                PickerRow::Cells(_) => None,
            })
            .collect();
        let expected: Vec<&str> = GROUP_KEYS.iter().map(|(_, id)| *id).collect();
        assert_eq!(headers, expected);
    }

    #[test]
    fn no_empty_section_or_row() {
        let rows = parse_rows(DATA, &identity);
        assert!(matches!(rows.first(), Some(PickerRow::Header(_))));
        for pair in rows.windows(2) {
            if let [PickerRow::Header(_), next] = pair {
                assert!(matches!(next, PickerRow::Cells(_)), "empty section");
            }
        }
        for row in &rows {
            if let PickerRow::Cells(cells) = row {
                assert!(!cells.is_empty() && cells.len() <= CELLS_PER_ROW);
            }
        }
    }

    #[test]
    fn total_cell_count_in_range() {
        let total: usize = parse_rows(DATA, &identity)
            .iter()
            .map(|row| match row {
                PickerRow::Cells(cells) => cells.len(),
                PickerRow::Header(_) => 0,
            })
            .sum();
        assert!((1500..2200).contains(&total), "total emoji cells out of range: {total}");
    }

    #[test]
    fn row_heights_follow_slint() {
        assert_eq!(PickerRow::Header(String::new()).height(), 28.0);
        assert_eq!(PickerRow::Cells(Vec::new()).height(), 44.0);
    }

    #[test]
    fn every_section_id_is_translated() {
        for (_, id) in GROUP_KEYS {
            assert!(crate::frontend::i18n::has_key(id), "{id}");
        }
    }
}
