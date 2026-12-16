use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};

use super::live::{
    ActiveConversation, AutoDownloadVm, Command, Event, EventHub, LiveSource, PrivacyVm, Request,
    SettingsVm, Snapshot, conversation, request_of,
};
use super::settings::{AppSettings, ThemeStyle};
use super::status::StatusVm;
use crate::outbox::Entry;
use crate::store::{MessageKind, Store, StoredMessage, now_secs};
use crate::vault::Vault;
use crate::wa::{Cmd, WaService};

// Keys the Slint settings page writes (src/bridge/settings*.rs, media.rs,
// session.rs). Anything else, including self_jid, pin_salt and mcp_token, is
// refused.
const SETTING_KEYS: &[&str] = &[
    "theme",
    "theme_style",
    "language",
    "notifications",
    "notify_previews",
    "message_sound",
    "send_receipts",
    "apply_deletions",
    "auto_download_photos",
    "auto_download_audio",
    "auto_download_video",
    "auto_download_documents",
    "auto_download_stickers",
    "privacy_blur_names",
    "privacy_blur_photos",
    "privacy_blur_messages",
    "privacy_blur_media",
    "chat_wallpaper_bg",
    "chat_wallpaper_fg",
    "chat_wallpaper_scale",
    "call_silence_repeat",
    "call_silence_minutes",
    "mcp_enabled",
    "mcp_port",
];

pub enum DispatchError {
    Unavailable(&'static str),
}

pub struct RealSource {
    wa: WaService,
    hub: Arc<EventHub>,
    vault: Mutex<Vault>,
    store: Mutex<Store>,
    outbox: Mutex<Vec<Entry>>,
    active: Mutex<Option<String>>,
}

// Builds the live source once for the process. main already did
// ensure_dirs, logging, the single-instance claim and the RT build; this
// only opens the vault and the WhatsApp service on the shared runtime.
pub fn build_source() -> Result<Arc<dyn LiveSource>, String> {
    let rt = crate::RT
        .get()
        .ok_or_else(|| "the tokio runtime is not initialised".to_string())?;
    let mut vault = Vault::new()?;
    vault.open()?;
    if vault.locked() {
        return Err("the vault is locked; unlock it before the live source starts".to_string());
    }
    let account = vault.active_account();
    vault.set_account(&account);
    let (wa, _registered) = WaService::start(rt, &account)?;
    let mut store = Store::default();
    store.load_from(&vault);
    let outbox = vault
        .get("store:outbox")
        .and_then(|json| serde_json::from_str::<Vec<Entry>>(&json).ok())
        .unwrap_or_default();
    Ok(Arc::new(RealSource {
        wa,
        hub: Arc::new(EventHub::new()),
        vault: Mutex::new(vault),
        store: Mutex::new(store),
        outbox: Mutex::new(outbox),
        active: Mutex::new(None),
    }))
}

impl RealSource {
    pub fn try_dispatch(&self, command: Command) -> Result<(), DispatchError> {
        match request_of(&command) {
            Request::Logout => {
                self.wa.send(Cmd::Logout);
                Ok(())
            }
            Request::Select { jid } => {
                if let Ok(mut active) = self.active.lock() {
                    *active = Some(jid);
                }
                Ok(())
            }
            Request::SendQueued { jid, text } => self.send_text(&jid, &text),
            Request::ReadChat { jid } => {
                self.send_read_receipts(&jid);
                Ok(())
            }
            Request::SelectReplyOption { message_id, index } => {
                self.select_reply_option(&message_id, index)
            }
            Request::SetSetting { key, value } => self.set_setting(&key, &value),
            Request::UpdateCheck => {
                self.spawn_update(false);
                Ok(())
            }
            Request::UpdateApply => {
                self.spawn_update(true);
                Ok(())
            }
            Request::SwitchAccount(id) => self.switch_account(&id),
            // Playback and recording run in the bridge (cpal decoder, Slint
            // timers). Until the bridge is wired into this source these stay
            // refused; nothing is simulated here.
            Request::AudioToggle { .. }
            | Request::AudioSeek { .. }
            | Request::AudioCycleRate
            | Request::AudioStop
            | Request::AudioMarkListened { .. }
            | Request::RecordStart
            | Request::RecordPauseResume
            | Request::RecordPreviewToggle
            | Request::RecordCancel
            | Request::RecordStop { .. } => Err(DispatchError::Unavailable(
                "audio playback and recording are not wired to the live source yet",
            )),
        }
    }

    // Only keys the Slint settings page writes; identity, PIN and MCP token
    // keys are never reachable from the UI.
    fn set_setting(&self, key: &str, value: &str) -> Result<(), DispatchError> {
        if !SETTING_KEYS.contains(&key) || value.len() > 256 {
            return Err(DispatchError::Unavailable("setting is not writable"));
        }
        self.vault().setting_set(key, value);
        self.hub.emit(Event::PrivacyChanged);
        Ok(())
    }

    fn switch_account(&self, id: &str) -> Result<(), DispatchError> {
        let known = self.vault().accounts().iter().any(|a| a.id == id);
        if !known {
            return Err(DispatchError::Unavailable("unknown account"));
        }
        self.wa.send(Cmd::SwitchAccount(id.to_string()));
        Ok(())
    }

    // update::check/apply block on network and disk, so they run off the
    // dispatch thread and report through UpdateChanged.
    fn spawn_update(&self, apply: bool) {
        let hub = Arc::clone(&self.hub);
        std::thread::spawn(move || {
            let result = if apply {
                crate::update::apply().map(|_| ())
            } else {
                crate::update::check().map(|_| ())
            };
            if let Err(e) = result {
                log::warn!("[gpui-live] update failed: {e}");
            }
            hub.emit(Event::UpdateChanged);
        });
    }

    fn send_text(&self, jid: &str, text: &str) -> Result<(), DispatchError> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(());
        }
        let jid = self.store_canon(jid)?;
        let message = crate::wa::build_text(&jid, text.to_string(), &None, Vec::new(), None);
        self.enqueue(&jid, message)
    }

    fn store_canon(&self, jid: &str) -> Result<String, DispatchError> {
        self.store
            .lock()
            .map(|store| store.canon_owned(jid))
            .map_err(|_| DispatchError::Unavailable("store is unavailable"))
    }

    // Persisted before the send leaves, so a restart can resume it.
    fn enqueue(
        &self,
        jid: &str,
        message: whatsapp_rust::waproto::whatsapp::Message,
    ) -> Result<(), DispatchError> {
        let id = crate::outbox::new_id();
        let entry = Entry::new(
            id.clone(),
            jid.to_string(),
            Arc::new(message.clone()),
            now_secs(),
        );
        let Ok(mut outbox) = self.outbox.lock() else {
            return Err(DispatchError::Unavailable("outbox is unavailable"));
        };
        let mut next = outbox.clone();
        next.push(entry);
        let json = serde_json::to_string(&next)
            .map_err(|_| DispatchError::Unavailable("outbox serialisation failed"))?;
        self.vault()
            .set_checked("store:outbox", &json)
            .map_err(|_| DispatchError::Unavailable("outbox storage failed"))?;
        *outbox = next;
        drop(outbox);
        self.wa.send(Cmd::SendQueued {
            id,
            jid: jid.to_string(),
            message: Arc::new(message),
        });
        self.hub.emit(Event::MessagesChanged(jid.to_string()));
        Ok(())
    }

    fn send_read_receipts(&self, jid: &str) {
        if self.vault().setting_get("send_receipts").as_deref() != Some("1") {
            return;
        }
        let Ok(mut store) = self.store.lock() else {
            return;
        };
        let canon = store.canon_owned(jid);
        let is_group = crate::store::is_group(&canon);
        let mut by_sender: std::collections::BTreeMap<Option<String>, Vec<String>> =
            Default::default();
        let mut acked = Vec::new();
        for m in store
            .messages_for(&canon)
            .iter()
            .filter(|m| !m.from_me && !m.read_sent && m.kind != MessageKind::System)
        {
            let sender = read_participant(m, is_group);
            by_sender.entry(sender).or_default().push(m.id.clone());
            acked.push(m.id.clone());
        }
        if acked.is_empty() {
            return;
        }
        for (sender, ids) in by_sender {
            self.wa.send(Cmd::MarkRead {
                jid: canon.clone(),
                sender,
                ids,
            });
        }
        store.mark_read_sent(&canon, &acked);
        drop(store);
        self.hub.emit(Event::ChatsChanged);
    }

    // Channels are refused, as in the Slint bridge.
    fn select_reply_option(&self, message_id: &str, index: usize) -> Result<(), DispatchError> {
        let Ok(store) = self.store.lock() else {
            return Err(DispatchError::Unavailable("store is unavailable"));
        };
        let Some(message) = store
            .messages
            .values()
            .flatten()
            .find(|m| m.id == message_id)
        else {
            return Ok(());
        };
        if message.from_me || message.jid.ends_with("@newsletter") {
            return Ok(());
        }
        let Some(response) = crate::wa_map::reply_response(message, index) else {
            return Ok(());
        };
        let jid = message.jid.clone();
        drop(store);
        self.enqueue(&jid, response)
    }

    fn vault(&self) -> std::sync::MutexGuard<'_, Vault> {
        self.vault
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn settings(&self) -> SettingsVm {
        let vault = self.vault();
        let app = AppSettings::load(|key| vault.setting_get(key));
        let flag = |key: &str| vault.setting_get(key).as_deref() == Some("1");
        let port = vault
            .setting_get("mcp_port")
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(0);
        SettingsVm {
            locale: None,
            dark: app.is_dark(true),
            translucent: app.style != ThemeStyle::Opaque,
            app,
            send_receipts: flag("send_receipts"),
            apply_deletions: flag("apply_deletions"),
            auto_download: AutoDownloadVm {
                photos: flag("auto_download_photos"),
                audio: flag("auto_download_audio"),
                video: flag("auto_download_video"),
                documents: flag("auto_download_documents"),
                stickers: flag("auto_download_stickers"),
            },
            wallpaper_custom: vault
                .setting_get("chat_wallpaper_bg")
                .is_some_and(|v| !v.is_empty()),
            pin_set: vault.has_pin(),
            mcp_enabled: flag("mcp_enabled"),
            mcp_port: port,
        }
    }

    fn privacy(&self) -> PrivacyVm {
        let vault = self.vault();
        let flag = |key: &str| vault.setting_get(key).as_deref() == Some("1");
        PrivacyVm {
            locked: vault.locked(),
            pin_set: vault.has_pin(),
            veil: false,
            blur_names: flag("privacy_blur_names"),
            blur_photos: flag("privacy_blur_photos"),
            blur_messages: flag("privacy_blur_messages"),
            blur_media: flag("privacy_blur_media"),
        }
    }

    fn active_conversation(&self, store: &Store) -> Option<ActiveConversation> {
        let jid = self.active.lock().ok()?.clone()?;
        let canon = store.canon_owned(&jid);
        let is_group = crate::store::is_group(&canon);
        let now = now_secs();
        let stored: Vec<&StoredMessage> = store.messages_for(&canon).iter().collect();
        let messages = conversation(&stored, is_group, now, &|jid| store.chat_name(jid));
        Some(ActiveConversation {
            jid: canon,
            messages,
        })
    }

    fn status(&self, store: &Store) -> Option<StatusVm> {
        let (author, messages) = store
            .statuses
            .iter()
            .filter(|(_, list)| !list.is_empty())
            .max_by_key(|(_, list)| list.last().map(|m| m.timestamp).unwrap_or_default())?;
        let name = store.chat_name(author);
        Some(StatusVm::from_stored(
            author,
            &name,
            messages.as_slice(),
            |_| false,
        ))
    }
}

fn read_participant(m: &StoredMessage, is_group: bool) -> Option<String> {
    if !is_group {
        return None;
    }
    Some(m.sender_jid.clone()).filter(|jid| !jid.is_empty())
}

impl LiveSource for RealSource {
    fn snapshot(&self) -> Snapshot {
        let Ok(store) = self.store.lock() else {
            return Snapshot::default();
        };
        let metas: Vec<_> = store.sorted_chats();
        let title_of = |meta: &crate::store::ChatMeta| store.chat_name(&meta.jid);
        Snapshot {
            chats: super::live::chats(&metas, now_secs(), super::i18n::current_locale(), &title_of),
            accounts: self.vault().accounts().into_iter().map(|a| a.id).collect(),
            active: self.active_conversation(&store),
            status: self.status(&store),
            settings: self.settings(),
            privacy: self.privacy(),
            ..Snapshot::default()
        }
    }

    fn subscribe(&self) -> Receiver<Event> {
        self.hub.subscribe()
    }

    fn dispatch(&self, command: Command) {
        let label = format!("{command:?}");
        if let Err(DispatchError::Unavailable(reason)) = self.try_dispatch(command) {
            log::warn!("[gpui-live] {label} not sent: {reason}");
        }
    }
}
