// Envelope-encryption storage (the model password managers use), port of
// src/db.ts on master minus the legacy migrations (fresh data by design):
// - a random 256-bit Data Key (DK) encrypts every kv row and media file;
// - the DK is stored wrapped: AES-256-GCM under a KEK derived from the PIN
//   (scrypt, N=2^17) when a PIN is set, and always wrapped again by the OS
//   key store (DPAPI / keychain / Secret Service), binding the vault to
//   this account;
// - the PIN itself is never stored; changing it only re-wraps the DK.
use crate::paths::vault_path;
#[cfg(not(test))]
use crate::platform::{unwrap_secret, wrap_secret};
use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use hmac::{Hmac, Mac};
use rand::RngCore as _;
use rusqlite::{Connection, OptionalExtension, params};
use sha2::Sha256;
use std::sync::{Arc, RwLock};
use std::time::Instant;
use zeroize::Zeroizing;

// Tests never touch the OS keyring: the real data key lives in a single
// global slot that a test vault would overwrite.
#[cfg(test)]
fn wrap_secret(inner: &str) -> String {
    format!("raw:{}", B64.encode(inner.as_bytes()))
}

#[cfg(test)]
fn unwrap_secret(stored: &str) -> Result<String, String> {
    let b64 = stored
        .strip_prefix("raw:")
        .ok_or("unexpected secret format")?;
    let bytes = B64.decode(b64).map_err(|e| e.to_string())?;
    String::from_utf8(bytes).map_err(|e| e.to_string())
}

const FILE_MAGIC: &[u8; 5] = b"ZENC1";

type Key = Zeroizing<[u8; 32]>;

// The data key, shareable with the tokio side for media file encryption.
// Empty while the vault is locked.
#[derive(Clone, Default)]
pub struct KeyHandle(Arc<RwLock<Option<Key>>>);

impl KeyHandle {
    fn set(&self, key: Option<Key>) {
        *self.0.write().unwrap() = key;
    }

    fn with<T>(&self, f: impl FnOnce(Option<&[u8; 32]>) -> T) -> T {
        f(self.0.read().unwrap().as_deref())
    }

    pub fn unlocked(&self) -> bool {
        self.with(|k| k.is_some())
    }

    // A key for a specific purpose, derived from the DK so it needs no
    // storage of its own and dies with the vault lock. Used to key the
    // FTS5 search index (src/search.rs) without giving it the DK itself.
    pub fn derive(&self, label: &[u8]) -> Option<[u8; 32]> {
        self.with(|key| {
            let key = key?;
            let mut mac =
                <Hmac<Sha256> as Mac>::new_from_slice(key).expect("HMAC accepts any key size");
            mac.update(label);
            let out = mac.finalize().into_bytes();
            Some(out.into())
        })
    }

    // ZENC1 | iv(12) | GCM tag(16) | ciphertext. Plaintext passthrough
    // only while locked (never expected in practice).
    pub fn encrypt_bytes(&self, plain: &[u8]) -> Vec<u8> {
        self.with(|key| {
            let Some(key) = key else {
                return plain.to_vec();
            };
            let iv: [u8; 12] = rand::random();
            let cipher = Aes256Gcm::new(key.into());
            // aes-gcm appends the tag; the file format keeps it before the
            // ciphertext, matching the Node build.
            let mut sealed = cipher
                .encrypt(&Nonce::from(iv), Payload::from(plain))
                .expect("AES-GCM encryption cannot fail");
            let tag = sealed.split_off(sealed.len() - 16);
            let mut out = Vec::with_capacity(5 + 12 + 16 + sealed.len());
            out.extend_from_slice(FILE_MAGIC);
            out.extend_from_slice(&iv);
            out.extend_from_slice(&tag);
            out.extend_from_slice(&sealed);
            out
        })
    }

    pub fn decrypt_bytes(&self, data: &[u8]) -> Result<Vec<u8>, String> {
        if data.len() < 33 || &data[..5] != FILE_MAGIC {
            return Ok(data.to_vec()); // legacy plaintext file
        }
        self.with(|key| {
            let key = key.ok_or("file is encrypted and vault is locked")?;
            let iv: [u8; 12] = data[5..17].try_into().expect("validated nonce length");
            let tag = &data[17..33];
            let mut ct = data[33..].to_vec();
            ct.extend_from_slice(tag);
            let cipher = Aes256Gcm::new(key.into());
            cipher
                .decrypt(&Nonce::from(iv), Payload::from(ct.as_slice()))
                .map_err(|_| "media decryption failed".to_string())
        })
    }
}

pub struct Vault {
    conn: Connection,
    key: KeyHandle,
    // The account whose rows `get`/`set` reach. One vault (one PIN, one
    // data key) serves every account; what separates them is this prefix
    // on the kv keys. The first account has the empty id and no prefix,
    // which is the layout a single-account install already has.
    account: std::cell::RefCell<String>,
    failed_attempts: u32,
    next_try_at: Option<Instant>,
}

// One linked WhatsApp account. `jid` is whoever paired it last -- kept
// after a logout so a new pairing can tell whether the conversations on
// disk are its own -- and `name` is what the switcher shows.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Account {
    pub id: String,
    #[serde(default)]
    pub jid: String,
    #[serde(default)]
    pub name: String,
}

pub const MAX_ACCOUNTS: usize = 5;

#[derive(Debug, PartialEq, Eq)]
pub enum PinError {
    WrongPin,
    BadFormat,
}

impl Vault {
    pub fn new() -> Result<Self, String> {
        Self::open_at(&vault_path().to_string_lossy())
    }

    pub fn open_at(path: &str) -> Result<Self, String> {
        let conn = Connection::open(path).map_err(|e| e.to_string())?;
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(|e| e.to_string())?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS kv (k TEXT PRIMARY KEY, v TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS meta (k TEXT PRIMARY KEY, v TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS history (account TEXT NOT NULL, jid TEXT NOT NULL, id TEXT NOT NULL, timestamp INTEGER NOT NULL, payload TEXT NOT NULL, PRIMARY KEY(account,jid,id));
             CREATE INDEX IF NOT EXISTS history_page ON history(account,jid,timestamp,id);",
        )
        .map_err(|e| e.to_string())?;
        Ok(Self {
            conn,
            key: KeyHandle::default(),
            account: Default::default(),
            failed_attempts: 0,
            next_try_at: None,
        })
    }

    pub fn key_handle(&self) -> KeyHandle {
        self.key.clone()
    }

    pub fn has_pin(&self) -> bool {
        self.meta_get("pin_salt").is_some()
    }

    pub fn locked(&self) -> bool {
        !self.key.unlocked()
    }

    // Opens the vault when no PIN is set (DK protected by the OS only).
    pub fn open(&mut self) -> Result<(), String> {
        if !self.locked() || self.has_pin() {
            return Ok(());
        }
        if let Some(stored) = self.meta_get("dk") {
            let inner = unwrap_secret(&stored)?;
            let raw = inner.strip_prefix("k:").ok_or("vault key corrupted")?;
            self.key.set(Some(decode_key(raw)?));
            return Ok(());
        }
        // First run: create the DK.
        let mut dk = Zeroizing::new([0u8; 32]);
        rand::rng().fill_bytes(&mut dk[..]);
        let wrapped = wrap_secret(&format!("k:{}", B64.encode(&dk[..])));
        self.key.set(Some(dk));
        self.meta_set("dk", &wrapped);
        Ok(())
    }

    pub fn unlock(&mut self, pin: &str) -> bool {
        if !self.has_pin() {
            return self.open().is_ok();
        }
        if let Some(at) = self.next_try_at
            && Instant::now() < at
        {
            return false;
        }
        let attempt = || -> Result<Key, ()> {
            let salt = hex_decode(&self.meta_get("pin_salt").ok_or(())?)?;
            let stored = self.meta_get("dk").ok_or(())?;
            let inner = unwrap_secret(&stored).map_err(|_| ())?;
            let kek = derive_kek(pin, &salt);
            let dk_b64 = decrypt_str(&inner, &kek).map_err(|_| ())?; // GCM auth fails on wrong PIN
            decode_key(&dk_b64).map_err(|_| ())
        };
        match attempt() {
            Ok(dk) => {
                self.key.set(Some(dk));
                self.failed_attempts = 0;
                self.next_try_at = None;
                true
            }
            Err(()) => self.register_failure(),
        }
    }

    fn register_failure(&mut self) -> bool {
        self.failed_attempts += 1;
        if self.failed_attempts >= 3 {
            let delay = (500u64 * 2u64.pow(self.failed_attempts - 3)).min(8000);
            self.next_try_at = Some(Instant::now() + std::time::Duration::from_millis(delay));
        }
        false
    }

    // Zeroes and drops the in-memory key.
    #[cfg(test)]
    pub fn lock(&mut self) {
        self.key.set(None);
    }

    // Set, change, or remove (next = None) the PIN. Only re-wraps the DK —
    // the data itself is never re-encrypted.
    pub fn change_pin(&mut self, current: &str, next: Option<&str>) -> Result<(), PinError> {
        if self.has_pin() {
            if !self.unlock(current) {
                return Err(PinError::WrongPin);
            }
        } else {
            self.open().map_err(|_| PinError::WrongPin)?;
        }
        if let Some(next) = next {
            if next.len() < 4 || next.len() > 10 || !next.bytes().all(|b| b.is_ascii_digit()) {
                return Err(PinError::BadFormat);
            }
            self.persist_wrapped_dk(next);
        } else {
            let inner = self
                .key
                .with(|k| format!("k:{}", B64.encode(k.expect("unlocked"))));
            let wrapped = wrap_secret(&inner);
            self.meta_set("dk", &wrapped);
            let _ = self
                .conn
                .execute("DELETE FROM meta WHERE k = 'pin_salt'", []);
        }
        Ok(())
    }

    fn persist_wrapped_dk(&mut self, pin: &str) {
        let salt: [u8; 16] = rand::random();
        let kek = derive_kek(pin, &salt);
        let sealed = self
            .key
            .with(|k| encrypt_str(&B64.encode(k.expect("unlocked")), &kek));
        self.meta_set("pin_salt", &hex_encode(&salt));
        self.meta_set("dk", &wrap_secret(&sealed));
    }

    // ---- plaintext settings (needed before unlock, e.g. theme) ----

    pub fn setting_get(&self, k: &str) -> Option<String> {
        self.meta_get(&format!("setting:{k}"))
    }

    pub fn setting_set(&self, k: &str, v: &str) {
        self.meta_set(&format!("setting:{k}"), v);
    }

    fn meta_get(&self, k: &str) -> Option<String> {
        self.conn
            .query_row("SELECT v FROM meta WHERE k = ?1", [k], |row| {
                row.get::<_, String>(0)
            })
            .ok()
    }

    fn meta_set(&self, k: &str, v: &str) {
        let _ = self.conn.execute(
            "INSERT INTO meta(k,v) VALUES(?1,?2) ON CONFLICT(k) DO UPDATE SET v=excluded.v",
            [k, v],
        );
    }

    // ---- accounts ----

    pub fn account(&self) -> String {
        self.account.borrow().clone()
    }

    pub fn set_account(&self, id: &str) {
        *self.account.borrow_mut() = id.to_string();
    }

    fn scope(&self) -> String {
        let account = self.account.borrow();
        if account.is_empty() {
            String::new()
        } else {
            format!("acct:{account}:")
        }
    }

    // The registry is plaintext on purpose: main needs the active
    // account before the PIN is typed, to open the right session.
    pub fn accounts(&self) -> Vec<Account> {
        let mut list: Vec<Account> = self
            .setting_get("accounts")
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        if list.is_empty() {
            // A single-account install from before the registry existed.
            list.push(Account {
                id: String::new(),
                jid: self.setting_get("self_jid").unwrap_or_default(),
                name: String::new(),
            });
        }
        list
    }

    pub fn set_accounts(&self, list: &[Account]) {
        self.setting_set(
            "accounts",
            &serde_json::to_string(list).unwrap_or_else(|_| "[]".into()),
        );
    }

    // The account to open at launch; falls back to the first one when the
    // saved id no longer exists.
    pub fn active_account(&self) -> String {
        let list = self.accounts();
        let saved = self.setting_get("active_account").unwrap_or_default();
        if list.iter().any(|a| a.id == saved) {
            saved
        } else {
            list.first().map(|a| a.id.clone()).unwrap_or_default()
        }
    }

    pub fn set_active_account(&self, id: &str) {
        self.setting_set("active_account", id);
    }

    // Every row of one account, whichever account is active.
    pub fn wipe_account(&self, id: &str) {
        let _ = self
            .conn
            .execute("DELETE FROM history WHERE account=?1", [id]);
        let scope = if id.is_empty() {
            "store:".to_string()
        } else {
            format!("acct:{id}:")
        };
        let _ = self
            .conn
            .execute("DELETE FROM kv WHERE k LIKE ?1", [format!("{scope}%")]);
    }

    // ---- kv (values encrypted with the DK) ----

    pub fn get(&self, k: &str) -> Option<String> {
        let k = &format!("{}{k}", self.scope());
        let stored = self
            .conn
            .query_row("SELECT v FROM kv WHERE k = ?1", [k], |row| {
                row.get::<_, String>(0)
            })
            .ok()?;
        self.key.with(|key| decrypt_str(&stored, key?).ok())
    }

    pub fn set_checked(&self, k: &str, v: &str) -> Result<(), String> {
        // The store saves every map on each pass, most of them untouched.
        // Comparing first spares the commit and its disk flush.
        if self.get(k).is_some_and(|stored| stored == v) {
            return Ok(());
        }
        let encoded = self
            .key
            .with(|key| key.map(|key| encrypt_str(v, key)))
            .ok_or("vault is locked")?;
        self.conn
            .execute(
                "INSERT INTO kv(k,v) VALUES(?1,?2) ON CONFLICT(k) DO UPDATE SET v=excluded.v",
                params![format!("{}{k}", self.scope()), encoded],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn batch_checked(&self, writes: &[(&str, &str)], deletes: &[&str]) -> Result<(), String> {
        self.key.with(|key| {
            let key = key.ok_or("vault is locked")?;
            let scope = self.scope();
            let tx = self
                .conn
                .unchecked_transaction()
                .map_err(|e| e.to_string())?;
            for (k, v) in writes {
                let encoded = encrypt_str(v, key);
                tx.execute(
                    "INSERT INTO kv(k,v) VALUES(?1,?2) ON CONFLICT(k) DO UPDATE SET v=excluded.v",
                    params![format!("{scope}{k}"), encoded],
                )
                .map_err(|e| e.to_string())?;
            }
            for k in deletes {
                tx.execute("DELETE FROM kv WHERE k=?1", [format!("{scope}{k}")])
                    .map_err(|e| e.to_string())?;
            }
            tx.commit().map_err(|e| e.to_string())
        })
    }

    pub fn set(&self, k: &str, v: &str) {
        let k = &format!("{}{k}", self.scope());
        // Dropping the write beats panicking: callers race the PIN unlock
        // (the WhatsApp client connects while the vault is still locked).
        let Some(encoded) = self.key.with(|key| key.map(|key| encrypt_str(v, key))) else {
            eprintln!("[vault] write dropped: vault is locked");
            return;
        };
        let _ = self.conn.execute(
            "INSERT INTO kv(k,v) VALUES(?1,?2) ON CONFLICT(k) DO UPDATE SET v=excluded.v",
            [k, &encoded],
        );
    }

    pub fn del_prefix(&self, prefix: &str) {
        if prefix == "store:" || prefix == "store:msgs:" {
            let _ = self
                .conn
                .execute("DELETE FROM history WHERE account=?1", [self.account()]);
        } else if let Some(jid) = prefix.strip_prefix("store:msgs:") {
            let _ = self.conn.execute(
                "DELETE FROM history WHERE account=?1 AND substr(jid,1,length(?2))=?2",
                params![self.account(), jid],
            );
        }
        let _ = self.conn.execute(
            "DELETE FROM kv WHERE k LIKE ?1",
            [format!("{}{prefix}%", self.scope())],
        );
    }

    // Ok(None): the row cannot be opened with the current key (or is not valid
    // JSON). The caller skips it and leaves it in the database.
    fn open_row<T: serde::de::DeserializeOwned>(
        &self,
        label: &str,
        raw: &str,
    ) -> Result<Option<T>, String> {
        self.key.with(|key| {
            let key = key.ok_or_else(|| "vault is locked".to_string())?;
            let opened = decrypt_str(raw, key)
                .and_then(|plain| serde_json::from_str::<T>(&plain).map_err(|e| e.to_string()));
            match opened {
                Ok(value) => Ok(Some(value)),
                Err(why) => {
                    note_skipped(label, &why);
                    Ok(None)
                }
            }
        })
    }

    fn history_import(&self, conn: &Connection, jid: &str) -> Result<(), String> {
        let k = format!("{}store:msgs:{jid}", self.scope());
        let raw: Option<String> = conn
            .query_row("SELECT v FROM kv WHERE k=?1", [&k], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some(raw) = raw {
            let Some(messages) = self.open_row::<Vec<crate::store::StoredMessage>>(&k, &raw)?
            else {
                return Ok(());
            };
            for mut message in messages {
                message.jid = jid.to_string();
                self.history_put(conn, &message, false)?;
            }
            conn.execute("DELETE FROM kv WHERE k=?1", [&k])
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn history_put(
        &self,
        conn: &Connection,
        message: &crate::store::StoredMessage,
        replace: bool,
    ) -> Result<(), String> {
        let plain = serde_json::to_string(message).map_err(|e| e.to_string())?;
        let payload = self
            .key
            .with(|key| key.map(|key| encrypt_str(&plain, key)))
            .ok_or("vault is locked")?;
        let sql = if replace {
            "INSERT INTO history(account,jid,id,timestamp,payload) VALUES(?1,?2,?3,?4,?5) ON CONFLICT(account,jid,id) DO UPDATE SET timestamp=excluded.timestamp,payload=excluded.payload"
        } else {
            "INSERT OR IGNORE INTO history(account,jid,id,timestamp,payload) VALUES(?1,?2,?3,?4,?5)"
        };
        conn.execute(
            sql,
            params![
                self.account(),
                message.jid,
                message.id,
                message.timestamp,
                payload
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn history_commit(
        &self,
        messages: &[crate::store::StoredMessage],
        clears: &[String],
        removals: &[(String, String)],
        merges: &[(String, String)],
    ) -> Result<(), String> {
        if self.locked() {
            return Err("vault is locked".into());
        }
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        for jid in messages
            .iter()
            .map(|m| m.jid.as_str())
            .chain(clears.iter().map(String::as_str))
            .chain(removals.iter().map(|(jid, _)| jid.as_str()))
            .chain(merges.iter().flat_map(|(a, b)| [a.as_str(), b.as_str()]))
        {
            self.history_import(&tx, jid)?;
        }
        for jid in clears {
            tx.execute(
                "DELETE FROM history WHERE account=?1 AND jid=?2",
                params![self.account(), jid],
            )
            .map_err(|e| e.to_string())?;
        }
        for (from, into) in merges {
            let rows: Vec<(String, String)> = {
                let mut stmt = tx
                    .prepare("SELECT id, payload FROM history WHERE account=?1 AND jid=?2")
                    .map_err(|e| e.to_string())?;
                let mapped = stmt
                    .query_map(params![self.account(), from], |r| {
                        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                    })
                    .map_err(|e| e.to_string())?;
                let collected: Result<Vec<_>, _> = mapped.collect();
                collected.map_err(|e| e.to_string())?
            };
            for (id, raw) in rows {
                let Some(mut message) = self.open_row::<crate::store::StoredMessage>(
                    &format!("history:{from}:{id}"),
                    &raw,
                )?
                else {
                    continue;
                };
                message.jid = into.clone();
                self.history_put(&tx, &message, false)?;
                tx.execute(
                    "DELETE FROM history WHERE account=?1 AND jid=?2 AND id=?3",
                    params![self.account(), from, id],
                )
                .map_err(|e| e.to_string())?;
            }
        }
        for message in messages {
            self.history_put(&tx, message, true)?;
        }
        for (jid, id) in removals {
            tx.execute(
                "DELETE FROM history WHERE account=?1 AND jid=?2 AND id=?3",
                params![self.account(), jid, id],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn history_reader(&self) -> impl FnOnce() -> Result<Self, String> + Send + 'static {
        let path = self.conn.path().unwrap_or_default().to_string();
        let key = self.key_handle();
        let account = self.account();
        move || {
            let conn =
                Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                    .map_err(|e| e.to_string())?;
            Ok(Self {
                conn,
                key,
                account: std::cell::RefCell::new(account),
                failed_attempts: 0,
                next_try_at: None,
            })
        }
    }

    pub fn history_latest_outgoing(
        &self,
        jids: &[String],
    ) -> Result<std::collections::HashMap<String, i64>, String> {
        #[derive(serde::Deserialize)]
        struct Outgoing {
            from_me: bool,
            kind: crate::store::MessageKind,
            #[serde(default)]
            status: u32,
            timestamp: i64,
        }
        impl Outgoing {
            fn sent(&self) -> bool {
                self.from_me && self.kind != crate::store::MessageKind::System && self.status > 0
            }
        }
        if self.locked() {
            return Err("vault is locked".into());
        }
        let mut latest = std::collections::HashMap::new();
        let mut stmt = self.conn.prepare(
            "SELECT payload FROM history WHERE account=?1 AND jid=?2 ORDER BY timestamp DESC,id DESC",
        ).map_err(|e| e.to_string())?;
        for jid in jids {
            let rows = stmt
                .query_map(params![self.account(), jid], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            let mut timestamp = None;
            for row in rows {
                let raw = row.map_err(|e| e.to_string())?;
                if let Some(message) = self.open_row::<Outgoing>("history", &raw)?
                    && message.sent()
                {
                    timestamp = Some(message.timestamp);
                    break;
                }
            }
            let raw: Option<String> = self
                .conn
                .query_row(
                    "SELECT v FROM kv WHERE k=?1",
                    [format!("{}store:msgs:{jid}", self.scope())],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if let Some(raw) = raw
                && let Some(messages) = self.open_row::<Vec<Outgoing>>("history", &raw)?
            {
                timestamp = messages
                    .iter()
                    .filter(|m| m.sent())
                    .map(|m| m.timestamp)
                    .chain(timestamp)
                    .max();
            }
            if let Some(timestamp) = timestamp {
                latest.insert(jid.clone(), timestamp);
            }
        }
        Ok(latest)
    }

    pub fn history_page(
        &self,
        jid: &str,
        before: Option<(i64, &str)>,
        limit: usize,
    ) -> Result<Vec<crate::store::StoredMessage>, String> {
        if self.locked() {
            return Err("vault is locked".into());
        }
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        self.history_import(&tx, jid)?;
        tx.commit().map_err(|e| e.to_string())?;
        let mut stmt = self.conn.prepare("SELECT id, payload FROM history WHERE account=?1 AND jid=?2 AND (?3 IS NULL OR (timestamp,id)<(?3,?4)) ORDER BY timestamp DESC,id DESC LIMIT ?5").map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(
                params![
                    self.account(),
                    jid,
                    before.map(|v| v.0),
                    before.map(|v| v.1),
                    limit as i64
                ],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .map_err(|e| e.to_string())?;
        let mut messages = Vec::new();
        for row in rows {
            let (id, raw) = row.map_err(|e| e.to_string())?;
            let Some(message) = self.open_row(&format!("history:{jid}:{id}"), &raw)? else {
                continue;
            };
            messages.push(message);
        }
        messages.reverse();
        Ok(messages)
    }

    // Drops a chat's messages at or before `cutoff` (unix seconds).
    pub fn history_prune(&self, jid: &str, cutoff: i64) -> Result<(), String> {
        self.history_page(jid, None, 0)?;
        self.conn
            .execute(
                "DELETE FROM history WHERE account=?1 AND jid=?2 AND timestamp<=?3",
                params![self.account(), jid, cutoff],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub fn history_after(
        &self,
        jid: &str,
        timestamp: i64,
        id: &str,
        limit: usize,
    ) -> Result<Vec<crate::store::StoredMessage>, String> {
        self.history_page(jid, None, 0)?;
        let mut stmt = self.conn.prepare("SELECT id, payload FROM history WHERE account=?1 AND jid=?2 AND (timestamp,id)>(?3,?4) ORDER BY timestamp,id LIMIT ?5").map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(
                params![self.account(), jid, timestamp, id, limit as i64],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .map_err(|e| e.to_string())?;
        let mut messages = Vec::new();
        for row in rows {
            let (id, raw) = row.map_err(|e| e.to_string())?;
            let Some(message) = self.open_row(&format!("history:{jid}:{id}"), &raw)? else {
                continue;
            };
            messages.push(message);
        }
        Ok(messages)
    }

    pub fn history_id(
        &self,
        jid: &str,
        id: &str,
    ) -> Result<Option<crate::store::StoredMessage>, String> {
        self.history_page(jid, None, 0)?;
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT payload FROM history WHERE account=?1 AND jid=?2 AND id=?3",
                params![self.account(), jid, id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        match raw {
            Some(raw) => self.open_row(&format!("history:{jid}:{id}"), &raw),
            None => Ok(None),
        }
    }

    // Keys come back the way the caller wrote them, without the scope.
    pub fn keys(&self, prefix: &str) -> Vec<String> {
        let scope = self.scope();
        let mut out = Vec::new();
        if let Ok(mut stmt) = self.conn.prepare("SELECT k FROM kv WHERE k LIKE ?1")
            && let Ok(rows) =
                stmt.query_map([format!("{scope}{prefix}%")], |row| row.get::<_, String>(0))
        {
            for k in rows.flatten() {
                out.push(k[scope.len()..].to_string());
            }
        }
        if prefix == "store:msgs:" {
            if let Ok(mut stmt) = self
                .conn
                .prepare("SELECT DISTINCT jid FROM history WHERE account=?1")
                && let Ok(rows) = stmt.query_map([self.account()], |row| row.get::<_, String>(0))
            {
                for jid in rows.flatten() {
                    out.push(format!("store:msgs:{jid}"));
                }
            }
            out.sort();
            out.dedup();
        }
        out
    }
}

fn derive_kek(pin: &str, salt: &[u8]) -> Key {
    // The low-level scrypt() takes its output length from `kek` (32 bytes), so
    // these are the same parameters and the same key as before scrypt 0.12.
    let params = scrypt::Params::new(17, 8, 1).expect("valid scrypt params");
    let mut kek = Zeroizing::new([0u8; 32]);
    scrypt::scrypt(pin.as_bytes(), salt, &params, &mut kek[..]).expect("scrypt cannot fail");
    kek
}

fn decode_key(b64: &str) -> Result<Key, String> {
    let raw = B64.decode(b64).map_err(|e| e.to_string())?;
    let arr: [u8; 32] = raw.try_into().map_err(|_| "vault key has the wrong size")?;
    Ok(Zeroizing::new(arr))
}

// String rows: e:<iv b64>:<tag b64>:<ct b64>, AES-256-GCM, 12-byte IV.
fn encrypt_str(plain: &str, key: &[u8; 32]) -> String {
    let iv: [u8; 12] = rand::random();
    let cipher = Aes256Gcm::new(key.into());
    let mut sealed = cipher
        .encrypt(&Nonce::from(iv), Payload::from(plain.as_bytes()))
        .expect("AES-GCM encryption cannot fail");
    let tag = sealed.split_off(sealed.len() - 16);
    format!(
        "e:{}:{}:{}",
        B64.encode(iv),
        B64.encode(tag),
        B64.encode(sealed)
    )
}

fn decrypt_str(stored: &str, key: &[u8; 32]) -> Result<String, String> {
    let mut parts = stored.split(':');
    let (marker, iv, tag, ct) = (parts.next(), parts.next(), parts.next(), parts.next());
    let (Some("e"), Some(iv), Some(tag), Some(ct)) = (marker, iv, tag, ct) else {
        return Err("bad ciphertext".into());
    };
    let iv: [u8; 12] = B64
        .decode(iv)
        .map_err(|e| e.to_string())?
        .try_into()
        .map_err(|_| "bad nonce length".to_string())?;
    let tag = B64.decode(tag).map_err(|e| e.to_string())?;
    let mut ct = B64.decode(ct).map_err(|e| e.to_string())?;
    ct.extend_from_slice(&tag);
    let cipher = Aes256Gcm::new(key.into());
    let plain = cipher
        .decrypt(&Nonce::from(iv), Payload::from(ct.as_slice()))
        .map_err(|_| "decryption failed".to_string())?;
    String::from_utf8(plain).map_err(|e| e.to_string())
}

fn note_skipped(label: &str, why: &str) {
    static SKIPPED: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> =
        std::sync::OnceLock::new();
    let seen = SKIPPED.get_or_init(Default::default);
    if seen
        .lock()
        .map(|mut s| s.insert(label.to_string()))
        .unwrap_or(false)
    {
        let kind = label.split(':').next().unwrap_or("row");
        eprintln!("[vault] skipping an undecryptable {kind} row: {why}");
    }
}

fn hex_encode(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

fn hex_decode(s: &str) -> Result<Vec<u8>, ()> {
    if !s.len().is_multiple_of(2) {
        return Err(());
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| ()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aes_gcm_storage_formats_remain_compatible() {
        let key = [0; 32];
        let iv = [0; 12];
        let tag = hex_decode("530f8afbc74536b9a963b4f1c4cb738b").unwrap();
        let stored = format!("e:{}:{}:", B64.encode(iv), B64.encode(&tag));
        assert_eq!(decrypt_str(&stored, &key).unwrap(), "");
        assert_eq!(
            decrypt_str(&encrypt_str("test record", &key), &key).unwrap(),
            "test record"
        );

        let handle = KeyHandle::default();
        handle.set(Some(Zeroizing::new(key)));
        let mut file = FILE_MAGIC.to_vec();
        file.extend_from_slice(&iv);
        file.extend_from_slice(&tag);
        assert_eq!(handle.decrypt_bytes(&file).unwrap(), b"");
        let encrypted = handle.encrypt_bytes(b"test media");
        assert!(encrypted.starts_with(FILE_MAGIC));
        assert_eq!(handle.decrypt_bytes(&encrypted).unwrap(), b"test media");
    }

    #[test]
    fn encrypted_records_reject_invalid_nonce_lengths() {
        for length in [0, 11, 13] {
            let stored = format!("e:{}:{}:", B64.encode(vec![0; length]), B64.encode([0; 16]));
            assert_eq!(
                decrypt_str(&stored, &[0; 32]).unwrap_err(),
                "bad nonce length"
            );
        }
    }

    #[test]
    fn pin_kek_stays_compatible_with_scrypt_0_11() {
        let actual = derive_kek("1234", b"zapive-test-salt");
        let expected = "d2f3de990301323a44735efb6988b9a8ab7ea8e14314c61bc52960813d91a1a7";
        let hex: String = actual.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(hex, expected);
    }

    struct TempVault {
        vault: Vault,
        path: std::path::PathBuf,
    }

    impl Drop for TempVault {
        fn drop(&mut self) {
            crate::paths::remove_db(&self.path);
        }
    }

    fn temp_vault(tag: &str) -> TempVault {
        let path = std::env::temp_dir().join(format!(
            "zapive_test_accounts_{}_{tag}.db",
            std::process::id()
        ));
        let mut vault = Vault::open_at(&path.to_string_lossy()).expect("open vault");
        vault.open().expect("unlock vault (no pin)");
        TempVault { vault, path }
    }

    #[test]
    fn accounts_keep_their_rows_apart() {
        let t = temp_vault("rows");
        let v = &t.vault;
        // The first account is what a single-account install already has.
        v.set("store:chats", "first");
        v.set("store:msgs:a@s.whatsapp.net", "hello");
        v.set_account("1a2b3c4d");
        assert_eq!(v.get("store:chats"), None);
        v.set("store:chats", "second");
        v.set("store:msgs:b@s.whatsapp.net", "hi");
        assert_eq!(
            v.keys("store:msgs:"),
            vec!["store:msgs:b@s.whatsapp.net".to_string()]
        );
        v.set_account("");
        assert_eq!(v.get("store:chats").as_deref(), Some("first"));
        assert_eq!(
            v.keys("store:msgs:"),
            vec!["store:msgs:a@s.whatsapp.net".to_string()]
        );
        // A logout's wipe takes one account's conversations only.
        v.del_prefix("store:");
        assert_eq!(v.get("store:chats"), None);
        v.set_account("1a2b3c4d");
        assert_eq!(v.get("store:chats").as_deref(), Some("second"));
        // Removing an account works from wherever the vault is pointed.
        v.set_account("");
        v.wipe_account("1a2b3c4d");
        v.set_account("1a2b3c4d");
        assert_eq!(v.get("store:chats"), None);
    }

    #[test]
    fn batch_promotes_outbox_with_encrypted_values() {
        let t = temp_vault("batch_promotion");
        let v = &t.vault;
        v.set_checked("store:preparation:id", "prepared").unwrap();
        v.batch_checked(&[("store:outbox", "queued")], &["store:preparation:id"])
            .unwrap();
        assert_eq!(v.get("store:outbox").as_deref(), Some("queued"));
        assert_eq!(v.get("store:preparation:id"), None);
        let stored: String = v
            .conn
            .query_row("SELECT v FROM kv WHERE k=?1", ["store:outbox"], |row| {
                row.get(0)
            })
            .unwrap();
        assert_ne!(stored, "queued");
        assert_eq!(
            v.key
                .with(|key| decrypt_str(&stored, key.unwrap()))
                .unwrap(),
            "queued"
        );
    }

    #[test]
    fn batch_rolls_back_when_second_write_fails() {
        let t = temp_vault("batch_rollback");
        let v = &t.vault;
        v.set_checked("store:outbox", "previous").unwrap();
        v.set_checked("store:preparation:id", "prepared").unwrap();
        v.conn
            .execute_batch(
                "CREATE TRIGGER fail_batch_write BEFORE INSERT ON kv WHEN NEW.k='store:fail'
             BEGIN SELECT RAISE(ABORT, 'second write failed'); END;",
            )
            .unwrap();
        assert!(
            v.batch_checked(
                &[("store:outbox", "queued"), ("store:fail", "fail")],
                &["store:preparation:id"],
            )
            .is_err()
        );
        assert_eq!(v.get("store:outbox").as_deref(), Some("previous"));
        assert_eq!(v.get("store:fail"), None);
        assert_eq!(v.get("store:preparation:id").as_deref(), Some("prepared"));
    }

    #[test]
    fn batch_rolls_back_when_delete_fails() {
        let t = temp_vault("batch_delete_rollback");
        let v = &t.vault;
        v.set_checked("store:outbox", "previous").unwrap();
        v.set_checked("store:preparation:id", "prepared").unwrap();
        v.conn.execute_batch(
            "CREATE TRIGGER fail_batch_delete BEFORE DELETE ON kv WHEN OLD.k='store:preparation:id'
             BEGIN SELECT RAISE(ABORT, 'delete failed'); END;",
        ).unwrap();
        assert!(
            v.batch_checked(&[("store:outbox", "queued")], &["store:preparation:id"])
                .is_err()
        );
        assert_eq!(v.get("store:outbox").as_deref(), Some("previous"));
        assert_eq!(v.get("store:preparation:id").as_deref(), Some("prepared"));
    }

    #[test]
    fn batch_scopes_writes_and_deletes_to_the_active_account() {
        let t = temp_vault("batch_scope");
        let v = &t.vault;
        for account in ["", "other", "active"] {
            v.set_account(account);
            v.set_checked("store:outbox", "previous").unwrap();
            v.set_checked("store:preparation:id", "prepared").unwrap();
        }
        v.batch_checked(&[("store:outbox", "queued")], &["store:preparation:id"])
            .unwrap();
        assert_eq!(v.get("store:outbox").as_deref(), Some("queued"));
        assert_eq!(v.get("store:preparation:id"), None);
        for account in ["", "other"] {
            v.set_account(account);
            assert_eq!(v.get("store:outbox").as_deref(), Some("previous"));
            assert_eq!(v.get("store:preparation:id").as_deref(), Some("prepared"));
        }
    }

    #[test]
    fn batch_rejects_locked_writes_and_deletes() {
        let mut t = temp_vault("batch_locked");
        t.vault.set_checked("store:outbox", "previous").unwrap();
        t.vault
            .set_checked("store:preparation:id", "prepared")
            .unwrap();
        t.vault.lock();
        let v = &t.vault;
        assert_eq!(
            v.batch_checked(&[("store:outbox", "queued")], &["store:preparation:id"]),
            Err("vault is locked".into())
        );
        assert_eq!(
            v.batch_checked(&[], &["store:preparation:id"]),
            Err("vault is locked".into())
        );
        assert_eq!(v.batch_checked(&[], &[]), Err("vault is locked".into()));
        t.vault.open().unwrap();
        assert_eq!(t.vault.get("store:outbox").as_deref(), Some("previous"));
        assert_eq!(
            t.vault.get("store:preparation:id").as_deref(),
            Some("prepared")
        );
    }

    #[test]
    fn registry_starts_from_the_single_account_install() {
        let t = temp_vault("registry");
        let v = &t.vault;
        v.setting_set("self_jid", "5511999998888@s.whatsapp.net");
        let list = v.accounts();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "");
        assert_eq!(list[0].jid, "5511999998888@s.whatsapp.net");
        assert_eq!(v.active_account(), "");
        let mut list = list;
        list.push(Account {
            id: "0badc0de".into(),
            ..Default::default()
        });
        v.set_accounts(&list);
        v.set_active_account("0badc0de");
        assert_eq!(v.active_account(), "0badc0de");
        // An id that is gone falls back to the first account.
        v.set_active_account("missing");
        assert_eq!(v.active_account(), "");
    }

    #[test]
    fn latest_outgoing_reads_cold_and_legacy_history_on_a_worker() {
        let t = temp_vault("latest_outgoing");
        let v = &t.vault;
        let jid = "example@s.whatsapp.net";
        let legacy = "legacy@lid";
        let incoming = "incoming@s.whatsapp.net";
        let message = |jid: &str, id: &str, timestamp, from_me, status, kind| {
            let mut message = crate::wa_map::system_message(jid, id, timestamp, "Example".into());
            message.from_me = from_me;
            message.status = status;
            message.kind = kind;
            message
        };
        use crate::store::MessageKind::{System, Text};
        let mut messages = vec![
            message(jid, "sent", 10, true, 1, Text),
            message(jid, "older", 5, true, 2, Text),
            message(jid, "pending", 500, true, 0, Text),
            message(jid, "system", 600, true, 2, System),
            message(incoming, "received", 700, false, 0, Text),
        ];
        for index in 20..320 {
            messages.push(message(
                jid,
                &format!("incoming-{index}"),
                index,
                false,
                0,
                Text,
            ));
        }
        v.history_commit(&messages, &[], &[], &[]).unwrap();
        v.set_checked(
            &format!("store:msgs:{legacy}"),
            &serde_json::to_string(&vec![
                message(legacy, "legacy-sent", 15, true, 2, Text),
                message(legacy, "legacy-incoming", 800, false, 0, Text),
            ])
            .unwrap(),
        )
        .unwrap();
        v.set_account("other");
        v.history_commit(
            &[message(jid, "other-account", 900, true, 2, Text)],
            &[],
            &[],
            &[],
        )
        .unwrap();
        v.set_account("");
        let reader = v.history_reader();
        let jids = vec![jid.to_string(), legacy.to_string(), incoming.to_string()];
        let latest =
            std::thread::spawn(move || reader().unwrap().history_latest_outgoing(&jids).unwrap())
                .join()
                .unwrap();
        assert_eq!(latest.len(), 2);
        assert_eq!(latest[jid], 10);
        assert_eq!(latest[legacy], 15);
        assert!(v.get(&format!("store:msgs:{legacy}")).is_some());
        let mut reopened = Vault::open_at(&t.path.to_string_lossy()).unwrap();
        reopened.open().unwrap();
        assert_eq!(
            reopened
                .history_latest_outgoing(&[jid.into(), legacy.into()])
                .unwrap(),
            latest
        );
        let reader = v.history_reader();
        reopened.lock();
        assert!(reopened.history_latest_outgoing(&[jid.into()]).is_err());
        let mut worker = reader().unwrap();
        worker.lock();
        assert!(
            v.history_reader()()
                .unwrap()
                .history_latest_outgoing(&[jid.into()])
                .is_err()
        );
    }

    #[test]
    fn undecryptable_history_is_skipped_and_kept() {
        let t = temp_vault("skip_history");
        let v = &t.vault;
        v.history_commit(
            &[crate::wa_map::system_message("chat", "a", 1, "ok".into())],
            &[],
            &[],
            &[],
        )
        .unwrap();
        v.conn
            .execute(
                "INSERT INTO history(account,jid,id,timestamp,payload) VALUES('','chat','b',2,?1)",
                [encrypt_str("{}", &rand::random::<[u8; 32]>())],
            )
            .unwrap();
        let page = v.history_page("chat", None, 100).unwrap();
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].id, "a");
        let after = v.history_after("chat", 0, "", 100).unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].id, "a");
        assert!(v.history_id("chat", "b").unwrap().is_none());
        let n: i64 = v
            .conn
            .query_row("SELECT count(*) FROM history", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 2);
    }

    #[test]
    fn undecryptable_legacy_row_is_kept_on_import() {
        let t = temp_vault("skip_legacy");
        let v = &t.vault;
        v.conn
            .execute(
                "INSERT INTO kv(k,v) VALUES('store:msgs:old', ?1)",
                [encrypt_str("[]", &rand::random::<[u8; 32]>())],
            )
            .unwrap();
        v.history_commit(
            &[crate::wa_map::system_message("new", "x", 1, "hi".into())],
            &[],
            &[],
            &[("old".into(), "new".into())],
        )
        .unwrap();
        let n: i64 = v
            .conn
            .query_row(
                "SELECT count(*) FROM kv WHERE k='store:msgs:old'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1);
        assert_eq!(v.history_page("new", None, 100).unwrap().len(), 1);
    }

    #[test]
    fn merge_moves_readable_rows_and_keeps_unreadable_ones() {
        let t = temp_vault("merge_skip");
        let v = &t.vault;
        v.history_commit(
            &[crate::wa_map::system_message("old", "good", 1, "ok".into())],
            &[],
            &[],
            &[],
        )
        .unwrap();
        v.conn
            .execute(
                "INSERT INTO history(account,jid,id,timestamp,payload) VALUES('','old','bad',2,?1)",
                [encrypt_str("{}", &rand::random::<[u8; 32]>())],
            )
            .unwrap();
        v.history_commit(&[], &[], &[], &[("old".into(), "new".into())])
            .unwrap();
        let new = v.history_page("new", None, 100).unwrap();
        assert_eq!(new.len(), 1);
        assert_eq!(new[0].id, "good");
        let n: i64 = v
            .conn
            .query_row("SELECT count(*) FROM history WHERE jid='old'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(n, 1);
    }
}
