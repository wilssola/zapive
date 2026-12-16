#![allow(dead_code)]

// Toolkit-neutral call view-models (no slint/gpui). Sources:
//   ui/components/call-window.slint  (call screen: state, controls, sizes)
//   ui/components/silenced-call-banner.slint (held-back incoming call card)
//   src/bridge/calls.rs              (paint_call, refresh_calls, tick_call,
//                                     refresh_silenced_calls)
// Copy comes from the shared catalog through `frontend::i18n`.
use super::chat_list::{color_idx_of, initial_of};
use super::i18n::tr;
use crate::store::CallEntry;

// Logical window size of a voice call (portrait card) and of a video call.
pub const VOICE_WINDOW_SIZE: (f32, f32) = (360.0, 540.0);
pub const VIDEO_WINDOW_SIZE: (f32, f32) = (760.0, 560.0);

// Colours of the round call buttons (call-window.slint).
pub const COLOR_DECLINE: u32 = 0xea0038;
pub const COLOR_ACCEPT: u32 = 0x00a884;
pub const COLOR_ACTIVE_VIDEO: u32 = 0x2a3942;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallState {
    Incoming,
    Outgoing,
    Connecting,
    Active,
    Ended,
}

impl CallState {
    // Bridge strings: "incoming" | "outgoing" | "connecting" | "active" |
    // "ended". Unknown values count as ended, like `paint_call`.
    pub fn parse(value: &str) -> Self {
        match value {
            "incoming" => Self::Incoming,
            "outgoing" => Self::Outgoing,
            "connecting" => Self::Connecting,
            "active" => Self::Active,
            _ => Self::Ended,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Incoming => "incoming",
            Self::Outgoing => "outgoing",
            Self::Connecting => "connecting",
            Self::Active => "active",
            Self::Ended => "ended",
        }
    }

    // Catalog key of the status line under the peer name (`paint_call`).
    pub fn detail_key(self, video: bool) -> &'static str {
        match self {
            Self::Incoming if video => "call.incoming_video",
            Self::Incoming => "call.incoming_voice",
            Self::Outgoing => "call.calling",
            Self::Connecting => "call.connecting",
            Self::Active => "call.in_call",
            Self::Ended => "call.ended",
        }
    }
}

// The round buttons, left to right, as call-window.slint lays them out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallActionKind {
    Decline,
    Accept,
    ToggleVideo,
    ToggleMute,
    HangUp,
}

impl CallActionKind {
    // Lucide/Tabler icon file stem of `ui/icons/`.
    pub fn icon(self, video_call: bool) -> &'static str {
        match self {
            Self::Decline | Self::HangUp => "phone",
            Self::Accept if video_call => "video",
            Self::Accept => "phone",
            Self::ToggleVideo => "video",
            Self::ToggleMute => "microphone",
        }
    }

    // The receiver glyph is turned upside down for decline and hang-up.
    pub fn rotated(self) -> bool {
        matches!(self, Self::Decline | Self::HangUp)
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct CallVm {
    pub state: Option<CallState>,
    pub peer_name: String,
    // Status line, e.g. "Calling..."; replaced by `timer` once it runs.
    pub detail: String,
    pub timer: String,
    pub initial: String,
    pub color_idx: usize,
    pub has_avatar: bool,
    pub muted: bool,
    // The call was placed/offered as video.
    pub video_call: bool,
    // Our camera is on.
    pub video_on: bool,
    // The peer's camera is on.
    pub peer_video: bool,
    // The peer asked us to turn the camera on.
    pub video_wanted: bool,
    pub has_remote_video: bool,
    pub has_local_video: bool,
}

impl std::fmt::Debug for CallVm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CallVm")
            .field("state", &self.state)
            .field("peer_name", &format_args!("[redacted]"))
            .field("detail", &format_args!("[redacted]"))
            .field("timer", &self.timer)
            .field("initial", &format_args!("[redacted]"))
            .field("color_idx", &self.color_idx)
            .field("has_avatar", &self.has_avatar)
            .field("muted", &self.muted)
            .field("video_call", &self.video_call)
            .field("video_on", &self.video_on)
            .field("peer_video", &self.peer_video)
            .field("video_wanted", &self.video_wanted)
            .field("has_remote_video", &self.has_remote_video)
            .field("has_local_video", &self.has_local_video)
            .finish()
    }
}

impl CallVm {
    // A fresh call card for `peer_jid`/`peer_name`, detail filled from the
    // catalog for `state`.
    pub fn new(state: CallState, peer_jid: &str, peer_name: &str, video: bool) -> Self {
        Self {
            state: Some(state),
            peer_name: peer_name.to_string(),
            detail: tr(state.detail_key(video)),
            initial: initial_of(peer_name),
            color_idx: color_idx_of(peer_jid),
            video_call: video,
            ..Default::default()
        }
    }

    pub fn state(&self) -> CallState {
        self.state.unwrap_or(CallState::Ended)
    }

    // Second line under the name: the running timer, else the status.
    pub fn primary_text(&self) -> &str {
        if self.timer.is_empty() {
            &self.detail
        } else {
            &self.timer
        }
    }

    // Any video on the call turns the window landscape (`paint_call`).
    pub fn is_video_window(&self) -> bool {
        self.video_call || self.video_on || self.peer_video
    }

    pub fn window_size(&self) -> (f32, f32) {
        if self.is_video_window() {
            VIDEO_WINDOW_SIZE
        } else {
            VOICE_WINDOW_SIZE
        }
    }

    // Controls shown for the state: ringing offers decline + answer, an
    // active call video + mute + end, outgoing/connecting only end, an
    // ended call nothing.
    pub fn actions(&self) -> Vec<CallActionKind> {
        match self.state() {
            CallState::Incoming => vec![CallActionKind::Decline, CallActionKind::Accept],
            CallState::Active => vec![
                CallActionKind::ToggleVideo,
                CallActionKind::ToggleMute,
                CallActionKind::HangUp,
            ],
            CallState::Outgoing | CallState::Connecting => vec![CallActionKind::HangUp],
            CallState::Ended => Vec::new(),
        }
    }

    // The answer button carries a camera icon for video offers.
    pub fn accept_is_video(&self) -> bool {
        self.video_call
    }

    // Space between the round buttons: wider while ringing.
    pub fn action_spacing(&self) -> f32 {
        if self.state() == CallState::Incoming {
            44.0
        } else {
            12.0
        }
    }

    pub fn action_label(&self, action: CallActionKind) -> String {
        tr(match action {
            CallActionKind::Decline => "call.incoming.decline",
            CallActionKind::Accept => "call.incoming.accept",
            CallActionKind::ToggleVideo if self.video_on => "call.controls.stop_video",
            CallActionKind::ToggleVideo => "call.controls.video",
            CallActionKind::ToggleMute if self.muted => "call.controls.unmute",
            CallActionKind::ToggleMute => "call.controls.mute",
            CallActionKind::HangUp => "call.controls.end",
        })
    }

    // Button fill (RGB) for the fixed-colour buttons; `None` means the
    // theme's control colour.
    pub fn action_tint(&self, action: CallActionKind) -> Option<u32> {
        match action {
            CallActionKind::Decline | CallActionKind::HangUp => Some(COLOR_DECLINE),
            CallActionKind::Accept => Some(COLOR_ACCEPT),
            CallActionKind::ToggleVideo if self.video_wanted => Some(COLOR_ACCEPT),
            CallActionKind::ToggleVideo if self.video_on => Some(COLOR_ACTIVE_VIDEO),
            CallActionKind::ToggleVideo => None,
            CallActionKind::ToggleMute if self.muted => Some(COLOR_DECLINE),
            CallActionKind::ToggleMute => None,
        }
    }

    // Icon is white on a lit button, theme text colour otherwise.
    pub fn action_icon_white(&self, action: CallActionKind) -> bool {
        match action {
            CallActionKind::ToggleVideo => self.video_wanted || self.video_on,
            CallActionKind::ToggleMute => self.muted,
            _ => true,
        }
    }

    pub fn accessible_label(&self) -> String {
        format!("{}, {}", self.peer_name, self.primary_text())
    }
}

// Timer text of `tick_call`: m:ss, or h:mm:ss from an hour on.
pub fn format_call_timer(secs: u64) -> String {
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, (secs / 60) % 60, secs % 60)
    } else {
        format!("{}:{:02}", secs / 60, secs % 60)
    }
}

// An incoming call held back by the anti-spam rule, shown in its chat
// (silenced-call-banner.slint).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct SilencedCallVm {
    pub id: String,
    // "Incoming call - silenced".
    pub name: String,
    // "Voice call" / "Video call".
    pub kind: String,
    pub caller: String,
    pub video: bool,
    pub group: bool,
    pub time: String,
}

impl std::fmt::Debug for SilencedCallVm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SilencedCallVm")
            .field("id", &format_args!("[redacted]"))
            .field("name", &format_args!("[redacted]"))
            .field("kind", &self.kind)
            .field("caller", &format_args!("[redacted]"))
            .field("video", &self.video)
            .field("group", &self.group)
            .field("time", &self.time)
            .finish()
    }
}

impl SilencedCallVm {
    pub fn new(
        id: &str,
        video: bool,
        group: bool,
        caller: &str,
        time: &str,
    ) -> Self {
        Self {
            id: id.to_string(),
            name: tr("call.silenced.title"),
            kind: tr(if video {
                "call.silenced.video"
            } else {
                "call.silenced.voice"
            }),
            caller: caller.to_string(),
            video,
            group,
            time: time.to_string(),
        }
    }

    // `kind · caller · time` for groups with a known caller, else
    // `kind · time`.
    pub fn subtitle(&self) -> String {
        if self.group && !self.caller.is_empty() {
            format!("{} · {} · {}", self.kind, self.caller, self.time)
        } else {
            format!("{} · {}", self.kind, self.time)
        }
    }

    pub fn answer_label(&self) -> String {
        tr("call.silenced.answer")
    }

    pub fn decline_label(&self) -> String {
        tr("call.silenced.decline")
    }
}

// One row of the calls tab (`refresh_calls`).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct CallLogItem {
    pub id: String,
    // Chat/peer jid the call belongs to.
    pub from: String,
    pub name: String,
    // "In · Voice call · Answered".
    pub detail: String,
    pub time: String,
    pub initial: String,
    pub color_idx: usize,
    pub video: bool,
    pub group: bool,
}

impl std::fmt::Debug for CallLogItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CallLogItem")
            .field("id", &format_args!("[redacted]"))
            .field("from", &format_args!("[redacted]"))
            .field("name", &format_args!("[redacted]"))
            .field("detail", &format_args!("[redacted]"))
            .field("time", &self.time)
            .field("initial", &format_args!("[redacted]"))
            .field("color_idx", &self.color_idx)
            .field("video", &self.video)
            .field("group", &self.group)
            .finish()
    }
}

// Catalog key of the outcome in `detail` (`refresh_calls`).
pub fn outcome_key(status: &str, outgoing: bool) -> &'static str {
    match status {
        "accept" => "call.answered",
        "reject" => "call.declined",
        "timeout" if outgoing => "call.no_answer",
        "timeout" => "call.missed",
        "offer" => "call.ringing",
        "outgoing" => "call.calling",
        _ => "call.ended",
    }
}

pub fn log_detail(video: bool, outgoing: bool, status: &str) -> String {
    let label = tr(outcome_key(status, outgoing));
    let kind = tr(if video { "call.video" } else { "call.voice" });
    let arrow = tr(if outgoing { "call.out" } else { "call.in" });
    format!("{arrow} · {kind} · {label}")
}

// Row for a stored call; `name` is the resolved chat name and `time` the
// label from `chat_list::time_label_at`/the store formatter.
pub fn call_log_item(entry: &CallEntry, name: &str, time: &str) -> CallLogItem {
    CallLogItem {
        id: entry.id.clone(),
        from: entry.jid.clone(),
        name: name.to_string(),
        detail: log_detail(entry.video, entry.outgoing, &entry.status),
        time: time.to_string(),
        initial: initial_of(name),
        color_idx: color_idx_of(&entry.jid),
        video: entry.video,
        group: entry.group,
    }
}

// The three demo calls (`demo/data.rs::calls`). The Slint demo writes the
// time labels and the "· N min" details as literals; the day names here use
// the catalog so the Portuguese demo reads "Ontem"/"Seg" instead of English.
pub fn demo_calls(en: bool) -> Vec<CallLogItem> {
    let rows = [
        ("demo-helena", "Helena Park", false, "12:04".to_string()),
        ("demo-theo", "Theo Marques", true, tr("day.yesterday")),
        ("demo-nina", "Nina Okafor", false, tr("day.monday")),
    ];
    rows.into_iter()
        .enumerate()
        .map(|(i, (id, name, video, time))| CallLogItem {
            id: format!("demo-call-{i}"),
            from: id.to_string(),
            name: name.to_string(),
            detail: match (video, en) {
                (true, true) => "Video call · 14 min",
                (true, false) => "Chamada de vídeo · 14 min",
                (false, true) => "Voice call · 3 min",
                (false, false) => "Chamada de voz · 3 min",
            }
            .to_string(),
            time,
            initial: initial_of(name),
            color_idx: color_idx_of(id),
            video,
            group: false,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn en<R>(f: impl FnOnce() -> R) -> R {
        let _guard = crate::i18n::LOCALE_TEST_LOCK.lock().unwrap();
        crate::i18n::set_locale(crate::i18n::Locale::En);
        f()
    }

    #[test]
    fn state_round_trip_and_unknown_is_ended() {
        for s in [
            CallState::Incoming,
            CallState::Outgoing,
            CallState::Connecting,
            CallState::Active,
            CallState::Ended,
        ] {
            assert_eq!(CallState::parse(s.id()), s);
        }
        assert_eq!(CallState::parse("???"), CallState::Ended);
    }

    #[test]
    fn actions_per_state() {
        let mut vm = CallVm::default();
        let mut set = |s| {
            vm.state = Some(s);
            vm.actions()
        };
        assert_eq!(
            set(CallState::Incoming),
            [CallActionKind::Decline, CallActionKind::Accept]
        );
        assert_eq!(
            set(CallState::Active),
            [
                CallActionKind::ToggleVideo,
                CallActionKind::ToggleMute,
                CallActionKind::HangUp
            ]
        );
        assert_eq!(set(CallState::Outgoing), [CallActionKind::HangUp]);
        assert_eq!(set(CallState::Connecting), [CallActionKind::HangUp]);
        assert!(set(CallState::Ended).is_empty());
    }

    #[test]
    fn window_size_follows_any_video() {
        let mut vm = CallVm::new(CallState::Active, "a", "A", false);
        assert_eq!(vm.window_size(), VOICE_WINDOW_SIZE);
        vm.peer_video = true;
        assert_eq!(vm.window_size(), VIDEO_WINDOW_SIZE);
        vm.peer_video = false;
        vm.video_on = true;
        assert_eq!(vm.window_size(), VIDEO_WINDOW_SIZE);
        let offered = CallVm::new(CallState::Incoming, "a", "A", true);
        assert_eq!(offered.window_size(), VIDEO_WINDOW_SIZE);
        assert!(offered.accept_is_video());
        assert_eq!(CallActionKind::Accept.icon(true), "video");
        assert_eq!(CallActionKind::Accept.icon(false), "phone");
    }

    #[test]
    fn timer_replaces_status_line() {
        en(|| {
            let mut vm = CallVm::new(CallState::Outgoing, "a", "Ana", false);
            assert_eq!(vm.primary_text(), tr("call.calling"));
            assert_ne!(vm.primary_text(), "call.calling");
            vm.timer = format_call_timer(65);
            assert_eq!(vm.primary_text(), "1:05");
            assert_eq!(vm.accessible_label(), "Ana, 1:05");
        });
        assert_eq!(format_call_timer(3725), "1:02:05");
        assert_eq!(format_call_timer(0), "0:00");
    }

    #[test]
    fn labels_and_tints_follow_toggles() {
        en(|| {
            let mut vm = CallVm::new(CallState::Active, "a", "A", false);
            assert_eq!(vm.action_label(CallActionKind::ToggleMute), "Mute");
            assert_eq!(vm.action_tint(CallActionKind::ToggleMute), None);
            vm.muted = true;
            assert_eq!(vm.action_label(CallActionKind::ToggleMute), "Unmute");
            assert_eq!(
                vm.action_tint(CallActionKind::ToggleMute),
                Some(COLOR_DECLINE)
            );
            assert!(vm.action_icon_white(CallActionKind::ToggleMute));
            vm.video_wanted = true;
            assert_eq!(
                vm.action_tint(CallActionKind::ToggleVideo),
                Some(COLOR_ACCEPT)
            );
            vm.video_wanted = false;
            vm.video_on = true;
            assert_eq!(
                vm.action_tint(CallActionKind::ToggleVideo),
                Some(COLOR_ACTIVE_VIDEO)
            );
            assert!(CallActionKind::Decline.rotated());
            assert!(!CallActionKind::Accept.rotated());
            assert_eq!(vm.action_spacing(), 12.0);
        });
    }

    #[test]
    fn silenced_subtitle_hides_caller_outside_groups() {
        en(|| {
            let one = SilencedCallVm::new("c1", false, false, "Ana", "09:00");
            assert_eq!(one.subtitle(), format!("{} · 09:00", one.kind));
            let group = SilencedCallVm::new("c2", true, true, "Ana", "09:00");
            assert_eq!(group.subtitle(), format!("{} · Ana · 09:00", group.kind));
            let nameless = SilencedCallVm::new("c3", true, true, "", "09:00");
            assert_eq!(nameless.subtitle(), format!("{} · 09:00", nameless.kind));
        });
    }

    #[test]
    fn log_outcomes_match_bridge() {
        assert_eq!(outcome_key("accept", false), "call.answered");
        assert_eq!(outcome_key("reject", true), "call.declined");
        assert_eq!(outcome_key("timeout", true), "call.no_answer");
        assert_eq!(outcome_key("timeout", false), "call.missed");
        assert_eq!(outcome_key("offer", false), "call.ringing");
        assert_eq!(outcome_key("terminate", false), "call.ended");
        en(|| {
            let entry = CallEntry {
                id: "x".into(),
                jid: "5538920006927@s.whatsapp.net".into(),
                video: true,
                group: false,
                status: "timeout".into(),
                timestamp: 0,
                outgoing: false,
                seen: false,
            };
            let item = call_log_item(&entry, "Ana", "09:00");
            assert_eq!(item.detail, log_detail(true, false, "timeout"));
            assert_eq!(item.initial, "A");
            assert!(item.video);
        });
    }

    #[test]
    fn demo_calls_use_catalog_day_names() {
        en(|| {
            let calls = demo_calls(true);
            assert_eq!(calls.len(), 3);
            assert_eq!(calls[0].time, "12:04");
            assert_eq!(calls[1].time, "Yesterday");
            assert_eq!(calls[2].time, "Monday");
            assert_eq!(calls[1].detail, "Video call · 14 min");
        });
        let _guard = crate::i18n::LOCALE_TEST_LOCK.lock().unwrap();
        crate::i18n::set_locale(crate::i18n::Locale::Pt);
        let pt = demo_calls(false);
        crate::i18n::set_locale(crate::i18n::Locale::En);
        assert_eq!(pt[1].time, "Ontem");
        assert_eq!(pt[0].detail, "Chamada de voz · 3 min");
    }
}
