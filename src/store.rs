// In-memory chat/message store with vault persistence. Port of
// src/store.ts on master; jids are canonical strings (device suffix
// stripped, LID resolved through the alias table).
use crate::i18n::{t, ta};
use crate::vault::Vault;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use whatsapp_rust::waproto::whatsapp as wa;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MessageKind {
    Text,
    Image,
    Audio,
    Doc,
    Video,
    // A centered notice about the chat itself (members joined, subject
    // changed, disappearing messages toggled); `text` is the sentence.
    System,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct StoredMessage {
    pub id: String,
    pub jid: String,
    pub kind: MessageKind,
    pub text: String,
    pub from_me: bool,
    pub sender: String,
    #[serde(default)]
    pub sender_jid: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub forwarded: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
    // The sender took this message back. `deleted` additionally means the
    // body was dropped; with the "apply deletions" setting off, text and
    // media survive and only this flag is set, so the reader knows what
    // happened without losing the message (see Store::mark_revoked).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub revoked: bool,
    // A read (or played) receipt for this message was already sent, so
    // "send message viewed" (opt-in) doesn't ack it twice.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read_sent: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub listened: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub played_sent: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gif: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub starred: bool,
    #[serde(default)]
    pub pinned_until: i64,
    #[serde(default)]
    pub edited: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edit_versions: Vec<EditVersion>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub receipts: HashMap<String, ParticipantReceipt>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sticker: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mentions: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mentions_me: bool,
    // The message this one replies to, as WhatsApp sends it inline.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub quote_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub quote_jid: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub quote_author: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub quote_text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_selection: Option<ReplySelection>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub link_title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub link_desc: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub link_url: String,
    pub timestamp: i64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mimetype: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub media_w: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub media_h: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub duration_sec: u32,
    // WhatsApp delivery status for own messages (2 ack, 3 delivered, 4 read).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub status: u32,
    // reactor jid -> emoji
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub reactions: HashMap<String, String>,
    // The full protobuf, kept for media download / forward / quote; stored
    // as prost bytes in base64.
    #[serde(default, with = "raw_proto", skip_serializing_if = "Option::is_none")]
    pub raw: Option<Arc<wa::Message>>,
    // Poll messages only. The secret derives every vote's key; it lives in
    // the same encrypted history row as the message. Base64, 32 bytes.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub poll_secret: String,
    // Poll messages only: voter jid -> the option hashes (hex) they picked.
    // A newer vote replaces the older one, so only the latest is kept.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub poll_votes: HashMap<String, PollVote>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReplySelection {
    pub option_index: usize,
    pub timestamp: i64,
    pub response_id: String,
}

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Debug)]
pub struct PollVote {
    pub options: Vec<String>,
    pub timestamp_ms: i64,
}

// One poll option as the bubble shows it.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct PollTally {
    pub name: String,
    pub votes: usize,
    pub voted: bool,
    // Display names, in the order the votes came in.
    pub voters: Vec<String>,
}

pub fn poll_option_hash(name: &str) -> String {
    use sha2::Digest as _;
    let digest = sha2::Sha256::digest(name.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

// Counts the stored votes per option. `me` is the key a vote of ours is
// stored under; `name_of` turns a voter jid into what the sheet shows.
pub fn tally_poll(
    options: &[String],
    votes: &HashMap<String, PollVote>,
    me: &str,
    name_of: impl Fn(&str) -> String,
) -> Vec<PollTally> {
    let mut ordered: Vec<(&String, &PollVote)> = votes.iter().collect();
    ordered.sort_by(|a, b| {
        a.1.timestamp_ms
            .cmp(&b.1.timestamp_ms)
            .then_with(|| a.0.cmp(b.0))
    });
    options
        .iter()
        .map(|name| {
            let hash = poll_option_hash(name);
            let mut tally = PollTally {
                name: name.clone(),
                ..Default::default()
            };
            for (voter, vote) in &ordered {
                if vote.options.contains(&hash) {
                    tally.votes += 1;
                    if voter.as_str() == me {
                        tally.voted = true;
                        tally.voters.push(name_of("me"));
                    } else {
                        tally.voters.push(name_of(voter));
                    }
                }
            }
            tally
        })
        .collect()
}

// Distinct people who voted for at least one option.
pub fn poll_voter_count(votes: &HashMap<String, PollVote>) -> usize {
    votes
        .values()
        .filter(|vote| !vote.options.is_empty())
        .count()
}

// The option names a vote should carry after `me` toggles `index`: single
// choice replaces the pick (or clears it when it was the pick), multi
// choice flips just that one. Out-of-range indexes change nothing.
pub fn next_poll_selection(
    options: &[String],
    current: &[String],
    index: usize,
    multi: bool,
) -> Option<Vec<String>> {
    let name = options.get(index)?;
    let picked = current.iter().any(|existing| existing == name);
    let mut next: Vec<String> = if multi {
        options
            .iter()
            .filter(|option| current.iter().any(|c| c == *option) && *option != name)
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    if !picked {
        next.push(name.clone());
    }
    if multi {
        next.sort_by_key(|option| options.iter().position(|o| o == option));
    }
    Some(next)
}

#[derive(Clone, Serialize, Deserialize)]
pub struct EditVersion {
    pub text: String,
    pub timestamp: Option<i64>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct ParticipantReceipt {
    #[serde(default)]
    pub level: u32,
    pub delivered: Option<i64>,
    pub read: Option<i64>,
    pub played: Option<i64>,
}

impl ParticipantReceipt {
    pub fn promote(&mut self, status: u32, timestamp: i64) {
        self.level = self.level.max(status);
        let time = (timestamp > 0).then_some(timestamp);
        for (enabled, slot) in [
            (status == 3, &mut self.delivered),
            (status == 4, &mut self.read),
            (status == 5, &mut self.played),
        ] {
            if enabled && let Some(time) = time {
                *slot = Some(slot.map_or(time, |old| old.min(time)));
            }
        }
    }

    pub fn status(&self) -> u32 {
        self.level.max(if self.played.is_some() {
            5
        } else if self.read.is_some() {
            4
        } else if self.delivered.is_some() {
            3
        } else {
            0
        })
    }
}

impl StoredMessage {
    pub fn record_edit(&mut self, text: String, timestamp: i64) -> bool {
        if self.deleted || self.text == text {
            return false;
        }
        let time = (timestamp > 0).then_some(timestamp);
        if self
            .edit_versions
            .iter()
            .any(|v| v.text == text && v.timestamp == time)
        {
            return false;
        }
        if self.edit_versions.is_empty() {
            self.edit_versions.push(EditVersion {
                text: self.text.clone(),
                timestamp: (!self.edited).then_some(self.timestamp),
            });
        }
        self.edit_versions.push(EditVersion {
            text,
            timestamp: time,
        });
        self.edit_versions.sort_by_key(|v| v.timestamp.unwrap_or(0));
        self.text = self.edit_versions.last().unwrap().text.clone();
        self.edited = true;
        true
    }

    pub fn is_audio(&self) -> bool {
        use whatsapp_rust::proto_helpers::MessageExt as _;
        let audio_mime = |mime: &str| {
            mime.split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .split_once('/')
                .is_some_and(|(kind, subtype)| {
                    kind.eq_ignore_ascii_case("audio") && !subtype.trim().is_empty()
                })
        };
        self.kind == MessageKind::Audio
            || (self.kind == MessageKind::Doc
                && (audio_mime(&self.mimetype)
                    || self
                        .raw
                        .as_ref()
                        .and_then(|raw| raw.get_base_message().document_message.as_option())
                        .and_then(|doc| doc.mimetype.as_deref())
                        .is_some_and(audio_mime)))
    }

    pub fn is_voice_message(&self) -> bool {
        use whatsapp_rust::proto_helpers::MessageExt as _;
        self.kind == MessageKind::Audio
            && self
                .raw
                .as_ref()
                .and_then(|raw| raw.get_base_message().audio_message.as_option())
                .and_then(|audio| audio.ptt)
                .unwrap_or(false)
    }

    pub fn audio_format(&self, source: Option<&str>) -> String {
        let filename = self.audio_filename(source);
        if let Some((_, extension)) = filename.rsplit_once('.')
            && !extension.is_empty()
            && extension.len() <= 10
            && extension.bytes().all(|byte| byte.is_ascii_alphanumeric())
        {
            return extension.to_ascii_uppercase();
        }
        match self.mimetype.split(';').next().unwrap_or_default().trim() {
            "audio/opus" => "OPUS",
            "audio/ogg" => "OGG",
            "audio/mpeg" => "MP3",
            "audio/mp4" | "audio/x-m4a" => "M4A",
            "audio/flac" | "audio/x-flac" => "FLAC",
            "audio/wav" | "audio/x-wav" => "WAV",
            "audio/aac" => "AAC",
            _ => "",
        }
        .into()
    }

    pub fn audio_filename(&self, source: Option<&str>) -> String {
        use whatsapp_rust::proto_helpers::MessageExt as _;
        let original = source
            .and_then(|path| path.rsplit(['/', '\\']).next())
            .filter(|name| !name.trim().is_empty());
        let document = self
            .raw
            .as_ref()
            .and_then(|raw| raw.get_base_message().document_message.as_option())
            .filter(|_| self.is_audio())
            .and_then(|doc| doc.file_name.as_deref())
            .filter(|name| !name.trim().is_empty());
        original
            .or(document)
            .map(clean_text)
            .unwrap_or_else(|| t("audio.fallback_name"))
    }
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

mod raw_proto {
    use super::*;
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD as B64;
    use whatsapp_rust::waproto::protobuf::Message as _;

    pub fn serialize<S: serde::Serializer>(
        value: &Option<Arc<wa::Message>>,
        ser: S,
    ) -> Result<S::Ok, S::Error> {
        match value {
            Some(msg) => ser.serialize_some(&B64.encode(msg.encode_to_vec())),
            None => ser.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: serde::Deserializer<'de>>(
        de: D,
    ) -> Result<Option<Arc<wa::Message>>, D::Error> {
        let b64: Option<String> = Option::deserialize(de)?;
        Ok(b64
            .and_then(|s| B64.decode(s).ok())
            .and_then(|bytes| wa::Message::decode(&mut bytes.as_slice()).ok())
            .map(Arc::new))
    }
}

// The level of a one-to-one message is whatever the peer reached. In a
// group the delivered/read ticks need EVERY other member: the value is the
// lowest level across the roster, and an unknown roster never goes past
// the server ack (2) so the bubble cannot turn blue early.
pub fn aggregate_status(
    group: bool,
    current: u32,
    incoming: u32,
    receipts: &HashMap<String, ParticipantReceipt>,
    others: &[String],
) -> u32 {
    if !group {
        return current.max(incoming);
    }
    if others.is_empty() {
        return current.max(incoming.min(2));
    }
    let lowest = others
        .iter()
        .map(|jid| receipts.get(jid).map_or(0, ParticipantReceipt::status))
        .min()
        .unwrap_or(0);
    // played (5) counts as read for the blue ticks
    current.max(lowest.min(5))
}

// ReceiptType-independent core of the mapping: what a receipt's kind means
// for the ticks. `None` = not a delivery state (retry, errors, ...).
pub fn ticks_for(m: &StoredMessage) -> (&'static str, bool) {
    if !m.from_me {
        return ("", false);
    }
    match m.status {
        s if s >= 4 => ("✓✓", true),
        s if s >= 3 => ("✓✓", false),
        _ => ("✓", false),
    }
}

// The reaction chip under a bubble: up to three distinct emoji, and how
// many reacted when more than one did. Kept apart so the count is drawn in
// the text font rather than the emoji one.
pub fn reaction_summary(m: &StoredMessage) -> (String, String) {
    let values: Vec<&String> = m.reactions.values().filter(|v| !v.is_empty()).collect();
    if values.is_empty() {
        return (String::new(), String::new());
    }
    let mut unique: Vec<&str> = Vec::new();
    for v in &values {
        if !unique.contains(&v.as_str()) {
            unique.push(v);
            if unique.len() == 3 {
                break;
            }
        }
    }
    let count = if values.len() > 1 {
        values.len().to_string()
    } else {
        String::new()
    };
    (unique.concat(), count)
}

#[derive(Clone, Serialize, Deserialize)]
pub struct CallEntry {
    pub id: String,
    pub jid: String, // caller (or group) jid
    pub video: bool,
    pub group: bool,
    pub status: String, // offer | outgoing | accept | reject | timeout | terminate
    pub timestamp: i64,
    // Calls placed from here. Defaulted so vaults written before calls
    // could be placed still load.
    #[serde(default)]
    pub outgoing: bool,
    #[serde(default)]
    pub seen: bool,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct ChatMeta {
    pub jid: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub preview: String,
    pub timestamp: i64,
    #[serde(default)]
    pub unread: u32,
    // An unread message mentions us.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mentioned: bool,
    // Pin timestamp; 0 = not pinned.
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub pinned: i64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,
    // Parent community jid, when this group belongs to one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub community: String,
    // This jid is the community itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_community: bool,
    // Notifications: 0 = on, -1 = muted always, otherwise muted until
    // this unix time (seconds).
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub muted: i64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub favorite: bool,
    // Disappearing-message timer in seconds; 0 = off.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub ephemeral: u32,
    // Group settings that decide whether we may write here.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub announce: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub admin: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub left: bool,
}

impl ChatMeta {
    pub fn is_muted(&self) -> bool {
        self.muted == -1 || (self.muted > 0 && self.muted > now_secs())
    }

    // Announcement groups only take messages from admins.
    pub fn can_send(&self) -> bool {
        !self.left && (!self.announce || self.admin)
    }
}

// One group participant, as the group roster lists them.
#[derive(Clone, Serialize, Deserialize)]
pub struct Member {
    pub jid: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub phone: String,
    // The name the server shows for this participant, when it sends one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub admin: bool,
}

// A WhatsApp list (label) chats can be filed under.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Label {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub color: i32,
    #[serde(default)]
    pub order: i32,
    #[serde(default)]
    pub list_type: Option<i32>,
}

impl Label {
    pub fn is_builtin_filter(&self) -> bool {
        matches!(self.list_type, Some(1..=3))
    }
}

fn is_zero_i64(n: &i64) -> bool {
    *n == 0
}

pub fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn fresh(timestamp: i64) -> bool {
    timestamp > now_secs() - 24 * 60 * 60
}

pub fn is_channel(jid: &str) -> bool {
    jid.ends_with("@newsletter")
}

pub fn is_displayable_jid(jid: &str) -> bool {
    if jid.is_empty() || jid == "status@broadcast" || jid.ends_with("@broadcast") {
        return false;
    }
    jid.ends_with("@s.whatsapp.net")
        || jid.ends_with("@g.us")
        || jid.ends_with("@lid")
        || is_channel(jid)
}

pub fn is_group(jid: &str) -> bool {
    jid.ends_with("@g.us")
}

fn local_date(timestamp: i64) -> chrono::DateTime<chrono::Local> {
    use chrono::TimeZone as _;
    chrono::Local
        .timestamp_opt(timestamp, 0)
        .single()
        .unwrap_or_else(chrono::Local::now)
}

pub fn format_time(timestamp: i64) -> String {
    if timestamp == 0 {
        return String::new();
    }
    format_time_at(
        local_date(timestamp).naive_local(),
        chrono::Local::now().date_naive(),
    )
}

fn format_time_at(d: chrono::NaiveDateTime, today: chrono::NaiveDate) -> String {
    use chrono::Datelike as _;
    match today.signed_duration_since(d.date()).num_days() {
        0 => d.format("%H:%M").to_string(),
        1 => t("day.yesterday"),
        2..=6 => t(match d.weekday() {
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

// The wall-clock time of a message, whatever day it is from: bubbles
// always carry the hour; the day comes from the separator above them.
pub fn format_clock(timestamp: i64) -> String {
    if timestamp == 0 {
        return String::new();
    }
    local_date(timestamp).format("%H:%M").to_string()
}

// Day and time together, for search results and exports.
pub fn format_stamp(timestamp: i64) -> String {
    if timestamp == 0 {
        return String::new();
    }
    local_date(timestamp).format("%d/%m/%Y %H:%M").to_string()
}

pub fn format_day(timestamp: i64) -> String {
    if timestamp == 0 {
        return String::new();
    }
    let d = local_date(timestamp).date_naive();
    let today = chrono::Local::now().date_naive();
    if d == today {
        return t("day.today");
    }
    if today.pred_opt() == Some(d) {
        return t("day.yesterday");
    }
    d.format("%d/%m/%Y").to_string()
}

// Legacy normalization for names and other fields that historically strip variation selectors.
pub fn clean_text(s: &str) -> String {
    s.chars()
        .filter(|c| !('\u{FE00}'..='\u{FE0F}').contains(c))
        .collect()
}

// A readable identity for a jid without a known name.
pub fn display_id(jid: &str) -> String {
    let user = jid.split('@').next().unwrap_or(jid);
    if jid.ends_with("@s.whatsapp.net")
        && (10..=15).contains(&user.len())
        && user.bytes().all(|b| b.is_ascii_digit())
    {
        return format!("+{user}");
    }
    user.to_string()
}

// +5538920006927 -> +55 38 92000-6927 (falls back to a plain +digits).
pub fn format_number(jid: &str) -> String {
    if jid.ends_with("@lid") {
        return String::new(); // LIDs are not phone numbers
    }
    let digits: String = jid
        .split('@')
        .next()
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        return String::new();
    }
    if digits.starts_with("55") && (digits.len() == 12 || digits.len() == 13) {
        let area = &digits[2..4];
        let rest = &digits[4..];
        let split = rest.len() - 4;
        return format!("+55 {area} {}-{}", &rest[..split], &rest[split..]);
    }
    format!("+{digits}")
}

pub fn format_duration(seconds: u32) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Draft {
    pub text: String,
    pub mentions: Vec<(String, String)>,
    pub promoted: u64,
}

#[derive(Default)]
pub struct Store {
    pub chats: HashMap<String, ChatMeta>,
    pub drafts: HashMap<String, Draft>,
    // Our own identities (phone jid and lid).
    pub self_jids: HashSet<String>,
    pub messages: HashMap<String, Vec<StoredMessage>>,
    // Address-book names.
    pub contacts: HashMap<String, String>,
    // Names announced in messages.
    pub push_names: HashMap<String, String>,
    // Verified business names (official accounts), used after push names.
    pub verified_names: HashMap<String, String>,
    // @lid jid -> phone-number jid.
    pub aliases: HashMap<String, String>,
    // Stars can arrive before the message does.
    pub starred_ids: HashSet<String>,
    // Jids known from the address book.
    pub saved_contacts: HashSet<String>,
    pub deleted_jids: HashSet<String>,
    pub calls: Vec<CallEntry>,
    // Author jid -> updates (status@broadcast, 24h lifetime).
    pub statuses: HashMap<String, Vec<StoredMessage>>,
    pub dirty_jids: HashSet<String>,
    // Chats whose message list has been read from the vault this run.
    // Cold chats keep only their ChatMeta in RAM; bodies load on demand.
    pub hydrated: HashSet<String>,
    pub calls_dirty: bool,
    pub starred_dirty: bool,
    pub statuses_dirty: bool,
    // Group jid -> roster, from the last metadata fetch.
    pub members: HashMap<String, Vec<Member>>,
    pub members_dirty: bool,
    // WhatsApp lists: label id -> label, and label id -> chats filed there.
    pub labels: HashMap<String, Label>,
    pub label_chats: HashMap<String, HashSet<String>>,
    pub labels_dirty: bool,
    pub search: crate::search::SearchIndex,
    pending_removals: HashSet<(String, String)>,
    pending_merges: Vec<(String, String)>,
    // Chats whose search rows have to be rebuilt. Reading a whole chat back
    // takes seconds, so the bridge does it a slice at a time.
    pub reindex: Vec<String>,
    older_cursors: HashMap<String, (i64, String)>,
    older_exhausted: HashSet<String>,
}

// What a chat loads when it opens: a screenful and some to spare, so
// scrolling does not show the gap. More comes as the top gets close.
const FIRST_PAGE: usize = 30;
const OLDER_PAGE: usize = 50;

impl Store {
    // Resolves a jid through the LID->PN alias table.
    pub fn canon<'a>(&'a self, jid: &'a str) -> &'a str {
        self.aliases.get(jid).map(String::as_str).unwrap_or(jid)
    }

    pub fn canon_owned(&self, jid: &str) -> String {
        self.canon(jid).to_string()
    }

    // Learns that `lid` and `pn` are the same contact; merges duplicates.
    pub fn learn_alias(&mut self, lid: &str, pn: &str) -> bool {
        if lid == pn || self.aliases.get(lid).map(String::as_str) == Some(pn) {
            return false;
        }
        self.aliases.insert(lid.to_string(), pn.to_string());
        self.merge_jid(lid, pn);
        true
    }

    fn merge_jid(&mut self, from: &str, into: &str) {
        if from == into {
            return;
        }
        self.pending_merges
            .push((from.to_string(), into.to_string()));
        self.older_cursors.remove(into);
        self.older_exhausted.remove(into);
        if let Some(src) = self.drafts.remove(from)
            && self.drafts.get(into).is_none_or(|dst| {
                (!src.text.trim().is_empty(), src.promoted)
                    > (!dst.text.trim().is_empty(), dst.promoted)
            })
        {
            self.drafts.insert(into.to_string(), src);
        }
        if let Some(src) = self.chats.remove(from) {
            let dst = self.chats.get(into);
            let merged = ChatMeta {
                jid: into.to_string(),
                name: dst
                    .filter(|d| !d.name.is_empty())
                    .map(|d| d.name.clone())
                    .unwrap_or_else(|| src.name.clone()),
                preview: if dst.map(|d| d.timestamp).unwrap_or(0) >= src.timestamp {
                    dst.map(|d| d.preview.clone())
                        .unwrap_or_else(|| src.preview.clone())
                } else {
                    src.preview.clone()
                },
                timestamp: src.timestamp.max(dst.map(|d| d.timestamp).unwrap_or(0)),
                unread: src.unread + dst.map(|d| d.unread).unwrap_or(0),
                mentioned: src.mentioned || dst.map(|d| d.mentioned).unwrap_or(false),
                pinned: src.pinned.max(dst.map(|d| d.pinned).unwrap_or(0)),
                archived: src.archived || dst.map(|d| d.archived).unwrap_or(false),
                community: dst
                    .map(|d| d.community.clone())
                    .unwrap_or_else(|| src.community.clone()),
                is_community: src.is_community || dst.map(|d| d.is_community).unwrap_or(false),
                muted: dst
                    .map(|d| d.muted)
                    .filter(|m| *m != 0)
                    .unwrap_or(src.muted),
                favorite: src.favorite || dst.map(|d| d.favorite).unwrap_or(false),
                ephemeral: dst
                    .map(|d| d.ephemeral)
                    .filter(|e| *e != 0)
                    .unwrap_or(src.ephemeral),
                announce: src.announce || dst.map(|d| d.announce).unwrap_or(false),
                admin: src.admin || dst.map(|d| d.admin).unwrap_or(false),
                left: src.left && dst.map(|d| d.left).unwrap_or(true),
            };
            self.chats.insert(into.to_string(), merged);
        }
        for set in self.label_chats.values_mut() {
            if set.remove(from) {
                set.insert(into.to_string());
                self.labels_dirty = true;
            }
        }
        self.search.remove_chat(from);
        self.pending_removals = self
            .pending_removals
            .drain()
            .map(|(jid, id)| (if jid == from { into.to_string() } else { jid }, id))
            .collect();
        if let Some(mut src_msgs) = self.messages.remove(from) {
            for m in &mut src_msgs {
                m.jid = into.to_string();
            }
            self.merge_page(into, src_msgs);
            self.dirty_jids.insert(into.to_string());
            self.dirty_jids.remove(from);
        }
        if let Some(name) = self.contacts.get(from).cloned()
            && (!self.contacts.contains_key(into)
                || (self.saved_contacts.contains(from) && !self.saved_contacts.contains(into)))
        {
            self.contacts.insert(into.to_string(), name);
        }
        if let Some(push) = self.push_names.get(from).cloned()
            && !self.push_names.contains_key(into)
        {
            self.push_names.insert(into.to_string(), push);
        }
        if let Some(verified) = self.verified_names.get(from).cloned()
            && !self.verified_names.contains_key(into)
        {
            self.verified_names.insert(into.to_string(), verified);
        }
        if self.saved_contacts.remove(from) {
            self.saved_contacts.insert(into.to_string());
        }
    }

    // The list, header and pickers show our own conversation as "Name (You)".
    pub fn chat_name(&self, jid: &str) -> String {
        let name = self.known_name(jid);
        if self.self_jids.contains(jid) || self.self_jids.contains(self.canon(jid)) {
            format!("{name} ({})", crate::i18n::t("reactions.you"))
        } else {
            name
        }
    }

    // A name from the address book, tied to both ids the phone knows for that
    // person: a conversation may be filed under either one.
    pub fn save_contact(&mut self, jid: &str, name: &str, lid: Option<&str>, pn: Option<&str>) {
        let jid = normalize_jid(jid);
        let pn = pn
            .map(normalize_jid)
            .filter(|p| p.ends_with("@s.whatsapp.net"));
        let lid = lid.map(normalize_jid).filter(|l| l.ends_with("@lid"));
        let pn = pn.or_else(|| jid.ends_with("@s.whatsapp.net").then(|| jid.clone()));
        let lid = lid.or_else(|| jid.ends_with("@lid").then(|| jid.clone()));
        if let (Some(lid), Some(pn)) = (lid, pn) {
            self.learn_alias(&lid, &pn);
        }
        self.upsert_contact(&jid, Some(name), None);
    }

    // Phone-number lids still waiting to be matched to a number.
    pub fn unmatched_lids(&self) -> Vec<String> {
        // Saved contacts too: one saved under its lid is invisible to a
        // conversation filed under the number.
        let mut lids: Vec<String> = self
            .chats
            .keys()
            .chain(self.saved_contacts.iter())
            .filter(|jid| jid.ends_with("@lid") && self.canon(jid) == jid.as_str())
            .cloned()
            .collect();
        lids.sort();
        lids.dedup();
        lids
    }

    // Group senders and quoted authors of a loaded chat that are known only
    // by their lid, so their saved name cannot be found yet.
    pub fn unmatched_authors(&self, jid: &str) -> Vec<String> {
        let mut lids: Vec<String> = self
            .messages_for(jid)
            .iter()
            .flat_map(|m| [&m.sender_jid, &m.quote_author])
            .map(|author| normalize_jid(author))
            .filter(|jid| jid.ends_with("@lid") && self.canon(jid) == jid.as_str())
            .collect();
        lids.sort();
        lids.dedup();
        lids
    }

    fn known_name(&self, jid: &str) -> String {
        // Names are stored under the canonical jid; rows written before an
        // alias was learned may still sit under the raw one.
        let canon = self.canon(jid);
        let keys = [canon, jid];
        for key in keys {
            if let Some(contact) = self.contacts.get(key) {
                return clean_text(contact);
            }
        }
        for key in keys {
            if let Some(meta) = self.chats.get(key)
                && !meta.name.is_empty()
            {
                return clean_text(&meta.name);
            }
        }
        for key in keys {
            if let Some(push) = self.push_names.get(key) {
                return clean_text(push);
            }
        }
        for key in keys {
            if let Some(verified) = self.verified_names.get(key) {
                return clean_text(verified);
            }
        }
        display_id(canon)
    }

    // Records a business name the server verified for `jid`. It only fills
    // the gap below saved contacts and push names; see `chat_name`.
    pub fn record_verified_name(&mut self, jid: &str, name: &str) {
        let name = clean_text(name);
        if name.trim().is_empty() {
            return;
        }
        let jid = self.canon_owned(jid);
        self.verified_names.insert(jid, name);
    }

    // Turns "@5511999999999" into "@Name" wherever we know who it is, so
    // previews and notifications read like the conversation does.
    pub fn named_mentions(&self, text: &str) -> String {
        if !text.contains('@') {
            return text.to_string();
        }
        let mut out = String::with_capacity(text.len());
        let bytes = text.as_bytes();
        let mut i = 0;
        while i < text.len() {
            if bytes[i] == b'@' {
                let digits_end = text[i + 1..]
                    .find(|c: char| !c.is_ascii_digit())
                    .map(|off| i + 1 + off)
                    .unwrap_or(text.len());
                let num = &text[i + 1..digits_end];
                if (5..=20).contains(&num.len()) {
                    let mut replaced = false;
                    for form in [format!("{num}@s.whatsapp.net"), format!("{num}@lid")] {
                        let jid = self.canon(&form);
                        let name = self
                            .contacts
                            .get(jid)
                            .or_else(|| {
                                self.chats
                                    .get(jid)
                                    .filter(|c| !c.name.is_empty())
                                    .map(|c| &c.name)
                            })
                            .or_else(|| self.push_names.get(jid))
                            .or_else(|| self.verified_names.get(jid));
                        if let Some(name) = name {
                            out.push('@');
                            out.push_str(&clean_text(name));
                            replaced = true;
                            break;
                        }
                    }
                    if !replaced {
                        out.push_str(&text[i..digits_end]);
                    }
                    i = digits_end;
                    continue;
                }
            }
            let ch = text[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
        out
    }

    // Records our own jids so mentions can be matched against them.
    pub fn set_self(&mut self, ids: &[&str]) {
        for id in ids {
            if id.is_empty() {
                continue;
            }
            let jid = normalize_jid(id);
            let canon = self.canon_owned(&jid);
            self.self_jids.insert(jid);
            self.self_jids.insert(canon);
        }
    }

    pub fn sorted_chats(&self) -> Vec<&ChatMeta> {
        let mut list: Vec<&ChatMeta> = self.chats.values().collect();
        list.sort_by(|a, b| {
            let (pa, pb) = (a.pinned, b.pinned);
            if (pa > 0) != (pb > 0) {
                return if pa > 0 {
                    std::cmp::Ordering::Less
                } else {
                    std::cmp::Ordering::Greater
                };
            }
            if pa > 0 {
                return pb.cmp(&pa);
            }
            let promotion = |chat: &ChatMeta| {
                self.drafts
                    .get(&chat.jid)
                    .filter(|draft| !draft.text.trim().is_empty())
                    .map(|draft| draft.promoted)
                    .unwrap_or(0)
            };
            promotion(b)
                .cmp(&promotion(a))
                .then_with(|| b.timestamp.cmp(&a.timestamp))
        });
        list
    }

    pub fn upsert_contact(&mut self, jid: &str, name: Option<&str>, notify: Option<&str>) {
        let jid = self.canon_owned(&normalize_jid(jid));
        if jid.is_empty() {
            return;
        }
        if let Some(name) = name.filter(|n| !n.is_empty()) {
            self.contacts.insert(jid.clone(), name.to_string());
            self.saved_contacts.insert(jid);
        } else if let Some(notify) = notify.filter(|n| !n.is_empty()) {
            self.push_names.insert(jid, notify.to_string());
        }
    }

    // Mute state synced from the phone. Creates the chat entry when the
    // mute arrives before the conversation does.
    pub fn set_muted(&mut self, jid: &str, muted: i64) {
        let jid = self.canon_owned(&normalize_jid(jid));
        if !is_displayable_jid(&jid) {
            return;
        }
        let mut meta = self.chats.get(&jid).cloned().unwrap_or_default();
        meta.jid = jid.clone();
        meta.muted = muted;
        self.chats.insert(jid, meta);
    }

    // A jid counts as saved when the address book knows it, or when the
    // phone gave its DM a name (which it only does for saved contacts).
    pub fn is_saved(&self, jid: &str) -> bool {
        let jid = self.canon(jid);
        if self.saved_contacts.contains(jid) {
            return true;
        }
        self.chats
            .get(jid)
            .map(|c| !c.name.is_empty() && jid.ends_with("@s.whatsapp.net"))
            .unwrap_or(false)
    }

    // Chat metadata from history sync / typed updates. `pinned` and
    // `archived` as None mean "unchanged".
    pub fn upsert_chat(
        &mut self,
        jid: &str,
        name: Option<&str>,
        timestamp: i64,
        unread: Option<u32>,
        pinned: Option<i64>,
        archived: Option<bool>,
    ) {
        let jid = self.canon_owned(&normalize_jid(jid));
        if !is_displayable_jid(&jid) {
            return;
        }
        let mut meta = self.chats.get(&jid).cloned().unwrap_or_default();
        meta.jid = jid.clone();
        if let Some(name) = name.filter(|n| !n.is_empty()) {
            meta.name = name.to_string();
        }
        meta.timestamp = timestamp.max(meta.timestamp);
        if let Some(unread) = unread {
            meta.unread = unread;
        }
        if let Some(pinned) = pinned {
            meta.pinned = pinned;
        }
        if let Some(archived) = archived {
            meta.archived = archived;
        }
        self.chats.insert(jid, meta);
    }

    // Group subjects / contact names discovered outside the chat events.
    pub fn set_name(&mut self, jid: &str, name: &str) {
        let jid = self.canon_owned(jid);
        if let Some(existing) = self.chats.get_mut(&jid) {
            existing.name = name.to_string();
        } else {
            self.contacts.insert(jid, name.to_string());
        }
    }

    // Returns true if the message was newly added (false = duplicate).
    pub fn add_message(&mut self, mut stored: StoredMessage) -> bool {
        if self
            .pending_removals
            .contains(&(self.canon_owned(&stored.jid), stored.id.clone()))
        {
            return false;
        }
        let list = self.messages.entry(stored.jid.clone()).or_default();
        if list.iter().any(|m| m.id == stored.id) {
            return false;
        }
        // A star may have synced before this message was backfilled.
        if self.starred_ids.contains(&stored.id) {
            stored.starred = true;
        }
        let jid = stored.jid.clone();
        let timestamp = stored.timestamp;
        let preview_msg = stored.clone();
        list.push(stored);
        list.sort_by_key(|m| m.timestamp);
        self.dirty_jids.insert(jid.clone());
        self.reconcile_reply_selections(&jid);

        let existing = self.chats.get(&jid);
        if existing.map(|e| timestamp >= e.timestamp).unwrap_or(true) {
            let preview = compute_preview(&preview_msg, self);
            let mut meta = self.chats.get(&jid).cloned().unwrap_or_default();
            meta.jid = jid.clone();
            meta.preview = preview;
            meta.timestamp = timestamp.max(meta.timestamp);
            self.chats.insert(jid.clone(), meta);
        }
        if preview_msg.kind != MessageKind::System
            && !preview_msg.from_me
            && !preview_msg.sender.is_empty()
            && (jid.ends_with("@s.whatsapp.net") || jid.ends_with("@lid"))
        {
            self.push_names.insert(jid, preview_msg.sender);
        }
        true
    }

    // Drops a chat's messages from RAM, the index and (via deleted_jids)
    // the vault, keeping the chat itself in the list.
    pub fn clear_messages(&mut self, jid: &str) {
        let canonical = self.canon_owned(jid);
        let jid = canonical.as_str();
        self.older_cursors.remove(jid);
        self.older_exhausted.remove(jid);
        self.pending_removals.retain(|(chat, _)| chat != jid);
        self.messages.remove(jid);
        self.hydrated.remove(jid);
        self.dirty_jids.remove(jid);
        self.deleted_jids.insert(jid.to_string());
        for (from, into) in &self.pending_merges {
            if into == jid {
                self.deleted_jids.insert(from.clone());
            }
        }
        self.search.remove_chat(jid);
        if let Some(meta) = self.chats.get_mut(jid) {
            meta.preview = String::new();
        }
    }

    // Mirrors a "delete chat" or "clear chat" done on another device. It
    // covers the messages up to `cutoff` (unix seconds; None = all of them).
    // WhatsApp replays these on every full app-state sync, so a chat that
    // was deleted long ago and has had new messages since keeps what came
    // after the cutoff, as it does on the phone. Returns whether the chat
    // itself is gone.
    pub fn apply_remote_clear(
        &mut self,
        vault: Option<&Vault>,
        jid: &str,
        cutoff: Option<i64>,
        delete: bool,
    ) -> bool {
        let jid = self.canon_owned(jid);
        let Some(cutoff) = cutoff else {
            if delete {
                self.delete_chat(&jid);
                return true;
            }
            self.clear_messages(&jid);
            return false;
        };
        // The replay can land before the chat (or its LID alias) is known:
        // only the covered range goes, nothing that arrives later.
        let newer = self
            .chats
            .get(&jid)
            .is_some_and(|meta| meta.timestamp > cutoff);
        if !newer && self.chats.contains_key(&jid) {
            if delete {
                self.delete_chat(&jid);
                return true;
            }
            self.clear_messages(&jid);
            return false;
        }
        // The vault first: pruning RAM alone would let the rows come back
        // on the next hydration.
        if let Some(vault) = vault {
            if let Err(e) = self
                .flush_history(vault)
                .and_then(|()| vault.history_prune(&jid, cutoff))
            {
                eprintln!("[store] prune {jid} failed: {e}");
                return false;
            }
            self.search.remove_chat(&jid);
            self.reindex.push(jid.clone());
        }
        if let Some(list) = self.messages.get_mut(&jid) {
            let gone: Vec<String> = list
                .iter()
                .filter(|m| m.timestamp <= cutoff)
                .map(|m| m.id.clone())
                .collect();
            list.retain(|m| m.timestamp > cutoff);
            for id in &gone {
                self.search.remove(&jid, id);
            }
        }
        let newest = match vault {
            Some(vault) => self
                .recent_messages(vault, &jid, 1)
                .ok()
                .and_then(|list| list.into_iter().next()),
            None => self
                .messages_for(&jid)
                .iter()
                .max_by_key(|m| m.timestamp)
                .cloned(),
        };
        let preview = newest.as_ref().map(|m| compute_preview(m, self));
        if let Some(meta) = self.chats.get_mut(&jid) {
            meta.preview = preview.unwrap_or_default();
        }
        false
    }

    // Removes a chat entirely (WhatsApp's "delete chat").
    pub fn delete_chat(&mut self, jid: &str) {
        let canonical = self.canon_owned(jid);
        let jid = canonical.as_str();
        self.clear_messages(jid);
        self.chats.remove(jid);
        self.drafts.remove(jid);
        for set in self.label_chats.values_mut() {
            set.remove(jid);
        }
    }

    pub fn sorted_labels(&self) -> Vec<&Label> {
        let mut out: Vec<&Label> = self.labels.values().collect();
        out.sort_by(|a, b| a.order.cmp(&b.order).then(a.name.cmp(&b.name)));
        out
    }

    pub fn set_label_chat(&mut self, label_id: &str, jid: &str, on: bool) -> bool {
        let set = self.label_chats.entry(label_id.to_string()).or_default();
        let changed = if on {
            set.insert(jid.to_string())
        } else {
            set.remove(jid)
        };
        if changed {
            self.labels_dirty = true;
        }
        changed
    }

    pub fn upsert_label(&mut self, label: Label) {
        self.labels.insert(label.id.clone(), label);
        self.labels_dirty = true;
    }

    pub fn remove_label(&mut self, id: &str) {
        self.labels.remove(id);
        self.label_chats.remove(id);
        self.labels_dirty = true;
    }

    // A fresh label id: WhatsApp numbers them, skipping the predefined
    // ones (below 5) it keeps for itself.
    pub fn next_label_id(&self) -> String {
        let max = self
            .labels
            .keys()
            .filter_map(|k| k.parse::<i64>().ok())
            .max()
            .unwrap_or(4);
        (max.max(4) + 1).to_string()
    }

    pub fn set_members(&mut self, jid: &str, members: Vec<Member>) {
        self.members.insert(jid.to_string(), members);
        self.members_dirty = true;
    }

    pub fn members_of(&self, jid: &str) -> &[Member] {
        self.members.get(jid).map(Vec::as_slice).unwrap_or(&[])
    }

    // Applies a roster change from a group notification. Returns whether
    // the roster is known at all (a fresh fetch fixes an unknown one).
    pub fn patch_members(&mut self, jid: &str, jids: &[String], action: &str) -> bool {
        let Some(list) = self.members.get_mut(jid) else {
            return false;
        };
        for who in jids {
            match action {
                "add" => {
                    if !list.iter().any(|m| m.jid == *who) {
                        list.push(Member {
                            jid: who.clone(),
                            phone: String::new(),
                            name: String::new(),
                            admin: false,
                        });
                    }
                }
                "remove" => list.retain(|m| m.jid != *who),
                "promote" | "demote" => {
                    if let Some(m) = list.iter_mut().find(|m| m.jid == *who) {
                        m.admin = action == "promote";
                    }
                }
                _ => {}
            }
        }
        self.members_dirty = true;
        true
    }

    // Whether one of our identities is an admin of this group.
    pub fn self_is_admin(&self, jid: &str) -> bool {
        self.members_of(jid).iter().any(|m| {
            m.admin
                && (self.self_jids.contains(&m.jid)
                    || self.self_jids.contains(self.canon(&m.jid))
                    || (!m.phone.is_empty() && self.self_jids.contains(&m.phone)))
        })
    }

    pub fn messages_for(&self, jid: &str) -> &[StoredMessage] {
        self.messages.get(jid).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn recent_messages(
        &self,
        vault: &Vault,
        jid: &str,
        count: usize,
    ) -> Result<Vec<StoredMessage>, String> {
        if count == 0 {
            return Ok(Vec::new());
        }
        let jid = self.canon_owned(jid);
        let mut by_id = HashMap::new();
        if !self.deleted_jids.contains(&jid) {
            let mut cursor: Option<(i64, String)> = None;
            while by_id.len() < count {
                let page = vault.history_page(
                    &jid,
                    cursor.as_ref().map(|(ts, id)| (*ts, id.as_str())),
                    count.min(100),
                )?;
                let Some(first) = page.first() else {
                    break;
                };
                cursor = Some((first.timestamp, first.id.clone()));
                for message in page {
                    if !self
                        .pending_removals
                        .contains(&(jid.clone(), message.id.clone()))
                    {
                        by_id.insert(message.id.clone(), message);
                    }
                }
            }
        }
        for message in self.messages_for(&jid) {
            if !self
                .pending_removals
                .contains(&(jid.clone(), message.id.clone()))
            {
                by_id.insert(message.id.clone(), message.clone());
            }
        }
        let mut list: Vec<StoredMessage> = by_id.into_values().collect();
        list.sort_by(|a, b| (a.timestamp, &a.id).cmp(&(b.timestamp, &b.id)));
        let skip = list.len().saturating_sub(count);
        Ok(list.split_off(skip))
    }

    // Loads a chat's message list from the vault, merging with whatever
    // arrived over the socket while the chat was cold.
    pub fn hydrate(&mut self, vault: &Vault, jid: &str) {
        let jid = self.canon_owned(jid);
        if self.hydrated.contains(&jid) {
            return;
        }
        if let Err(e) = self.flush_history(vault) {
            eprintln!("[store] hydrate {jid} failed: {e}");
            return;
        }
        // Enough to reach the oldest unread one, within reason.
        let unread = self.chats.get(&jid).map_or(0, |meta| meta.unread) as usize;
        let first_page = (unread + 10).clamp(FIRST_PAGE, 100);
        let disk = match vault.history_page(&jid, None, first_page) {
            Ok(disk) => disk,
            Err(e) => {
                eprintln!("[store] hydrate {jid} failed: {e}");
                return;
            }
        };
        if let Some(first) = disk.first() {
            self.older_cursors
                .insert(jid.clone(), (first.timestamp, first.id.clone()));
        }
        if disk.len() < first_page {
            self.older_exhausted.insert(jid.clone());
        }
        self.messages.remove(&jid);
        self.merge_page(&jid, disk);
        self.hydrated.insert(jid.clone());
        self.refresh_audio_preview(&jid);
    }

    fn merge_page(&mut self, jid: &str, disk: Vec<StoredMessage>) -> bool {
        let live = self.messages.entry(jid.to_string()).or_default();
        let removals = &self.pending_removals;
        live.retain(|m| !removals.contains(&(jid.to_string(), m.id.clone())));
        let known: HashSet<String> = live.iter().map(|m| m.id.clone()).collect();
        let before = live.len();
        live.extend(disk.into_iter().filter(|m| {
            !known.contains(&m.id) && !removals.contains(&(jid.to_string(), m.id.clone()))
        }));
        live.sort_by(|a, b| (a.timestamp, &a.id).cmp(&(b.timestamp, &b.id)));
        let added = live.len() > before;
        self.reconcile_reply_selections(jid);
        added
    }

    fn reconcile_reply_selections(&mut self, jid: &str) {
        let Some(messages) = self.messages.get(jid) else {
            return;
        };
        let originals: HashMap<&str, usize> = messages
            .iter()
            .enumerate()
            .map(|(index, message)| (message.id.as_str(), index))
            .collect();
        let mut selections: HashMap<usize, ReplySelection> = HashMap::new();
        for response in messages
            .iter()
            .filter(|message| message.from_me && !message.deleted && !message.revoked)
        {
            let Some(&index) = originals.get(response.quote_id.as_str()) else {
                continue;
            };
            let original = &messages[index];
            let Some(option_index) = crate::wa_map::reply_selection(original, response) else {
                continue;
            };
            let current = selections.get(&index).or(original.reply_selection.as_ref());
            if current.is_some_and(|selection| {
                (selection.timestamp, selection.response_id.as_str())
                    >= (response.timestamp, response.id.as_str())
            }) {
                continue;
            }
            selections.insert(
                index,
                ReplySelection {
                    option_index,
                    timestamp: response.timestamp,
                    response_id: response.id.clone(),
                },
            );
        }
        if selections.is_empty() {
            return;
        }
        let messages = self.messages.get_mut(jid).unwrap();
        for (index, selection) in selections {
            messages[index].reply_selection = Some(selection);
        }
        self.dirty_jids.insert(jid.to_string());
    }

    pub fn load_older(&mut self, vault: &Vault, jid: &str) -> bool {
        let jid = self.canon_owned(jid);
        self.hydrate(vault, &jid);
        if !self.hydrated.contains(&jid) || self.older_exhausted.contains(&jid) {
            return false;
        }
        if let Err(e) = self.flush_history(vault) {
            eprintln!("[store] load_older {jid} failed: {e}");
            return false;
        }
        let cursor = self
            .older_cursors
            .get(&jid)
            .map(|(ts, id)| (*ts, id.as_str()));
        let page = match vault.history_page(&jid, cursor, OLDER_PAGE) {
            Ok(page) => page,
            Err(e) => {
                eprintln!("[store] load_older {jid} failed: {e}");
                return false;
            }
        };
        if let Some(first) = page.first() {
            self.older_cursors
                .insert(jid.clone(), (first.timestamp, first.id.clone()));
        }
        if page.len() < OLDER_PAGE {
            self.older_exhausted.insert(jid.clone());
        }
        let found = !page.is_empty();
        self.merge_page(&jid, page);
        found
    }

    // For the few readers that need more than a screenful.
    pub fn hydrate_at_least(&mut self, vault: &Vault, jid: &str, count: usize) {
        self.hydrate(vault, jid);
        while self.messages_for(jid).len() < count && self.load_older(vault, jid) {}
    }

    pub fn hydrate_id(&mut self, vault: &Vault, jid: &str, id: &str) -> bool {
        let jid = self.canon_owned(jid);
        if self
            .pending_removals
            .contains(&(jid.clone(), id.to_string()))
        {
            return false;
        }
        if self.messages_for(&jid).iter().any(|m| m.id == id) {
            return true;
        }
        // A message that is not in RAM was either never seen or already
        // flushed, so the vault is current unless a clear or a merge is
        // still queued. Flushing on every call turned a history sync into
        // one transaction plus one index rewrite per message.
        if (!self.deleted_jids.is_empty() || !self.pending_merges.is_empty())
            && self.flush_history(vault).is_err()
        {
            return false;
        }
        let Ok(Some(message)) = vault.history_id(&jid, id) else {
            return false;
        };
        self.merge_page(&jid, vec![message]);
        true
    }

    pub fn load_around(&mut self, vault: &Vault, jid: &str, id: &str) -> bool {
        let jid = self.canon_owned(jid);
        if let Err(e) = self.flush_history(vault) {
            eprintln!("[store] load_around {jid} failed: {e}");
            return false;
        }
        self.hydrate(vault, &jid);
        if !self.hydrate_id(vault, &jid, id) {
            return false;
        }
        let Some(target) = self.messages_for(&jid).iter().find(|m| m.id == id) else {
            return false;
        };
        let mut page = match vault.history_page(&jid, Some((target.timestamp, &target.id)), 50) {
            Ok(page) => page,
            Err(e) => {
                eprintln!("[store] load_around {jid} failed: {e}");
                return false;
            }
        };
        let after = match vault.history_after(&jid, target.timestamp, &target.id, 50) {
            Ok(after) => after,
            Err(e) => {
                eprintln!("[store] load_around {jid} failed: {e}");
                return false;
            }
        };
        page.extend(after);
        self.merge_page(&jid, page);
        true
    }

    // Drops a hydrated chat back to metadata-only. Dirty chats stay: their
    // unsaved messages would be lost.
    pub fn evict(&mut self, jid: &str) {
        let jid = self.canon_owned(jid);
        if self.dirty_jids.contains(&jid) || !self.pending_merges.is_empty() {
            return;
        }
        self.messages.remove(&jid);
        self.hydrated.remove(&jid);
        self.older_cursors.remove(&jid);
        self.older_exhausted.remove(&jid);
    }

    // Records a call event; returns true when it is new or changed.
    #[allow(clippy::too_many_arguments)] // one call record, three call sites; a params struct adds noise
    pub fn upsert_call(
        &mut self,
        id: &str,
        from: &str,
        status: &str,
        video: bool,
        group: bool,
        timestamp: i64,
        outgoing: bool,
    ) -> Option<CallEntry> {
        let jid = self.canon_owned(&normalize_jid(from));
        if let Some(existing) = self.calls.iter_mut().find(|c| c.id == id) {
            if existing.status == status {
                return None;
            }
            existing.status = status.to_string();
            self.calls_dirty = true;
            return Some(existing.clone());
        }
        let entry = CallEntry {
            id: id.to_string(),
            jid,
            video,
            group,
            status: status.to_string(),
            timestamp: if timestamp > 0 { timestamp } else { now_secs() },
            outgoing,
            seen: outgoing,
        };
        self.calls.insert(0, entry.clone());
        self.calls.truncate(100);
        self.calls_dirty = true;
        Some(entry)
    }

    pub fn add_status(&mut self, mut entry: StoredMessage) -> bool {
        if !fresh(entry.timestamp) {
            return false;
        }
        let author = entry.jid.clone();
        entry.sender_jid = author.clone();
        let list = self.statuses.entry(author).or_default();
        if list.iter().any(|m| m.id == entry.id) {
            return false;
        }
        list.push(entry);
        list.sort_by_key(|m| m.timestamp);
        self.statuses_dirty = true;
        true
    }

    pub fn prune_statuses(&mut self) {
        self.statuses.retain(|_, list| {
            list.retain(|m| fresh(m.timestamp));
            !list.is_empty()
        });
    }

    pub fn sidebar_unread_counts(&self) -> (i32, i32, i32) {
        let (mut chats, mut channels, mut communities) = (0i32, 0i32, 0i32);
        for chat in self.chats.values() {
            let unread = i32::from(chat.unread > 0);
            if is_channel(&chat.jid) {
                channels = channels.saturating_add(unread);
            } else {
                if !chat.is_community {
                    chats = chats.saturating_add(unread);
                }
                if chat.is_community || !chat.community.is_empty() {
                    communities = communities.saturating_add(unread);
                }
            }
        }
        (chats, channels, communities)
    }

    pub fn unseen_calls(&self) -> i32 {
        self.calls
            .iter()
            .filter(|call| !call.outgoing && !call.seen && call.status == "timeout")
            .count()
            .min(i32::MAX as usize) as i32
    }

    pub fn mark_calls_seen(&mut self) {
        for call in &mut self.calls {
            if !call.seen && call.status == "timeout" {
                call.seen = true;
                self.calls_dirty = true;
            }
        }
    }

    pub fn status_authors(&mut self) -> Vec<(String, StoredMessage, usize)> {
        self.prune_statuses();
        let mut out: Vec<(String, StoredMessage, usize)> = self
            .statuses
            .iter()
            .filter_map(|(jid, list)| {
                list.last()
                    .map(|latest| (jid.clone(), latest.clone(), list.len()))
            })
            .collect();
        out.sort_by_key(|entry| std::cmp::Reverse(entry.1.timestamp));
        out
    }

    // The oldest stored message that still has its raw protobuf (needed as
    // the anchor for on-demand history fetches).
    pub fn oldest_message(&self) -> Option<&StoredMessage> {
        self.messages
            .values()
            .flatten()
            .filter(|m| m.timestamp > 0 && m.raw.is_some())
            .min_by_key(|m| m.timestamp)
    }

    // Stickers the user actually sent, newest first, deduped by content.
    pub fn recent_stickers(&self, limit: usize) -> Vec<&StoredMessage> {
        self.dedupe_stickers(|m| m.from_me, limit)
    }

    // Stickers starred on the phone; starring syncs through app state.
    pub fn starred_stickers(&self, limit: usize) -> Vec<&StoredMessage> {
        self.dedupe_stickers(|m| m.starred, limit)
    }

    fn dedupe_stickers(
        &self,
        keep: impl Fn(&StoredMessage) -> bool,
        limit: usize,
    ) -> Vec<&StoredMessage> {
        let mut items: Vec<&StoredMessage> = self
            .messages
            .values()
            .flatten()
            .filter(|m| m.sticker && keep(m))
            .collect();
        items.sort_by_key(|m| std::cmp::Reverse(m.timestamp));
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for m in items {
            let key = m
                .raw
                .as_ref()
                .and_then(|r| r.sticker_message.as_option())
                .and_then(|s| s.file_sha256.clone())
                .map(|sha| {
                    use base64::Engine as _;
                    base64::engine::general_purpose::STANDARD.encode(sha)
                })
                .unwrap_or_else(|| m.id.clone());
            if seen.insert(key) {
                out.push(m);
                if out.len() >= limit {
                    break;
                }
            }
        }
        out
    }

    // Stores `voter`'s latest vote for a poll. Older votes (by sender
    // timestamp) never overwrite newer ones, so a replayed or reordered
    // stanza cannot resurrect a pick the voter already changed.
    pub fn apply_poll_vote(
        &mut self,
        jid: &str,
        poll_id: &str,
        voter: &str,
        options: Vec<String>,
        timestamp_ms: i64,
    ) -> bool {
        let Some(m) = self
            .messages
            .get_mut(jid)
            .and_then(|l| l.iter_mut().find(|x| x.id == poll_id))
        else {
            return false;
        };
        if let Some(existing) = m.poll_votes.get(voter)
            && existing.timestamp_ms >= timestamp_ms
        {
            return false;
        }
        m.poll_votes.insert(
            voter.to_string(),
            PollVote {
                options,
                timestamp_ms,
            },
        );
        self.dirty_jids.insert(jid.to_string());
        true
    }

    // Starred messages across the cached chats, newest first. Messages of
    // cold chats are not loaded here; the caller hydrates them by id.
    pub fn starred_messages(&self, only_chat: Option<&str>) -> Vec<&StoredMessage> {
        let mut list: Vec<&StoredMessage> = self
            .messages
            .iter()
            .filter(|(jid, _)| only_chat.is_none_or(|chat| chat == jid.as_str()))
            .flat_map(|(_, list)| list.iter())
            .filter(|m| m.starred && !m.deleted && m.kind != MessageKind::System)
            .collect();
        list.sort_by(|a, b| b.timestamp.cmp(&a.timestamp).then_with(|| b.id.cmp(&a.id)));
        list
    }

    // The newest starred messages of every chat. Cold chats are opened one at
    // a time and dropped again, so listing them never loads all history.
    pub fn collect_starred(&mut self, vault: &Vault, limit: usize) -> Vec<StoredMessage> {
        let jids: HashSet<String> = self
            .chats
            .keys()
            .chain(self.messages.keys())
            .map(|jid| self.canon_owned(jid))
            .collect();
        let mut found: Vec<StoredMessage> = Vec::new();
        for jid in jids {
            let cold = !self.hydrated.contains(&jid) && !self.messages.contains_key(&jid);
            self.hydrate(vault, &jid);
            found.extend(self.starred_messages(Some(&jid)).into_iter().cloned());
            found.sort_by(|a, b| b.timestamp.cmp(&a.timestamp).then_with(|| b.id.cmp(&a.id)));
            found.truncate(limit);
            if cold {
                self.evict(&jid);
            }
        }
        found
    }

    pub fn set_starred(&mut self, jid: &str, id: &str, starred: bool) -> bool {
        if starred {
            self.starred_ids.insert(id.to_string());
        } else {
            self.starred_ids.remove(id);
        }
        self.starred_dirty = true;
        let Some(m) = self
            .messages
            .get_mut(jid)
            .and_then(|l| l.iter_mut().find(|x| x.id == id))
        else {
            return false;
        };
        if m.starred == starred {
            return false;
        }
        m.starred = starred;
        self.dirty_jids.insert(jid.to_string());
        true
    }

    pub fn total_messages(&self) -> usize {
        self.messages.values().map(Vec::len).sum()
    }

    // Marks a message as deleted-for-everyone (protocol REVOKE), wiping
    // its body: the destructive path, used when "apply deletions" is on,
    // and always for a revoke performed on this account's own devices.
    pub fn mark_deleted(&mut self, jid: &str, id: &str) -> bool {
        let Some(m) = self
            .messages
            .get_mut(jid)
            .and_then(|l| l.iter_mut().find(|x| x.id == id))
        else {
            return false;
        };
        if m.deleted {
            return false;
        }
        m.deleted = true;
        m.revoked = true;
        m.kind = MessageKind::Text;
        m.text = String::new();
        m.edit_versions.clear();
        m.raw = None;
        self.dirty_jids.insert(jid.to_string());
        self.search.remove(jid, id);
        true
    }

    // Notes that someone else revoked this message, without touching its
    // body: the default path while "apply deletions" is off. Text and
    // media survive -- the message stays exactly as rendered, just with
    // a "deleted by sender" indicator -- and it stays in the search
    // index, since its content is still there.
    pub fn mark_revoked(&mut self, jid: &str, id: &str) -> bool {
        let Some(m) = self
            .messages
            .get_mut(jid)
            .and_then(|l| l.iter_mut().find(|x| x.id == id))
        else {
            return false;
        };
        if m.revoked {
            return false;
        }
        m.revoked = true;
        self.dirty_jids.insert(jid.to_string());
        true
    }

    pub fn mark_listened(&mut self, jid: &str, id: &str) -> bool {
        let Some(message) = self
            .messages
            .get_mut(jid)
            .and_then(|messages| messages.iter_mut().find(|message| message.id == id))
        else {
            return false;
        };
        if !message.is_audio() || message.listened {
            return false;
        }
        message.listened = true;
        self.dirty_jids.insert(jid.to_string());
        true
    }

    pub fn mark_played_sent(&mut self, jid: &str, id: &str) {
        if let Some(message) = self
            .messages
            .get_mut(jid)
            .and_then(|messages| messages.iter_mut().find(|message| message.id == id))
        {
            message.played_sent = true;
            self.dirty_jids.insert(jid.to_string());
        }
    }

    pub fn mark_read_sent(&mut self, jid: &str, ids: &[String]) {
        let Some(list) = self.messages.get_mut(jid) else {
            return;
        };
        let mut changed = false;
        for m in list
            .iter_mut()
            .filter(|m| ids.contains(&m.id) && !m.read_sent)
        {
            m.read_sent = true;
            changed = true;
        }
        if changed {
            self.dirty_jids.insert(jid.to_string());
        }
    }

    // Removes messages locally only ("delete for me").
    pub fn remove_messages(&mut self, jid: &str, ids: &[String]) -> bool {
        let jid = self.canon_owned(jid);
        if ids.is_empty() {
            return false;
        }
        if let Some(list) = self.messages.get_mut(&jid) {
            list.retain(|m| !ids.contains(&m.id));
        }
        for id in ids {
            self.pending_removals.insert((jid.clone(), id.clone()));
            self.search.remove(&jid, id);
        }
        self.dirty_jids.insert(jid);
        true
    }

    // Updates the delivery status of an own message (monotonic).
    pub fn receipt_participants(
        &self,
        m: &StoredMessage,
    ) -> (bool, Vec<(String, ParticipantReceipt)>) {
        let known = !is_group(&m.jid) || self.members.contains_key(&m.jid);
        let mut rows: HashMap<String, ParticipantReceipt> = HashMap::new();
        let excluded = |jid: &str| {
            self.self_jids.iter().any(|s| self.canon(s) == jid)
                || (!m.sender_jid.is_empty() && self.canon(&m.sender_jid) == jid)
        };
        if m.from_me {
            if is_group(&m.jid) {
                for member in self.members_of(&m.jid) {
                    let jid = self.canon_owned(&normalize_jid(&member.jid));
                    if !excluded(&jid) {
                        rows.entry(jid).or_default();
                    }
                }
            } else {
                let jid = self.canon_owned(&m.jid);
                if !excluded(&jid) {
                    let row = rows.entry(jid).or_default();
                    row.level = m.status;
                }
            }
            for (jid, receipt) in &m.receipts {
                let jid = self.canon_owned(&normalize_jid(jid));
                if excluded(&jid) {
                    continue;
                }
                let row = rows.entry(jid).or_default();
                row.level = row.level.max(receipt.status());
                for (status, time) in [
                    (3, receipt.delivered),
                    (4, receipt.read),
                    (5, receipt.played),
                ] {
                    if let Some(time) = time {
                        row.promote(status, time);
                    }
                }
            }
        }
        let mut rows: Vec<_> = rows.into_iter().collect();
        rows.sort_by_key(|a| self.chat_name(&a.0));
        (known, rows)
    }

    pub fn apply_receipt(
        &mut self,
        jid: &str,
        id: &str,
        participant: &str,
        status: u32,
        timestamp: i64,
    ) -> bool {
        let participant = self.canon_owned(&normalize_jid(participant));
        if participant.is_empty() || self.self_jids.iter().any(|s| self.canon(s) == participant) {
            return false;
        }
        if !self
            .messages
            .get(jid)
            .and_then(|v| v.iter().find(|m| m.id == id))
            .is_some_and(|m| m.from_me)
        {
            return false;
        }
        let Some(m) = self
            .messages
            .get_mut(jid)
            .and_then(|v| v.iter_mut().find(|m| m.id == id))
        else {
            return false;
        };
        m.receipts
            .entry(participant)
            .or_default()
            .promote(status, timestamp);
        let group = is_group(jid);
        let roster: Vec<String> = if group {
            self.members
                .get(jid)
                .map(|list| {
                    list.iter()
                        .map(|member| self.canon_owned(&normalize_jid(&member.jid)))
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let me = self.self_jids.clone();
        let Some(m) = self
            .messages
            .get_mut(jid)
            .and_then(|v| v.iter_mut().find(|m| m.id == id))
        else {
            return false;
        };
        let others: Vec<String> = roster
            .into_iter()
            .filter(|j| !me.iter().any(|s| s == j))
            .collect();
        let next = aggregate_status(group, m.status, status, &m.receipts, &others);
        m.status = m.status.max(next);
        self.dirty_jids.insert(jid.into());
        true
    }

    pub fn set_status(&mut self, jid: &str, id: &str, status: u32) -> bool {
        let Some(m) = self
            .messages
            .get_mut(jid)
            .and_then(|l| l.iter_mut().find(|x| x.id == id))
        else {
            return false;
        };
        if !m.from_me || m.status >= status {
            return false;
        }
        m.status = status;
        self.dirty_jids.insert(jid.to_string());
        true
    }

    // Applies (or removes, when emoji is empty) a reaction to a message.
    pub fn apply_reaction(
        &mut self,
        jid: &str,
        target_id: &str,
        reactor: &str,
        emoji: &str,
    ) -> bool {
        let Some(target) = self
            .messages
            .get_mut(jid)
            .and_then(|l| l.iter_mut().find(|m| m.id == target_id))
        else {
            return false;
        };
        if emoji.is_empty() {
            target.reactions.remove(reactor);
        } else {
            target
                .reactions
                .insert(reactor.to_string(), emoji.to_string());
        }
        self.dirty_jids.insert(jid.to_string());
        true
    }

    // ---- persistence (WhatsApp only sends history sync at pairing time,
    // so everything must survive restarts locally) ----

    fn flush_history(&mut self, vault: &Vault) -> Result<(), String> {
        for (jid, id) in &self.pending_removals {
            if let Some(live) = self.messages.get_mut(jid) {
                live.retain(|m| m.id != *id);
            }
            self.search.remove(jid, id);
        }
        let messages: Vec<StoredMessage> = self
            .dirty_jids
            .iter()
            .filter_map(|jid| self.messages.get(jid))
            .flatten()
            .cloned()
            .collect();
        let clears: Vec<String> = self.deleted_jids.iter().cloned().collect();
        let removals: Vec<(String, String)> = self.pending_removals.iter().cloned().collect();
        let commit = std::time::Instant::now();
        vault.history_commit(&messages, &clears, &removals, &self.pending_merges)?;
        let commit = commit.elapsed();
        let indexing = std::time::Instant::now();
        let merged = self.pending_merges.len();
        let mut live_by_jid: HashMap<String, Vec<StoredMessage>> = HashMap::new();
        for message in messages {
            if message.deleted {
                self.search.remove(&message.jid, &message.id);
            } else {
                live_by_jid
                    .entry(message.jid.clone())
                    .or_default()
                    .push(message);
            }
        }
        for (jid, live) in &live_by_jid {
            self.search.add_all(jid, live);
        }
        for (from, into) in std::mem::take(&mut self.pending_merges) {
            self.search.remove_chat(&from);
            self.reindex.push(into);
        }
        if (commit + indexing.elapsed()).as_millis() >= 100 {
            log::info!(
                "[save] commit {} ms, search {} ms, {merged} merged chats",
                commit.as_millis(),
                indexing.elapsed().as_millis()
            );
        }
        self.deleted_jids.clear();
        self.pending_removals.clear();
        for jid in &self.dirty_jids {
            if !self.hydrated.contains(jid) {
                self.messages.remove(jid);
            }
        }
        self.dirty_jids.clear();
        Ok(())
    }

    pub fn save_to(&mut self, vault: &Vault) {
        if let Err(error) = self.save_checked(vault) {
            eprintln!("[store] save failed: {error}");
        }
    }

    pub fn save_checked(&mut self, vault: &Vault) -> Result<(), String> {
        let started = std::time::Instant::now();
        let chats = self.dirty_jids.len();
        let messages: usize = self
            .dirty_jids
            .iter()
            .filter_map(|jid| self.messages.get(jid))
            .map(Vec::len)
            .sum();
        self.flush_history(vault)?;
        let history = started.elapsed();
        vault.set_checked("store:chats", &to_json(&self.chats))?;
        vault.set_checked("store:drafts", &to_json(&self.drafts))?;
        vault.set_checked("store:contacts", &to_json(&self.contacts))?;
        vault.set_checked("store:pushnames", &to_json(&self.push_names))?;
        vault.set_checked("store:verified", &to_json(&self.verified_names))?;
        vault.set_checked("store:saved", &to_json(&self.saved_contacts))?;
        vault.set_checked("store:aliases", &to_json(&self.aliases))?;
        if self.starred_dirty {
            vault.set_checked("store:starred", &to_json(&self.starred_ids))?;
            self.starred_dirty = false;
        }
        if self.calls_dirty {
            vault.set_checked("store:calls", &to_json(&self.calls))?;
            self.calls_dirty = false;
        }
        if self.statuses_dirty {
            self.prune_statuses();
            let dehydrated: HashMap<&String, Vec<&StoredMessage>> = self
                .statuses
                .iter()
                .map(|(jid, list)| (jid, list.iter().collect()))
                .collect();
            vault.set_checked("store:statuses", &to_json(&dehydrated))?;
            self.statuses_dirty = false;
        }
        if self.members_dirty {
            vault.set_checked("store:members", &to_json(&self.members))?;
            self.members_dirty = false;
        }
        if self.labels_dirty {
            vault.set_checked("store:labels", &to_json(&self.labels))?;
            vault.set_checked("store:labelchats", &to_json(&self.label_chats))?;
            self.labels_dirty = false;
        }
        self.flush_history(vault)?;
        self.search.save_to(vault);
        // Counts and times only: nothing about who or what.
        if started.elapsed().as_millis() >= 100 {
            log::info!(
                "[save] history {} ms ({messages} messages of {chats} chats), all {} ms",
                history.as_millis(),
                started.elapsed().as_millis()
            );
        }
        Ok(())
    }

    // Indexes one cold chat straight from the vault (first-run backfill
    // for chats stored before the search index existed).
    fn refresh_audio_preview(&mut self, jid: &str) {
        let preview = self
            .messages
            .get(jid)
            .and_then(|messages| messages.iter().max_by_key(|m| m.timestamp))
            .filter(|m| {
                m.kind == MessageKind::Audio
                    && self
                        .chats
                        .get(jid)
                        .is_some_and(|chat| chat.timestamp == m.timestamp)
            })
            .map(|m| compute_preview(m, self));
        if let Some(preview) = preview
            && let Some(chat) = self.chats.get_mut(jid)
        {
            chat.preview = preview;
        }
    }

    // Indexes the `size` messages before `cursor`. Returns where to go on
    // from, or None once the whole chat is in the index.
    pub fn index_page(
        &mut self,
        vault: &Vault,
        jid: &str,
        cursor: Option<&(i64, String)>,
        size: usize,
    ) -> Result<Option<(i64, String)>, String> {
        let jid = self.canon_owned(jid);
        let page = vault.history_page(&jid, cursor.map(|(ts, id)| (*ts, id.as_str())), size)?;
        let live: Vec<StoredMessage> = page
            .iter()
            .filter(|m| !self.pending_removals.contains(&(jid.clone(), m.id.clone())))
            .cloned()
            .collect();
        self.search.add_all(&jid, &live);
        match page.first() {
            Some(first) if page.len() >= size => Ok(Some((first.timestamp, first.id.clone()))),
            _ => {
                self.search.mark_complete(&jid);
                Ok(None)
            }
        }
    }

    pub fn load_from(&mut self, vault: &Vault) {
        fn read<T: serde::de::DeserializeOwned>(vault: &Vault, key: &str) -> Option<T> {
            serde_json::from_str(&vault.get(key)?).ok()
        }
        if let Some(v) = read(vault, "store:chats") {
            self.chats = v;
        }
        if let Some(v) = read(vault, "store:drafts") {
            self.drafts = v;
        }
        if let Some(v) = read(vault, "store:contacts") {
            self.contacts = v;
        }
        if let Some(v) = read(vault, "store:pushnames") {
            self.push_names = v;
        }
        if let Some(v) = read(vault, "store:verified") {
            self.verified_names = v;
        }
        if let Some(v) = read(vault, "store:saved") {
            self.saved_contacts = v;
        }
        if let Some(v) = read(vault, "store:aliases") {
            self.aliases = v;
            // Only aliases that still own stored messages have work left:
            // queueing every known one re-read and re-indexed the whole
            // history of those chats on each launch.
            let stored: HashSet<String> = vault.keys("store:msgs:").into_iter().collect();
            self.pending_merges.extend(
                self.aliases
                    .iter()
                    .filter(|(from, into)| {
                        from != into && stored.contains(&format!("store:msgs:{from}"))
                    })
                    .map(|(from, into)| (from.clone(), into.clone())),
            );
        }
        // Message bodies stay on disk; chats hydrate on open/hover. The
        // list itself renders from ChatMeta.preview alone.
        if let Some(v) = read(vault, "store:starred") {
            self.starred_ids = v;
        }
        if let Some(v) = read(vault, "store:calls") {
            self.calls = v;
        }
        if let Some(v) = read::<HashMap<String, Vec<StoredMessage>>>(vault, "store:statuses") {
            self.statuses = v;
            self.prune_statuses();
        }
        if let Some(v) = read(vault, "store:members") {
            self.members = v;
        }
        if let Some(v) = read(vault, "store:labels") {
            self.labels = v;
        }
        if let Some(v) = read(vault, "store:labelchats") {
            self.label_chats = v;
        }
        self.search.open(vault);
    }
}

// Messages that are pinned right now, newest pin first. `now` is a
// parameter so expiry is testable.
pub fn active_pins(list: &[StoredMessage], now: i64) -> Vec<&StoredMessage> {
    let mut pins: Vec<&StoredMessage> = list
        .iter()
        .filter(|m| m.pinned_until > now && !m.deleted && m.kind != MessageKind::System)
        .collect();
    pins.sort_by(|a, b| {
        b.pinned_until
            .cmp(&a.pinned_until)
            .then_with(|| b.timestamp.cmp(&a.timestamp))
    });
    pins
}

// Index of the next chat when moving `delta` steps through a list of
// `len` rows, wrapping at both ends. With nothing selected, forward starts
// at the first row and backward at the last.
pub fn adjacent_index(current: Option<usize>, len: usize, delta: i32) -> Option<usize> {
    if len == 0 {
        return None;
    }
    match current {
        Some(index) => Some((index as i64 + i64::from(delta)).rem_euclid(len as i64) as usize),
        None => Some(if delta >= 0 { 0 } else { len - 1 }),
    }
}

// The row a Ctrl+digit shortcut opens, or None past the end of the list.
pub fn shortcut_index(position: i32, len: usize) -> Option<usize> {
    usize::try_from(position).ok().filter(|index| *index < len)
}

// Reactor jid -> emoji, grouped by emoji for the reaction sheet: most
// used first, ties keep the emoji order of the sorted reactor keys.
pub fn reaction_groups(reactions: &HashMap<String, String>) -> Vec<(String, Vec<String>)> {
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    let mut keys: Vec<&String> = reactions.keys().collect();
    keys.sort();
    for reactor in keys {
        let emoji = reactions[reactor].clone();
        if emoji.is_empty() {
            continue;
        }
        match groups.iter_mut().find(|(existing, _)| *existing == emoji) {
            Some((_, who)) => who.push(reactor.clone()),
            None => groups.push((emoji, vec![reactor.clone()])),
        }
    }
    groups.sort_by_key(|group| std::cmp::Reverse(group.1.len()));
    groups
}

fn to_json<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".to_string())
}

// Strips the device part and maps known server aliases (c.us -> pn).
pub fn normalize_jid(jid: &str) -> String {
    match jid.parse::<whatsapp_rust::Jid>() {
        Ok(parsed) => parsed.to_non_ad_string(),
        Err(_) => jid.to_string(),
    }
}

// One line describing a quoted message, from the copy WhatsApp embeds in
// the reply.
pub fn quoted_summary(quoted: &wa::Message) -> String {
    use whatsapp_rust::proto_helpers::MessageExt as _;
    if quoted.is_view_once() {
        return t("compat.view_once");
    }
    if let Some(text) = crate::wa_map::reply_summary(quoted.get_base_message()) {
        return text.chars().take(120).collect();
    }
    if let Some(card) = crate::wa_map::compatibility_card(quoted.get_base_message()) {
        return card.chars().take(120).collect();
    }
    let inner: &wa::Message = quoted
        .ephemeral_message
        .as_option()
        .and_then(|e| e.message.as_option())
        .or_else(|| {
            quoted
                .view_once_message_v2
                .as_option()
                .and_then(|v| v.message.as_option())
        })
        .unwrap_or(quoted);
    if let Some(text) = inner.conversation.as_deref().or_else(|| {
        inner
            .extended_text_message
            .as_option()
            .and_then(|e| e.text.as_deref())
    }) {
        return text.chars().take(120).collect();
    }
    if let Some(img) = inner.image_message.as_option() {
        return match img.caption.as_deref() {
            Some(c) if !c.is_empty() => format!("{} {}", t("preview.photo"), c),
            _ => t("preview.photo"),
        };
    }
    if inner.sticker_message.is_set() {
        return t("preview.sticker");
    }
    if let Some(audio) = inner.audio_message.as_option() {
        return audio_preview(audio.ptt.unwrap_or(false), audio.seconds.unwrap_or(0));
    }
    if let Some(v) = inner.video_message.as_option() {
        return match v.caption.as_deref() {
            Some(c) if !c.is_empty() => format!("{} {}", t("preview.video"), c),
            _ => t("preview.video"),
        };
    }
    if let Some(doc) = inner.document_message.as_option() {
        let name = doc.file_name.as_deref().unwrap_or("");
        return ta("preview.document", &[&clean_text(name)]);
    }
    String::new()
}

// What a message looks like in the chat list, without the sender prefix.
fn audio_preview(voice: bool, seconds: u32) -> String {
    let label = t(if voice {
        "preview.voice"
    } else {
        "preview.audio"
    });
    if seconds > 0 {
        format!("{label} ({})", format_duration(seconds))
    } else {
        label
    }
}

pub fn preview_body(stored: &StoredMessage) -> String {
    match stored.kind {
        MessageKind::Image => t("preview.photo"),
        MessageKind::Audio => audio_preview(stored.is_voice_message(), stored.duration_sec),
        MessageKind::Video => {
            if stored.gif {
                t("preview.gif")
            } else {
                t("preview.video")
            }
        }
        MessageKind::Doc => ta("preview.document", &[&stored.text]),
        MessageKind::Text | MessageKind::System => {
            stored.text.split_whitespace().collect::<Vec<_>>().join(" ")
        }
    }
}

pub fn compute_preview(stored: &StoredMessage, store: &Store) -> String {
    let body = store.named_mentions(&preview_body(stored));
    if stored.kind == MessageKind::System {
        return body;
    }
    let prefix = if stored.from_me {
        "✓ ".to_string()
    } else if is_group(&stored.jid) && !stored.sender.is_empty() {
        format!(
            "{}: ",
            clean_text(&stored.sender).split(' ').next().unwrap_or("")
        )
    } else {
        String::new()
    };
    format!("{prefix}{body}")
}

#[cfg(test)]
mod tests {
    use super::*;

    // History already on disk holds protobuf bytes written by earlier builds.
    #[test]
    fn only_aliases_with_stored_history_are_merged_again_on_load() {
        let path = std::env::temp_dir().join(format!("zapive-alias-{}.db", std::process::id()));
        crate::paths::remove_db(&path);
        let mut vault = Vault::open_at(&path.to_string_lossy()).unwrap();
        vault.open().unwrap();
        let aliases = HashMap::from([
            ("merged@lid".to_string(), "done".to_string()),
            ("waiting@lid".to_string(), "todo".to_string()),
        ]);
        vault
            .set_checked("store:aliases", &to_json(&aliases))
            .unwrap();
        vault
            .history_commit(&[history_message("waiting@lid", 1)], &[], &[], &[])
            .unwrap();

        let mut store = Store::default();
        store.load_from(&vault);

        assert_eq!(
            store.pending_merges,
            vec![("waiting@lid".to_string(), "todo".to_string())]
        );
        drop(vault);
        crate::paths::remove_db(&path);
    }

    #[test]
    fn a_stored_raw_message_still_decodes() {
        // Message { conversation: "hi" }: field 1, two bytes.
        let saved = r#"{"id":"1","jid":"a@g.us","kind":"text","text":"hi",
            "from_me":false,"sender":"Ana","timestamp":1,"raw":"CgJoaQ=="}"#;
        let message: StoredMessage = serde_json::from_str(saved).unwrap();
        let raw = message.raw.as_ref().expect("raw message");
        assert_eq!(raw.conversation.as_deref(), Some("hi"));
        let written = serde_json::to_value(&message).unwrap();
        assert_eq!(written["raw"], "CgJoaQ==");
    }

    #[test]
    fn stored_unicode_text_and_reactions_round_trip() {
        let saved = r#"{"id":"1","jid":"a@g.us","kind":"text","text":"❤︎ ❤️ 1️⃣ 🇧🇷 👍🏽 👩🏽‍🤝‍👨🏻","from_me":false,"sender":"Ana","timestamp":1,"reactions":{"reactor":"👩🏽‍🤝‍👨🏻"}}"#;
        let message: StoredMessage = serde_json::from_str(saved).unwrap();
        let round_trip: StoredMessage =
            serde_json::from_str(&serde_json::to_string(&message).unwrap()).unwrap();
        assert_eq!(round_trip.text, "❤︎ ❤️ 1️⃣ 🇧🇷 👍🏽 👩🏽‍🤝‍👨🏻");
        assert_eq!(round_trip.reactions["reactor"], "👩🏽‍🤝‍👨🏻");
    }

    #[test]
    fn reactions_preserve_unicode_and_group_variants_exactly() {
        let mut store = Store::default();
        store.add_message(history_message("chat", 1));
        let sequences = ["❤", "❤︎", "❤️", "1️⃣", "🇧🇷", "👍🏽", "👩🏽‍🤝‍👨🏻"];
        for (index, sequence) in sequences.iter().enumerate() {
            let reactor = format!("reactor-{index}");
            assert!(store.apply_reaction("chat", "00001", &reactor, sequence));
            assert_eq!(store.messages["chat"][0].reactions[&reactor], *sequence);
        }
        let groups = reaction_groups(&store.messages["chat"][0].reactions);
        assert!(groups.iter().any(|(emoji, _)| emoji == "❤︎"));
        assert!(groups.iter().any(|(emoji, _)| emoji == "❤️"));
        assert!(store.apply_reaction("chat", "00001", "reactor-0", ""));
        assert!(
            !store.messages["chat"][0]
                .reactions
                .contains_key("reactor-0")
        );
    }

    fn history_message(jid: &str, n: i64) -> StoredMessage {
        let mut message = crate::wa_map::system_message(
            jid,
            &format!("{n:05}"),
            n / 3,
            format!("history body {n}"),
        );
        message.kind = MessageKind::Text;
        message
    }

    fn reply_original() -> StoredMessage {
        use wa::message::{ButtonsMessage, buttons_message};
        let mut message = text_msg("reply@g.us", "original", "Choose");
        message.raw = Some(Arc::new(pb!(wa::Message {
            buttons_message: Some(pb!(ButtonsMessage {
                content_text: Some("Choose".into()),
                buttons: ["first", "second"]
                    .iter()
                    .map(|id| pb!(buttons_message::Button {
                        button_id: Some((*id).into()),
                        button_text: Some(pb!(buttons_message::button::ButtonText {
                            display_text: Some((*id).into()),
                        }))
                        .into(),
                        r#type: Some(buttons_message::button::Type::Response),
                    }))
                    .collect(),
            }))
            .into(),
        })));
        message
    }

    fn reply_message(id: &str, timestamp: i64, option_index: usize) -> StoredMessage {
        let original = reply_original();
        let mut response = text_msg(&original.jid, id, "selection");
        response.timestamp = timestamp;
        response.from_me = true;
        response.quote_id = original.id.clone();
        response.raw = Some(Arc::new(
            crate::wa_map::reply_response(&original, option_index).unwrap(),
        ));
        response
    }

    #[test]
    fn reply_selection_roundtrips_and_defaults_for_old_history() {
        let mut original = reply_original();
        let legacy = serde_json::to_value(&original).unwrap();
        assert!(legacy.get("reply_selection").is_none());
        let restored: StoredMessage = serde_json::from_value(legacy).unwrap();
        assert_eq!(restored.reply_selection, None);

        original.reply_selection = Some(ReplySelection {
            option_index: 1,
            timestamp: 20,
            response_id: "response".into(),
        });
        let restored: StoredMessage =
            serde_json::from_str(&serde_json::to_string(&original).unwrap()).unwrap();
        assert_eq!(restored.reply_selection, original.reply_selection);
    }

    #[test]
    fn reply_selection_reconciles_out_of_order_pages_and_breaks_timestamp_ties() {
        let mut store = Store::default();
        store.add_message(reply_message("b", 20, 1));
        store.dirty_jids.clear();
        assert!(store.merge_page("reply@g.us", vec![reply_original()]));
        assert!(store.dirty_jids.contains("reply@g.us"));
        let selection = || ReplySelection {
            option_index: 1,
            timestamp: 20,
            response_id: "b".into(),
        };
        assert_eq!(
            store.messages_for("reply@g.us")[0].reply_selection,
            Some(selection())
        );
        store.add_message(reply_message("a", 20, 0));
        store.add_message(reply_message("older", 19, 0));
        assert_eq!(
            store.messages_for("reply@g.us")[0].reply_selection,
            Some(selection())
        );
        store.add_message(reply_message("c", 20, 0));
        assert_eq!(
            store.messages_for("reply@g.us")[0].reply_selection,
            Some(ReplySelection {
                option_index: 0,
                timestamp: 20,
                response_id: "c".into(),
            })
        );
        store.dirty_jids.clear();
        assert!(!store.merge_page("reply@g.us", Vec::new()));
        assert!(!store.dirty_jids.contains("reply@g.us"));
    }

    #[test]
    fn reply_selection_ignores_invalid_responses_and_preserves_unloaded_winner() {
        let mut original = reply_original();
        original.reply_selection = Some(ReplySelection {
            option_index: 1,
            timestamp: 30,
            response_id: "unloaded".into(),
        });
        let persisted = original.reply_selection.clone();
        let mut store = Store::default();
        store.merge_page("reply@g.us", vec![original, reply_message("older", 20, 0)]);
        assert!(!store.dirty_jids.contains("reply@g.us"));
        for (id, invalid) in ["incoming", "deleted", "revoked", "plain", "unknown"]
            .iter()
            .enumerate()
        {
            let mut response = reply_message(invalid, 40 + id as i64, 0);
            match *invalid {
                "incoming" => response.from_me = false,
                "deleted" => response.deleted = true,
                "revoked" => response.revoked = true,
                "plain" => response.raw = None,
                "unknown" => response.quote_id = "missing".into(),
                _ => unreachable!(),
            }
            store.add_message(response);
        }
        assert_eq!(
            store.messages_for("reply@g.us")[0].reply_selection,
            persisted
        );
        store.add_message(reply_message("newer", 50, 0));
        assert_eq!(
            store.messages_for("reply@g.us")[0]
                .reply_selection
                .as_ref()
                .unwrap()
                .response_id,
            "newer"
        );
    }

    #[test]
    fn remote_delete_keeps_a_chat_with_messages_after_the_cutoff() {
        let path =
            std::env::temp_dir().join(format!("zapive_remote_clear_{}.db", std::process::id()));
        crate::paths::remove_db(&path);
        let mut vault = Vault::open_at(&path.to_string_lossy()).unwrap();
        vault.open().unwrap();
        let mut store = Store::default();
        let jid = "5511999990000@s.whatsapp.net";
        for n in [30, 60, 90, 120] {
            assert!(store.add_message(history_message(jid, n)));
        }
        store.save_checked(&vault).unwrap();
        // Deleted on the phone when the newest message was at t=20;
        // messages at t=30 and t=40 came after and must survive.
        assert!(!store.apply_remote_clear(Some(&vault), jid, Some(25), true));
        assert!(store.chats.contains_key(jid));
        let kept: Vec<i64> = store
            .recent_messages(&vault, jid, 10)
            .unwrap()
            .iter()
            .map(|m| m.timestamp)
            .collect();
        assert_eq!(kept, vec![30, 40]);
        assert!(vault.history_id(jid, "00030").unwrap().is_none());
        assert!(vault.history_id(jid, "00090").unwrap().is_some());
        // A delete that covers everything still removes the chat.
        assert!(store.apply_remote_clear(Some(&vault), jid, Some(40), true));
        assert!(!store.chats.contains_key(jid));

        let other = "5511888880000@s.whatsapp.net";
        assert!(store.add_message(history_message(other, 30)));
        assert!(!store.apply_remote_clear(Some(&vault), other, None, false));
        assert!(store.chats.contains_key(other));
        assert!(store.recent_messages(&vault, other, 10).unwrap().is_empty());

        // Replayed before the chat is known: nothing is marked for a full wipe.
        let unknown = "123456789@lid";
        assert!(!store.apply_remote_clear(Some(&vault), unknown, Some(25), true));
        assert!(!store.deleted_jids.contains(unknown));
        assert!(store.add_message(history_message(unknown, 90)));
        assert!(store.chats.contains_key(unknown));
        crate::paths::remove_db(&path);
    }

    #[test]
    fn history_chunk_ingest_writes_once_per_save_not_per_message() {
        let path =
            std::env::temp_dir().join(format!("zapive_history_chunk_{}.db", std::process::id()));
        crate::paths::remove_db(&path);
        let mut vault = Vault::open_at(&path.to_string_lossy()).unwrap();
        vault.open().unwrap();
        let mut store = Store::default();
        let started = std::time::Instant::now();
        for n in 0..300 {
            let stored = history_message("chat", n);
            store.hydrate_id(&vault, "chat", &stored.id);
            assert!(store.add_message(stored));
        }
        let ingest = started.elapsed();
        let persisted = vault.history_page("chat", None, 1000).unwrap().len();
        eprintln!(
            "[bench] 300 messages ingested in {ingest:?}, {persisted} rows persisted before save"
        );
        assert_eq!(
            persisted, 0,
            "ingesting a history chunk must not commit to the vault per message"
        );
        store.save_checked(&vault).unwrap();
        assert_eq!(vault.history_page("chat", None, 1000).unwrap().len(), 300);
        drop(vault);
        crate::paths::remove_db(&path);
    }

    #[test]
    fn recent_messages_merges_live_and_pages_past_pending_removals() {
        let path = std::env::temp_dir().join(format!(
            "zapive_recent_messages_removals_{}.db",
            std::process::id()
        ));
        crate::paths::remove_db(&path);
        {
            let mut vault = Vault::open_at(&path.to_string_lossy()).unwrap();
            vault.open().unwrap();
            let mut store = Store::default();
            for n in 0..300 {
                store.add_message(history_message("chat", n));
            }
            store.save_checked(&vault).unwrap();
            assert!(store.messages_for("chat").is_empty());
            let removed: Vec<_> = (150..300).map(|n| format!("{n:05}")).collect();
            assert!(store.remove_messages("chat", &removed));
            let mut edited = history_message("chat", 149);
            edited.text = "live edit".into();
            assert!(store.add_message(edited));
            assert!(store.add_message(history_message("chat", 301)));
            store.aliases.insert("alias@lid".into(), "chat".into());

            let recent = store.recent_messages(&vault, "alias@lid", 5).unwrap();
            assert_eq!(
                recent.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
                ["00146", "00147", "00148", "00149", "00301"]
            );
            assert_eq!(recent[3].text, "live edit");
            assert_eq!(
                store.recent_messages(&vault, "chat", 500).unwrap().len(),
                151
            );
            assert!(store.recent_messages(&vault, "chat", 0).unwrap().is_empty());
            assert_eq!(store.pending_removals.len(), 150);
            assert!(store.dirty_jids.contains("chat"));
            assert!(store.hydrated.is_empty());
            assert!(vault.history_id("chat", "00299").unwrap().is_some());
            assert!(vault.history_id("chat", "00301").unwrap().is_none());
            assert_ne!(
                vault.history_id("chat", "00149").unwrap().unwrap().text,
                "live edit"
            );
        }
        crate::paths::remove_db(&path);
    }

    #[test]
    fn listing_starred_messages_leaves_cold_chats_unloaded() {
        let path = std::env::temp_dir().join(format!("zapive_starred_{}.db", std::process::id()));
        crate::paths::remove_db(&path);
        let mut vault = Vault::open_at(&path.to_string_lossy()).unwrap();
        vault.open().unwrap();
        let mut store = Store::default();
        for (chat, n) in [("a", 1), ("b", 2), ("b", 3)] {
            let mut m = history_message(chat, n);
            m.starred = n != 2;
            store.starred_ids.extend(m.starred.then(|| m.id.clone()));
            store.upsert_chat(chat, None, m.timestamp, None, None, None);
            store.add_message(m);
        }
        store.save_checked(&vault).unwrap();
        store.evict("a");
        store.evict("b");

        let found = store.collect_starred(&vault, 10);

        let ids: Vec<&str> = found.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["00003", "00001"]);
        assert!(store.hydrated.is_empty() && store.total_messages() == 0);
        drop(vault);
        crate::paths::remove_db(&path);
    }

    #[test]
    fn hydrate_id_still_flushes_when_a_clear_is_queued() {
        let path =
            std::env::temp_dir().join(format!("zapive_hydrate_clear_{}.db", std::process::id()));
        crate::paths::remove_db(&path);
        let mut vault = Vault::open_at(&path.to_string_lossy()).unwrap();
        vault.open().unwrap();
        let mut store = Store::default();
        store.add_message(history_message("chat", 1));
        store.save_checked(&vault).unwrap();
        store.clear_messages("chat");
        assert!(!store.hydrate_id(&vault, "chat", "00001"));
        drop(vault);
        crate::paths::remove_db(&path);
    }

    #[test]
    fn recent_messages_respects_clear_and_new_incoming_before_save() {
        let path = std::env::temp_dir().join(format!(
            "zapive_recent_messages_clear_{}.db",
            std::process::id()
        ));
        crate::paths::remove_db(&path);
        {
            let mut vault = Vault::open_at(&path.to_string_lossy()).unwrap();
            vault.open().unwrap();
            let mut store = Store::default();
            store.add_message(history_message("chat", 1));
            store.save_checked(&vault).unwrap();
            store.clear_messages("chat");
            assert!(store.recent_messages(&vault, "chat", 5).unwrap().is_empty());
            let mut incoming = history_message("chat", 2);
            incoming.from_me = false;
            assert!(store.add_message(incoming));
            assert_eq!(
                store.recent_messages(&vault, "chat", 5).unwrap()[0].id,
                "00002"
            );
            assert_eq!(store.recent_messages(&vault, "chat", 5).unwrap().len(), 1);
            assert!(store.remove_messages("chat", &["00002".into()]));
            assert!(store.recent_messages(&vault, "chat", 5).unwrap().is_empty());
            assert!(store.add_message(history_message("chat", 3)));
            store.delete_chat("chat");
            assert!(store.recent_messages(&vault, "chat", 5).unwrap().is_empty());
            assert!(store.deleted_jids.contains("chat"));
            assert!(vault.history_id("chat", "00001").unwrap().is_some());
            assert!(vault.history_id("chat", "00002").unwrap().is_none());
            assert!(vault.history_id("chat", "00003").unwrap().is_none());
        }
        crate::paths::remove_db(&path);
    }

    #[test]
    fn set_muted_creates_and_updates_chat_mute_state() {
        let mut store = Store::default();
        store.set_muted("111@g.us", -1);
        assert!(store.chats["111@g.us"].is_muted());
        store.set_muted("111@g.us", 0);
        assert!(!store.chats["111@g.us"].is_muted());
        store.set_muted("status@broadcast", -1);
        assert!(!store.chats.contains_key("status@broadcast"));
    }

    #[test]
    fn a_saved_name_reaches_the_conversation_filed_under_the_other_id() {
        let (pn, lid) = ("5511900000000@s.whatsapp.net", "111@lid");
        let mut store = Store::default();
        store.upsert_chat(lid, None, 1, None, None, None);
        store.push_names.insert(lid.into(), "apelido".into());
        assert_eq!(store.unmatched_lids(), [lid]);

        store.save_contact(pn, "Maria Trabalho", Some(lid), None);

        assert_eq!(store.chat_name(lid), "Maria Trabalho");
        assert_eq!(store.chat_name(pn), "Maria Trabalho");
        assert!(store.unmatched_lids().is_empty());
    }

    #[test]
    fn a_quoted_author_known_only_by_lid_is_looked_up_and_then_named() {
        let (pn, lid) = ("5511900000000@s.whatsapp.net", "111@lid");
        let mut store = Store::default();
        let mut reply = text_msg("g@g.us", "1", "resposta");
        reply.quote_author = lid.into();
        store.add_message(reply);
        store.upsert_contact(pn, Some("Ana"), None);
        assert_eq!(store.unmatched_authors("g@g.us"), [lid]);

        store.learn_alias(lid, pn);

        assert_eq!(store.chat_name(lid), "Ana");
        assert!(store.unmatched_authors("g@g.us").is_empty());
    }

    #[test]
    fn a_pin_on_the_lid_joins_the_conversation_that_has_the_history() {
        let (pn, lid) = ("5511900000000@s.whatsapp.net", "111@lid");
        let mut store = Store::default();
        store.add_message(text_msg(pn, "1", "oi"));
        store.upsert_chat(lid, None, 0, None, Some(5), None);
        assert_eq!(store.unmatched_lids(), [lid]);

        store.learn_alias(lid, pn);

        assert!(!store.chats.contains_key(lid));
        assert_eq!(store.chats[pn].pinned, 5);
        assert_eq!(store.messages_for(pn).len(), 1);
    }

    #[test]
    fn our_own_conversation_is_marked_as_you() {
        let me = "5511900000000@s.whatsapp.net";
        let mut store = Store::default();
        store.upsert_contact(me, Some("Ana"), None);
        store.set_self(&[me]);
        let you = crate::i18n::t("reactions.you");
        assert_eq!(store.chat_name(me), format!("Ana ({you})"));
        assert_eq!(
            store.chat_name("5511900000001@s.whatsapp.net"),
            "+5511900000001"
        );
    }

    #[test]
    fn a_contact_saved_under_its_lid_names_the_number_once_matched() {
        let (pn, lid) = ("5511900000000@s.whatsapp.net", "222@lid");
        let mut store = Store::default();
        store.push_names.insert(pn.into(), "Perfil".into());
        store.upsert_chat(pn, None, 0, None, None, None);
        store.contacts.insert(pn.into(), "Antigo".into());
        store.save_contact(lid, "Salvo", None, None);
        assert_eq!(store.unmatched_lids(), vec![lid.to_string()]);
        store.learn_alias(lid, pn);
        assert_eq!(store.chat_name(pn), "Salvo");
    }

    #[test]
    fn chat_name_prefers_saved_contact_then_push_then_verified_then_number() {
        let jid = "5511900000000@s.whatsapp.net";
        let mut store = Store::default();
        assert_eq!(store.chat_name(jid), "+5511900000000");

        store.record_verified_name(jid, "Mercado Livre");
        assert_eq!(store.chat_name(jid), "Mercado Livre");

        store.push_names.insert(jid.into(), "Loja Push".into());
        assert_eq!(store.chat_name(jid), "Loja Push");

        store.upsert_contact(jid, Some("Minha Loja"), None);
        assert_eq!(store.chat_name(jid), "Minha Loja");
    }

    #[test]
    fn verified_name_never_overrides_a_saved_contact_name() {
        let jid = "5511900000000@s.whatsapp.net";
        let mut store = Store::default();
        store.upsert_contact(jid, Some("Mãe"), None);
        store.record_verified_name(jid, "Instagram");
        assert_eq!(store.chat_name(jid), "Mãe");
        assert_eq!(store.verified_names[jid], "Instagram");
    }

    #[test]
    fn verified_name_is_cleaned_and_blank_names_are_ignored() {
        let mut store = Store::default();
        store.record_verified_name("1@s.whatsapp.net", "   ");
        assert!(store.verified_names.is_empty());
        store.record_verified_name("1@s.whatsapp.net", "Loja\u{FE0F}");
        assert_eq!(store.verified_names["1@s.whatsapp.net"], "Loja");
    }

    #[test]
    fn verified_name_follows_a_lid_alias_to_the_phone_chat() {
        let phone = "5511900000000@s.whatsapp.net";
        let mut store = Store::default();
        store.learn_alias("111@lid", phone);
        store.record_verified_name("111@lid", "Instagram");
        assert_eq!(store.verified_names[phone], "Instagram");
        assert_eq!(store.chat_name("111@lid"), "Instagram");
    }

    #[test]
    fn contact_name_for_a_lid_shows_under_its_phone_number_alias() {
        let mut store = Store::default();
        store.learn_alias("111@lid", "5511900000000@s.whatsapp.net");
        store.upsert_contact("111@lid", Some("Ana"), None);
        assert_eq!(store.chat_name("5511900000000@s.whatsapp.net"), "Ana");
    }

    #[test]
    fn verified_names_persist_and_old_vaults_without_them_load_empty() {
        let path =
            std::env::temp_dir().join(format!("zapive_verified_names_{}.db", std::process::id()));
        crate::paths::remove_db(&path);
        {
            let mut vault = Vault::open_at(&path.to_string_lossy()).unwrap();
            vault.open().unwrap();
            let mut store = Store::default();
            store.record_verified_name("5511900000000@s.whatsapp.net", "Mercado Livre");
            store.upsert_contact("5511900000000@s.whatsapp.net", Some("Minha Loja"), None);
            store.save_checked(&vault).unwrap();
            vault.batch_checked(&[], &["store:verified"]).unwrap();
            assert!(vault.get("store:verified").is_none());
        }
        {
            let mut vault = Vault::open_at(&path.to_string_lossy()).unwrap();
            vault.open().unwrap();
            let mut restored = Store::default();
            restored.load_from(&vault);
            assert_eq!(
                restored.chat_name("5511900000000@s.whatsapp.net"),
                "Minha Loja"
            );
            assert!(restored.verified_names.is_empty());
        }
        {
            let mut vault = Vault::open_at(&path.to_string_lossy()).unwrap();
            vault.open().unwrap();
            let mut store = Store::default();
            store.record_verified_name("5511900000000@s.whatsapp.net", "Mercado Livre");
            store.save_checked(&vault).unwrap();
        }
        let mut vault = Vault::open_at(&path.to_string_lossy()).unwrap();
        vault.open().unwrap();
        let mut restored = Store::default();
        restored.load_from(&vault);
        assert_eq!(
            restored.verified_names["5511900000000@s.whatsapp.net"],
            "Mercado Livre"
        );
        drop(vault);
        crate::paths::remove_db(&path);
    }

    #[test]
    fn contact_name_is_found_through_the_raw_lid_and_saved_state_follows() {
        let mut store = Store::default();
        store.learn_alias("111@lid", "5511900000000@s.whatsapp.net");
        store.upsert_contact("111@lid", Some("Ana"), None);
        assert_eq!(store.chat_name("111@lid"), "Ana");
        assert_eq!(store.chat_name("5511900000000@s.whatsapp.net"), "Ana");
        assert!(store.is_saved("111@lid"));
    }

    #[test]
    fn set_name_for_a_lid_lands_on_the_phone_number_chat() {
        let mut store = Store::default();
        store.learn_alias("111@lid", "5511900000000@s.whatsapp.net");
        store.set_name("111@lid", "Bia");
        assert_eq!(store.chat_name("111@lid"), "Bia");
        assert_eq!(store.chat_name("5511900000000@s.whatsapp.net"), "Bia");
    }

    #[test]
    fn durable_history_restart_pages_and_off_window_mutations() {
        let path =
            std::env::temp_dir().join(format!("zapive_history_restart_{}.db", std::process::id()));
        crate::paths::remove_db(&path);
        {
            let mut vault = Vault::open_at(&path.to_string_lossy()).unwrap();
            vault.open().unwrap();
            let mut store = Store::default();
            for n in 0..751 {
                store.add_message(history_message("chat", n));
            }
            store.save_checked(&vault).unwrap();
            assert_eq!(vault.history_page("chat", None, 1000).unwrap().len(), 751);
            assert!(store.messages_for("chat").is_empty());
        }
        {
            let mut vault = Vault::open_at(&path.to_string_lossy()).unwrap();
            vault.open().unwrap();
            let mut store = Store::default();
            store.hydrate(&vault, "chat");
            assert_eq!(store.messages_for("chat").len(), FIRST_PAGE);
            store.hydrate_at_least(&vault, "chat", 100);
            assert!(store.messages_for("chat").len() >= 100);
            assert!(store.hydrate_id(&vault, "chat", "00001"));
            assert!(store.mark_deleted("chat", "00001"));
            assert!(store.remove_messages("chat", &["00002".into()]));
            store.save_checked(&vault).unwrap();
            store.evict("chat");
            store.hydrate(&vault, "chat");
            assert!(store.load_around(&vault, "chat", "00200"));
            while store.load_older(&vault, "chat") {}
            assert_eq!(store.messages_for("chat").len(), 750);
            assert!(
                store
                    .messages_for("chat")
                    .iter()
                    .find(|m| m.id == "00001")
                    .unwrap()
                    .deleted
            );
            assert!(vault.history_id("chat", "00002").unwrap().is_none());
            store.add_message(history_message("chat", 999));
            vault.lock();
            assert!(store.save_checked(&vault).is_err());
            store.evict("chat");
            assert!(store.messages_for("chat").iter().any(|m| m.id == "00999"));
            vault.open().unwrap();
            store.save_checked(&vault).unwrap();
            assert!(vault.history_id("chat", "00999").unwrap().is_some());
        }
        crate::paths::remove_db(&path);
    }

    #[test]
    fn durable_history_removals_survive_loading_dirty_save_and_restart() {
        for around in [false, true] {
            let path = std::env::temp_dir().join(format!(
                "zapive_history_removals_{}_{around}.db",
                std::process::id()
            ));
            crate::paths::remove_db(&path);
            {
                let mut vault = Vault::open_at(&path.to_string_lossy()).unwrap();
                vault.open().unwrap();
                let mut store = Store::default();
                for n in 0..300 {
                    store.add_message(history_message("chat", n));
                }
                store.save_checked(&vault).unwrap();
                if around {
                    store.hydrate(&vault, "chat");
                }
                let removed = if around {
                    ["00249", "00251"]
                } else {
                    ["00298", "00299"]
                };
                assert!(store.remove_messages("chat", &removed.map(String::from)));
                if around {
                    assert!(store.load_around(&vault, "chat", "00250"));
                } else {
                    store.hydrate(&vault, "chat");
                }
                assert!(
                    store
                        .messages_for("chat")
                        .iter()
                        .all(|m| !removed.contains(&m.id.as_str()))
                );
                assert!(!store.hydrate_id(&vault, "chat", removed[0]));
                assert!(!store.load_around(&vault, "chat", removed[1]));
                assert!(store.add_message(history_message("chat", 999)));
                store.save_checked(&vault).unwrap();
            }
            {
                let mut vault = Vault::open_at(&path.to_string_lossy()).unwrap();
                vault.open().unwrap();
                let mut store = Store::default();
                store.load_from(&vault);
                store.hydrate(&vault, "chat");
                while store.load_older(&vault, "chat") {}
                let removed = if around {
                    ["00249", "00251"]
                } else {
                    ["00298", "00299"]
                };
                assert_eq!(store.messages_for("chat").len(), 299);
                for id in removed {
                    assert!(vault.history_id("chat", id).unwrap().is_none());
                    assert!(store.messages_for("chat").iter().all(|m| m.id != id));
                }
                assert!(store.messages_for("chat").iter().any(|m| m.id == "00999"));
            }
            crate::paths::remove_db(&path);
        }
    }

    #[test]
    fn flush_history_indexes_each_live_message_once_per_chat() {
        let path =
            std::env::temp_dir().join(format!("zapive_flush_index_{}.db", std::process::id()));
        crate::paths::remove_db(&path);
        let search_path =
            std::env::temp_dir().join(format!("zapive_flush_search_{}.db", std::process::id()));
        crate::paths::remove_db(&search_path);
        let mut vault = Vault::open_at(&path.to_string_lossy()).unwrap();
        vault.open().unwrap();
        let mut store = Store::default();
        store.search.open_at(&vault, &search_path);
        let jid = "5511999990000@s.whatsapp.net";
        let other = "5511999990001@s.whatsapp.net";
        for n in 1..=40 {
            let mut m = history_message(jid, n);
            m.text = format!("reuniao {n}");
            assert!(store.add_message(m));
        }
        assert!(store.add_message(history_message(other, 5)));
        assert!(store.search.search("reuniao", None, 1000).is_empty());
        store.save_checked(&vault).unwrap();
        assert_eq!(store.search.search("reuniao", Some(jid), 1000).len(), 40);
        assert_eq!(store.search.search("history", Some(other), 1000).len(), 1);
        store.save_checked(&vault).unwrap();
        assert_eq!(store.search.search("reuniao", Some(jid), 1000).len(), 40);
        crate::paths::remove_db(&path);
        crate::paths::remove_db(&search_path);
    }

    #[test]
    fn a_chat_is_indexed_a_slice_at_a_time() {
        let search_path =
            std::env::temp_dir().join(format!("zapive_slices_search_{}.db", std::process::id()));
        crate::paths::remove_db(&search_path);
        let mut vault = Vault::open_at(":memory:").unwrap();
        vault.open().unwrap();
        let rows: Vec<_> = (1..=60)
            .map(|n| {
                let mut m = history_message("chat", n);
                m.text = format!("reuniao {n}");
                m
            })
            .collect();
        vault.history_commit(&rows, &[], &[], &[]).unwrap();
        let mut store = Store::default();
        store.search.open_at(&vault, &search_path);
        let mut cursor = store.index_page(&vault, "chat", None, 25).unwrap();
        assert_eq!(store.search.search("reuniao", None, 1000).len(), 25);
        assert!(!store.search.has_chat("chat"));
        let mut slices = 1;
        while let Some(at) = cursor {
            cursor = store.index_page(&vault, "chat", Some(&at), 25).unwrap();
            slices += 1;
        }
        assert_eq!(slices, 3);
        assert_eq!(store.search.search("reuniao", None, 1000).len(), 60);
        assert!(store.search.has_chat("chat"));
        crate::paths::remove_db(&search_path);
    }

    #[test]
    fn durable_history_pending_removals_filter_merges_and_resident_flush() {
        let mut vault = Vault::open_at(":memory:").unwrap();
        vault.open().unwrap();
        let mut store = Store::default();
        store.hydrated.insert("chat".into());
        store.add_message(history_message("chat", 1));
        store.save_checked(&vault).unwrap();
        assert!(store.remove_messages("chat", &["00001".into()]));
        assert!(!store.merge_page("chat", vec![history_message("chat", 1)]));
        assert!(!store.add_message(history_message("chat", 1)));
        assert!(!store.hydrate_id(&vault, "chat", "00001"));
        store.add_message(history_message("old@lid", 1));
        store.learn_alias("old@lid", "chat");
        assert!(store.messages_for("chat").is_empty());
        store
            .messages
            .get_mut("chat")
            .unwrap()
            .push(history_message("chat", 1));
        store.save_checked(&vault).unwrap();
        assert!(store.messages_for("chat").is_empty());
        assert!(store.pending_removals.is_empty());
        store.add_message(history_message("chat", 2));
        store.save_checked(&vault).unwrap();
        let mut restarted = Store::default();
        restarted.hydrate(&vault, "chat");
        assert_eq!(restarted.messages_for("chat").len(), 1);
        assert_eq!(restarted.messages_for("chat")[0].id, "00002");
        assert!(vault.history_id("chat", "00001").unwrap().is_none());
    }

    #[test]
    fn durable_history_legacy_migration_rollback_and_account_isolation() {
        let mut vault = Vault::open_at(":memory:").unwrap();
        vault.open().unwrap();
        let legacy: Vec<_> = (0..610).map(|n| history_message("chat", n)).collect();
        vault
            .set_checked("store:msgs:chat", &to_json(&legacy))
            .unwrap();
        vault
            .set_checked("store:msgs:broken", "invalid json")
            .unwrap();
        vault
            .history_commit(
                &[history_message("broken", 900)],
                &["broken".into()],
                &[],
                &[],
            )
            .unwrap();
        assert_eq!(vault.history_page("broken", None, 1000).unwrap().len(), 1);
        assert!(vault.get("store:msgs:chat").is_some());
        assert!(vault.get("store:msgs:broken").is_some());
        let mut store = Store::default();
        store.hydrate(&vault, "chat");
        assert_eq!(store.messages_for("chat").len(), FIRST_PAGE);
        assert!(vault.get("store:msgs:chat").is_none());
        assert_eq!(vault.history_page("chat", None, 1000).unwrap().len(), 610);
        vault
            .set_checked("store:msgs:chat", &to_json(&legacy))
            .unwrap();
        assert_eq!(vault.history_page("chat", None, 1000).unwrap().len(), 610);
        vault.set_account("other");
        assert!(vault.history_page("chat", None, 1000).unwrap().is_empty());
        vault
            .history_commit(&[history_message("chat", 999)], &[], &[], &[])
            .unwrap();
        vault.set_account("");
        store.remove_messages("chat", &["00000".into()]);
        store.save_checked(&vault).unwrap();
        assert!(vault.history_id("chat", "00000").unwrap().is_none());
        store.clear_messages("chat");
        store.add_message(history_message("chat", 888));
        store.save_checked(&vault).unwrap();
        assert_eq!(vault.history_page("chat", None, 1000).unwrap().len(), 1);
        vault.set_account("other");
        assert_eq!(
            vault.history_page("chat", None, 1000).unwrap()[0].id,
            "00999"
        );
        vault.wipe_account("");
        assert_eq!(vault.history_page("chat", None, 1000).unwrap().len(), 1);
        vault.wipe_account("other");
        assert!(vault.history_page("chat", None, 1000).unwrap().is_empty());
    }

    #[test]
    fn durable_history_cold_alias_merge_and_delete_chat() {
        let mut vault = Vault::open_at(":memory:").unwrap();
        vault.open().unwrap();
        let source: Vec<_> = (0..620).map(|n| history_message("old@lid", n)).collect();
        vault
            .set_checked("store:msgs:old@lid", &to_json(&source))
            .unwrap();
        vault
            .history_commit(&[history_message("new", 900)], &[], &[], &[])
            .unwrap();
        let mut store = Store::default();
        store.learn_alias("old@lid", "new");
        store.save_checked(&vault).unwrap();
        assert!(
            vault
                .history_page("old@lid", None, 1000)
                .unwrap()
                .is_empty()
        );
        let merged = vault.history_page("new", None, 1000).unwrap();
        assert_eq!(merged.len(), 621);
        assert!(merged.iter().all(|m| m.jid == "new"));
        store.delete_chat("new");
        store.save_checked(&vault).unwrap();
        assert!(vault.history_page("new", None, 1000).unwrap().is_empty());
    }

    #[test]
    fn sidebar_time_uses_calendar_day_boundaries() {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 1, 2).unwrap();
        let at = |year, month, day, hour, minute| {
            chrono::NaiveDate::from_ymd_opt(year, month, day)
                .unwrap()
                .and_hms_opt(hour, minute, 0)
                .unwrap()
        };
        assert_eq!(format_time(0), "");
        assert_eq!(format_time_at(at(2026, 1, 2, 9, 5), now), "09:05");
        assert_eq!(
            format_time_at(at(2026, 1, 1, 23, 59), now),
            t("day.yesterday")
        );
        for (day, key) in [
            (31, "day.wednesday"),
            (30, "day.tuesday"),
            (29, "day.monday"),
            (28, "day.sunday"),
            (27, "day.saturday"),
        ] {
            assert_eq!(format_time_at(at(2025, 12, day, 23, 59), now), t(key));
        }
        assert_eq!(format_time_at(at(2025, 12, 26, 23, 59), now), "26/12");
        assert_eq!(format_time_at(at(2025, 1, 2, 9, 5), now), "02/01");
        assert_eq!(format_time_at(at(2026, 1, 3, 9, 5), now), "03/01");
        let now = chrono::NaiveDate::from_ymd_opt(2026, 1, 4).unwrap();
        assert_eq!(format_time_at(at(2026, 1, 2, 0, 0), now), t("day.friday"));
        assert_eq!(format_time_at(at(2026, 1, 1, 0, 0), now), t("day.thursday"));
    }

    #[test]
    fn sidebar_time_uses_local_dates_across_offset_changes() {
        for (message, now, key) in [
            (
                "2026-03-07T23:30:00-05:00",
                "2026-03-09T00:15:00-04:00",
                "day.saturday",
            ),
            (
                "2026-10-31T00:15:00-04:00",
                "2026-11-01T23:30:00-05:00",
                "day.yesterday",
            ),
        ] {
            let message = chrono::DateTime::parse_from_rfc3339(message).unwrap();
            let now = chrono::DateTime::parse_from_rfc3339(now).unwrap();
            assert_eq!(
                format_time_at(message.naive_local(), now.date_naive()),
                t(key)
            );
        }
    }

    #[test]
    fn draft_sorting_preserves_pinned_precedence() {
        let mut store = Store::default();
        for (jid, timestamp, pinned, text, promoted) in [
            ("pin-new", 1, 20, "", 0),
            ("pin-old", 2, 10, "draft", 999),
            ("draft-new", 3, 0, "draft", 200),
            ("draft-old", 4, 0, "draft", 100),
            ("normal", 50, 0, "", 0),
            ("blank", 40, 0, " \n\t", 999),
            ("unpromoted", 30, 0, "draft", 0),
        ] {
            store.chats.insert(
                jid.into(),
                ChatMeta {
                    jid: jid.into(),
                    timestamp,
                    pinned,
                    ..Default::default()
                },
            );
            store.drafts.insert(
                jid.into(),
                Draft {
                    text: text.into(),
                    promoted,
                    ..Default::default()
                },
            );
        }
        assert_eq!(
            store
                .sorted_chats()
                .iter()
                .map(|chat| chat.jid.as_str())
                .collect::<Vec<_>>(),
            [
                "pin-new",
                "pin-old",
                "draft-new",
                "draft-old",
                "normal",
                "blank",
                "unpromoted"
            ]
        );
        assert_eq!(store.chats["draft-new"].timestamp, 3);
        assert_eq!(store.chats["draft-old"].timestamp, 4);
    }

    #[test]
    fn draft_removal_restores_timestamp_order() {
        let mut store = Store::default();
        for (jid, timestamp) in [("older", 10), ("newer", 20)] {
            store.chats.insert(
                jid.into(),
                ChatMeta {
                    jid: jid.into(),
                    timestamp,
                    ..Default::default()
                },
            );
        }
        store.drafts.insert(
            "older".into(),
            Draft {
                text: "draft".into(),
                promoted: 1,
                ..Default::default()
            },
        );
        assert_eq!(store.sorted_chats()[0].jid, "older");
        store.drafts.remove("older");
        assert_eq!(
            store
                .sorted_chats()
                .iter()
                .map(|chat| chat.jid.as_str())
                .collect::<Vec<_>>(),
            ["newer", "older"]
        );
        assert_eq!(store.chats["older"].timestamp, 10);
        assert_eq!(store.chats["newer"].timestamp, 20);
    }

    #[test]
    fn draft_serialization_preserves_mentions() {
        let draft = Draft {
            text: "Hello @Alice and @Bob 👋".into(),
            mentions: vec![
                ("Alice".into(), "1@s.whatsapp.net".into()),
                ("Bob".into(), "2@lid".into()),
            ],
            promoted: u64::MAX,
        };
        let drafts = HashMap::from([("group@g.us".to_string(), draft.clone())]);
        let restored: HashMap<String, Draft> = serde_json::from_str(&to_json(&drafts)).unwrap();
        assert_eq!(restored["group@g.us"].text, draft.text);
        assert_eq!(restored["group@g.us"].mentions, draft.mentions);
        assert_eq!(restored["group@g.us"].promoted, draft.promoted);
    }

    #[test]
    fn draft_merge_keeps_newest_nonblank_draft_and_mentions() {
        let mut store = Store::default();
        for (source_text, source_promoted, target_text, target_promoted, expected) in [
            ("source", 20, "target", 10, "source"),
            ("source", 10, "target", 20, "target"),
            ("source", 10, "target", 10, "target"),
            (" \t", 30, "target", 20, "target"),
            ("source", 0, "", 20, "source"),
        ] {
            for (jid, text, promoted) in [
                ("from", source_text, source_promoted),
                ("into", target_text, target_promoted),
            ] {
                store.drafts.insert(
                    jid.into(),
                    Draft {
                        text: text.into(),
                        mentions: vec![(text.into(), jid.into())],
                        promoted,
                    },
                );
            }
            store.merge_jid("from", "into");
            assert!(!store.drafts.contains_key("from"));
            assert_eq!(store.drafts["into"].text, expected);
            assert_eq!(store.drafts["into"].mentions[0].0, expected);
        }
        store.drafts.remove("into");
        store.drafts.insert(
            "from".into(),
            Draft {
                text: "only source".into(),
                ..Default::default()
            },
        );
        store.merge_jid("from", "into");
        assert_eq!(store.drafts["into"].text, "only source");
    }

    #[test]
    fn delete_chat_removes_draft() {
        let mut store = Store::default();
        store.chats.insert(
            "chat".into(),
            ChatMeta {
                jid: "chat".into(),
                ..Default::default()
            },
        );
        store.drafts.insert(
            "chat".into(),
            Draft {
                text: "draft".into(),
                ..Default::default()
            },
        );
        store.delete_chat("chat");
        assert!(!store.chats.contains_key("chat"));
        assert!(!store.drafts.contains_key("chat"));
    }

    #[test]
    fn sidebar_counts_include_archived_and_community_groups() {
        let mut store = Store::default();
        for (jid, unread, community, shell) in [
            ("a@s.whatsapp.net", 3, "", false),
            ("b@g.us", 5, "community@g.us", false),
            ("community@g.us", 2, "", true),
            ("c@newsletter", 7, "", false),
        ] {
            store.chats.insert(
                jid.into(),
                ChatMeta {
                    jid: jid.into(),
                    unread,
                    community: community.into(),
                    is_community: shell,
                    archived: true,
                    ..Default::default()
                },
            );
        }
        assert_eq!(store.sidebar_unread_counts(), (2, 1, 2));
        store.chats.get_mut("a@s.whatsapp.net").unwrap().unread = u32::MAX;
        assert_eq!(store.sidebar_unread_counts(), (2, 1, 2));
        store.chats.get_mut("b@g.us").unwrap().unread = 0;
        assert_eq!(store.sidebar_unread_counts(), (1, 1, 1));
        for chat in store.chats.values_mut() {
            chat.unread = 0;
        }
        assert_eq!(store.sidebar_unread_counts(), (0, 0, 0));
    }

    #[test]
    fn missed_call_badge_clears_and_persists_seen_state() {
        let mut store = Store::default();
        store.upsert_call(
            "incoming",
            "a@s.whatsapp.net",
            "offer",
            false,
            false,
            1,
            false,
        );
        assert_eq!(store.unseen_calls(), 0);
        store.upsert_call(
            "incoming",
            "a@s.whatsapp.net",
            "timeout",
            false,
            false,
            1,
            false,
        );
        store.upsert_call(
            "outgoing",
            "a@s.whatsapp.net",
            "timeout",
            false,
            false,
            1,
            true,
        );
        assert_eq!(store.unseen_calls(), 1);
        store.mark_calls_seen();
        assert_eq!(store.unseen_calls(), 0);
        let restored: Vec<CallEntry> =
            serde_json::from_str(&serde_json::to_string(&store.calls).unwrap()).unwrap();
        assert!(restored.iter().all(|call| call.seen));
        let legacy: CallEntry = serde_json::from_str(r#"{"id":"old","jid":"a@s.whatsapp.net","video":false,"group":false,"status":"timeout","timestamp":1}"#).unwrap();
        assert!(!legacy.seen);
    }

    #[test]
    fn edit_versions_roundtrip_dedupe_and_out_of_order() {
        let mut m = crate::wa_map::system_message("g@g.us", "edit", 100, "original".into());
        assert!(m.record_edit("second".into(), 200));
        assert!(!m.record_edit("second".into(), 201));
        assert!(m.record_edit("current".into(), 400));
        assert!(m.record_edit("middle".into(), 300));
        assert_eq!(m.text, "current");
        assert!(!m.record_edit("second".into(), 200));
        let restored: StoredMessage =
            serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
        assert_eq!(
            restored
                .edit_versions
                .iter()
                .map(|v| v.text.as_str())
                .collect::<Vec<_>>(),
            ["original", "second", "middle", "current"]
        );
        assert_eq!(restored.edit_versions[0].timestamp, Some(100));
        let mut value = serde_json::to_value(&m).unwrap();
        value.as_object_mut().unwrap().remove("edit_versions");
        value.as_object_mut().unwrap().remove("receipts");
        let mut legacy: StoredMessage = serde_json::from_value(value).unwrap();
        assert!(legacy.edit_versions.is_empty());
        assert!(legacy.record_edit("observed".into(), 500));
        assert_eq!(legacy.edit_versions[0].timestamp, None);
    }

    #[test]
    fn receipts_promote_without_inventing_times_and_group_canonical_roster() {
        let mut store = Store::default();
        store.set_self(&["self@s.whatsapp.net"]);
        store.learn_alias("person@lid", "person@s.whatsapp.net");
        let mut m = crate::wa_map::system_message("g@g.us", "receipt", 100, "body".into());
        m.from_me = true;
        store.add_message(m);
        assert!(
            !store
                .receipt_participants(&store.messages_for("g@g.us")[0])
                .0
        );
        assert!(store.apply_receipt("g@g.us", "receipt", "person@lid", 4, 400));
        assert!(store.apply_receipt("g@g.us", "receipt", "person@s.whatsapp.net", 3, 300));
        assert!(store.apply_receipt("g@g.us", "receipt", "person@lid", 3, 350));
        assert!(!store.apply_receipt("g@g.us", "receipt", "self@s.whatsapp.net", 4, 200));
        store.set_members(
            "g@g.us",
            [
                "person@s.whatsapp.net",
                "person@lid",
                "self@s.whatsapp.net",
                "other@s.whatsapp.net",
            ]
            .iter()
            .map(|jid| Member {
                jid: (*jid).into(),
                phone: String::new(),
                name: String::new(),
                admin: false,
            })
            .collect(),
        );
        let m = &store.messages_for("g@g.us")[0];
        let (known, rows) = store.receipt_participants(m);
        assert!(known);
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows.iter()
                .find(|(jid, _)| jid == "person@s.whatsapp.net")
                .unwrap()
                .1
                .status(),
            4
        );
        assert_eq!(
            rows.iter()
                .find(|(jid, _)| jid == "other@s.whatsapp.net")
                .unwrap()
                .1
                .status(),
            0
        );
        let restored: StoredMessage =
            serde_json::from_str(&serde_json::to_string(m).unwrap()).unwrap();
        let receipt = &restored.receipts["person@s.whatsapp.net"];
        assert_eq!(receipt.delivered, Some(300));
        assert_eq!(receipt.read, Some(400));
        // `other` has not received it, so the group as a whole is not read.
        assert!(restored.status < 3);
        let mut only_read = ParticipantReceipt::default();
        only_read.promote(4, 500);
        assert_eq!(only_read.status(), 4);
        assert_eq!(only_read.delivered, None);
        let mut no_time = ParticipantReceipt::default();
        no_time.promote(3, 0);
        assert_eq!(no_time.status(), 3);
        assert_eq!(no_time.delivered, None);
    }

    #[test]
    fn private_legacy_receipts_keep_status_without_fabricated_time() {
        let store = Store::default();
        let mut m =
            crate::wa_map::system_message("peer@s.whatsapp.net", "private", 100, "body".into());
        m.from_me = true;
        m.status = 4;
        let (known, rows) = store.receipt_participants(&m);
        assert!(known);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].1.status(), 4);
        assert_eq!(rows[0].1.read, None);
        assert_eq!(rows[0].1.delivered, None);
        m.from_me = false;
        assert!(store.receipt_participants(&m).1.is_empty());
    }

    #[test]
    fn deleting_message_discards_observed_edit_bodies() {
        let mut store = Store::default();
        let mut m =
            crate::wa_map::system_message("peer@s.whatsapp.net", "deleted", 100, "original".into());
        m.record_edit("updated".into(), 200);
        store.add_message(m);
        assert!(store.mark_deleted("peer@s.whatsapp.net", "deleted"));
        let m = &store.messages_for("peer@s.whatsapp.net")[0];
        assert!(m.edit_versions.is_empty());
        assert!(m.text.is_empty());
    }

    fn audio_message(ptt: Option<bool>) -> StoredMessage {
        let raw = pb!(wa::Message {
            audio_message: pb!(wa::message::AudioMessage {
                ptt: ptt,
                seconds: Some(65),
            })
            .into(),
        });
        let mut stored =
            crate::wa_map::system_message("123@s.whatsapp.net", "audio", 100, String::new());
        stored.kind = MessageKind::Audio;
        stored.duration_sec = 65;
        stored.raw = Some(Arc::new(raw));
        stored
    }

    #[test]
    fn audio_documents_are_detected_without_known_formats() {
        let mut message = audio_message(None);
        message.raw = None;
        assert!(message.is_audio());
        message.kind = MessageKind::Doc;
        for mime in [
            "audio/mpeg",
            "audio/x-unrecognized",
            " Audio/X-New ; codecs=test",
        ] {
            message.mimetype = mime.into();
            assert!(message.is_audio());
            assert!(!message.is_voice_message());
        }
        for mime in ["", "audio/", "audio", "application/ogg", "video/mp4"] {
            message.mimetype = mime.into();
            assert!(!message.is_audio());
        }
        message.raw = Some(Arc::new(pb!(wa::Message {
            document_message: pb!(wa::message::DocumentMessage {
                mimetype: Some("audio/x-unrecognized".into()),
                file_name: Some("recording".into()),
            })
            .into(),
        })));
        assert!(message.is_audio());
        assert!(message.audio_format(None).is_empty());
        assert_eq!(message.audio_filename(None), "recording");
        message.kind = MessageKind::Video;
        message.mimetype = "audio/mpeg".into();
        assert!(!message.is_audio());
    }

    #[test]
    fn audio_documents_keep_local_listened_state_without_played_receipts() {
        let mut message = audio_message(None);
        message.kind = MessageKind::Doc;
        message.mimetype = "audio/x-unrecognized".into();
        message.duration_sec = 0;
        message.raw = None;
        let jid = message.jid.clone();
        let id = message.id.clone();
        let mut store = Store::default();
        store.add_message(message);
        store.dirty_jids.clear();
        assert!(store.mark_listened(&jid, &id));
        assert!(!store.mark_listened(&jid, &id));
        assert!(store.dirty_jids.contains(&jid));
        let restored: StoredMessage =
            serde_json::from_str(&serde_json::to_string(&store.messages_for(&jid)[0]).unwrap())
                .unwrap();
        assert!(restored.is_audio());
        assert!(restored.listened);
        assert!(!restored.played_sent);
        assert_eq!(format_duration(restored.duration_sec), "0:00");
    }

    #[test]
    fn audio_listened_defaults_and_is_independent_of_receipts() {
        let mut message = audio_message(Some(true));
        message.read_sent = true;
        message.status = 5;
        let legacy = serde_json::to_value(&message).unwrap();
        assert!(legacy.get("listened").is_none());
        assert!(legacy.get("played_sent").is_none());
        let restored: StoredMessage = serde_json::from_value(legacy).unwrap();
        assert!(!restored.listened);
        assert!(!restored.played_sent);
        let mut store = Store::default();
        let jid = message.jid.clone();
        let id = message.id.clone();
        store.add_message(message);
        store.dirty_jids.clear();
        assert!(store.mark_listened(&jid, &id));
        assert!(store.dirty_jids.contains(&jid));
        assert!(!store.mark_listened(&jid, &id));
        assert!(!store.mark_listened(&jid, "missing"));
        let message = &store.messages_for(&jid)[0];
        assert!(message.listened);
        assert!(message.read_sent);
        assert!(!message.played_sent);
        store.mark_played_sent(&jid, &id);
        let restored: StoredMessage =
            serde_json::from_str(&serde_json::to_string(&store.messages_for(&jid)[0]).unwrap())
                .unwrap();
        assert!(restored.listened);
        assert!(restored.played_sent);
        let mut text = history_message(&jid, 1);
        text.status = 5;
        let text_id = text.id.clone();
        store.add_message(text);
        assert!(!store.mark_listened(&jid, &text_id));
    }

    #[test]
    fn audio_listened_survives_vault_reload() {
        let path =
            std::env::temp_dir().join(format!("zapive_audio_listened_{}.db", std::process::id()));
        crate::paths::remove_db(&path);
        {
            let mut vault = Vault::open_at(&path.to_string_lossy()).unwrap();
            vault.open().unwrap();
            let mut store = Store::default();
            let message = audio_message(Some(true));
            let jid = message.jid.clone();
            let id = message.id.clone();
            store.add_message(message);
            store.hydrated.insert(jid.clone());
            store.save_checked(&vault).unwrap();
            assert!(store.mark_listened(&jid, &id));
            store.save_checked(&vault).unwrap();
            let mut reloaded = Store::default();
            reloaded.hydrate(&vault, &jid);
            let message = reloaded
                .messages_for(&jid)
                .iter()
                .find(|m| m.id == id)
                .unwrap();
            assert!(message.listened);
            assert!(!message.read_sent);
            assert!(!message.played_sent);
        }
        crate::paths::remove_db(&path);
    }

    #[test]
    fn audio_format_uses_known_metadata_without_inventing_values() {
        let mut message = audio_message(Some(false));
        assert!(message.audio_format(None).is_empty());
        assert_eq!(message.audio_format(Some("/music/original.opus")), "OPUS");
        message.mimetype = "audio/ogg; codecs=opus".into();
        assert_eq!(message.audio_format(None), "OGG");
        message.mimetype = "audio/opus".into();
        assert_eq!(message.audio_format(None), "OPUS");
        message.kind = MessageKind::Doc;
        message.raw = Some(Arc::new(pb!(wa::Message {
            document_message: pb!(wa::message::DocumentMessage {
                mimetype: Some("audio/ogg".into()),
                file_name: Some("original.opus".into()),
                file_length: Some(204 * 1024),
            })
            .into(),
        })));
        assert_eq!(message.audio_filename(None), "original.opus");
        assert_eq!(message.audio_format(None), "OPUS");
        assert_eq!(
            crate::media::format_size(
                crate::media::expected_bytes(message.raw.as_ref().unwrap()).unwrap()
            ),
            "204.0 KB"
        );
    }

    #[test]
    fn audio_preview_distinguishes_ptt_and_defaults_to_file() {
        for ptt in [None, Some(false), Some(true)] {
            let stored = audio_message(ptt);
            assert_eq!(stored.is_voice_message(), ptt == Some(true));
            let label = t(if ptt == Some(true) {
                "preview.voice"
            } else {
                "preview.audio"
            });
            assert_eq!(preview_body(&stored), format!("{label} (1:05)"));
            assert_eq!(
                quoted_summary(stored.raw.as_ref().unwrap()),
                preview_body(&stored)
            );
            let restored: StoredMessage =
                serde_json::from_str(&serde_json::to_string(&stored).unwrap()).unwrap();
            assert_eq!(restored.is_voice_message(), stored.is_voice_message());
        }
        let mut stored = audio_message(Some(true));
        stored.raw = None;
        stored.duration_sec = 0;
        assert!(!stored.is_voice_message());
        assert_eq!(preview_body(&stored), t("preview.audio"));
    }

    #[test]
    fn audio_filename_uses_only_original_sources_or_document_names() {
        let mut stored = audio_message(Some(false));
        assert_eq!(
            stored.audio_filename(Some(r"D:\Music\original song.mp3")),
            "original song.mp3"
        );
        assert_eq!(
            stored.audio_filename(Some("/music/original.flac")),
            "original.flac"
        );
        assert_eq!(stored.audio_filename(None), t("audio.fallback_name"));
        stored.kind = MessageKind::Doc;
        stored.raw = Some(Arc::new(pb!(wa::Message {
            document_message: pb!(wa::message::DocumentMessage {
                mimetype: Some("audio/mpeg".into()),
                file_name: Some("received.mp3".into()),
            })
            .into(),
        })));
        assert_eq!(stored.audio_filename(None), "received.mp3");
        assert_eq!(stored.audio_filename(Some("")), "received.mp3");
    }

    #[test]
    fn audio_preview_refresh_preserves_prefix_and_newer_chat_metadata() {
        let mut store = Store::default();
        let mut stored = audio_message(Some(true));
        stored.from_me = true;
        let jid = stored.jid.clone();
        store.add_message(stored.clone());
        store.chats.get_mut(&jid).unwrap().preview = "old preview".into();
        store.refresh_audio_preview(&jid);
        assert_eq!(
            store.chats[&jid].preview,
            format!("✓ {}", preview_body(&stored))
        );
        store.chats.get_mut(&jid).unwrap().timestamp += 1;
        store.chats.get_mut(&jid).unwrap().preview = "newer preview".into();
        store.refresh_audio_preview(&jid);
        assert_eq!(store.chats[&jid].preview, "newer preview");
    }

    #[test]
    fn builtin_filters_use_protocol_type_not_names_or_label_ids() {
        for list_type in [1, 2, 3] {
            for name in [
                "Unread",
                "Não lidas",
                "Groups",
                "Grupos",
                "Favorites",
                "Favoritos",
                "renamed",
            ] {
                let label = Label {
                    id: "123".into(),
                    name: name.into(),
                    list_type: Some(list_type),
                    ..Default::default()
                };
                assert!(label.is_builtin_filter());
                let restored: Label =
                    serde_json::from_str(&serde_json::to_string(&label).unwrap()).unwrap();
                assert!(restored.is_builtin_filter());
            }
        }
        for list_type in [None, Some(0), Some(4), Some(5), Some(6), Some(7), Some(12)] {
            for id in ["1", "2", "3", "unread", "groups", "favorites"] {
                let label = Label {
                    id: id.into(),
                    name: "Unread".into(),
                    list_type,
                    ..Default::default()
                };
                assert!(!label.is_builtin_filter());
            }
        }
        let legacy: Label = serde_json::from_str(r#"{"id":"1","name":"Groups"}"#).unwrap();
        assert!(!legacy.is_builtin_filter());
    }

    fn text_msg(jid: &str, id: &str, text: &str) -> StoredMessage {
        let mut m = crate::wa_map::system_message(jid, id, 1, text.to_string());
        m.kind = MessageKind::Text;
        m
    }

    #[test]
    fn mark_deleted_wipes_the_body_mark_revoked_keeps_it() {
        let mut store = Store::default();
        store.add_message(text_msg("a@g.us", "1", "hello"));
        store.add_message(text_msg("a@g.us", "2", "world"));

        // "Apply deletions" off: the message stays, only flagged.
        assert!(store.mark_revoked("a@g.us", "1"));
        let kept = store
            .messages_for("a@g.us")
            .iter()
            .find(|m| m.id == "1")
            .unwrap();
        assert!(kept.revoked);
        assert!(!kept.deleted);
        assert_eq!(kept.text, "hello");

        // "Apply deletions" on (or a revoke from this account's own
        // devices): the destructive path wipes the body.
        assert!(store.mark_deleted("a@g.us", "2"));
        let wiped = store
            .messages_for("a@g.us")
            .iter()
            .find(|m| m.id == "2")
            .unwrap();
        assert!(wiped.revoked);
        assert!(wiped.deleted);
        assert!(wiped.text.is_empty());

        // Idempotent: a repeat reports no change and doesn't clobber
        // anything already set.
        assert!(!store.mark_revoked("a@g.us", "1"));
        assert!(!store.mark_deleted("a@g.us", "2"));
    }
    fn receipt(level: u32) -> ParticipantReceipt {
        let mut r = ParticipantReceipt::default();
        r.promote(level, 10);
        r
    }

    #[test]
    fn group_turns_blue_only_when_every_other_member_read() {
        let others = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        let mut got: HashMap<String, ParticipantReceipt> = HashMap::new();
        got.insert("a".into(), receipt(4));
        assert_eq!(aggregate_status(true, 2, 4, &got, &others), 2);
        got.insert("b".into(), receipt(4));
        assert_eq!(aggregate_status(true, 2, 4, &got, &others), 2);
        got.insert("c".into(), receipt(3));
        assert_eq!(aggregate_status(true, 2, 4, &got, &others), 3);
        got.insert("c".into(), receipt(5));
        assert_eq!(aggregate_status(true, 3, 4, &got, &others), 4);
    }

    #[test]
    fn group_with_unknown_roster_never_passes_the_server_ack() {
        let mut got: HashMap<String, ParticipantReceipt> = HashMap::new();
        got.insert("a".into(), receipt(4));
        assert_eq!(aggregate_status(true, 2, 4, &got, &[]), 2);
        assert_eq!(aggregate_status(true, 1, 3, &got, &[]), 2);
    }

    #[test]
    fn direct_chat_takes_the_highest_and_never_regresses() {
        let got: HashMap<String, ParticipantReceipt> = HashMap::new();
        assert_eq!(aggregate_status(false, 2, 4, &got, &[]), 4);
        assert_eq!(aggregate_status(false, 4, 3, &got, &[]), 4);
    }

    #[test]
    fn apply_receipt_in_a_group_waits_for_the_whole_roster() {
        let mut store = Store::default();
        store.set_self(&["me@s.whatsapp.net"]);
        store.members.insert(
            "g@g.us".into(),
            ["me@s.whatsapp.net", "a@s.whatsapp.net", "b@s.whatsapp.net"]
                .iter()
                .map(|j| Member {
                    jid: j.to_string(),
                    phone: String::new(),
                    name: String::new(),
                    admin: false,
                })
                .collect(),
        );
        let mut m = text_msg("g@g.us", "1", "hi");
        m.from_me = true;
        m.status = 2;
        store.add_message(m);
        store.apply_receipt("g@g.us", "1", "a@s.whatsapp.net", 4, 5);
        assert_eq!(store.messages_for("g@g.us")[0].status, 2);
        store.apply_receipt("g@g.us", "1", "b@s.whatsapp.net", 4, 6);
        assert_eq!(store.messages_for("g@g.us")[0].status, 4);
    }

    fn poll_msg(id: &str, ts: i64) -> StoredMessage {
        let mut m = text_msg("a@g.us", id, "poll");
        m.timestamp = ts;
        m
    }

    fn votes(entries: &[(&str, &[&str], i64)]) -> HashMap<String, PollVote> {
        entries
            .iter()
            .map(|(voter, picked, ts)| {
                (
                    voter.to_string(),
                    PollVote {
                        options: picked.iter().map(|name| poll_option_hash(name)).collect(),
                        timestamp_ms: *ts,
                    },
                )
            })
            .collect()
    }

    fn names(options: &[&str]) -> Vec<String> {
        options.iter().map(|o| o.to_string()).collect()
    }

    #[test]
    fn tally_counts_votes_per_option_and_flags_mine() {
        let options = names(&["Pizza", "Sushi", "Tacos"]);
        let all = votes(&[
            ("me", &["Pizza"], 3),
            ("a@s.whatsapp.net", &["Pizza", "Tacos"], 1),
            ("b@s.whatsapp.net", &["Sushi"], 2),
        ]);
        let tally = tally_poll(&options, &all, "me", |jid| {
            if jid == "me" {
                "You".into()
            } else {
                jid.split('@').next().unwrap().to_string()
            }
        });
        assert_eq!(tally[0].votes, 2);
        assert!(tally[0].voted);
        assert_eq!(tally[0].voters, vec!["a".to_string(), "You".to_string()]);
        assert_eq!(tally[1].votes, 1);
        assert!(!tally[1].voted);
        assert_eq!(tally[2].votes, 1);
        assert_eq!(tally[2].voters, vec!["a".to_string()]);
        assert_eq!(poll_voter_count(&all), 3);
    }

    #[test]
    fn tally_ignores_unknown_hashes_and_empty_votes() {
        let options = names(&["Yes", "No"]);
        let mut all = votes(&[("a", &["Maybe"], 1), ("b", &[], 2)]);
        all.insert(
            "c".into(),
            PollVote {
                options: vec!["zz".into()],
                timestamp_ms: 3,
            },
        );
        let tally = tally_poll(&options, &all, "me", |jid| jid.to_string());
        assert!(tally.iter().all(|t| t.votes == 0 && !t.voted));
        assert_eq!(poll_voter_count(&all), 2);
    }

    #[test]
    fn selection_single_choice_replaces_and_toggles_off() {
        let options = names(&["A", "B", "C"]);
        assert_eq!(
            next_poll_selection(&options, &[], 1, false),
            Some(names(&["B"]))
        );
        assert_eq!(
            next_poll_selection(&options, &names(&["A"]), 2, false),
            Some(names(&["C"]))
        );
        assert_eq!(
            next_poll_selection(&options, &names(&["B"]), 1, false),
            Some(Vec::new())
        );
    }

    #[test]
    fn selection_multi_choice_flips_one_and_keeps_option_order() {
        let options = names(&["A", "B", "C"]);
        assert_eq!(
            next_poll_selection(&options, &names(&["C"]), 0, true),
            Some(names(&["A", "C"]))
        );
        assert_eq!(
            next_poll_selection(&options, &names(&["A", "C"]), 2, true),
            Some(names(&["A"]))
        );
        assert_eq!(
            next_poll_selection(&options, &names(&["A"]), 0, true),
            Some(Vec::new())
        );
    }

    #[test]
    fn selection_rejects_out_of_range_index() {
        let options = names(&["A", "B"]);
        assert_eq!(next_poll_selection(&options, &[], 2, false), None);
        assert_eq!(next_poll_selection(&[], &[], 0, true), None);
    }

    #[test]
    fn newer_vote_replaces_older_and_stale_votes_are_dropped() {
        let mut store = Store::default();
        store.add_message(poll_msg("p", 10));
        assert!(store.apply_poll_vote("a@g.us", "p", "a", vec!["x".into()], 100));
        assert!(!store.apply_poll_vote("a@g.us", "p", "a", vec!["y".into()], 50));
        assert!(!store.apply_poll_vote("a@g.us", "p", "a", vec!["y".into()], 100));
        assert!(store.apply_poll_vote("a@g.us", "p", "a", vec!["y".into()], 101));
        assert_eq!(
            store.messages_for("a@g.us")[0].poll_votes["a"].options,
            vec!["y".to_string()]
        );
        assert!(!store.apply_poll_vote("a@g.us", "missing", "a", vec![], 1));
    }

    #[test]
    fn active_pins_drop_expired_and_sort_newest_first() {
        let mut expired = poll_msg("old", 1);
        expired.pinned_until = 99;
        let mut soon = poll_msg("soon", 2);
        soon.pinned_until = 200;
        let mut later = poll_msg("later", 3);
        later.pinned_until = 900;
        let unpinned = poll_msg("plain", 4);
        let mut deleted = poll_msg("gone", 5);
        deleted.pinned_until = 900;
        deleted.deleted = true;
        let list = vec![expired, soon, later, unpinned, deleted];
        let ids: Vec<&str> = active_pins(&list, 100)
            .iter()
            .map(|m| m.id.as_str())
            .collect();
        assert_eq!(ids, vec!["later", "soon"]);
        assert!(active_pins(&list, 1000).is_empty());
        assert!(active_pins(&list, 200).iter().all(|m| m.id == "later"));
    }

    #[test]
    fn adjacent_selection_wraps_in_both_directions() {
        assert_eq!(adjacent_index(Some(0), 3, 1), Some(1));
        assert_eq!(adjacent_index(Some(2), 3, 1), Some(0));
        assert_eq!(adjacent_index(Some(0), 3, -1), Some(2));
        assert_eq!(adjacent_index(Some(1), 3, -1), Some(0));
        assert_eq!(adjacent_index(Some(0), 1, 1), Some(0));
        assert_eq!(adjacent_index(Some(0), 1, -1), Some(0));
    }

    #[test]
    fn adjacent_selection_without_current_starts_at_the_ends() {
        assert_eq!(adjacent_index(None, 4, 1), Some(0));
        assert_eq!(adjacent_index(None, 4, -1), Some(3));
        assert_eq!(adjacent_index(None, 0, 1), None);
        assert_eq!(adjacent_index(Some(0), 0, -1), None);
    }

    #[test]
    fn shortcut_index_is_bounds_checked() {
        assert_eq!(shortcut_index(0, 3), Some(0));
        assert_eq!(shortcut_index(2, 3), Some(2));
        assert_eq!(shortcut_index(3, 3), None);
        assert_eq!(shortcut_index(8, 0), None);
        assert_eq!(shortcut_index(-1, 5), None);
    }

    #[test]
    fn starred_messages_are_newest_first_and_filterable() {
        let mut store = Store::default();
        for (jid, id, ts, starred) in [
            ("a@g.us", "1", 10, true),
            ("a@g.us", "2", 30, true),
            ("b@g.us", "3", 20, true),
            ("b@g.us", "4", 40, false),
        ] {
            let mut m = text_msg(jid, id, "x");
            m.timestamp = ts;
            m.starred = starred;
            store.add_message(m);
        }
        let all: Vec<&str> = store
            .starred_messages(None)
            .iter()
            .map(|m| m.id.as_str())
            .collect();
        assert_eq!(all, vec!["2", "3", "1"]);
        let one: Vec<&str> = store
            .starred_messages(Some("a@g.us"))
            .iter()
            .map(|m| m.id.as_str())
            .collect();
        assert_eq!(one, vec!["2", "1"]);
    }

    #[test]
    fn reaction_groups_order_by_count_and_skip_empty() {
        let mut reactions = HashMap::new();
        reactions.insert("a".to_string(), "👍".to_string());
        reactions.insert("b".to_string(), "❤".to_string());
        reactions.insert("c".to_string(), "👍".to_string());
        reactions.insert("d".to_string(), String::new());
        let groups = reaction_groups(&reactions);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].0, "👍");
        assert_eq!(groups[0].1, vec!["a".to_string(), "c".to_string()]);
        assert_eq!(groups[1].0, "❤");
    }
}
