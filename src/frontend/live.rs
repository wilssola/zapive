use std::fmt;
use std::sync::mpsc::{Receiver, Sender};

use super::calls::CallVm;
use super::chat_list::{ChatListItem, chat_list_named};
use super::conversation::{
    AudioPayload, DeliveryStatus, DocumentPayload, ImagePayload, MessageFlags, MessagePayload,
    MessageVm, ReplyOptionsPayload, SenderVm, TextRun, VideoPayload, parse_runs,
};
use super::i18n::Locale;
use super::settings::AppSettings;
use super::status::StatusVm;
use super::updates::{UpdatePhase, UpdateVm};
use crate::store::{ChatMeta, MessageKind, StoredMessage, format_time};

#[derive(Clone, Default, PartialEq, Eq)]
pub struct ContactVm {
    pub jid: String,
    pub name: String,
    pub initial: String,
    pub color_idx: usize,
}

impl std::fmt::Debug for ContactVm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ContactVm")
            .field("jid", &format_args!("[redacted]"))
            .field("name", &format_args!("[redacted]"))
            .field("initial", &format_args!("[redacted]"))
            .field("color_idx", &self.color_idx)
            .finish()
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct QrVm {
    pub code: String,
    pub expires_in_secs: u32,
    // i18n key of the pairing failure (pairing.throttled, pairing.qr_expired,
    // ...). None while the code is valid; never a raw error string.
    pub failure_key: Option<&'static str>,
}

impl std::fmt::Debug for QrVm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QrVm")
            .field("code", &format_args!("[redacted]"))
            .field("expires_in_secs", &self.expires_in_secs)
            .field("failure_key", &self.failure_key)
            .finish()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AutoDownloadVm {
    pub photos: bool,
    pub audio: bool,
    pub video: bool,
    pub documents: bool,
    pub stickers: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SettingsVm {
    pub locale: Option<Locale>,
    pub dark: bool,
    pub translucent: bool,
    pub app: AppSettings,
    pub send_receipts: bool,
    pub apply_deletions: bool,
    pub auto_download: AutoDownloadVm,
    pub wallpaper_custom: bool,
    pub pin_set: bool,
    pub mcp_enabled: bool,
    pub mcp_port: u16,
}

#[derive(Clone, Default, PartialEq)]
pub struct ActiveConversation {
    pub jid: String,
    pub messages: Vec<MessageVm>,
}

impl std::fmt::Debug for ActiveConversation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ActiveConversation")
            .field("jid", &format_args!("[redacted]"))
            .field("messages", &self.messages)
            .finish()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrivacyVm {
    pub locked: bool,
    pub pin_set: bool,
    pub veil: bool,
    pub blur_names: bool,
    pub blur_photos: bool,
    pub blur_messages: bool,
    pub blur_media: bool,
}

// Playback rates the bridge cycles through (src/bridge/audio.rs RATES).
pub const AUDIO_RATES: [f32; 5] = [1.0, 1.5, 2.0, 2.5, 3.0];

// The voice note or audio file currently playing or paused. Only the bridge
// owns the decoder; the UI receives this view and never the samples.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioVm {
    pub message_id: String,
    pub jid: String,
    // Name shown on the mini player (contact or group title).
    pub title: String,
    pub playing: bool,
    // 0.0..=1.0 of the total duration.
    pub progress: f32,
    pub position_label: String,
    pub duration_label: String,
    // Index into AUDIO_RATES.
    pub rate_index: usize,
    pub voice_note: bool,
}

// The recording bar. `preview` is the paused take being listened to before
// it is sent (Slint rec-previewing).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecordingVm {
    pub paused: bool,
    pub previewing: bool,
    pub view_once: bool,
    pub elapsed_label: String,
}

#[derive(Clone, Default, PartialEq)]
pub struct Snapshot {
    pub chats: Vec<ChatListItem>,
    pub accounts: Vec<String>,
    pub active: Option<ActiveConversation>,
    pub contacts: Vec<ContactVm>,
    pub qr: Option<QrVm>,
    pub update: UpdateVm,
    pub settings: SettingsVm,
    pub call: Option<CallVm>,
    pub status: Option<StatusVm>,
    pub privacy: PrivacyVm,
    // Mini player: `Some` while a note plays outside its own chat.
    pub audio: Option<AudioVm>,
    // `Some` while a recording is active (including paused or previewing).
    pub recording: Option<RecordingVm>,
}

impl std::fmt::Debug for Snapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Snapshot")
            .field("chats", &self.chats)
            .field(
                "accounts",
                &format_args!("[redacted; {}]", self.accounts.len()),
            )
            .field("active", &self.active)
            .field("contacts", &self.contacts)
            .field("qr", &self.qr)
            .field("update", &self.update)
            .field("settings", &self.settings)
            .field("call", &self.call)
            .field("status", &self.status)
            .field("privacy", &self.privacy)
            .field("audio", &self.audio.as_ref().map(|_| "[present]"))
            .field("recording", &self.recording)
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum Event {
    ChatsChanged,
    MessagesChanged(String),
    AccountsChanged,
    QrChanged,
    PairingFailed(&'static str),
    UpdateChanged,
    CallChanged,
    StatusChanged,
    PrivacyChanged,
    AudioChanged,
    RecordingChanged,
}

impl fmt::Debug for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ChatsChanged => f.write_str("ChatsChanged"),
            Self::MessagesChanged(_) => f.write_str("MessagesChanged"),
            Self::AccountsChanged => f.write_str("AccountsChanged"),
            Self::QrChanged => f.write_str("QrChanged"),
            Self::PairingFailed(_) => f.write_str("PairingFailed"),
            Self::UpdateChanged => f.write_str("UpdateChanged"),
            Self::CallChanged => f.write_str("CallChanged"),
            Self::StatusChanged => f.write_str("StatusChanged"),
            Self::PrivacyChanged => f.write_str("PrivacyChanged"),
            Self::AudioChanged => f.write_str("AudioChanged"),
            Self::RecordingChanged => f.write_str("RecordingChanged"),
        }
    }
}

#[derive(Clone, PartialEq)]
pub enum Command {
    SendText { jid: String, text: String },
    OpenChat { jid: String },
    MarkRead { jid: String },
    SelectReplyOption { message_id: String, index: usize },
    SetSetting { key: String, value: String },
    UpdateCheck,
    UpdateApply,
    SwitchAccount(String),
    Logout,
    // Audio player (voice notes and files). `message_id` names the note; the
    // bridge resolves it against its own state, the UI never gets samples.
    AudioToggle { message_id: String },
    AudioSeek { message_id: String, fraction: f32 },
    AudioCycleRate,
    AudioStop,
    AudioMarkListened { message_id: String },
    // Recording bar.
    RecordStart,
    RecordPauseResume,
    RecordPreviewToggle,
    RecordCancel,
    RecordStop { send: bool },
}

impl fmt::Debug for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SendText { text, .. } => f
                .debug_struct("SendText")
                .field("len", &text.len())
                .finish(),
            Self::OpenChat { .. } => f.write_str("OpenChat"),
            Self::MarkRead { .. } => f.write_str("MarkRead"),
            Self::SelectReplyOption { .. } => f.write_str("SelectReplyOption"),
            Self::SetSetting { key, value } => f
                .debug_struct("SetSetting")
                .field("key", key)
                .field("value_len", &value.len())
                .finish(),
            Self::UpdateCheck => f.write_str("UpdateCheck"),
            Self::UpdateApply => f.write_str("UpdateApply"),
            Self::SwitchAccount(_) => f.write_str("SwitchAccount"),
            Self::Logout => f.write_str("Logout"),
            Self::AudioToggle { .. } => f.write_str("AudioToggle"),
            Self::AudioSeek { .. } => f.write_str("AudioSeek"),
            Self::AudioCycleRate => f.write_str("AudioCycleRate"),
            Self::AudioStop => f.write_str("AudioStop"),
            Self::AudioMarkListened { .. } => f.write_str("AudioMarkListened"),
            Self::RecordStart => f.write_str("RecordStart"),
            Self::RecordPauseResume => f.write_str("RecordPauseResume"),
            Self::RecordPreviewToggle => f.write_str("RecordPreviewToggle"),
            Self::RecordCancel => f.write_str("RecordCancel"),
            Self::RecordStop { send } => f.debug_struct("RecordStop").field("send", send).finish(),
        }
    }
}

#[derive(Clone, PartialEq)]
#[allow(dead_code)]
pub enum Request {
    SendQueued { jid: String, text: String },
    Select { jid: String },
    ReadChat { jid: String },
    SelectReplyOption { message_id: String, index: usize },
    SetSetting { key: String, value: String },
    UpdateCheck,
    UpdateApply,
    SwitchAccount(String),
    Logout,
    AudioToggle { message_id: String },
    AudioSeek { message_id: String, fraction: f32 },
    AudioCycleRate,
    AudioStop,
    AudioMarkListened { message_id: String },
    RecordStart,
    RecordPauseResume,
    RecordPreviewToggle,
    RecordCancel,
    RecordStop { send: bool },
}

impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SendQueued { text, .. } => f
                .debug_struct("SendQueued")
                .field("len", &text.len())
                .finish(),
            Self::Select { .. } => f.write_str("Select"),
            Self::ReadChat { .. } => f.write_str("ReadChat"),
            Self::SelectReplyOption { .. } => f.write_str("SelectReplyOption"),
            Self::SetSetting { .. } => f.write_str("SetSetting"),
            Self::UpdateCheck => f.write_str("UpdateCheck"),
            Self::UpdateApply => f.write_str("UpdateApply"),
            Self::SwitchAccount(_) => f.write_str("SwitchAccount"),
            Self::Logout => f.write_str("Logout"),
            Self::AudioToggle { .. } => f.write_str("AudioToggle"),
            Self::AudioSeek { .. } => f.write_str("AudioSeek"),
            Self::AudioCycleRate => f.write_str("AudioCycleRate"),
            Self::AudioStop => f.write_str("AudioStop"),
            Self::AudioMarkListened { .. } => f.write_str("AudioMarkListened"),
            Self::RecordStart => f.write_str("RecordStart"),
            Self::RecordPauseResume => f.write_str("RecordPauseResume"),
            Self::RecordPreviewToggle => f.write_str("RecordPreviewToggle"),
            Self::RecordCancel => f.write_str("RecordCancel"),
            Self::RecordStop { send } => f.debug_struct("RecordStop").field("send", send).finish(),
        }
    }
}

// Maps each UI command to the backend request the bridge sends today:
// `SendText` -> `Cmd::SendQueued` (the runtime builds the `outbox::Entry`
// and persists it, which needs bridge state); `MarkRead` -> `Cmd::MarkRead`
// (the runtime fills `ids` and `sender` from unread state, which the UI
// does not carry); `Logout` -> `Cmd::Logout`; `OpenChat` only selects the
// chat in the runtime, it sends nothing.
#[allow(dead_code)]
pub fn request_of(command: &Command) -> Request {
    match command {
        Command::SendText { jid, text } => Request::SendQueued {
            jid: jid.clone(),
            text: text.clone(),
        },
        Command::OpenChat { jid } => Request::Select { jid: jid.clone() },
        Command::MarkRead { jid } => Request::ReadChat { jid: jid.clone() },
        Command::SelectReplyOption { message_id, index } => Request::SelectReplyOption {
            message_id: message_id.clone(),
            index: *index,
        },
        Command::SetSetting { key, value } => Request::SetSetting {
            key: key.clone(),
            value: value.clone(),
        },
        Command::UpdateCheck => Request::UpdateCheck,
        Command::UpdateApply => Request::UpdateApply,
        Command::SwitchAccount(id) => Request::SwitchAccount(id.clone()),
        Command::Logout => Request::Logout,
        Command::AudioToggle { message_id } => Request::AudioToggle {
            message_id: message_id.clone(),
        },
        Command::AudioSeek {
            message_id,
            fraction,
        } => Request::AudioSeek {
            message_id: message_id.clone(),
            fraction: *fraction,
        },
        Command::AudioCycleRate => Request::AudioCycleRate,
        Command::AudioStop => Request::AudioStop,
        Command::AudioMarkListened { message_id } => Request::AudioMarkListened {
            message_id: message_id.clone(),
        },
        Command::RecordStart => Request::RecordStart,
        Command::RecordPauseResume => Request::RecordPauseResume,
        Command::RecordPreviewToggle => Request::RecordPreviewToggle,
        Command::RecordCancel => Request::RecordCancel,
        Command::RecordStop { send } => Request::RecordStop { send: *send },
    }
}

pub trait LiveSource: Send + Sync {
    fn snapshot(&self) -> Snapshot;
    fn subscribe(&self) -> Receiver<Event>;
    fn dispatch(&self, command: Command);
}

#[allow(dead_code)]
pub struct EventHub {
    subscribers: std::sync::Mutex<Vec<Sender<Event>>>,
}

impl EventHub {
    pub fn new() -> Self {
        Self {
            subscribers: std::sync::Mutex::new(Vec::new()),
        }
    }

    pub fn subscribe(&self) -> Receiver<Event> {
        let (tx, rx) = std::sync::mpsc::channel();
        if let Ok(mut list) = self.subscribers.lock() {
            list.push(tx);
        }
        rx
    }

    pub fn emit(&self, event: Event) {
        if let Ok(mut list) = self.subscribers.lock() {
            list.retain(|tx| tx.send(event.clone()).is_ok());
        }
    }
}

impl Default for EventHub {
    fn default() -> Self {
        Self::new()
    }
}

#[allow(dead_code)]
pub fn message_vm(
    message: &StoredMessage,
    is_group: bool,
    now: i64,
    name_of: &dyn Fn(&str) -> String,
) -> MessageVm {
    // `Store::is_audio` also covers documents whose MIME is audio; classify
    // on it before the match so they get the audio payload. `message.kind`
    // is persisted and stays unchanged.
    let audio = message.is_audio();
    let payload = match message.kind {
        MessageKind::Image => MessagePayload::Image(ImagePayload {
            width: 0,
            height: 0,
            media_key: message.id.clone(),
            caption: caption_runs(&message.text),
        }),
        _ if audio => MessagePayload::Audio(AudioPayload {
            duration: format_duration(message.duration_sec),
            voice_note: message.is_voice_message(),
            progress: 0.0,
            waveform_seed: 0,
            listened: message.listened,
            file_name: if message.is_voice_message() {
                String::new()
            } else {
                message.audio_filename(None)
            },
            format: message.audio_format(None),
            // No per-message playback source here: the bridge owns the decoder.
            playing: false,
            rate_label: String::new(),
            position_label: String::new(),
        }),
        MessageKind::Doc => MessagePayload::Document(DocumentPayload {
            file_name: message.text.clone(),
            file_type: String::new(),
            size_label: String::new(),
            caption: Vec::new(),
        }),
        MessageKind::Video => MessagePayload::Video(VideoPayload {
            width: message.media_w,
            height: message.media_h,
            media_key: message.id.clone(),
            duration: format_duration(message.duration_sec),
            caption: caption_runs(&message.text),
        }),
        MessageKind::System => MessagePayload::System(message.text.clone()),
        MessageKind::Text => reply_or_text(message),
    };
    // Same order as Store::chat_name: saved contact > push name > verified
    // business name. The stored sender text is only a last resort.
    // Store::chat_name falls back to the phone number when no name is known;
    // keep the name recorded with the message in that case.
    let resolved = name_of(&message.sender_jid);
    let sender_name = if resolved.is_empty()
        || (resolved == crate::store::display_id(&message.sender_jid) && !message.sender.is_empty())
    {
        message.sender.clone()
    } else {
        resolved
    };
    let sender = (!message.from_me && is_group).then(|| SenderVm {
        id: message.sender_jid.clone(),
        name: sender_name.clone(),
        initial: sender_name
            .chars()
            .next()
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_default(),
        color_idx: 0,
    });
    MessageVm {
        id: message.id.clone(),
        from_me: message.from_me,
        show_sender: sender.is_some(),
        sender,
        payload,
        quote: None,
        time: format_time(message.timestamp),
        timestamp: message.timestamp,
        day_label: String::new(),
        status: delivery_status(message),
        reactions: None,
        flags: MessageFlags {
            pinned: message.pinned_until > now,
            starred: message.starred,
            forwarded: message.forwarded,
            deleted: message.deleted,
            first_of_run: false,
        },
    }
}

fn reply_or_text(message: &StoredMessage) -> MessagePayload {
    let card = crate::wa_map::special_card(message);
    if card.kind == "reply-options" {
        return MessagePayload::ReplyOptions(ReplyOptionsPayload {
            title: card.title,
            can_reply: !message.from_me,
            options: card.options,
        });
    }
    MessagePayload::Text(parse_runs(&message.text))
}

fn format_duration(seconds: u32) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn delivery_status(message: &StoredMessage) -> DeliveryStatus {
    if !message.from_me {
        return DeliveryStatus::None;
    }
    match message.status {
        s if s >= 4 => DeliveryStatus::Read,
        3 => DeliveryStatus::Delivered,
        _ => DeliveryStatus::Sent,
    }
}

fn caption_runs(text: &str) -> Vec<TextRun> {
    if text.is_empty() {
        Vec::new()
    } else {
        parse_runs(text)
    }
}

#[allow(dead_code)]
pub fn conversation(
    messages: &[&StoredMessage],
    is_group: bool,
    now: i64,
    name_of: &dyn Fn(&str) -> String,
) -> Vec<MessageVm> {
    messages
        .iter()
        .map(|m| message_vm(m, is_group, now, name_of))
        .collect()
}

#[allow(dead_code)]
pub fn chats(
    metas: &[&ChatMeta],
    now: i64,
    _locale: Locale,
    title_of: &dyn Fn(&ChatMeta) -> String,
) -> Vec<ChatListItem> {
    chat_list_named(metas, now, title_of)
}

#[allow(dead_code)]
pub fn contact_vm(jid: &str, name: &str, color_idx: usize) -> ContactVm {
    let display = if name.is_empty() {
        crate::store::display_id(jid)
    } else {
        name.to_string()
    };
    ContactVm {
        jid: jid.to_string(),
        initial: display
            .chars()
            .next()
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_default(),
        name: display,
        color_idx,
    }
}

#[allow(dead_code)]
pub fn qr_vm(code: Option<&str>, expires_in_secs: u32) -> Option<QrVm> {
    code.filter(|c| !c.is_empty()).map(|code| QrVm {
        code: code.to_string(),
        expires_in_secs,
        failure_key: None,
    })
}

#[allow(dead_code)]
pub fn pairing_failure_vm(key: &'static str) -> QrVm {
    QrVm {
        failure_key: Some(key),
        ..QrVm::default()
    }
}

#[allow(dead_code)]
pub fn settings_vm(locale: Option<Locale>, dark: bool, translucent: bool) -> SettingsVm {
    SettingsVm {
        locale,
        dark,
        translucent,
        ..SettingsVm::default()
    }
}

#[allow(dead_code)]
pub fn update_phase(code: i32) -> UpdatePhase {
    UpdatePhase::from_code(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pinned_message(pinned_until: i64) -> StoredMessage {
        let mut message = crate::wa_map::system_message("123@s.whatsapp.net", "m1", 10, "x".into());
        message.kind = MessageKind::Text;
        message.pinned_until = pinned_until;
        message
    }

    #[test]
    fn pin_is_active_only_until_it_expires() {
        let now = 100;
        let name_of = |_: &str| String::new();
        assert!(
            message_vm(&pinned_message(200), false, now, &name_of)
                .flags
                .pinned
        );
        assert!(
            !message_vm(&pinned_message(100), false, now, &name_of)
                .flags
                .pinned
        );
        assert!(
            !message_vm(&pinned_message(0), false, now, &name_of)
                .flags
                .pinned
        );
    }
}
