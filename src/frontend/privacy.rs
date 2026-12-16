//! Privacy veil state and redaction rules shared by every frontend.
//!
//! Pure view-model code: no UI toolkit, no vault, no I/O. It mirrors
//! `ui/components/privacy-veil.slint`, the `blur-*` conditions in
//! `ui/components/{app-window,avatar,special-message}.slint` and the
//! persistence rules in `src/bridge/{session,settings}.rs`.

#![cfg_attr(not(feature = "gpui"), allow(dead_code))]

use std::fmt;

pub const SETTING_BLUR_NAMES: &str = "privacy_blur_names";
pub const SETTING_BLUR_PHOTOS: &str = "privacy_blur_photos";
pub const SETTING_BLUR_MESSAGES: &str = "privacy_blur_messages";
pub const SETTING_BLUR_MEDIA: &str = "privacy_blur_media";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PrivacyCategory {
    Names,
    Photos,
    Messages,
    Media,
}

impl PrivacyCategory {
    pub const ALL: [PrivacyCategory; 4] = [Self::Names, Self::Photos, Self::Messages, Self::Media];

    pub fn id(self) -> &'static str {
        match self {
            Self::Names => "names",
            Self::Photos => "photos",
            Self::Messages => "messages",
            Self::Media => "media",
        }
    }

    /// Vault setting key under which the flag is persisted.
    pub fn setting_key(self) -> &'static str {
        match self {
            Self::Names => SETTING_BLUR_NAMES,
            Self::Photos => SETTING_BLUR_PHOTOS,
            Self::Messages => SETTING_BLUR_MESSAGES,
            Self::Media => SETTING_BLUR_MEDIA,
        }
    }
}

/// Only the exact string `"1"` enables a flag; absent or anything else is off.
pub fn parse_setting(value: Option<&str>) -> bool {
    value == Some("1")
}

/// The four blur flags. Everything defaults to off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PrivacySettings {
    pub names: bool,
    pub photos: bool,
    pub messages: bool,
    pub media: bool,
}

impl PrivacySettings {
    pub fn load(mut get: impl FnMut(&str) -> Option<String>) -> Self {
        let mut s = Self::default();
        for c in PrivacyCategory::ALL {
            s.set(c, parse_setting(get(c.setting_key()).as_deref()));
        }
        s
    }

    pub fn set(&mut self, category: PrivacyCategory, enabled: bool) {
        match category {
            PrivacyCategory::Names => self.names = enabled,
            PrivacyCategory::Photos => self.photos = enabled,
            PrivacyCategory::Messages => self.messages = enabled,
            PrivacyCategory::Media => self.media = enabled,
        }
    }

    #[cfg(test)]
    pub fn any(&self) -> bool {
        self.names || self.photos || self.messages || self.media
    }

    /// Whether a surface is covered right now.
    pub fn hides(&self, surface: Surface, reveal: Reveal) -> bool {
        self.covered(surface) && !reveal.is_revealed()
    }

    fn covered(&self, surface: Surface) -> bool {
        match surface {
            Surface::ChatName | Surface::ParticipantName => self.names,
            Surface::ChatPreview | Surface::MessageText => self.messages,
            Surface::Avatar => self.photos,
            Surface::MediaThumbnail => self.media,
            Surface::Card(kind) => self.card_covered(kind),
        }
    }

    fn card_covered(&self, kind: CardKind) -> bool {
        self.messages
            || (self.names && kind == CardKind::Contact)
            || (self.media && matches!(kind, CardKind::Location | CardKind::LiveLocation))
    }
}

impl From<&super::live::PrivacyVm> for PrivacySettings {
    fn from(vm: &super::live::PrivacyVm) -> Self {
        Self {
            names: vm.blur_names,
            photos: vm.blur_photos,
            messages: vm.blur_messages,
            media: vm.blur_media,
        }
    }
}

/// Where a veil can appear.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    ChatName,
    ChatPreview,
    ParticipantName,
    MessageText,
    Avatar,
    MediaThumbnail,
    Card(CardKind),
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardKind {
    Contact,
    Location,
    LiveLocation,
    Poll,
    ViewOnce,
    Other,
}

impl CardKind {
    /// Parses `MessageItem.cardKind`; empty means "not a card".
    #[allow(dead_code)]
    pub fn parse(kind: &str) -> Option<Self> {
        Some(match kind {
            "" => return None,
            "contact" => Self::Contact,
            "location" => Self::Location,
            "live-location" => Self::LiveLocation,
            "poll" => Self::Poll,
            "view-once" => Self::ViewOnce,
            _ => Self::Other,
        })
    }
}

/// Temporary reveal: pointer over the row/media, keyboard focus, or the demo
/// hover region used for screenshots.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reveal {
    pub hover: bool,
    pub focus: bool,
    pub demo: bool,
}

impl Reveal {
    pub const NONE: Reveal = Reveal {
        hover: false,
        focus: false,
        demo: false,
    };
    #[cfg(test)]
    pub const HOVER: Reveal = Reveal {
        hover: true,
        focus: false,
        demo: false,
    };

    pub fn is_revealed(self) -> bool {
        self.hover || self.focus || self.demo
    }
}

/// Veil flavour. Mirrors `PrivacyVeil.blur` / `.cover`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VeilKind {
    /// See-through glass over text the owner already made transparent.
    Text,
    /// Opaque cover over bubbles and cards (`cover: true`).
    Cover,
    /// Opaque cover over media (`blur > 12px`), no text bars.
    Media,
}

impl VeilKind {
    /// Maps a Slint call-site `blur` value: only `> 12` is media.
    #[allow(dead_code)]
    pub fn from_blur(blur: f32, cover: bool) -> Self {
        if blur > 12.0 {
            Self::Media
        } else if cover {
            Self::Cover
        } else {
            Self::Text
        }
    }

    pub fn tint_alpha(self) -> f32 {
        match self {
            Self::Text => 0.35,
            Self::Cover | Self::Media => 1.0,
        }
    }
}

pub const BAR_GAP: f32 = 6.0;
pub const BAR_ALPHA: f32 = 0.28;
const BAR_INSET_X: f32 = 2.0;

/// One "text-line" bar, in px relative to the veil's top-left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VeilBar {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub radius: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VeilLayout {
    pub kind: VeilKind,
    pub tint_alpha: f32,
    pub bars: Vec<VeilBar>,
}

/// Geometry of a veil of a given size, from `privacy-veil.slint`.
pub fn veil_layout(kind: VeilKind, width: f32, height: f32) -> VeilLayout {
    let width = width.max(0.0);
    let height = height.max(0.0);
    let bar = (height * 0.42).clamp(4.0, 10.0);
    let lines = if kind == VeilKind::Media {
        0
    } else {
        ((height / 22.0).floor() as i32).clamp(1, 3) as usize
    };
    let step = bar + BAR_GAP;
    let top = (height - lines as f32 * step + BAR_GAP) / 2.0;
    let bars = (0..lines)
        .map(|i| {
            let short = i == lines - 1 && lines > 1;
            let full = width - 2.0 * BAR_INSET_X;
            VeilBar {
                x: BAR_INSET_X,
                y: top + i as f32 * step,
                width: (full * if short { 0.6 } else { 1.0 }).max(0.0),
                height: bar,
                radius: bar / 2.0,
            }
        })
        .collect();
    VeilLayout {
        kind,
        tint_alpha: kind.tint_alpha(),
        bars,
    }
}

/// Wrapper that keeps secrets out of logs and UI: `Debug` and `Display` never
/// print the value.
#[allow(dead_code)]
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret<T>(T);

#[allow(dead_code)]
impl<T> Secret<T> {
    pub fn new(value: T) -> Self {
        Self(value)
    }

    /// Explicit access; grep for `expose` to audit every use.
    pub fn expose(&self) -> &T {
        &self.0
    }

    pub fn into_inner(self) -> T {
        self.0
    }
}

impl<T> fmt::Debug for Secret<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret([redacted])")
    }
}

impl<T> fmt::Display for Secret<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

/// Shortens an identifier (JID, phone number) for diagnostics: keeps the
/// domain part and at most the last two characters of the user part.
#[allow(dead_code)]
pub fn redact_identifier(id: &str) -> String {
    let (user, domain) = match id.split_once('@') {
        Some((u, d)) => (u, Some(d)),
        None => (id, None),
    };
    let chars: Vec<char> = user.chars().collect();
    let keep = if chars.len() > 4 { 2 } else { 0 };
    let tail: String = chars[chars.len() - keep..].iter().collect();
    match domain {
        Some(d) => format!("***{tail}@{d}"),
        None => format!("***{tail}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_off_and_parse_strict() {
        let s = PrivacySettings::load(|_| None);
        assert_eq!(s, PrivacySettings::default());
        assert!(!s.any());
        assert!(parse_setting(Some("1")));
        for v in [None, Some("0"), Some(""), Some("true"), Some("01")] {
            assert!(!parse_setting(v));
        }
    }

    #[test]
    fn privacy_vm_maps_each_flag() {
        let vm = super::super::live::PrivacyVm {
            blur_names: true,
            blur_media: true,
            veil: true,
            ..Default::default()
        };
        let s = PrivacySettings::from(&vm);
        assert_eq!(
            s,
            PrivacySettings { names: true, photos: false, messages: false, media: true }
        );
    }

    #[test]
    fn load_reads_each_key() {
        let s = PrivacySettings::load(|k| {
            (k == SETTING_BLUR_PHOTOS || k == SETTING_BLUR_MEDIA).then(|| "1".to_owned())
        });
        assert_eq!(
            s,
            PrivacySettings {
                names: false,
                photos: true,
                messages: false,
                media: true
            }
        );
    }

    #[test]
    fn surface_maps_to_category_and_reveal_lifts_it() {
        let mut s = PrivacySettings::default();
        assert!(!s.hides(Surface::ChatName, Reveal::NONE));
        s.names = true;
        assert!(s.hides(Surface::ChatName, Reveal::NONE));
        assert!(s.hides(Surface::ParticipantName, Reveal::NONE));
        assert!(!s.hides(Surface::ChatPreview, Reveal::NONE));
        assert!(!s.hides(Surface::ChatName, Reveal::HOVER));
        let focus = Reveal {
            focus: true,
            ..Reveal::NONE
        };
        let demo = Reveal {
            demo: true,
            ..Reveal::NONE
        };
        assert!(!s.hides(Surface::ChatName, focus));
        assert!(!s.hides(Surface::ChatName, demo));
        s.messages = true;
        assert!(s.hides(Surface::ChatPreview, Reveal::NONE));
        assert!(s.hides(Surface::MessageText, Reveal::NONE));
        s.media = true;
        assert!(s.hides(Surface::MediaThumbnail, Reveal::NONE));
        s.photos = true;
        assert!(s.hides(Surface::Avatar, Reveal::NONE));
    }

    #[test]
    fn card_rules_match_slint() {
        let names = PrivacySettings {
            names: true,
            ..Default::default()
        };
        let media = PrivacySettings {
            media: true,
            ..Default::default()
        };
        let messages = PrivacySettings {
            messages: true,
            ..Default::default()
        };
        let hid = |s: &PrivacySettings, k| s.hides(Surface::Card(k), Reveal::NONE);
        assert!(hid(&names, CardKind::Contact));
        assert!(!hid(&names, CardKind::Location));
        assert!(hid(&media, CardKind::Location));
        assert!(hid(&media, CardKind::LiveLocation));
        assert!(!hid(&media, CardKind::Contact));
        assert!(!hid(&media, CardKind::Poll));
        for k in [
            CardKind::Poll,
            CardKind::ViewOnce,
            CardKind::Other,
            CardKind::Contact,
            CardKind::Location,
        ] {
            assert!(hid(&messages, k));
        }
        assert!(!messages.hides(Surface::Card(CardKind::Poll), Reveal::HOVER));
        assert!(!hid(&PrivacySettings::default(), CardKind::Contact));
    }

    #[test]
    fn card_kind_parse() {
        assert_eq!(CardKind::parse(""), None);
        assert_eq!(
            CardKind::parse("live-location"),
            Some(CardKind::LiveLocation)
        );
        assert_eq!(CardKind::parse("weird"), Some(CardKind::Other));
    }

    #[test]
    fn veil_kind_from_call_sites() {
        assert_eq!(VeilKind::from_blur(8.0, false), VeilKind::Text);
        assert_eq!(VeilKind::from_blur(8.0, true), VeilKind::Cover);
        assert_eq!(VeilKind::from_blur(12.0, false), VeilKind::Text);
        assert_eq!(VeilKind::from_blur(20.0, false), VeilKind::Media);
        assert_eq!(VeilKind::from_blur(24.0, true), VeilKind::Media);
        assert_eq!(VeilKind::Text.tint_alpha(), 0.35);
        assert_eq!(VeilKind::Cover.tint_alpha(), 1.0);
        assert_eq!(VeilKind::Media.tint_alpha(), 1.0);
    }

    #[test]
    fn veil_geometry() {
        let l = veil_layout(VeilKind::Text, 100.0, 20.0);
        assert_eq!(l.bars.len(), 1);
        let b = l.bars[0];
        assert_eq!((b.x, b.width), (2.0, 96.0));
        assert!((b.height - 8.4).abs() < 1e-4);
        assert!((b.y - (20.0 - 14.4 + 6.0) / 2.0).abs() < 1e-4);

        let l = veil_layout(VeilKind::Text, 200.0, 80.0);
        assert_eq!(l.bars.len(), 3);
        assert_eq!(l.bars[0].height, 10.0);
        assert_eq!(l.bars[0].width, 196.0);
        assert!((l.bars[2].width - 196.0 * 0.6).abs() < 1e-3);
        assert!((l.bars[1].y - l.bars[0].y - 16.0).abs() < 1e-4);

        let l = veil_layout(VeilKind::Media, 300.0, 200.0);
        assert!(l.bars.is_empty());
        assert_eq!(l.tint_alpha, 1.0);

        let l = veil_layout(VeilKind::Text, 1.0, 0.0);
        assert_eq!(l.bars.len(), 1);
        assert!(l.bars[0].width >= 0.0);
        assert_eq!(l.bars[0].height, 4.0);
    }

    #[test]
    fn secret_never_prints() {
        let s = Secret::new("hunter2".to_owned());
        assert!(!format!("{s:?}").contains("hunter2"));
        assert!(!format!("{s}").contains("hunter2"));
        assert_eq!(s.expose(), "hunter2");
        let wrapped = format!("{:?}", Some(Secret::new(vec![7u8, 8, 9])));
        assert!(!wrapped.contains('7'));
    }

    #[test]
    fn identifiers_are_shortened() {
        assert_eq!(
            redact_identifier("5511987654321@s.whatsapp.net"),
            "***21@s.whatsapp.net"
        );
        assert_eq!(redact_identifier("ab@lid"), "***@lid");
        assert_eq!(redact_identifier("12345"), "***45");
        assert_eq!(redact_identifier(""), "***");
        assert!(!redact_identifier("5511987654321@s.whatsapp.net").contains("5511"));
    }
}
