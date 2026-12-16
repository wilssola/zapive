// Media pipeline: encrypted cache, downloads and pixel decoding. Port of
// the receive half of src/media.ts on master. Everything here runs on the
// tokio side; decoded pixels cross to the UI as plain RGBA buffers.
use crate::paths::media_cache;
use crate::vault::KeyHandle;
use image::AnimationDecoder as _;
use image::imageops;
use std::path::{Path, PathBuf};
use whatsapp_rust::waproto::whatsapp as wa;

// A decoded bitmap ready to become a slint::Image on the UI thread.
#[derive(Clone)]
pub struct Decoded {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

pub fn sanitize(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

// Cached media carries the app's own extensions, one per kind, since
// every file is a sealed blob only Zapive reads: `.photo`, `.sticker`,
// `.video`, `.audio`, `.doc`, `.link` (link-card pictures) and `.avatar`.
pub fn kind_ext(mimetype: &str) -> &'static str {
    let mime = mimetype.split(';').next().unwrap_or("").trim();
    if mime.starts_with("image/") {
        "photo"
    } else if mime.starts_with("video/") {
        "video"
    } else if mime.starts_with("audio/") {
        "audio"
    } else {
        "doc"
    }
}

// The plain extension a decrypted copy gets, so whatever opens it (the
// OS, a decoder that sniffs names) knows what it is.
fn plain_ext(kind: &str) -> &'static str {
    match kind {
        "photo" | "link" | "avatar" => "jpg",
        "sticker" => "webp",
        "video" => "mp4",
        "audio" => "ogg",
        _ => "bin",
    }
}

pub fn cache_path(id: &str, mimetype: &str) -> PathBuf {
    media_cache().join(format!("{}.{}", sanitize(id), kind_ext(mimetype)))
}

// Files written by earlier builds carried the media's real extension
// (and a prefix for stickers and link pictures); they are renamed into
// the current scheme once, at boot.
pub fn migrate_cache() {
    let moved = migrate_dir(&media_cache());
    if moved > 0 {
        println!("[media] renamed {moved} cached file(s) into the current scheme");
    }
}

// The cache holds tens of thousands of files and this runs on the interface
// thread, so it must not ask the disk about each one: the directory listing
// already says what every entry is.
fn migrate_dir(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut moved = 0;
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
            continue;
        }
        let path = entry.path();
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        let (new_stem, kind) = match ext {
            "jpg" if stem.starts_with("lnk_") => (stem["lnk_".len()..].to_string(), "link"),
            "webp" if stem.starts_with("stk_") => (stem["stk_".len()..].to_string(), "sticker"),
            "jpg" | "png" | "gif" | "webp" => (stem.to_string(), "photo"),
            "mp4" | "3gp" => (stem.to_string(), "video"),
            "ogg" | "mp3" | "m4a" | "wav" => (stem.to_string(), "audio"),
            "pdf" | "bin" => (stem.to_string(), "doc"),
            _ => continue,
        };
        let target = dir.join(format!("{new_stem}.{kind}"));
        if target.exists() {
            let _ = std::fs::remove_file(&path);
        } else if std::fs::rename(&path, &target).is_ok() {
            moved += 1;
        }
    }
    moved
}

// The downloadable part of a message, if any.
fn downloadable(msg: &wa::Message) -> Option<&dyn whatsapp_rust::wacore::download::Downloadable> {
    let inner = crate::wa_map::unwrap_sound_sticker(msg);
    if let Some(m) = inner.image_message.as_option() {
        return Some(m);
    }
    if let Some(m) = inner.sticker_message.as_option() {
        return Some(m);
    }
    if let Some(m) = inner.video_message.as_option() {
        return Some(m);
    }
    if let Some(m) = inner.audio_message.as_option() {
        return Some(m);
    }
    if let Some(m) = inner.document_message.as_option() {
        return Some(m);
    }
    None
}

// How many plaintext bytes the download will write, as declared by the
// message (encrypted size on the CDN, minus padding/IV/tag).
pub fn expected_bytes(msg: &wa::Message) -> Option<u64> {
    downloadable(msg)?.file_length()
}

// Human size: 640 B, 18.4 KB, 3.2 MB. Empty when the size is unknown.
pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

// Stickers are keyed by their content hash rather than the message id:
// the same sticker sent ten times is one file and one decode.
pub fn sticker_key(msg: &wa::Message) -> Option<String> {
    let sha = crate::wa_map::unwrap_sound_sticker(msg)
        .sticker_message
        .as_option()?
        .file_sha256
        .as_ref()?;
    if sha.is_empty() {
        return None;
    }
    Some(sha.iter().map(|b| format!("{b:02x}")).collect())
}

// Where a message's media lives in the cache, and whether it is there.
// Stickers cached per message by earlier builds are moved under their
// content hash the first time they are asked for.
pub fn cached_path(id: &str, mimetype: &str, msg: &wa::Message) -> (PathBuf, bool) {
    let path = match sticker_key(msg) {
        Some(sha) => {
            let by_hash = media_cache().join(format!("{sha}.sticker"));
            if !by_hash.exists() {
                let legacy = cache_path(id, "image/webp");
                if legacy.exists() {
                    let _ = std::fs::rename(&legacy, &by_hash);
                }
            }
            by_hash
        }
        None => cache_path(id, mimetype),
    };
    let exists = path.exists();
    (path, exists)
}

// The mimetype a message declares for its media, if it carries any.
pub fn declared_mimetype(msg: &wa::Message) -> Option<String> {
    use whatsapp_rust::proto_helpers::MessageExt as _;
    let inner = msg.get_base_message();
    inner
        .image_message
        .as_option()
        .and_then(|m| m.mimetype.clone())
        .or_else(|| {
            inner
                .audio_message
                .as_option()
                .and_then(|m| m.mimetype.clone())
        })
}

// Sealed copy of a file I am sending, written before the message shows, so
// my own pictures come from disk and never depend on a download round trip
// that can fail (rate limits, expired links) and leave a placeholder.
pub fn seal_sent_local(
    key: &KeyHandle,
    id: &str,
    msg: &wa::Message,
    bytes: &[u8],
) -> Option<PathBuf> {
    if !key.unlocked() || bytes.is_empty() || bytes.len() > MAX_SEALED_SENT {
        return None;
    }
    let mimetype = declared_mimetype(msg)?;
    let (path, exists) = cached_path(id, &mimetype, msg);
    if exists {
        return Some(path);
    }
    std::fs::create_dir_all(media_cache()).ok()?;
    if let Err(e) = std::fs::write(&path, key.encrypt_bytes(bytes)) {
        eprintln!("[media] cache write failed for {id}: {e}");
        return None;
    }
    Some(path)
}

const MAX_SEALED_SENT: usize = 32 * 1024 * 1024;

#[cfg(test)]
pub async fn cache_sent(
    key: &KeyHandle,
    id: &str,
    mimetype: &str,
    msg: &wa::Message,
    bytes: &[u8],
) -> Option<PathBuf> {
    if !key.unlocked() {
        return None;
    }
    let (path, _) = cached_path(id, mimetype, msg);
    if let Err(e) = tokio::fs::write(&path, key.encrypt_bytes(bytes)).await {
        eprintln!("[media] cache write failed for {id}: {e}");
        return None;
    }
    Some(path)
}

// Downloads (if missing) and returns the cached, encrypted file's path.
// The permit is only held while bytes actually move: a task waiting out
// a rate limit must not sit on it, or cached media queues behind it.
pub async fn ensure_cached(
    client: &std::sync::Arc<whatsapp_rust::client::Client>,
    key: &KeyHandle,
    id: &str,
    mimetype: &str,
    msg: &wa::Message,
    sem: &std::sync::Arc<tokio::sync::Semaphore>,
) -> Option<PathBuf> {
    ensure_cached_with_progress(client, Some(key), id, mimetype, msg, sem, |_| {}).await
}

struct ProgressWriter<F> {
    bytes: std::io::Cursor<Vec<u8>>,
    progress: std::sync::Arc<F>,
    // Last reported byte count: the socket hands over ~16 KB chunks, which
    // on a fast CDN would repaint the bar hundreds of times a second.
    reported: std::sync::atomic::AtomicU64,
}

impl<F: Fn(u64)> ProgressWriter<F> {
    fn report(&self) {
        let written = self.bytes.position();
        let last = self.reported.load(std::sync::atomic::Ordering::Relaxed);
        if written.saturating_sub(last) >= PROGRESS_STEP_BYTES {
            self.reported
                .store(written, std::sync::atomic::Ordering::Relaxed);
            (self.progress)(written);
        }
    }
}

const PROGRESS_STEP_BYTES: u64 = 32 * 1024;

impl<F: Fn(u64)> std::io::Write for ProgressWriter<F> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let written = std::io::Write::write(&mut self.bytes, buf)?;
        self.report();
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        std::io::Write::flush(&mut self.bytes)
    }
}

impl<F: Fn(u64)> std::io::Seek for ProgressWriter<F> {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        std::io::Seek::seek(&mut self.bytes, pos)
    }
}

impl<F: Fn(u64)> whatsapp_rust::wacore::download::DownloadWriter for ProgressWriter<F> {
    fn truncate(&mut self, len: u64) -> std::io::Result<()> {
        self.bytes
            .get_mut()
            .truncate(usize::try_from(len).unwrap_or(usize::MAX));
        self.reported.store(0, std::sync::atomic::Ordering::Relaxed);
        (self.progress)(self.bytes.get_ref().len() as u64);
        Ok(())
    }
}

/**
 * Reports plaintext bytes written, resetting progress when a download is
 * retried. A cache hit does not invoke the callback.
 *
 * The result carries the persisted path; when `key` is None the plaintext is
 * written in place of the sealed blob (never after a fresh download: the
 * encryption keeps decrypted media off disk).
 */
pub async fn ensure_cached_with_progress<F>(
    client: &std::sync::Arc<whatsapp_rust::client::Client>,
    key: Option<&KeyHandle>,
    id: &str,
    mimetype: &str,
    msg: &wa::Message,
    sem: &std::sync::Arc<tokio::sync::Semaphore>,
    progress: F,
) -> Option<PathBuf>
where
    F: Fn(u64) + Send + Sync + 'static,
{
    let (path, exists) = cached_path(id, mimetype, msg);
    if exists {
        return Some(path);
    }
    let key = key?;
    let target = downloadable(msg)?;
    let total = target.file_length().unwrap_or(0);
    let progress = std::sync::Arc::new(progress);
    let writer = || {
        progress(0);
        ProgressWriter {
            bytes: std::io::Cursor::new(Vec::new()),
            progress: progress.clone(),
            reported: std::sync::atomic::AtomicU64::new(0),
        }
    };
    wait_for_backoff().await;
    let mut attempt = {
        let _permit = sem.acquire().await;
        client
            .download_to_writer(target, writer(), Default::default())
            .await
    };
    if attempt
        .as_ref()
        .is_err_and(|e| rate_limited(&e.to_string()))
    {
        // The server is throttling media: back everything off, then try
        // this one once more.
        note_rate_limit();
        wait_for_backoff().await;
        let _permit = sem.acquire().await;
        attempt = client
            .download_to_writer(target, writer(), Default::default())
            .await;
    }
    match attempt {
        Ok(bytes) => {
            let len = bytes.bytes.get_ref().len() as u64;
            // The last chunk may be smaller than a step: land on the real end.
            // A declared total smaller than what arrived must not push the
            // bar past 100%.
            progress(if total == 0 { len } else { len.min(total) });
            let sealed = key.encrypt_bytes(&bytes.bytes.into_inner());
            if let Err(e) = tokio::fs::write(&path, sealed).await {
                eprintln!("[media] cache write failed for {id}: {e}");
                return None;
            }
            Some(path)
        }
        Err(e) => {
            eprintln!("[media] download failed for {id}: {e}");
            None
        }
    }
}

// Sealed avatar cache: one file per jid, so the chat list fills from
// disk instead of asking the server for every picture on every boot.
// An empty file remembers "this jid has no picture".
pub fn avatar_cache_path(jid: &str) -> PathBuf {
    let dir = media_cache().join("avatars");
    let _ = std::fs::create_dir_all(&dir);
    dir.join(format!("{}.avatar", sanitize(jid)))
}

// Decode sizes: a bubble is at most 330x380 logical, a link card 360
// wide, so these cover a 2x display without keeping a screen-sized
// bitmap per message. The lightbox re-decodes at FULL_PX on demand.
// Longest edge a picture is decoded to for its bubble, which is at most
// 380 logical pixels: what the display can show, and no more.
pub fn bubble_px() -> u32 {
    let scale = f64::from(DISPLAY_SCALE_PERCENT.load(std::sync::atomic::Ordering::Relaxed)) / 100.0;
    bubble_edge(scale)
}

fn bubble_edge(scale: f64) -> u32 {
    ((380.0 * scale).ceil() as u32).clamp(380, 640)
}

static DISPLAY_SCALE_PERCENT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(100);
pub const CARD_PX: u32 = 480;
pub const FULL_PX: u32 = 2048;

// Every chat keeps its face decoded, so the size follows the display scale:
// enough for the list on this screen and no more. The info panel asks for a
// larger cut on demand.
static AVATAR_EDGE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(72);

pub fn set_display_scale(scale: f64) {
    AVATAR_EDGE.store(avatar_edge(scale), std::sync::atomic::Ordering::Relaxed);
    DISPLAY_SCALE_PERCENT.store(
        (scale * 100.0).round() as u32,
        std::sync::atomic::Ordering::Relaxed,
    );
}

pub fn avatar_px() -> u32 {
    AVATAR_EDGE.load(std::sync::atomic::Ordering::Relaxed)
}

fn avatar_edge(scale: f64) -> u32 {
    ((64.0 * scale).round() as u32).clamp(72, 112)
}

pub const AVATAR_LARGE_PX: u32 = 320;

// Whether cached avatar bytes hold the full picture. Earlier builds
// stored the server's 96px preview; anything that small is refetched
// and overwritten in place.
pub fn avatar_is_full(bytes: &[u8]) -> bool {
    image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(image::ImageError::from)
        .and_then(image::ImageReader::into_dimensions)
        .map(|(width, height)| width.min(height) >= 200)
        .unwrap_or(false)
}

// A link preview's high-resolution thumbnail, cached like other media.
pub fn link_thumb_path(id: &str) -> PathBuf {
    media_cache().join(format!("{}.link", sanitize(id)))
}

// WhatsApp answers bursts of media downloads with 429 rate-overlimit.
// One shared "not before" instant holds every download back for a while
// after that, instead of each task hammering on.
static BACKOFF_UNTIL_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn rate_limited(err: &str) -> bool {
    err.contains("rate-overlimit") || err.contains("429")
}

pub fn note_rate_limit() {
    BACKOFF_UNTIL_MS.store(now_ms() + 30_000, std::sync::atomic::Ordering::SeqCst);
}

pub async fn wait_for_backoff() {
    let until = BACKOFF_UNTIL_MS.load(std::sync::atomic::Ordering::SeqCst);
    let now = now_ms();
    if until > now {
        tokio::time::sleep(std::time::Duration::from_millis(until - now)).await;
    }
}

pub fn read_cached(key: &KeyHandle, path: &PathBuf) -> Option<Vec<u8>> {
    let data = std::fs::read(path).ok()?;
    key.decrypt_bytes(&data).ok()
}

// Decode and decrypt jobs run on the blocking pool (512 threads by default),
// so a burst of media would fan out into hundreds of CPU-heavy threads. This
// caps them; a permit is held only while the blocking work runs.
const DECODE_CONCURRENCY: usize = 2;

static DECODE_SEM: std::sync::LazyLock<std::sync::Arc<tokio::sync::Semaphore>> =
    std::sync::LazyLock::new(|| {
        std::sync::Arc::new(tokio::sync::Semaphore::new(DECODE_CONCURRENCY))
    });

// Runs `work` on the blocking pool once a decode permit is free. None when the
// work panics or the semaphore is closed.
pub async fn bounded_blocking<T, F>(work: F) -> Option<T>
where
    T: Send + 'static,
    F: FnOnce() -> Option<T> + Send + 'static,
{
    let permit = DECODE_SEM.clone().acquire_owned().await.ok()?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        work()
    })
    .await
    .ok()
    .flatten()
}

// Decrypted copy for consumers that need a real file (FFmpeg, the OS
// opener). Lives under .tmp, which is wiped at boot.
pub fn temp_plain(key: &KeyHandle, path: &PathBuf) -> Option<PathBuf> {
    let dir = media_cache().join(".tmp");
    let _ = std::fs::create_dir_all(&dir);
    let kind = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let out = dir.join(format!(
        "{}.{}",
        path.file_stem()?.to_str()?,
        plain_ext(kind)
    ));
    if !out.exists() {
        let plain = read_cached(key, path)?;
        std::fs::write(&out, plain).ok()?;
    }
    Some(out)
}

pub fn clean_tmp() {
    let _ = std::fs::remove_dir_all(media_cache().join(".tmp"));
    clean_notification_thumbnails();
}

pub fn clean_notification_thumbnails() {
    let _ = std::fs::remove_dir_all(crate::paths::cache_dir().join(".toast"));
}

pub fn notification_thumbnail(bytes: &[u8]) -> Option<PathBuf> {
    const MAX_INPUT: usize = 64 * 1024;
    const MAX_DIMENSION: u32 = 1024;
    if bytes.is_empty() || bytes.len() > MAX_INPUT {
        return None;
    }
    let image = image::load_from_memory(bytes).ok()?;
    if image.width() > MAX_DIMENSION || image.height() > MAX_DIMENSION {
        return None;
    }
    let mut encoded = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut encoded, image::ImageFormat::Jpeg)
        .ok()?;
    if encoded.get_ref().len() > MAX_INPUT {
        return None;
    }
    let dir = crate::paths::cache_dir().join(".toast");
    std::fs::create_dir_all(&dir).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).ok()?;
    }
    use rand::RngCore as _;
    let mut random = [0u8; 16];
    rand::rng().fill_bytes(&mut random);
    let name = random
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let path = dir.join(format!("{name}.jpg"));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    use std::io::Write as _;
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        options.custom_flags(0x100000);
    }
    let mut file = options.open(&path).ok()?;
    file.write_all(encoded.get_ref()).ok()?;
    Some(path)
}

pub enum PreviewEdit {
    Crop(f32, f32, f32, f32),
    Text(String, f32, f32),
    Draw(String, [u8; 4], f32),
}

pub fn crop_preview(
    image: &image::RgbaImage,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) -> Option<image::RgbaImage> {
    if ![x, y, w, h].iter().all(|v| v.is_finite()) || w <= 0.0 || h <= 0.0 {
        return None;
    }
    let (iw, ih) = image.dimensions();
    let left = (x.clamp(0.0, 1.0) * iw as f32).floor() as u32;
    let top = (y.clamp(0.0, 1.0) * ih as f32).floor() as u32;
    let right = ((x + w).clamp(0.0, 1.0) * iw as f32).ceil() as u32;
    let bottom = ((y + h).clamp(0.0, 1.0) * ih as f32).ceil() as u32;
    if right <= left || bottom <= top {
        return None;
    }
    Some(imageops::crop_imm(image, left, top, right - left, bottom - top).to_image())
}

fn preview_font() -> Option<ab_glyph::FontArc> {
    static FONT: std::sync::OnceLock<Option<ab_glyph::FontArc>> = std::sync::OnceLock::new();
    FONT.get_or_init(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        let query = fontdb::Query {
            families: &[
                fontdb::Family::Name("Arial"),
                fontdb::Family::Name("DejaVu Sans"),
                fontdb::Family::SansSerif,
            ],
            weight: fontdb::Weight::BOLD,
            ..Default::default()
        };
        let preferred = db.query(&query);
        preferred
            .into_iter()
            .chain(db.faces().map(|face| face.id))
            .find_map(|id| {
                db.with_face_data(id, |data, index| {
                    ab_glyph::FontVec::try_from_vec_and_index(data.to_vec(), index)
                        .ok()
                        .map(ab_glyph::FontArc::new)
                })
                .flatten()
            })
    })
    .clone()
}

pub fn burn_preview_text(image: &mut image::RgbaImage, text: &str, x: f32, y: f32) -> Option<()> {
    use ab_glyph::{Font, ScaleFont};
    if !x.is_finite()
        || !y.is_finite()
        || text.trim().is_empty()
        || image.width() == 0
        || image.height() == 0
    {
        return None;
    }
    let font = preview_font()?;
    let size = (image.width().min(image.height()) as f32 * 0.055).clamp(16.0, 96.0);
    let scaled = font.as_scaled(size);
    let outline = (size / 16.0).ceil() as i32;
    let margin = outline as f32 + 1.0;
    let start_x = (x.clamp(0.0, 1.0) * image.width() as f32).clamp(
        margin.min(image.width() as f32),
        (image.width() as f32 - margin).max(margin),
    );
    let mut pen_x = start_x;
    let mut pen_y = (y.clamp(0.0, 1.0) * image.height() as f32)
        .min((image.height() as f32 - size - margin).max(0.0))
        + scaled.ascent();
    let mut previous = None;
    let mut glyphs = Vec::new();
    for ch in text.chars().take(4096) {
        if ch == '\n' {
            pen_x = margin;
            pen_y += scaled.height() + scaled.line_gap();
            previous = None;
            continue;
        }
        if ch.is_control() {
            continue;
        }
        let id = scaled.glyph_id(ch);
        if let Some(prev) = previous {
            pen_x += scaled.kern(prev, id);
        }
        let advance = scaled.h_advance(id);
        if pen_x + advance > image.width() as f32 - margin && pen_x > margin {
            pen_x = margin;
            pen_y += scaled.height() + scaled.line_gap();
        }
        if pen_y - scaled.ascent() >= image.height() as f32 {
            break;
        }
        if let Some(glyph) =
            font.outline_glyph(id.with_scale_and_position(size, ab_glyph::point(pen_x, pen_y)))
        {
            glyphs.push(glyph);
        }
        pen_x += advance;
        previous = Some(id);
    }
    for dark in [true, false] {
        for glyph in &glyphs {
            let bounds = glyph.px_bounds();
            glyph.draw(|gx, gy, coverage| {
                let radius = if dark { outline } else { 0 };
                for dy in -radius..=radius {
                    for dx in -radius..=radius {
                        if dx * dx + dy * dy > radius * radius {
                            continue;
                        }
                        let px = bounds.min.x as i32 + gx as i32 + dx;
                        let py = bounds.min.y as i32 + gy as i32 + dy;
                        if px < 0
                            || py < 0
                            || px >= image.width() as i32
                            || py >= image.height() as i32
                        {
                            continue;
                        }
                        let pixel = image.get_pixel_mut(px as u32, py as u32);
                        let alpha = coverage + pixel[3] as f32 / 255.0 * (1.0 - coverage);
                        for channel in 0..3 {
                            let value = if dark { 16.0 } else { 255.0 };
                            pixel[channel] = ((value * coverage
                                + pixel[channel] as f32 * pixel[3] as f32 / 255.0
                                    * (1.0 - coverage))
                                / alpha.max(f32::EPSILON))
                            .round() as u8;
                        }
                        pixel[3] = (alpha * 255.0).round() as u8;
                    }
                }
            });
        }
    }
    Some(())
}

fn preview_draw_points(points: &str) -> Option<Vec<(f32, f32)>> {
    let mut parsed = Vec::new();
    for point in points
        .trim()
        .strip_suffix(';')
        .unwrap_or(points.trim())
        .split(';')
    {
        if parsed.len() == 20_000 {
            return None;
        }
        let (x, y) = point.split_once(',')?;
        let x: f32 = x.trim().parse().ok()?;
        let y: f32 = y.trim().parse().ok()?;
        if ![x, y]
            .iter()
            .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
        {
            return None;
        }
        parsed.push((x, y));
    }
    Some(parsed)
}

pub fn burn_preview_draw(
    image: &mut image::RgbaImage,
    points: &str,
    color: [u8; 4],
    thickness: f32,
) -> Option<()> {
    if !thickness.is_finite()
        || thickness <= 0.0
        || thickness > 1.0
        || image.width() == 0
        || image.height() == 0
    {
        return None;
    }
    let points = preview_draw_points(points)?;
    let (w, h) = image.dimensions();
    let radius = thickness * w.min(h) as f32 * 0.5;
    let mut coverage = vec![0u8; (w as usize).checked_mul(h as usize)?];
    let scaled: Vec<_> = points
        .iter()
        .map(|&(x, y)| (x * w as f32, y * h as f32))
        .collect();
    for i in 0..scaled.len() {
        let (ax, ay) = scaled[i.saturating_sub(1)];
        let (bx, by) = scaled[i];
        let left = (ax.min(bx) - radius - 1.0).max(0.0) as u32;
        let top = (ay.min(by) - radius - 1.0).max(0.0) as u32;
        let right = (ax.max(bx) + radius + 1.0).ceil().min(w as f32) as u32;
        let bottom = (ay.max(by) + radius + 1.0).ceil().min(h as f32) as u32;
        let dx = bx - ax;
        let dy = by - ay;
        let length_squared = dx * dx + dy * dy;
        for y in top..bottom {
            for x in left..right {
                let px = x as f32 + 0.5 - ax;
                let py = y as f32 + 0.5 - ay;
                let t = if length_squared > 0.0 {
                    ((px * dx + py * dy) / length_squared).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let distance = (px - t * dx).hypot(py - t * dy);
                let alpha = ((radius + 0.5 - distance).clamp(0.0, 1.0) * 255.0).round() as u8;
                let cell = &mut coverage[y as usize * w as usize + x as usize];
                *cell = (*cell).max(alpha);
            }
        }
    }
    for (pixel, coverage) in image.pixels_mut().zip(coverage) {
        let source_alpha = coverage as f32 / 255.0 * color[3] as f32 / 255.0;
        if source_alpha == 0.0 {
            continue;
        }
        let destination_alpha = pixel[3] as f32 / 255.0;
        let alpha = source_alpha + destination_alpha * (1.0 - source_alpha);
        for channel in 0..3 {
            pixel[channel] = ((color[channel] as f32 * source_alpha
                + pixel[channel] as f32 * destination_alpha * (1.0 - source_alpha))
                / alpha)
                .round() as u8;
        }
        pixel[3] = (alpha * 255.0).round() as u8;
    }
    Some(())
}

pub fn edit_preview(path: &std::path::Path, edit: PreviewEdit) -> Option<(PathBuf, Decoded)> {
    let bytes = std::fs::read(path).ok()?;
    let mut image =
        apply_orientation(image::load_from_memory(&bytes).ok()?, exif_rotation(&bytes)).to_rgba8();
    match edit {
        PreviewEdit::Crop(x, y, w, h) => image = crop_preview(&image, x, y, w, h)?,
        PreviewEdit::Text(text, x, y) => burn_preview_text(&mut image, &text, x, y)?,
        PreviewEdit::Draw(points, color, thickness) => {
            burn_preview_draw(&mut image, &points, color, thickness)?
        }
    }
    let dir = media_cache().join(".tmp");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(format!("edit-{:032x}.png", rand::random::<u128>()));
    image.save(&path).ok()?;
    let preview = image::DynamicImage::ImageRgba8(image)
        .thumbnail(1280, 1280)
        .to_rgba8();
    Some((
        path,
        Decoded {
            w: preview.width(),
            h: preview.height(),
            rgba: preview.into_raw(),
        },
    ))
}

// A 512x512 webp sticker with transparent padding, like WhatsApp makes.
pub fn to_webp_sticker(data: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(data).ok()?;
    let fitted = img
        .resize(512, 512, imageops::FilterType::Triangle)
        .to_rgba8();
    let mut canvas = image::RgbaImage::new(512, 512);
    let (x, y) = ((512 - fitted.width()) / 2, (512 - fitted.height()) / 2);
    imageops::overlay(&mut canvas, &fitted, x as i64, y as i64);
    let encoder = webp::Encoder::from_rgba(&canvas, 512, 512);
    Some(encoder.encode(90.0).to_vec())
}

fn exif_rotation(data: &[u8]) -> u32 {
    let mut cursor = std::io::Cursor::new(data);
    exif::Reader::new()
        .read_from_container(&mut cursor)
        .ok()
        .and_then(|meta| {
            meta.get_field(exif::Tag::Orientation, exif::In::PRIMARY)
                .and_then(|f| f.value.get_uint(0))
        })
        .unwrap_or(1)
}

fn apply_orientation(img: image::DynamicImage, orientation: u32) -> image::DynamicImage {
    match orientation {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate270().fliph(),
        8 => img.rotate270(),
        _ => img,
    }
}

// Decode + EXIF rotate + fit into max_dim (never upscaling) + RGBA8.
pub fn decode_bytes(data: &[u8], max_dim: u32) -> Option<Decoded> {
    let orientation = exif_rotation(data);
    let img = image::load_from_memory(data).ok()?;
    let img = apply_orientation(img, orientation);
    let (w, h) = (img.width(), img.height());
    let scale = (max_dim as f64 / w as f64)
        .min(max_dim as f64 / h as f64)
        .min(1.0);
    let (tw, th) = (
        ((w as f64 * scale) as u32).max(1),
        ((h as f64 * scale) as u32).max(1),
    );
    let resized = if scale < 1.0 {
        // A box filter on the bytes themselves: `resize` builds a float copy
        // four times the size of the result, the largest buffer on opening a
        // chat.
        img.thumbnail_exact(tw, th)
    } else {
        img
    };
    let rgba = resized.to_rgba8();
    Some(Decoded {
        w: rgba.width(),
        h: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

// Square cover crop (avatars in the UI).
pub fn decode_cover(data: &[u8], size: u32) -> Option<Decoded> {
    let img = image::load_from_memory(data).ok()?;
    // Box-filtered thumbnail: a windowed filter works through a float copy of
    // the source, and hundreds of avatars decoding at once made that the
    // largest allocation of the whole start-up.
    let edge = img.width().min(img.height());
    let square = img.crop_imm(
        (img.width() - edge) / 2,
        (img.height() - edge) / 2,
        edge,
        edge,
    );
    let rgba = square.thumbnail_exact(size, size).to_rgba8();
    Some(Decoded {
        w: rgba.width(),
        h: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

/// A frame of an animation and how many milliseconds it stays on screen.
pub type Timed = (Decoded, u32);

/// Frames are never needed closer together than the UI draws them.
const TICK_MS: u32 = 66;
const CLIP_MIN_FRAMES: usize = 24;
const CLIP_MAX_FRAMES: usize = 90;
/// Pixel bytes one animation in a bubble may take.
pub const CLIP_BYTES: usize = 12 * 1024 * 1024;

/// Collects an animation of any length within a memory budget. The whole
/// duration is always kept: a long one gets fewer frames, never a shorter loop.
pub struct ClipBuilder {
    frames: Vec<Timed>,
    budget: usize,
    max: usize,
    min_ms: u32,
    total_hint_ms: u32,
}

impl ClipBuilder {
    /// `total_hint_ms` spreads the frames evenly from the start when the
    /// length is known up front; pass 0 when it is not.
    pub fn new(budget: usize, total_hint_ms: u32) -> Self {
        Self {
            frames: Vec::new(),
            budget,
            max: CLIP_MAX_FRAMES,
            min_ms: TICK_MS,
            total_hint_ms,
        }
    }

    /// `make` runs only for frames that are kept.
    pub fn push(&mut self, ms: u32, make: impl FnOnce() -> Decoded) {
        // Files that declare no delay are shown at 10 fps, as browsers do.
        let ms = if ms == 0 { 100 } else { ms };
        if let Some(last) = self.frames.last_mut()
            && last.1 < self.min_ms
        {
            last.1 = last.1.saturating_add(ms);
            return;
        }
        let frame = make();
        if self.frames.is_empty() {
            self.max =
                (self.budget / frame.rgba.len().max(1)).clamp(CLIP_MIN_FRAMES, CLIP_MAX_FRAMES);
            self.min_ms = TICK_MS.max(self.total_hint_ms / self.max as u32);
        }
        self.frames.push((frame, ms));
        if self.frames.len() > self.max {
            // Every other frame goes, its time passing to the one before.
            let mut pairs = std::mem::take(&mut self.frames).into_iter();
            while let Some((frame, mut ms)) = pairs.next() {
                if let Some((_, extra)) = pairs.next() {
                    ms = ms.saturating_add(extra);
                }
                self.frames.push((frame, ms));
            }
            self.min_ms = self.min_ms.saturating_mul(2);
        }
    }

    pub fn finish(self) -> Vec<Timed> {
        self.frames
    }
}

/// The most source frames read from one file, whatever it claims to hold.
pub const CLIP_SOURCE_FRAMES: usize = 1800;

// Sticker frames: animated webp/gif, each fit into a square box.
pub fn sticker_frames(data: &[u8], box_dim: u32, budget: usize) -> Vec<Timed> {
    let fit = |frame: image::RgbaImage| -> Decoded {
        let img = image::DynamicImage::ImageRgba8(frame);
        let (w, h) = (img.width(), img.height());
        let scale = (box_dim as f64 / w as f64)
            .min(box_dim as f64 / h as f64)
            .min(1.0);
        let resized = if scale < 1.0 {
            img.resize(
                ((w as f64 * scale) as u32).max(1),
                ((h as f64 * scale) as u32).max(1),
                imageops::FilterType::Triangle,
            )
        } else {
            img
        };
        let rgba = resized.to_rgba8();
        Decoded {
            w: rgba.width(),
            h: rgba.height(),
            rgba: rgba.into_raw(),
        }
    };
    let collect = |frames: image::Frames| {
        let mut clip = ClipBuilder::new(budget, 0);
        for frame in frames.take(CLIP_SOURCE_FRAMES).filter_map(|f| f.ok()) {
            let (num, den) = frame.delay().numer_denom_ms();
            clip.push(num / den.max(1), || fit(frame.into_buffer()));
        }
        clip.finish()
    };
    // Try the animated decoders first; a still image is the fallback.
    let animated: Option<Vec<Timed>> = (|| {
        let frames = image::codecs::webp::WebPDecoder::new(std::io::Cursor::new(data))
            .ok()
            .filter(|d| d.has_animation())
            .map(|mut d| {
                // The file's background colour is often opaque black;
                // WhatsApp ignores it, so uncovered areas stay clear.
                let _ = d.set_background_color(image::Rgba([0, 0, 0, 0]));
                collect(d.into_frames())
            })
            .or_else(|| {
                image::codecs::gif::GifDecoder::new(std::io::Cursor::new(data))
                    .ok()
                    .map(|d| collect(d.into_frames()))
            })?;
        (!frames.is_empty()).then_some(frames)
    })();
    if let Some(frames) = animated {
        return frames;
    }
    decode_bytes(data, box_dim)
        .map(|d| vec![(d, 0)])
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_cache_names_move_once_and_folders_stay() {
        let dir = std::env::temp_dir().join(format!("zapive-migrate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("folder.jpg")).unwrap();
        for name in ["stk_a.webp", "b.ogg", "c.photo"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        assert_eq!(migrate_dir(&dir), 2);
        for name in ["a.sticker", "b.audio", "c.photo", "folder.jpg"] {
            assert!(dir.join(name).exists(), "{name}");
        }
        assert_eq!(migrate_dir(&dir), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // A 4x4 animation whose header asks for an opaque black background, like
    // some stickers do: a full red frame that clears itself, then a 2x2 one.
    fn partial_frame_webp() -> Vec<u8> {
        let chunk = |tag: &[u8; 4], body: &[u8]| {
            let mut out = tag.to_vec();
            out.extend((body.len() as u32).to_le_bytes());
            out.extend(body);
            out.resize(out.len() + body.len() % 2, 0);
            out
        };
        let frame = |edge: u32, flags: u8| {
            let red = image::RgbaImage::from_pixel(edge, edge, image::Rgba([255, 0, 0, 255]));
            let mut still = Vec::new();
            image::codecs::webp::WebPEncoder::new_lossless(&mut still)
                .encode(red.as_raw(), edge, edge, image::ExtendedColorType::Rgba8)
                .unwrap();
            // Offset 0,0; size minus one; 100 ms; disposal and blending.
            let side = edge as u8 - 1;
            let mut body = vec![0, 0, 0, 0, 0, 0, side, 0, 0, side, 0, 0, 100, 0, 0, flags];
            body.extend(&still[12..]);
            chunk(b"ANMF", &body)
        };
        // Flags (animation, alpha) and the canvas size minus one.
        let header = [0x12, 0, 0, 0, 3, 0, 0, 3, 0, 0];
        // Background in BGRA, then the loop count.
        let anim = [0, 0, 0, 255, 0, 0];
        let mut body = b"WEBP".to_vec();
        body.extend(chunk(b"VP8X", &header));
        body.extend(chunk(b"ANIM", &anim));
        body.extend(frame(4, 3));
        body.extend(frame(2, 2));
        chunk(b"RIFF", &body)
    }

    #[test]
    fn a_sticker_has_no_black_border_around_a_partial_frame() {
        let frames = sticker_frames(&partial_frame_webp(), 180, CLIP_BYTES);
        let frame = &frames[1].0;
        assert_eq!((frame.w, frame.h), (4, 4));
        assert_eq!(frame.rgba[..4], [255, 0, 0, 255]);
        assert_eq!(
            frame.rgba[frame.rgba.len() - 1],
            0,
            "uncovered area is opaque"
        );
    }

    fn dot() -> Decoded {
        Decoded {
            w: 1,
            h: 1,
            rgba: vec![0; 4],
        }
    }

    // Ten seconds of 33 ms frames: the loop must still last ten seconds.
    #[test]
    fn a_long_animation_keeps_its_length() {
        for hint in [0, 9_900] {
            let mut clip = ClipBuilder::new(CLIP_BYTES, hint);
            for _ in 0..300 {
                clip.push(33, dot);
            }
            let frames = clip.finish();
            assert_eq!(frames.iter().map(|f| f.1).sum::<u32>(), 9_900);
            assert!((40..=90).contains(&frames.len()), "{}", frames.len());
        }
    }

    #[test]
    fn heavy_frames_are_fewer_and_a_missing_delay_is_a_tenth() {
        let mut clip = ClipBuilder::new(4, 0);
        for _ in 0..100 {
            clip.push(0, dot);
        }
        let frames = clip.finish();
        assert_eq!(frames.iter().map(|f| f.1).sum::<u32>(), 10_000);
        assert!(frames.len() <= CLIP_MIN_FRAMES, "{}", frames.len());
    }

    #[test]
    fn the_wallpaper_doodles_are_drawn_on_transparency() {
        let tile = image::load_from_memory(include_bytes!("../ui/wallpaper-tile.png"))
            .unwrap()
            .to_rgba8();
        let clear = tile.pixels().filter(|p| p[3] < 32).count();
        assert!(clear > tile.len() / 8, "{clear} clear pixels");
        assert!(tile.pixels().any(|p| p[3] > 200));
    }

    // The tile repeats, so a drawing that leaves one edge has to come back
    // in on the opposite one.
    #[test]
    fn the_wallpaper_tile_wraps_around_its_edges() {
        let tile = image::load_from_memory(include_bytes!("../ui/wallpaper-tile.png"))
            .unwrap()
            .to_rgba8();
        let (w, h) = tile.dimensions();
        let inked = |x: u32, y: u32| tile.get_pixel(x % w, y % h)[3] > 40;
        let near = |x: u32, y: u32| (0..7).any(|d| (0..3).any(|e| inked(x + w - e, y + h + d - 3)));
        let near_row =
            |x: u32, y: u32| (0..7).any(|d| (0..3).any(|e| inked(x + w + d - 3, y + h - e)));
        let left: Vec<u32> = (0..h).filter(|&y| inked(0, y)).collect();
        let top: Vec<u32> = (0..w).filter(|&x| inked(x, 0)).collect();
        // A tile whose drawings stop short of the edges shows as a grid.
        assert!(left.len() + top.len() > 40, "the edges are left blank");
        let cut = left.iter().filter(|&&y| !near(w - 1, y)).count()
            + top.iter().filter(|&&x| !near_row(x, h - 1)).count();
        assert!(
            cut * 10 <= left.len() + top.len(),
            "{cut} strokes end at an edge"
        );
    }

    #[test]
    fn bubble_pictures_are_decoded_for_the_display_scale() {
        assert_eq!(bubble_edge(1.0), 380);
        assert_eq!(bubble_edge(1.5), 570);
        assert_eq!(bubble_edge(2.0), 640);
    }

    #[test]
    fn avatar_size_follows_the_display_scale_within_bounds() {
        assert_eq!(avatar_edge(1.0), 72);
        assert_eq!(avatar_edge(1.5), 96);
        assert_eq!(avatar_edge(3.0), 112);
    }

    #[test]
    fn preview_crop_uses_normalized_current_image_coordinates() {
        let image =
            image::RgbaImage::from_fn(100, 80, |x, y| image::Rgba([x as u8, y as u8, 0, 255]));
        let cropped = crop_preview(&image, 0.25, 0.25, 0.5, 0.5).unwrap();
        assert_eq!(cropped.dimensions(), (50, 40));
        assert_eq!(cropped.get_pixel(0, 0), image.get_pixel(25, 20));
        assert_eq!(
            crop_preview(&cropped, 0.0, 0.0, 0.5, 0.5)
                .unwrap()
                .dimensions(),
            (25, 20)
        );
        assert!(crop_preview(&image, f32::NAN, 0.0, 1.0, 1.0).is_none());
        assert!(crop_preview(&image, 1.0, 0.0, 0.1, 1.0).is_none());
        assert!(crop_preview(&image, 0.0, 0.0, 0.0, 1.0).is_none());
    }

    #[test]
    fn preview_draw_dot_is_round_and_antialiased() {
        let mut image = image::RgbaImage::new(100, 80);
        burn_preview_draw(&mut image, "0.5,0.5;", [20, 80, 160, 255], 0.125).unwrap();
        assert_eq!(image.get_pixel(50, 40).0, [20, 80, 160, 255]);
        assert_eq!(image.get_pixel(45, 35)[3], 0);
        assert!(image.pixels().any(|p| p[3] > 0 && p[3] < 255));
        assert_eq!(image.get_pixel(0, 0)[3], 0);
    }

    #[test]
    fn preview_draw_segments_are_continuous_and_blended_once() {
        let mut image = image::RgbaImage::new(100, 100);
        burn_preview_draw(
            &mut image,
            "0.1,0.2;0.8,0.2;0.8,0.9;0.8,0.9;",
            [12, 34, 56, 128],
            0.06,
        )
        .unwrap();
        for x in 10..81 {
            assert_eq!(image.get_pixel(x, 20).0, [12, 34, 56, 128]);
        }
        for y in 20..90 {
            assert_eq!(image.get_pixel(80, y).0, [12, 34, 56, 128]);
        }
    }

    #[test]
    fn preview_draw_respects_rgba_and_image_alpha() {
        let mut image = image::RgbaImage::from_pixel(40, 80, image::Rgba([0, 0, 255, 255]));
        burn_preview_draw(&mut image, "0.5,0.5", [255, 0, 0, 128], 0.2).unwrap();
        assert_eq!(image.get_pixel(20, 40).0, [128, 0, 127, 255]);
        let original = image.clone();
        burn_preview_draw(&mut image, "0,0;1,1;", [0, 255, 0, 0], 1.0).unwrap();
        assert_eq!(image, original);
    }

    #[test]
    fn preview_draw_rejects_invalid_input_without_changes() {
        let mut image = image::RgbaImage::new(20, 20);
        let original = image.clone();
        for points in [
            "",
            ";",
            "0.5",
            "0.5,0.5,0.5",
            "NaN,0",
            "0,inf",
            "-0.1,0",
            "0,1.1",
            "0,0;;",
            "0,0;bad",
        ] {
            assert!(
                burn_preview_draw(&mut image, points, [255; 4], 0.1).is_none(),
                "{points}"
            );
            assert_eq!(image, original);
        }
        for thickness in [0.0, -0.1, 1.1, f32::NAN, f32::INFINITY] {
            assert!(burn_preview_draw(&mut image, "0.5,0.5", [255; 4], thickness).is_none());
        }
        assert!(preview_draw_points(&"0,0;".repeat(20_000)).is_some());
        assert!(preview_draw_points(&"0,0;".repeat(20_001)).is_none());
        assert!(
            burn_preview_draw(&mut image::RgbaImage::new(0, 20), "0,0", [255; 4], 0.1).is_none()
        );
        assert_eq!(image, original);
    }

    #[test]
    fn preview_text_burns_white_letters_and_dark_outline() {
        let mut image = image::RgbaImage::from_pixel(640, 480, image::Rgba([120, 120, 120, 255]));
        burn_preview_text(&mut image, "Readable text", 0.2, 0.3)
            .expect("a system font is required");
        assert!(
            image
                .pixels()
                .any(|p| p[0] > 240 && p[1] > 240 && p[2] > 240)
        );
        assert!(image.pixels().any(|p| p[0] < 30 && p[1] < 30 && p[2] < 30));
        assert_eq!(image.get_pixel(0, 0), &image::Rgba([120, 120, 120, 255]));
        assert!(burn_preview_text(&mut image, "", 0.5, 0.5).is_none());
        assert!(burn_preview_text(&mut image, "text", f32::NAN, 0.5).is_none());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn bounded_blocking_never_exceeds_the_decode_limit() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let running = std::sync::Arc::new(AtomicUsize::new(0));
        let peak = std::sync::Arc::new(AtomicUsize::new(0));
        let mut jobs = Vec::new();
        for n in 0..24usize {
            let (running, peak) = (running.clone(), peak.clone());
            jobs.push(tokio::spawn(async move {
                bounded_blocking(move || {
                    let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                    peak.fetch_max(now, Ordering::SeqCst);
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    running.fetch_sub(1, Ordering::SeqCst);
                    Some(n)
                })
                .await
            }));
        }
        let mut done = Vec::new();
        for job in jobs {
            done.push(job.await.unwrap().unwrap());
        }
        done.sort_unstable();
        assert_eq!(done, (0..24).collect::<Vec<_>>());
        let peak = peak.load(Ordering::SeqCst);
        assert!(peak >= 1);
        assert!(peak <= DECODE_CONCURRENCY, "peak {peak}");
    }

    #[tokio::test]
    async fn bounded_blocking_survives_a_panicking_job_and_frees_its_permit() {
        let failed: Option<u8> = bounded_blocking(|| panic!("decode blew up")).await;
        assert!(failed.is_none());
        for _ in 0..DECODE_CONCURRENCY * 2 {
            assert_eq!(bounded_blocking(|| Some(7u8)).await, Some(7));
        }
    }

    #[tokio::test]
    async fn sent_image_is_cached_encrypted_and_decodable() {
        let id = format!("sent_image_test_{}", std::process::id());
        let vault_path = std::env::temp_dir().join(format!("{id}.db"));
        let mut vault = crate::vault::Vault::open_at(&vault_path.to_string_lossy()).unwrap();
        vault.open().unwrap();
        let key = vault.key_handle();
        let message = wa::Message::default();
        let image = image::DynamicImage::new_rgb8(2, 3);
        let mut bytes = std::io::Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let bytes = bytes.into_inner();
        std::fs::create_dir_all(media_cache()).unwrap();

        let path = cache_sent(&key, &id, "image/png", &message, &bytes)
            .await
            .unwrap();

        assert!(cached_path(&id, "image/png", &message).1);
        assert_ne!(std::fs::read(&path).unwrap(), bytes);
        let cached = read_cached(&key, &path).unwrap();
        assert_eq!(cached, bytes);
        let decoded = decode_bytes(&cached, bubble_px()).unwrap();
        assert_eq!((decoded.w, decoded.h), (2, 3));

        std::fs::remove_file(path).unwrap();
        drop(vault);
        crate::paths::remove_db(&vault_path);
    }

    #[tokio::test]
    async fn sent_image_is_not_cached_without_an_unlocked_key() {
        let path = cache_sent(
            &KeyHandle::default(),
            "sent_image_locked_test",
            "image/png",
            &wa::Message::default(),
            b"image bytes",
        )
        .await;
        assert!(path.is_none());
    }
}

#[cfg(test)]
mod notification_tests {
    use super::notification_thumbnail;

    #[test]
    fn rejects_empty_thumbnail() {
        assert!(notification_thumbnail(&[]).is_none());
    }

    #[test]
    fn rejects_thumbnail_above_input_limit() {
        assert!(notification_thumbnail(&vec![0; 64 * 1024 + 1]).is_none());
    }

    #[test]
    fn rejects_invalid_image_at_input_limit() {
        assert!(notification_thumbnail(&vec![0; 64 * 1024]).is_none());
    }

    #[test]
    fn rejects_corrupt_image_headers() {
        for bytes in [
            &b"\xff\xd8\xff"[..],
            &b"\x89PNG\r\n\x1a\n"[..],
            &b"not an image"[..],
        ] {
            assert!(notification_thumbnail(bytes).is_none());
        }
    }
}
