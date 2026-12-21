//! Emoji picker palette.
//!
//! Data from Unicode `emoji-test.txt` (latest version), © 2026 Unicode,
//! Inc. — https://www.unicode.org/terms_of_use.html. Filtered to
//! fully-qualified default sequences; positional variants are stored separately.

use crate::{EmojiRow, EmojiVariants};
use slint::{ModelRc, SharedString, VecModel};
use std::collections::HashMap;

const DATA: &str = include_str!("../ui/emoji/emoji.txt");
const VARIANTS: &str = include_str!("../ui/emoji/emoji-variants.tsv");
const CELLS: usize = 8;

/// Canonical Unicode group name → i18n key, in canonical order.
static GROUP_KEYS: &[(&str, &str)] = &[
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

/// Parse `DATA` into picker rows: section headers carry a translated label
/// and no cells; emoji lines are chunked into rows of at most `CELLS` cells.
fn rows() -> Vec<(String, Vec<SharedString>)> {
    let mut out: Vec<(String, Vec<SharedString>)> = Vec::new();
    for line in DATA.lines() {
        if line.is_empty() {
            continue;
        }
        if let Some(header) = line.strip_prefix("# ") {
            if let Some((_, key)) = GROUP_KEYS.iter().find(|(name, _)| *name == header) {
                out.push((crate::i18n::t(key), Vec::new()));
            }
            continue;
        }
        let cells: Vec<SharedString> = line.split_whitespace().map(SharedString::from).collect();
        for chunk in cells.chunks(CELLS) {
            out.push((String::new(), chunk.to_vec()));
        }
    }
    out
}

fn variant_lookup() -> HashMap<&'static str, Vec<SharedString>> {
    VARIANTS
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| {
            let mut values = line.split('\t');
            let base = values.next()?;
            Some((base, values.map(SharedString::from).collect()))
        })
        .collect()
}

/// The picker model: each cell has a positionally aligned variant group.
pub fn palette_rows() -> ModelRc<EmojiRow> {
    let variants = variant_lookup();
    let rows: Vec<EmojiRow> = rows()
        .into_iter()
        .map(|(label, cells)| {
            let groups: Vec<EmojiVariants> = cells
                .iter()
                .map(|cell| EmojiVariants {
                    values: ModelRc::new(VecModel::from(
                        variants.get(cell.as_str()).cloned().unwrap_or_default(),
                    )),
                })
                .collect();
            EmojiRow {
                label: label.into(),
                cells: ModelRc::new(VecModel::from(cells)),
                variants: ModelRc::new(VecModel::from(groups)),
            }
        })
        .collect();
    ModelRc::new(VecModel::from(rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPECTED_KEYS: &[&str] = &[
        "emoji.smileys",
        "emoji.people",
        "emoji.animals",
        "emoji.food",
        "emoji.travel",
        "emoji.activities",
        "emoji.objects",
        "emoji.symbols",
        "emoji.flags",
    ];

    #[test]
    fn sections_in_canonical_order() {
        let keys: Vec<&str> = GROUP_KEYS.iter().map(|(_, key)| *key).collect();
        assert_eq!(keys, EXPECTED_KEYS);
        let parsed: Vec<&str> = rows()
            .iter()
            .filter(|(label, _)| !label.is_empty())
            .map(|(label, _)| {
                GROUP_KEYS
                    .iter()
                    .map(|(_, key)| *key)
                    .find(|key| crate::i18n::t(key) == *label)
                    .expect("section label maps to a known key")
            })
            .collect();
        assert_eq!(parsed, EXPECTED_KEYS);
    }

    #[test]
    fn no_empty_section() {
        let rows = rows();
        let headers: Vec<usize> = rows
            .iter()
            .enumerate()
            .filter(|(_, (label, _))| !label.is_empty())
            .map(|(i, _)| i)
            .collect();
        assert_eq!(headers.len(), 9);
        for (k, &start) in headers.iter().enumerate() {
            let end = headers.get(k + 1).copied().unwrap_or(rows.len());
            assert!(start + 1 < end, "empty section at row {start}");
            assert!(
                rows[start + 1..end]
                    .iter()
                    .all(|(_, cells)| !cells.is_empty()),
                "empty data row in section at row {start}"
            );
        }
    }

    #[test]
    fn total_cell_count() {
        let total: usize = rows().iter().map(|(_, cells)| cells.len()).sum();
        assert_eq!(total, 1923);
    }

    #[test]
    fn every_cell_non_empty() {
        for (label, cells) in rows() {
            if label.is_empty() {
                assert!(!cells.is_empty(), "data row with no cells");
                assert!(cells.iter().all(|c| !c.is_empty()));
            }
        }
    }

    #[test]
    fn rows_within_cell_limit() {
        for (_, cells) in rows() {
            assert!(cells.len() <= CELLS);
        }
    }

    #[test]
    fn palette_variant_contract() {
        use slint::Model;
        use std::collections::{HashMap, HashSet};

        let mut expected: HashMap<&str, Vec<&str>> = HashMap::new();
        let mut variants = HashSet::new();
        for line in VARIANTS
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
        {
            let mut fields = line.split('\t');
            let base = fields.next().unwrap();
            assert!(!base.is_empty());
            let values: Vec<&str> = fields.collect();
            assert!(!values.is_empty(), "empty group for {base}");
            for &value in &values {
                assert!(!value.is_empty());
                assert!(variants.insert(value), "duplicate variant {value}");
            }
            assert!(
                expected.insert(base, values).is_none(),
                "duplicate key {base}"
            );
        }
        assert_eq!(variants.len(), 2040);

        let model = palette_rows();
        let mut bases = HashSet::new();
        let mut headers = 0;
        let mut short_rows = 0;
        let mut seen_groups: HashMap<String, Vec<String>> = HashMap::new();

        for row_index in 0..model.row_count() {
            let row = model.row_data(row_index).unwrap();
            let count = row.cells.row_count();
            assert_eq!(row.variants.row_count(), count, "row {row_index}");
            if count == 0 {
                headers += 1;
                assert!(!row.label.is_empty());
                continue;
            }
            assert!(row.label.is_empty());
            assert!(count <= CELLS);
            if count < CELLS {
                short_rows += 1;
            }
            for cell_index in 0..count {
                let cell = row.cells.row_data(cell_index).unwrap().to_string();
                assert!(bases.insert(cell.clone()), "duplicate base {cell}");
                let group = row.variants.row_data(cell_index).unwrap();
                let actual: Vec<String> = (0..group.values.row_count())
                    .map(|i| group.values.row_data(i).unwrap().to_string())
                    .collect();
                let wanted = expected
                    .get(cell.as_str())
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                assert_eq!(
                    actual.iter().map(String::as_str).collect::<Vec<_>>(),
                    wanted,
                    "variant group for {cell}"
                );
                seen_groups.insert(cell, actual);
            }
        }

        assert_eq!(headers, 9);
        assert!(short_rows > 0);
        assert_eq!(bases.len(), 1923);
        assert!(expected.keys().all(|base| bases.contains(*base)));
        assert!(variants.iter().all(|variant| !bases.contains(*variant)));

        let wave = &seen_groups["👋"];
        assert_eq!(
            wave.iter().map(String::as_str).collect::<Vec<_>>(),
            ["👋🏻", "👋🏼", "👋🏽", "👋🏾", "👋🏿"]
        );
        let handshake = &seen_groups["🤝"];
        assert_eq!(handshake.len(), 25);
        assert!(handshake.iter().any(|value| value == "🫱🏻‍🫲🏼"));
        assert_eq!(
            seen_groups["🖐️"]
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["🖐🏻", "🖐🏼", "🖐🏽", "🖐🏾", "🖐🏿"]
        );
        assert!(seen_groups["😀"].is_empty());
    }

    #[test]
    fn labels_translated() {
        for &(_, key) in GROUP_KEYS {
            let label = crate::i18n::t(key);
            assert!(!label.is_empty(), "missing translation for {key}");
            assert_ne!(label, key, "untranslated label for {key}");
        }
    }
}
