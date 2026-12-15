#![allow(dead_code)]

// Toolkit-neutral conversation view-model (no slint/gpui). Instead of mirroring
// the ~40 flat Slint `MessageItem` properties, a message is grouped by meaning:
// payload (text / image / audio / document / poll), sender, quote, delivery
// status, reactions and flags. Heights are never stored: views measure, and
// `estimate_height` gives virtual lists a first guess.
//
// M2 scope: text, image, day markers (+ audio/document/poll shapes used by the
// demo). Other Slint kinds land as new `MessagePayload` variants.
use super::chat_list::{color_idx_of, initial_of};
use super::i18n::{Locale, current_locale, tr};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageKind {
    Text,
    Image,
    Audio,
    Document,
    Video,
    Poll,
    System,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeliveryStatus {
    // Incoming messages, or nothing to show.
    #[default]
    None,
    Sent,
    Delivered,
    Read,
}

impl DeliveryStatus {
    // Slint's `ticks` / `ticksBlue` pair.
    pub fn from_ticks(ticks: &str, blue: bool) -> Self {
        match (ticks, blue) {
            ("✓", _) => Self::Sent,
            ("✓✓", true) => Self::Read,
            ("✓✓", false) => Self::Delivered,
            _ => Self::None,
        }
    }

    pub fn ticks(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Sent => "✓",
            Self::Delivered | Self::Read => "✓✓",
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct TextRun {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub mono: bool,
}

impl std::fmt::Debug for TextRun {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextRun")
            .field("text", &format_args!("[redacted]"))
            .field("bold", &self.bold)
            .field("italic", &self.italic)
            .field("strike", &self.strike)
            .field("mono", &self.mono)
            .finish()
    }
}

#[derive(Clone, PartialEq)]
pub struct ImagePayload {
    // Natural pixel size; views scale it to the bubble width.
    pub width: u32,
    pub height: u32,
    // Stable key for the picture source (demo: "demo-photo:<seed>").
    pub media_key: String,
    pub caption: Vec<TextRun>,
}

impl std::fmt::Debug for ImagePayload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImagePayload")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("media_key", &format_args!("[redacted]"))
            .field("caption", &self.caption)
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AudioPayload {
    pub duration: String,
    pub voice_note: bool,
    // 0.0..=1.0 playback position.
    pub progress: f32,
    pub waveform_seed: u32,
    // Slint `audioListened`: the played receipt was recorded for this note.
    pub listened: bool,
    // Slint `audioFile` / `audioFilename` / `audioFormat`: plain audio
    // files (not voice notes) show a name and a format tag.
    pub file_name: String,
    pub format: String,
    // Per-message playback state. Empty/false means no real source: the
    // bridge owns the decoder, so the live adapter never sets these.
    pub playing: bool,
    // Playback speed label, e.g. "1x" or "2x"; empty when unknown.
    pub rate_label: String,
    // Elapsed position label, e.g. "00:00"; empty when unknown.
    pub position_label: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct DocumentPayload {
    pub file_name: String,
    // "PDF", "DOC", ...
    pub file_type: String,
    pub size_label: String,
    pub caption: Vec<TextRun>,
}

impl std::fmt::Debug for DocumentPayload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DocumentPayload")
            .field("file_name", &format_args!("[redacted]"))
            .field("file_type", &self.file_type)
            .field("size_label", &self.size_label)
            .field("caption", &self.caption)
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct PollOptionVm {
    pub name: String,
    pub votes: u32,
    pub voted: bool,
    pub voters: Vec<String>,
}

impl std::fmt::Debug for PollOptionVm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PollOptionVm")
            .field("name", &format_args!("[redacted]"))
            .field("votes", &self.votes)
            .field("voted", &self.voted)
            .field("voters", &format_args!("[redacted; {}]", self.voters.len()))
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct PollPayload {
    pub question: String,
    pub options: Vec<PollOptionVm>,
    pub multiple: bool,
    pub total_votes: u32,
}

impl std::fmt::Debug for PollPayload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PollPayload")
            .field("question", &format_args!("[redacted]"))
            .field("options", &self.options)
            .field("multiple", &self.multiple)
            .field("total_votes", &self.total_votes)
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct VideoPayload {
    pub width: u32,
    pub height: u32,
    pub media_key: String,
    pub duration: String,
    pub caption: Vec<TextRun>,
}

impl std::fmt::Debug for VideoPayload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VideoPayload")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("media_key", &format_args!("[redacted]"))
            .field("duration", &self.duration)
            .field(
                "caption",
                &format_args!("[redacted; {}]", self.caption.len()),
            )
            .finish()
    }
}

// Interactive reply options. `can_reply` is `!from_me`; the UI also hides
// the actions while the message is privacy-blurred. An empty `options`
// means the card is unavailable (`card.reply_unavailable`).
#[derive(Clone, PartialEq, Eq)]
pub struct ReplyOptionsPayload {
    pub title: String,
    pub options: Vec<String>,
    pub can_reply: bool,
}

impl std::fmt::Debug for ReplyOptionsPayload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReplyOptionsPayload")
            .field("title", &format_args!("[redacted]"))
            .field(
                "options",
                &format_args!("[redacted; {}]", self.options.len()),
            )
            .field("can_reply", &self.can_reply)
            .finish()
    }
}

#[derive(Clone, PartialEq)]
pub enum MessagePayload {
    Text(Vec<TextRun>),
    Image(ImagePayload),
    Audio(AudioPayload),
    Document(DocumentPayload),
    Video(VideoPayload),
    Poll(PollPayload),
    ReplyOptions(ReplyOptionsPayload),
    // Centered notice (day markers use `TimelineItem::Day`, not this).
    System(String),
}

impl std::fmt::Debug for MessagePayload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Text(runs) => f.debug_tuple("Text").field(runs).finish(),
            Self::Image(p) => f.debug_tuple("Image").field(p).finish(),
            Self::Audio(p) => f.debug_tuple("Audio").field(p).finish(),
            Self::Document(p) => f.debug_tuple("Document").field(p).finish(),
            Self::Video(p) => f.debug_tuple("Video").field(p).finish(),
            Self::Poll(p) => f.debug_tuple("Poll").field(p).finish(),
            Self::ReplyOptions(p) => f.debug_tuple("ReplyOptions").field(p).finish(),
            Self::System(_) => f.write_str("System([redacted])"),
        }
    }
}

impl MessagePayload {
    pub fn kind(&self) -> MessageKind {
        match self {
            Self::Text(_) => MessageKind::Text,
            Self::Image(_) => MessageKind::Image,
            Self::Audio(_) => MessageKind::Audio,
            Self::Document(_) => MessageKind::Document,
            Self::Video(_) => MessageKind::Video,
            Self::Poll(_) => MessageKind::Poll,
            Self::ReplyOptions(_) => MessageKind::Text,
            Self::System(_) => MessageKind::System,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct SenderVm {
    pub id: String,
    pub name: String,
    pub initial: String,
    pub color_idx: usize,
}

impl std::fmt::Debug for SenderVm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SenderVm")
            .field("id", &format_args!("[redacted]"))
            .field("name", &format_args!("[redacted]"))
            .field("initial", &format_args!("[redacted]"))
            .field("color_idx", &self.color_idx)
            .finish()
    }
}

impl SenderVm {
    pub fn new(id: &str, name: &str) -> Self {
        Self {
            id: id.to_string(),
            name: name.to_string(),
            initial: initial_of(name),
            color_idx: color_idx_of(id),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct QuoteVm {
    // Id of the quoted message, when it is still known.
    pub message_id: String,
    pub author: String,
    pub text: String,
}

impl std::fmt::Debug for QuoteVm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QuoteVm")
            .field("message_id", &format_args!("[redacted]"))
            .field("author", &format_args!("[redacted]"))
            .field("text", &format_args!("[redacted]"))
            .finish()
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct ReactionsVm {
    // Concatenated emoji exactly as shown, e.g. "❤️🔥".
    pub emojis: String,
    // 0 = no count badge (a single reaction).
    pub count: u32,
}

impl std::fmt::Debug for ReactionsVm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReactionsVm")
            .field("emojis", &format_args!("[redacted]"))
            .field("count", &self.count)
            .finish()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MessageFlags {
    pub pinned: bool,
    pub starred: bool,
    pub forwarded: bool,
    pub deleted: bool,
    // First bubble of a run by the same sender (tail / avatar / spacing).
    pub first_of_run: bool,
}

#[derive(Clone, PartialEq)]
pub struct MessageVm {
    // Stable across refreshes; the list key.
    pub id: String,
    pub from_me: bool,
    // `None` in one-to-one chats and for our own messages.
    pub sender: Option<SenderVm>,
    // Group chat: show the sender name above the first bubble of a run.
    pub show_sender: bool,
    pub payload: MessagePayload,
    pub quote: Option<QuoteVm>,
    // Wall-clock label, "09:41".
    pub time: String,
    // Unix seconds of the message (0 when the source has no date). The day
    // separator is built from this; never inferred from `id`.
    pub timestamp: i64,
    // Localized day label such as "Today" or a date; empty when not resolved.
    pub day_label: String,
    pub status: DeliveryStatus,
    pub reactions: Option<ReactionsVm>,
    pub flags: MessageFlags,
}

impl std::fmt::Debug for MessageVm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MessageVm")
            .field("id", &format_args!("[redacted]"))
            .field("from_me", &self.from_me)
            .field("sender", &self.sender)
            .field("show_sender", &self.show_sender)
            .field("payload", &self.payload)
            .field("quote", &self.quote)
            .field("time", &self.time)
            .field("timestamp", &format_args!("[redacted]"))
            .field("day_label", &format_args!("[redacted]"))
            .field("status", &self.status)
            .field("reactions", &self.reactions)
            .field("flags", &self.flags)
            .finish()
    }
}

impl MessageVm {
    pub fn kind(&self) -> MessageKind {
        self.payload.kind()
    }

    pub fn plain_text(&self) -> String {
        match &self.payload {
            MessagePayload::Text(runs) => runs_text(runs),
            MessagePayload::Image(p) => runs_text(&p.caption),
            MessagePayload::Document(p) => p.file_name.clone(),
            MessagePayload::Video(p) => runs_text(&p.caption),
            MessagePayload::Audio(p) => p.duration.clone(),
            MessagePayload::Poll(p) => p.question.clone(),
            MessagePayload::ReplyOptions(p) => p.title.clone(),
            MessagePayload::System(text) => text.clone(),
        }
    }

    // Screen-reader label: "<sender>: <body>, <time>".
    pub fn accessible_label(&self) -> String {
        let who = if self.from_me {
            tr("reactions.you")
        } else {
            self.sender
                .as_ref()
                .map(|s| s.name.clone())
                .unwrap_or_default()
        };
        let body = self.plain_text();
        let mut label = match (who.is_empty(), body.is_empty()) {
            (true, _) => body,
            (false, true) => who,
            (false, false) => format!("{who}: {body}"),
        };
        if !self.time.is_empty() {
            label.push_str(", ");
            label.push_str(&self.time);
        }
        label
    }

    // First-guess height in logical px for a bubble `width` px wide, so a
    // virtual list can seed its layout before real measurement. Never fixed:
    // grows with wrapped lines, media aspect ratio, quote and sender rows.
    pub fn estimate_height(&self, width: f32) -> f32 {
        const PAD: f32 = 16.0;
        const LINE: f32 = 20.0;
        const CHAR_W: f32 = 7.5;
        const META_ROW: f32 = 16.0;
        let inner = (width - 2.0 * 12.0).max(40.0);
        let per_line = (inner / CHAR_W).floor().max(1.0) as usize;
        let lines = |text: &str| -> f32 {
            text.split('\n')
                .map(|l| l.chars().count().div_ceil(per_line).max(1))
                .sum::<usize>() as f32
        };
        let mut h = PAD + META_ROW;
        if self.show_sender {
            h += LINE;
        }
        if let Some(q) = &self.quote {
            h += 12.0 + LINE * lines(&q.text).min(2.0);
        }
        h += match &self.payload {
            MessagePayload::Text(runs) => LINE * lines(&runs_text(runs)),
            MessagePayload::Image(p) => {
                let ratio = p.height as f32 / p.width.max(1) as f32;
                inner * ratio.clamp(0.25, 1.5)
                    + if p.caption.is_empty() {
                        0.0
                    } else {
                        LINE * lines(&runs_text(&p.caption))
                    }
            }
            MessagePayload::Audio(_) => 44.0,
            MessagePayload::Video(p) => {
                let ratio = p.height as f32 / p.width.max(1) as f32;
                inner * ratio.clamp(0.25, 1.5)
                    + if p.caption.is_empty() {
                        0.0
                    } else {
                        LINE * lines(&runs_text(&p.caption))
                    }
            }
            MessagePayload::ReplyOptions(p) => {
                LINE * lines(&p.title) + 36.0 * p.options.len().max(1) as f32 + 12.0
            }
            MessagePayload::Document(p) => {
                56.0 + if p.caption.is_empty() {
                    0.0
                } else {
                    LINE * lines(&runs_text(&p.caption))
                }
            }
            MessagePayload::Poll(p) => {
                LINE * lines(&p.question) + 36.0 * p.options.len() as f32 + 24.0
            }
            MessagePayload::System(text) => LINE * lines(text),
        };

        if self.reactions.is_some() {
            h += 22.0;
        }
        h
    }
}

// What the message list renders: day separators between messages.
#[derive(Clone, PartialEq)]
pub enum TimelineItem {
    Day { id: String, label: String },
    Message(MessageVm),
}

impl std::fmt::Debug for TimelineItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Day { .. } => f.write_str("Day([redacted])"),
            Self::Message(m) => f.debug_tuple("Message").field(m).finish(),
        }
    }
}

impl TimelineItem {
    pub fn id(&self) -> &str {
        match self {
            Self::Day { id, .. } => id,
            Self::Message(m) => &m.id,
        }
    }
}

// Splits `[(day_label, message)]` into a timeline, emitting a `Day` marker
// whenever the label changes. Marker ids are `day:<index>` so they stay
// unique and stable for a given input. An empty label means "no date": it
// never gets a marker and does not change the current day, so such messages
// stay under the last dated marker and marker ids do not shift.
pub fn timeline(entries: Vec<(String, MessageVm)>) -> Vec<TimelineItem> {
    let mut out = Vec::with_capacity(entries.len() + 1);
    let mut last: Option<String> = None;
    let mut days = 0usize;
    for (day, message) in entries {
        if day.is_empty() {
            out.push(TimelineItem::Message(message));
            continue;
        }
        if last.as_deref() != Some(day.as_str()) {
            out.push(TimelineItem::Day {
                id: format!("day:{days}"),
                label: day.clone(),
            });
            days += 1;
            last = Some(day);
        }
        out.push(TimelineItem::Message(message));
    }
    out
}

// Day separator text for a Unix timestamp, mirroring `store::format_day`:
// today and yesterday through the catalog, else dd/mm/yyyy. A zero timestamp
// has no date, so it gets no label rather than an invented one.
pub fn day_label_at(timestamp: i64, today: chrono::NaiveDate) -> String {
    use chrono::TimeZone as _;
    if timestamp == 0 {
        return String::new();
    }
    let Some(date) = chrono::Local
        .timestamp_opt(timestamp, 0)
        .single()
        .map(|d| d.date_naive())
    else {
        return String::new();
    };
    if date == today {
        return tr("day.today");
    }
    if today.pred_opt() == Some(date) {
        return tr("day.yesterday");
    }
    date.format("%d/%m/%Y").to_string()
}

// Timeline for real messages: the day comes from `MessageVm::timestamp`.
// Messages without a date share one empty label, so no marker is invented.
pub fn timeline_by_date(messages: Vec<MessageVm>) -> Vec<TimelineItem> {
    let today = chrono::Local::now().date_naive();
    timeline_for_messages(messages, |m| {
        if m.day_label.is_empty() {
            day_label_at(m.timestamp, today)
        } else {
            m.day_label.clone()
        }
    })
}

// Builds a timeline from messages in display order, asking `day_label_of` for
// each message's day label. The caller owns the day source (a timestamp in the
// store or the demo fixture), so nothing here derives a label from `m.id`.
pub fn timeline_for_messages(
    messages: Vec<MessageVm>,
    day_label_of: impl Fn(&MessageVm) -> String,
) -> Vec<TimelineItem> {
    timeline(
        messages
            .into_iter()
            .map(|m| (day_label_of(&m), m))
            .collect(),
    )
}

pub fn runs_text(runs: &[TextRun]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

// WhatsApp-style inline formatting: *bold*, _italic_, ~strike~, `mono`.
// A marker opens before a non-space and closes after a non-space; unmatched
// markers stay literal. One style per run; nested styles are not combined.
pub fn parse_runs(text: &str) -> Vec<TextRun> {
    let chars: Vec<char> = text.chars().collect();
    let mut runs: Vec<TextRun> = Vec::new();
    let mut plain = String::new();
    let flush = |plain: &mut String, runs: &mut Vec<TextRun>| {
        if !plain.is_empty() {
            runs.push(TextRun {
                text: std::mem::take(plain),
                ..Default::default()
            });
        }
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let opens = matches!(c, '*' | '_' | '~' | '`')
            && (i == 0 || !chars[i - 1].is_alphanumeric())
            && chars
                .get(i + 1)
                .is_some_and(|n| !n.is_whitespace() && *n != c);
        if opens
            && let Some(end) =
                (i + 2..chars.len()).find(|&j| chars[j] == c && !chars[j - 1].is_whitespace())
        {
            flush(&mut plain, &mut runs);
            runs.push(TextRun {
                text: chars[i + 1..end].iter().collect(),
                bold: c == '*',
                italic: c == '_',
                strike: c == '~',
                mono: c == '`',
            });
            i = end + 1;
            continue;
        }
        plain.push(c);
        i += 1;
    }
    flush(&mut plain, &mut runs);
    runs
}

// --- Demo fixtures (same story as src/demo/data.rs; ids m1.. / g1..) ---------

fn l(en_text: &str, pt_text: &str) -> String {
    if current_locale() == Locale::En {
        en_text
    } else {
        pt_text
    }
    .to_string()
}

fn base(id: &str, from_me: bool, payload: MessagePayload, time: &str) -> MessageVm {
    MessageVm {
        timestamp: 0,
        day_label: String::new(),
        id: id.to_string(),
        from_me,
        sender: None,
        show_sender: false,
        payload,
        quote: None,
        time: time.to_string(),
        status: DeliveryStatus::None,
        reactions: None,
        flags: MessageFlags::default(),
    }
}

fn text(id: &str, body: &str, time: &str, from_me: bool) -> MessageVm {
    base(id, from_me, MessagePayload::Text(parse_runs(body)), time)
}

impl MessageVm {
    fn first(mut self) -> Self {
        self.flags.first_of_run = true;
        self
    }
    fn ticks(mut self, ticks: &str, blue: bool) -> Self {
        self.status = DeliveryStatus::from_ticks(ticks, blue);
        self
    }
    fn react(mut self, emojis: &str, count: &str) -> Self {
        self.reactions = Some(ReactionsVm {
            emojis: emojis.to_string(),
            count: count.parse().unwrap_or(0),
        });
        self
    }
    fn reply(mut self, author: &str, body: &str) -> Self {
        self.quote = Some(QuoteVm {
            message_id: "demo-quote".to_string(),
            author: author.to_string(),
            text: body.to_string(),
        });
        self
    }
    fn from(mut self, id: &str, name: &str) -> Self {
        self.sender = Some(SenderVm::new(id, name));
        self.show_sender = true;
        self
    }
    fn pinned(mut self) -> Self {
        self.flags.pinned = true;
        self
    }
    fn starred(mut self) -> Self {
        self.flags.starred = true;
        self
    }
    fn caption(&self) -> Vec<TextRun> {
        match &self.payload {
            MessagePayload::Text(runs) => runs.clone(),
            _ => Vec::new(),
        }
    }
    fn image(mut self, seed: u32, width: u32, height: u32) -> Self {
        let caption = self.caption();
        self.payload = MessagePayload::Image(ImagePayload {
            width,
            height,
            media_key: format!("demo-photo:{seed}"),
            caption,
        });
        self
    }
    fn voice(mut self, seed: u32, duration: &str, progress: f32) -> Self {
        self.payload = MessagePayload::Audio(AudioPayload {
            duration: duration.to_string(),
            voice_note: true,
            progress,
            waveform_seed: seed,
            listened: false,
            file_name: String::new(),
            format: String::new(),
            playing: false,
            rate_label: String::new(),
            position_label: String::new(),
        });
        self
    }
    fn document(mut self, name: &str, file_type: &str, size: &str) -> Self {
        let caption = self.caption();
        self.payload = MessagePayload::Document(DocumentPayload {
            file_name: name.to_string(),
            file_type: file_type.to_string(),
            size_label: size.to_string(),
            caption,
        });
        self
    }
}

const HELENA: (&str, &str) = ("demo-helena", "Helena Park");
const THEO: (&str, &str) = ("demo-theo", "Theo Marques");
const NINA: (&str, &str) = ("demo-nina", "Nina Okafor");
const IVY: (&str, &str) = ("demo-ivy", "Ivy Lindqvist");

fn dm_messages() -> Vec<MessageVm> {
    let route = l(
        "Here is the route and the packing list",
        "Segue o roteiro e a lista de itens",
    );
    vec![
        text(
            "m1",
            &l(
                "Morning! Are we still on for the trail this weekend?",
                "Bom dia! Ainda vamos na trilha neste fim de semana?",
            ),
            "09:02",
            false,
        )
        .first(),
        text(
            "m2",
            &l(
                "Yes! The forecast looks great ☀️",
                "Vamos! A previsão está ótima ☀️",
            ),
            "09:04",
            true,
        )
        .first()
        .ticks("✓✓", true)
        .react("👍", "")
        .pinned(),
        text(
            "m4",
            &l(
                "Sunrise from the ridge. Worth the 5 am alarm.",
                "Nascer do sol na crista. Valeu acordar às 5h.",
            ),
            "09:06",
            true,
        )
        .image(4, 330, 190)
        .ticks("✓✓", true)
        .react("❤️🔥", "2"),
        text(
            "m5",
            &l("Wow, that is unreal 😍", "Uau, isso é surreal 😍"),
            "09:08",
            false,
        )
        .first()
        .react("😮", ""),
        text("m6", "", "09:10", false).voice(8, "0:23", 0.42),
        text("m7", &route, "09:14", true)
            .first()
            .document(
                &l(
                    "trail-route-and-packing.pdf",
                    "roteiro-e-itens-da-trilha.pdf",
                ),
                "PDF",
                "1.2 MB",
            )
            .ticks("✓✓", false)
            .pinned()
            .starred(),
        text(
            "m8",
            &l(
                "Perfect. Should I bring the tent too?",
                "Perfeito. Levo a barraca também?",
            ),
            "09:30",
            false,
        )
        .first()
        .reply(&tr("reactions.you"), &route),
        text(
            "m9",
            &l(
                "Just the small one. We will camp near the lake.",
                "Só a pequena. Vamos acampar perto do lago.",
            ),
            "09:39",
            true,
        )
        .first()
        .ticks("✓✓", true),
        text(
            "m10",
            &l("Sounds perfect, see you there!", "Combinado, te vejo lá!"),
            "09:41",
            false,
        )
        .first()
        .starred(),
    ]
}

fn group_messages() -> Vec<MessageVm> {
    let who = |m: MessageVm, p: (&str, &str)| m.from(p.0, p.1).first();
    let opt = |name: String, votes: u32, voted: bool, voters: &str| PollOptionVm {
        name,
        votes,
        voted,
        voters: voters.split(", ").map(str::to_string).collect(),
    };
    let poll = MessagePayload::Poll(PollPayload {
        question: l(
            "Which trail next Sunday?",
            "Qual trilha no próximo domingo?",
        ),
        options: vec![
            opt(
                "Eagle Ridge".into(),
                6,
                true,
                "Nina, Theo, Ivy, Helena, Omar, You",
            ),
            opt(
                l("Cedar Falls", "Cachoeira do Cedro"),
                4,
                true,
                "Nina, Ivy, Raul, You",
            ),
            opt(l("Lake Loop", "Volta do Lago"), 2, false, "Theo, Sofia"),
            opt(
                l("Skip it, brunch instead", "Pular e fazer um brunch"),
                1,
                false,
                "Omar",
            ),
        ],
        multiple: true,
        total_votes: 8,
    });
    vec![
        who(
            text(
                "g1",
                &l(
                    "Meeting point is the old bridge, 7:30 sharp.",
                    "Ponto de encontro na ponte velha, 7h30 em ponto.",
                ),
                "08:50",
                false,
            ),
            NINA,
        )
        .pinned()
        .starred(),
        who(
            text(
                "g2",
                &l("I will bring maps and snacks 🥜", "Levo mapas e lanches 🥜"),
                "08:52",
                false,
            ),
            THEO,
        ),
        who(
            text(
                "g3",
                &l("Count me in!", "Podem contar comigo!"),
                "08:55",
                false,
            ),
            HELENA,
        )
        .react("🙌", ""),
        who(text("g4", "", "09:01", false).voice(21, "0:23", 0.0), NINA),
        who(
            text(
                "g5",
                &l(
                    "Last month's summit view, for motivation",
                    "A vista do cume do mês passado, pra motivar",
                ),
                "09:05",
                false,
            )
            .image(6, 330, 190),
            IVY,
        )
        .react("😍🔥👏", "5")
        .starred(),
        who(
            text(
                "g6",
                &l(
                    "Who is bringing the thermos?",
                    "Quem leva a garrafa térmica?",
                ),
                "09:12",
                false,
            ),
            NINA,
        )
        .reply(
            "Theo Marques",
            &l("I will bring maps and snacks 🥜", "Levo mapas e lanches 🥜"),
        ),
        who(base("g7", false, poll, "09:20"), THEO).pinned(),
    ]
}

// Demo messages for a demo chat id; empty for chats the demo has no thread for.
// Text follows the active frontend locale.
pub fn demo_messages(chat_id: &str) -> Vec<MessageVm> {
    let day_label = tr("day.today");
    let mut messages = match chat_id {
        "demo-helena" => dm_messages(),
        "demo-group-hikers" => group_messages(),
        _ => Vec::new(),
    };
    for message in &mut messages {
        message.day_label.clone_from(&day_label);
    }
    messages
}

// Demo timeline (one "Today" marker on top, like the Slint demo). The demo
// messages all sit on the semantic "today" day, so the label is the catalog key.
pub fn demo_timeline(chat_id: &str) -> Vec<TimelineItem> {
    timeline_for_messages(demo_messages(chat_id), |_| tr("day.today"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_en<R>(f: impl FnOnce() -> R) -> R {
        let _guard = crate::i18n::LOCALE_TEST_LOCK.lock().unwrap();
        crate::i18n::set_locale(crate::i18n::Locale::En);
        f()
    }

    #[test]
    fn demo_dm_matches_slint_story() {
        let msgs = with_en(|| demo_messages("demo-helena"));
        let ids: Vec<&str> = msgs.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["m1", "m2", "m4", "m5", "m6", "m7", "m8", "m9", "m10"]);
        let kinds: Vec<MessageKind> = msgs.iter().map(MessageVm::kind).collect();
        assert_eq!(kinds[2], MessageKind::Image);
        assert_eq!(kinds[4], MessageKind::Audio);
        assert_eq!(kinds[5], MessageKind::Document);
        assert!(msgs.iter().all(|m| m.sender.is_none()));
        assert_eq!(msgs[1].status, DeliveryStatus::Read);
        assert_eq!(msgs[5].status, DeliveryStatus::Delivered);
        assert_eq!(msgs[2].reactions.as_ref().unwrap().count, 2);
        assert_eq!(msgs[1].reactions.as_ref().unwrap().count, 0);
        assert_eq!(msgs[6].quote.as_ref().unwrap().author, "You");
    }

    #[test]
    fn demo_group_has_senders_and_poll() {
        let msgs = with_en(|| demo_messages("demo-group-hikers"));
        assert_eq!(msgs.len(), 7);
        assert!(msgs.iter().all(|m| m.sender.is_some() && m.show_sender));
        let MessagePayload::Poll(poll) = &msgs[6].payload else {
            panic!("g7 should be a poll");
        };
        assert_eq!(poll.options.len(), 4);
        assert_eq!(poll.options[0].voters.len(), 6);
        assert!(poll.multiple);
        assert!(msgs[6].flags.pinned);
    }

    #[test]
    fn ids_are_unique_and_unknown_chat_is_empty() {
        for chat in ["demo-helena", "demo-group-hikers"] {
            let msgs = with_en(|| demo_messages(chat));
            let mut ids: Vec<String> = msgs.iter().map(|m| m.id.clone()).collect();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), msgs.len());
        }
        assert!(demo_messages("demo-omar").is_empty());
    }

    #[test]
    fn demo_messages_carry_localized_today_label_for_timeline_by_date() {
        let items = with_en(|| timeline_by_date(demo_messages("demo-helena")));
        assert!(matches!(
            items.first(),
            Some(TimelineItem::Day { label, .. }) if label == "Today"
        ));
    }

    #[test]
    fn timeline_has_single_day_marker_first() {
        let items = with_en(|| demo_timeline("demo-helena"));
        assert_eq!(items.len(), 10);
        assert_eq!(
            items[0],
            TimelineItem::Day {
                id: "day:0".into(),
                label: "Today".into()
            }
        );
        assert_eq!(items[1].id(), "m1");
    }

    #[test]
    fn timeline_skips_marker_for_empty_day_label() {
        let m = |id: &str| text(id, "x", "09:00", false);
        let items = timeline(vec![
            (String::new(), m("0")),
            ("A".into(), m("1")),
            (String::new(), m("2")),
            ("A".into(), m("3")),
            ("B".into(), m("4")),
        ]);
        let ids: Vec<&str> = items.iter().map(TimelineItem::id).collect();
        assert_eq!(ids, ["0", "day:0", "1", "2", "3", "day:1", "4"]);
        assert!(items.iter().all(|item| !matches!(
            item,
            TimelineItem::Day { label, .. } if label.is_empty()
        )));
    }

    #[test]
    fn timeline_inserts_marker_on_label_change() {
        let m = |id: &str| text(id, "x", "09:00", false);
        let items = timeline(vec![
            ("A".into(), m("1")),
            ("A".into(), m("2")),
            ("B".into(), m("3")),
        ]);
        let ids: Vec<&str> = items.iter().map(TimelineItem::id).collect();
        assert_eq!(ids, ["day:0", "1", "2", "day:1", "3"]);
    }

    #[test]
    fn status_round_trips_slint_ticks() {
        for (t, b) in [("", false), ("✓", false), ("✓✓", false), ("✓✓", true)] {
            assert_eq!(DeliveryStatus::from_ticks(t, b).ticks(), t);
        }
        assert_eq!(DeliveryStatus::from_ticks("✓✓", true), DeliveryStatus::Read);
    }

    #[test]
    fn parse_runs_formats_and_keeps_literals() {
        let runs = parse_runs("a *bold* _it_ ~gone~ `code` 2*3 snake_case");
        assert_eq!(runs_text(&runs), "a bold it gone code 2*3 snake_case");
        assert!(runs.iter().any(|r| r.bold && r.text == "bold"));
        assert!(runs.iter().any(|r| r.italic && r.text == "it"));
        assert!(runs.iter().any(|r| r.strike && r.text == "gone"));
        assert!(runs.iter().any(|r| r.mono && r.text == "code"));
        let lone = parse_runs("5 * 3 and *open");
        assert_eq!(lone.len(), 1);
        assert_eq!(lone[0].text, "5 * 3 and *open");
    }

    #[test]
    fn height_estimate_grows_with_content_and_is_not_fixed() {
        let short = text("a", "hi", "09:00", false);
        let long = text("b", &"word ".repeat(80), "09:00", false);
        let image = text("c", "", "09:00", false).image(1, 330, 190);
        let quoted = text("d", "hi", "09:00", false).reply("X", "q");
        let w = 320.0;
        assert!(long.estimate_height(w) > short.estimate_height(w) * 3.0);
        assert!(image.estimate_height(w) > short.estimate_height(w));
        assert!(quoted.estimate_height(w) > short.estimate_height(w));
        assert!(short.estimate_height(w) > 0.0);
        assert!(long.estimate_height(200.0) > long.estimate_height(600.0));
    }

    #[test]
    fn accessible_label_names_sender_body_and_time() {
        with_en(|| {
            let msgs = demo_messages("demo-group-hikers");
            assert_eq!(
                msgs[1].accessible_label(),
                "Theo Marques: I will bring maps and snacks 🥜, 08:52"
            );
            let mine = &demo_messages("demo-helena")[1];
            assert!(mine.accessible_label().starts_with("You: Yes!"));
        });
    }

    #[test]
    fn portuguese_demo_uses_pt_text() {
        let _guard = crate::i18n::LOCALE_TEST_LOCK.lock().unwrap();
        crate::i18n::set_locale(crate::i18n::Locale::Pt);
        let msgs = demo_messages("demo-helena");
        crate::i18n::set_locale(crate::i18n::Locale::En);
        assert_eq!(
            msgs[0].plain_text(),
            "Bom dia! Ainda vamos na trilha neste fim de semana?"
        );
    }
}
