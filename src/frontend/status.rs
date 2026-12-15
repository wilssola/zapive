#![allow(dead_code)]

// Toolkit-neutral status/stories viewer view-model (no slint/gpui). Sources:
//   ui/components/status-viewer.slint (header, media area, text card, caption,
//                                      play/prev/next/close controls)
//   src/bridge/status.rs              (open_status_viewer, step_status,
//                                      show_status)
// The viewer shows the updates of ONE author, one at a time. Decoded pictures
// and video playback stay with the toolkit layer: the view-model only says
// which kind of media the current item is and whether it can be played.
// Copy comes from the shared catalog through `frontend::i18n`.
use super::chat_list::{color_idx_of, initial_of};
use super::i18n::tr;
use crate::store::{MessageKind, StoredMessage, format_time};

// What the media area of one status shows (`sv-has-image` / `sv-is-video`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StatusMedia {
    // Text only: the accent card with the text centred.
    #[default]
    Text,
    Image,
    Video,
}

// One story of an author.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct StatusItemVm {
    pub id: String,
    pub timestamp: i64,
    // `store::format_time`; "" when the timestamp is unknown.
    pub time: String,
    // The text card, or the caption under a picture ("" for none).
    pub text: String,
    pub media: StatusMedia,
    // A video can only be played once its file is on disk
    // (`media_path.contains_key`); the play button is disabled until then.
    pub video_ready: bool,
    // Our own updates and the ones whose view receipt was already sent.
    pub seen: bool,
}

impl std::fmt::Debug for StatusItemVm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StatusItemVm")
            .field("id", &format_args!("[redacted]"))
            .field("timestamp", &self.timestamp)
            .field("time", &self.time)
            .field("text", &format_args!("[redacted]"))
            .field("media", &self.media)
            .field("video_ready", &self.video_ready)
            .field("seen", &self.seen)
            .finish()
    }
}

impl StatusItemVm {
    // `video_ready`: the caller knows whether the media file is downloaded.
    pub fn from_stored(message: &StoredMessage, video_ready: bool) -> StatusItemVm {
        let is_video = message.kind == MessageKind::Video || raw_is_video(message);
        let media = if is_video {
            StatusMedia::Video
        } else if message.kind == MessageKind::Image {
            StatusMedia::Image
        } else {
            StatusMedia::Text
        };
        StatusItemVm {
            id: message.id.clone(),
            timestamp: message.timestamp,
            time: format_time(message.timestamp),
            text: message.text.clone(),
            media,
            video_ready: is_video && video_ready,
            seen: message.from_me || message.read_sent,
        }
    }

    pub fn has_image(&self) -> bool {
        self.media == StatusMedia::Image
    }

    pub fn is_video(&self) -> bool {
        self.media == StatusMedia::Video
    }

    // Slint shows the caption under a picture/video, and the text card only
    // when there is no picture (the card also covers videos without picture).
    pub fn shows_text_card(&self) -> bool {
        !self.has_image()
    }

    pub fn shows_caption(&self) -> bool {
        self.has_image() && !self.text.is_empty()
    }
}

// Same detection as `Bridge::show_status`: the raw proto carries a video.
fn raw_is_video(message: &StoredMessage) -> bool {
    message
        .raw
        .as_deref()
        .map(|raw| {
            use whatsapp_rust::proto_helpers::MessageExt as _;
            raw.get_base_message().video_message.is_set()
        })
        .unwrap_or(false)
}

// State of one segment of the story progress bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SegmentState {
    // Before the current item.
    Done,
    Current,
    // After the current item.
    Pending,
}

// What happens after stepping past either end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusStep {
    Moved,
    // `step_status` closes the viewer when the next index is out of range.
    Close,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct StatusVm {
    // The identity the updates arrived with (key of `Store::statuses`).
    pub author_jid: String,
    pub author_name: String,
    pub initial: String,
    pub color_idx: usize,
    pub items: Vec<StatusItemVm>,
    // Zero based; always `< items.len()` while `items` is not empty.
    pub index: usize,
}

impl std::fmt::Debug for StatusVm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StatusVm")
            .field("author_jid", &format_args!("[redacted]"))
            .field("author_name", &format_args!("[redacted]"))
            .field("initial", &format_args!("[redacted]"))
            .field("color_idx", &self.color_idx)
            .field("items", &self.items)
            .field("index", &self.index)
            .finish()
    }
}

impl StatusVm {
    pub fn new(
        author_jid: impl Into<String>,
        author_name: impl Into<String>,
        items: Vec<StatusItemVm>,
    ) -> StatusVm {
        let author_jid = author_jid.into();
        let author_name = author_name.into();
        StatusVm {
            initial: initial_of(&author_name),
            color_idx: color_idx_of(&author_jid),
            author_jid,
            author_name,
            items,
            index: 0,
        }
    }

    // `video_ready(id)` answers `media_path.contains_key(id)`.
    pub fn from_stored(
        author_jid: &str,
        author_name: &str,
        messages: &[StoredMessage],
        video_ready: impl Fn(&str) -> bool,
    ) -> StatusVm {
        let items = messages
            .iter()
            .map(|message| StatusItemVm::from_stored(message, video_ready(&message.id)))
            .collect();
        StatusVm::new(author_jid, author_name, items)
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn count(&self) -> usize {
        self.items.len()
    }

    pub fn current(&self) -> Option<&StatusItemVm> {
        self.items.get(self.index)
    }

    // One based, as the header shows it.
    pub fn position(&self) -> usize {
        self.index + 1
    }

    pub fn is_first(&self) -> bool {
        self.index == 0
    }

    pub fn is_last(&self) -> bool {
        self.index + 1 >= self.items.len()
    }

    // Fraction of the series already reached, `position / count` (0 when empty).
    pub fn progress(&self) -> f32 {
        if self.items.is_empty() {
            0.0
        } else {
            self.position() as f32 / self.items.len() as f32
        }
    }

    pub fn segments(&self) -> Vec<SegmentState> {
        (0..self.items.len())
            .map(|i| {
                if i < self.index {
                    SegmentState::Done
                } else if i == self.index {
                    SegmentState::Current
                } else {
                    SegmentState::Pending
                }
            })
            .collect()
    }

    // Same arithmetic as `Bridge::step_status`: out of range closes.
    pub fn step(&mut self, delta: i32) -> StatusStep {
        let next = self.index as i32 + delta;
        if next < 0 || next >= self.items.len() as i32 {
            return StatusStep::Close;
        }
        self.index = next as usize;
        StatusStep::Moved
    }

    pub fn next(&mut self) -> StatusStep {
        self.step(1)
    }

    pub fn prev(&mut self) -> StatusStep {
        self.step(-1)
    }

    // "09:12  ·  1/3", the header text of the Slint viewer.
    pub fn counter_label(&self) -> String {
        let time = self.current().map(|item| item.time.as_str()).unwrap_or("");
        format!("{time}  ·  {}/{}", self.position(), self.count())
    }

    // The play button of a video; disabled until the file is downloaded.
    pub fn can_play(&self) -> bool {
        self.current().is_some_and(|item| item.is_video() && item.video_ready)
    }

    // Marks the current item as seen (the bridge does it right after showing
    // it, together with the view receipt). Returns true when it changed.
    pub fn mark_current_seen(&mut self) -> bool {
        match self.items.get_mut(self.index) {
            Some(item) if !item.seen => {
                item.seen = true;
                true
            }
            _ => false,
        }
    }

    pub fn unseen_count(&self) -> usize {
        self.items.iter().filter(|item| !item.seen).count()
    }

    // Accessible labels, same ids as the Slint viewer.
    pub fn close_label(&self) -> String {
        tr("common.action.close")
    }

    pub fn play_label(&self) -> String {
        tr("accessibility.play")
    }

    pub fn previous_label(&self) -> String {
        tr("accessibility.previous")
    }

    pub fn next_label(&self) -> String {
        tr("accessibility.next")
    }
}

// The invented updates the demo viewer shows (same three as the Slint-free
// GPUI demo: a picture with caption, a text card and a video).
pub fn demo_status(en: bool) -> StatusVm {
    let l = |a: &str, b: &str| if en { a.to_string() } else { b.to_string() };
    let item = |id: &str, time: &str, text: String, media, ready| StatusItemVm {
        id: id.into(),
        timestamp: 0,
        time: time.into(),
        text,
        media,
        video_ready: ready,
        seen: false,
    };
    StatusVm::new(
        "demo-maria",
        "Maria",
        vec![
            item("s1", "09:12", l("Good morning!", "Bom dia!"), StatusMedia::Image, false),
            item(
                "s2",
                "09:40",
                l("Text-only update", "Atualização só de texto"),
                StatusMedia::Text,
                false,
            ),
            item("s3", "11:03", String::new(), StatusMedia::Video, true),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn en<R>(f: impl FnOnce() -> R) -> R {
        let _guard = crate::i18n::LOCALE_TEST_LOCK
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        crate::i18n::set_locale(crate::i18n::Locale::En);
        f()
    }

    fn stored(id: &str, kind: MessageKind, text: &str) -> StoredMessage {
        let mut message =
            crate::wa_map::system_message("status@broadcast", id, 0, text.to_string());
        message.kind = kind;
        message
    }

    #[test]
    fn media_kind_follows_the_stored_kind() {
        let image = StatusItemVm::from_stored(&stored("1", MessageKind::Image, "hi"), false);
        assert_eq!(image.media, StatusMedia::Image);
        assert!(image.shows_caption());
        assert!(!image.shows_text_card());

        let text = StatusItemVm::from_stored(&stored("2", MessageKind::Text, "hello"), false);
        assert_eq!(text.media, StatusMedia::Text);
        assert!(text.shows_text_card());
        assert!(!text.shows_caption());

        let video = StatusItemVm::from_stored(&stored("3", MessageKind::Video, ""), true);
        assert_eq!(video.media, StatusMedia::Video);
        assert!(video.video_ready);
    }

    #[test]
    fn video_is_not_ready_without_its_file() {
        let video = StatusItemVm::from_stored(&stored("3", MessageKind::Video, ""), false);
        assert!(!video.video_ready);
        let image = StatusItemVm::from_stored(&stored("1", MessageKind::Image, ""), true);
        assert!(!image.video_ready);
    }

    #[test]
    fn own_and_acknowledged_updates_count_as_seen() {
        let mut message = stored("1", MessageKind::Text, "x");
        assert!(!StatusItemVm::from_stored(&message, false).seen);
        message.read_sent = true;
        assert!(StatusItemVm::from_stored(&message, false).seen);
        message.read_sent = false;
        message.from_me = true;
        assert!(StatusItemVm::from_stored(&message, false).seen);
    }

    #[test]
    fn author_identity_matches_the_chat_list_rules() {
        let vm = StatusVm::new("5538920006927@s.whatsapp.net", "ana", Vec::new());
        assert_eq!(vm.initial, "A");
        assert_eq!(vm.color_idx, color_idx_of("5538920006927@s.whatsapp.net"));
        assert!(vm.is_empty());
        assert_eq!(vm.progress(), 0.0);
        assert!(vm.current().is_none());
    }

    #[test]
    fn stepping_closes_past_either_end() {
        let mut vm = demo_status(true);
        assert_eq!(vm.prev(), StatusStep::Close);
        assert_eq!(vm.index, 0);
        assert_eq!(vm.next(), StatusStep::Moved);
        assert_eq!(vm.next(), StatusStep::Moved);
        assert!(vm.is_last());
        assert_eq!(vm.next(), StatusStep::Close);
        assert_eq!(vm.index, 2);
        assert_eq!(vm.prev(), StatusStep::Moved);
        assert_eq!(vm.index, 1);
    }

    #[test]
    fn counter_label_matches_the_slint_header() {
        let mut vm = demo_status(true);
        assert_eq!(vm.counter_label(), "09:12  ·  1/3");
        vm.next();
        assert_eq!(vm.counter_label(), "09:40  ·  2/3");
    }

    #[test]
    fn progress_and_segments_track_the_index() {
        let mut vm = demo_status(true);
        assert!((vm.progress() - 1.0 / 3.0).abs() < 1e-6);
        assert_eq!(
            vm.segments(),
            vec![SegmentState::Current, SegmentState::Pending, SegmentState::Pending]
        );
        vm.step(2);
        assert!((vm.progress() - 1.0).abs() < 1e-6);
        assert_eq!(
            vm.segments(),
            vec![SegmentState::Done, SegmentState::Done, SegmentState::Current]
        );
    }

    #[test]
    fn play_needs_a_downloaded_video() {
        let mut vm = demo_status(true);
        assert!(!vm.can_play());
        vm.step(2);
        assert!(vm.can_play());
        vm.items[2].video_ready = false;
        assert!(!vm.can_play());
    }

    #[test]
    fn marking_seen_reports_changes_once() {
        let mut vm = demo_status(true);
        assert_eq!(vm.unseen_count(), 3);
        assert!(vm.mark_current_seen());
        assert!(!vm.mark_current_seen());
        assert_eq!(vm.unseen_count(), 2);
    }

    #[test]
    fn labels_come_from_the_shared_catalog() {
        en(|| {
            let vm = demo_status(true);
            assert_eq!(vm.close_label(), "Close");
            assert_eq!(vm.play_label(), "Play");
            assert_eq!(vm.previous_label(), "Previous");
            assert_eq!(vm.next_label(), "Next");
        });
    }

    #[test]
    fn from_stored_builds_every_item() {
        let messages = vec![
            stored("a", MessageKind::Image, "one"),
            stored("b", MessageKind::Video, ""),
        ];
        let vm = StatusVm::from_stored("x@s.whatsapp.net", "Xavi", &messages, |id| id == "b");
        assert_eq!(vm.count(), 2);
        assert_eq!(vm.items[0].media, StatusMedia::Image);
        assert!(vm.items[1].video_ready);
        assert_eq!(vm.initial, "X");
    }
}
