#![allow(dead_code)]

// Toolkit-neutral chat list view-model (no slint/gpui). Mirrors what
// `bridge::chats` shows per row, in the order of `Store::sorted_chats`.
use chrono::{Datelike as _, NaiveDate, NaiveDateTime, TimeZone as _};

use super::i18n::{tr, tr_args};
use crate::store::{ChatMeta, clean_text, display_id};

#[derive(Clone, Default, PartialEq, Eq)]
pub struct ChatListItem {
    pub id: String,
    pub title: String,
    pub preview: String,
    pub time_label: String,
    pub unread: u32,
    pub mentioned: bool,
    pub pinned: bool,
    pub avatar_initial: String,
    pub color_idx: usize,
    pub muted: bool,
    pub typing: bool,
    pub draft: bool,
    // "", "✓" or "✓✓".
    pub ticks: String,
    pub ticks_blue: bool,
    // Header metadata: a group (`@g.us`) or a direct chat.
    pub is_group: bool,
    // Whether the call button applies (direct chats; the Slint group has none).
    pub callable: bool,
    // Header subtitle: presence for a direct chat, member names for a group.
    // Empty when the source has none.
    pub status: String,
    // Store semantics: `archived` = in the archive (ChatMeta.archived);
    // `favorite` = starred chat (ChatMeta.favorite). Both false when absent.
    pub archived: bool,
    pub favorite: bool,
}

impl std::fmt::Debug for ChatListItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatListItem")
            .field("id", &format_args!("[redacted]"))
            .field("title", &format_args!("[redacted]"))
            .field("preview", &format_args!("[redacted]"))
            .field("time_label", &self.time_label)
            .field("unread", &self.unread)
            .field("mentioned", &self.mentioned)
            .field("pinned", &self.pinned)
            .field("avatar_initial", &format_args!("[redacted]"))
            .field("color_idx", &self.color_idx)
            .field("muted", &self.muted)
            .field("typing", &self.typing)
            .field("draft", &self.draft)
            .field("ticks", &self.ticks)
            .field("ticks_blue", &self.ticks_blue)
            .field("is_group", &self.is_group)
            .field("callable", &self.callable)
            .field("status", &format_args!("[redacted]"))
            .field("archived", &self.archived)
            .field("favorite", &self.favorite)
            .finish()
    }
}

// Same comparator as `Store::sorted_chats` (pinned first, newest pin first,
// then by `timestamp` desc) plus `jid` asc as a deterministic final tie-break:
// `sorted_chats` leaves ties in HashMap order.
pub fn sort_chats<'a>(chats: &[&'a ChatMeta]) -> Vec<&'a ChatMeta> {
    let mut list: Vec<&ChatMeta> = chats.to_vec();
    list.sort_by(|a, b| {
        let (pa, pb) = (a.pinned > 0, b.pinned > 0);
        pb.cmp(&pa)
            .then_with(|| {
                if pa {
                    b.pinned.cmp(&a.pinned)
                } else {
                    std::cmp::Ordering::Equal
                }
            })
            .then_with(|| b.timestamp.cmp(&a.timestamp))
            .then_with(|| a.jid.cmp(&b.jid))
    });
    list
}

// Rows for `chats`, sorted as `sort_chats` does. `now` is unix seconds and only
// drives the time label; `en` is kept for the demo fixtures, labels follow the
// active frontend locale (`frontend::i18n`).
pub fn chat_list(chats: &[&ChatMeta], now: i64, en: bool) -> Vec<ChatListItem> {
    let _ = en;
    chat_list_named(chats, now, &|meta| {
        if meta.name.is_empty() {
            display_id(&meta.jid)
        } else {
            clean_text(&meta.name)
        }
    })
}

// Same rows, with the title taken from `title_of` (the store's name order:
// saved contact > push name > verified business name > number).
pub fn chat_list_named(
    chats: &[&ChatMeta],
    now: i64,
    title_of: &dyn Fn(&ChatMeta) -> String,
) -> Vec<ChatListItem> {
    let today = local_naive(now).date();
    sort_chats(chats)
        .into_iter()
        .map(|meta| item_from_meta_named(meta, today, &title_of(meta), None))
        .collect()
}

// Ids in display order; the string the parity checks compare across toolkits.
pub fn chat_ids(items: &[ChatListItem]) -> Vec<String> {
    items.iter().map(|item| item.id.clone()).collect()
}

// One JSON array of ids, e.g. `["demo-helena","demo-group-hikers"]`.
pub fn chat_ids_json(items: &[ChatListItem]) -> String {
    serde_json::to_string(&chat_ids(items)).unwrap_or_else(|_| "[]".into())
}

pub fn initial_of(name: &str) -> String {
    name.trim()
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".to_string())
}

// Same spreading as the Slint bridge's `color_idx_of`.
pub fn color_idx_of(jid: &str) -> usize {
    let mut h: i32 = 0;
    for unit in jid.encode_utf16() {
        h = h.wrapping_add(unit as i32);
    }
    (h.wrapping_abs() % 8) as usize
}

pub(crate) fn item_from_meta(meta: &ChatMeta, today: NaiveDate) -> ChatListItem {
    let title = if meta.name.is_empty() {
        display_id(&meta.jid)
    } else {
        clean_text(&meta.name)
    };
    item_from_meta_named(meta, today, &title, None)
}

// `activity` is the already-resolved presence line of this chat (see
// `typing_line`). When set, the row shows it in place of the preview.
pub(crate) fn item_from_meta_named(
    meta: &ChatMeta,
    today: NaiveDate,
    title: &str,
    activity: Option<&str>,
) -> ChatListItem {
    let title = title.to_string();
    let one_line = meta.preview.replace('\n', " ");
    let (preview, ticks) = match one_line.strip_prefix("✓ ") {
        Some(body) => (body.to_string(), "✓".to_string()),
        None => (one_line, String::new()),
    };
    let (preview, typing) = match activity {
        Some(line) => (line.to_string(), true),
        None => (preview, false),
    };
    let is_group = crate::store::is_group(&meta.jid);
    ChatListItem {
        id: meta.jid.clone(),
        avatar_initial: initial_of(&title),
        color_idx: color_idx_of(&meta.jid),
        title,
        preview,
        time_label: time_label_at(local_naive(meta.timestamp), today, meta.timestamp),
        unread: meta.unread,
        mentioned: meta.mentioned && meta.unread > 0,
        pinned: meta.pinned > 0,
        muted: meta.is_muted(),
        typing,
        draft: false,
        ticks,
        ticks_blue: false,
        is_group,
        callable: !is_group,
        // Presence and member text need bridge contact/member state, which the
        // store's ChatMeta does not carry: left empty, not guessed.
        status: String::new(),
        archived: meta.archived,
        favorite: meta.favorite,
    }
}

// Mirrors bridge/chats.rs `sidebar_activity`. `members` holds (sender jid,
// activity token, presence text); the newest token wins. A group shows the
// first name of its one typing member, or a count; a direct chat shows the
// presence text itself.
pub fn typing_line(
    group: bool,
    members: &[(String, u64, String)],
    name_of: &dyn Fn(&str) -> String,
) -> Option<String> {
    let (sender, _, text) = members.iter().max_by_key(|(_, token, _)| *token)?;
    if !group || *text != tr("presence.typing") {
        return Some(text.clone());
    }
    Some(if members.len() == 1 {
        let name = name_of(sender);
        let first = name.split_whitespace().next().unwrap_or(&name).to_string();
        tr_args("presence.group_one", &[&first])
    } else {
        tr_args("presence.group_count", &[&members.len().to_string()])
    })
}

fn local_naive(timestamp: i64) -> NaiveDateTime {
    chrono::Local
        .timestamp_opt(timestamp, 0)
        .single()
        .unwrap_or_else(chrono::Local::now)
        .naive_local()
}

// Mirrors `store::format_time_at`: today HH:MM, yesterday, weekday within a
// week, else dd/mm. `timestamp == 0` means "never".
pub(crate) fn time_label_at(d: NaiveDateTime, today: NaiveDate, timestamp: i64) -> String {
    if timestamp == 0 {
        return String::new();
    }
    match today.signed_duration_since(d.date()).num_days() {
        0 => d.format("%H:%M").to_string(),
        1 => tr("day.yesterday"),
        2..=6 => tr(match d.weekday() {
            chrono::Weekday::Mon => "day.monday",
            chrono::Weekday::Tue => "day.tuesday",
            chrono::Weekday::Wed => "day.wednesday",
            chrono::Weekday::Thu => "day.thursday",
            chrono::Weekday::Fri => "day.friday",
            chrono::Weekday::Sat => "day.saturday",
            chrono::Weekday::Sun => "day.sunday",
        }),
        _ => d.format("%d/%m").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(jid: &str, ts: i64, pinned: i64) -> ChatMeta {
        ChatMeta {
            jid: jid.into(),
            name: jid.to_uppercase(),
            timestamp: ts,
            pinned,
            ..Default::default()
        }
    }

    fn ids(list: &[&ChatMeta]) -> Vec<String> {
        sort_chats(list).iter().map(|m| m.jid.clone()).collect()
    }

    #[test]
    fn pinned_first_newest_pin_first_then_recency() {
        let (a, b, c, d) = (
            meta("a", 10, 0),
            meta("b", 5, 1),
            meta("c", 1, 2),
            meta("d", 20, 0),
        );
        assert_eq!(ids(&[&a, &b, &c, &d]), ["c", "b", "d", "a"]);
    }

    #[test]
    fn ties_break_by_jid_ascending() {
        let (x, y, z) = (meta("z", 7, 0), meta("x", 7, 0), meta("y", 7, 0));
        assert_eq!(ids(&[&x, &y, &z]), ["x", "y", "z"]);
        assert_eq!(ids(&[&z, &y, &x]), ["x", "y", "z"]);
    }

    #[test]
    fn matches_store_sorted_chats_when_no_ties() {
        let mut store = crate::store::Store::default();
        for m in [
            meta("a", 10, 0),
            meta("b", 30, 0),
            meta("c", 1, 4),
            meta("d", 2, 9),
        ] {
            store.chats.insert(m.jid.clone(), m);
        }
        let expected: Vec<String> = store.sorted_chats().iter().map(|m| m.jid.clone()).collect();
        let refs: Vec<&ChatMeta> = store.chats.values().collect();
        assert_eq!(ids(&refs), expected);
    }

    #[test]
    fn initial_and_color() {
        assert_eq!(initial_of("  ana"), "A");
        assert_eq!(initial_of(""), "?");
        assert_eq!(color_idx_of("a"), (97 % 8) as usize);
        assert!(color_idx_of("demo-helena") < 8);
    }

    #[test]
    fn mention_requires_unread_and_title_falls_back_to_id() {
        let today = NaiveDate::from_ymd_opt(2026, 1, 10).unwrap();
        let m = ChatMeta {
            jid: "5511999999999@s.whatsapp.net".into(),
            mentioned: true,
            unread: 0,
            preview: "✓ oi\nlinha".into(),
            ..Default::default()
        };
        let item = item_from_meta(&m, today);
        assert!(!item.mentioned);
        assert_eq!(item.title, "+5511999999999");
        assert_eq!(item.preview, "oi linha");
        assert_eq!(item.ticks, "✓");
        assert_eq!(item.time_label, "");
    }

    #[test]
    fn time_label_buckets() {
        let _guard = crate::i18n::LOCALE_TEST_LOCK.lock().unwrap();
        crate::i18n::set_locale(crate::i18n::Locale::En);
        let today = NaiveDate::from_ymd_opt(2026, 11, 7).unwrap(); // Saturday
        let at = |y, m, d| {
            NaiveDate::from_ymd_opt(y, m, d)
                .unwrap()
                .and_hms_opt(9, 41, 0)
                .unwrap()
        };
        assert_eq!(time_label_at(at(2026, 11, 7), today, 1), "09:41");
        assert_eq!(time_label_at(at(2026, 11, 6), today, 1), "Yesterday");
        assert_eq!(time_label_at(at(2026, 11, 2), today, 1), "Monday");
        assert_eq!(time_label_at(at(2026, 10, 20), today, 1), "20/10");
    }

    #[test]
    fn ids_json_round_trips() {
        let items = vec![
            ChatListItem {
                id: "a".into(),
                ..Default::default()
            },
            ChatListItem {
                id: "b\"".into(),
                ..Default::default()
            },
        ];
        let parsed: Vec<String> = serde_json::from_str(&chat_ids_json(&items)).unwrap();
        assert_eq!(parsed, chat_ids(&items));
    }
}
