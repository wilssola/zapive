//! Icon map for the GPUI frontend: every `ui/icons/*.svg` (Tabler) resolved to
//! a Lucide glyph from `gpui-kit-assets` 0.9 (`lucide-gpui` is not usable, see
//! the shared decision log), or to a minimal embedded SVG when the catalog has
//! no equivalent.
//!
//! Catalog gaps investigated against the 1830 icons bundled in
//! `gpui-kit-assets` 0.9.0:
//! - `smile`: absent, but `face-slightly-smiling` has the same geometry as
//!   Lucide's `smile` (circle, two eyes, mouth) -> [`Fidelity::Alias`].
//! - `trash-2`: absent, but `trash` has exactly Lucide's `trash-2` paths
//!   -> [`Fidelity::Alias`].
//! - `clock-pause`: no Lucide icon exists -> [`Fidelity::Custom`] (clock with
//!   two pause bars, embedded below).
//! - `view-once`: project-specific glyph (dashed circle with a "1"), no Lucide
//!   icon exists -> [`Fidelity::Custom`].
//! - `heart-filled`: the catalog has `star-fill` but no `heart-fill`
//!   -> [`Fidelity::Custom`] (Lucide heart outline path, filled).
//! - `home-illustration.svg` is an illustration, not an icon, and is not mapped.

use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;

/// How faithful the GPUI glyph is to the intended Lucide icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fidelity {
    /// A catalog icon with the Lucide name the design asks for.
    Lucide,
    /// A catalog icon whose name differs from Lucide's but whose geometry is
    /// identical to the Lucide icon (`smile`, `trash-2`).
    Alias,
    /// No Lucide equivalent: an embedded SVG owned by the project.
    Custom,
}

#[derive(Clone, Copy, Debug)]
pub enum Glyph {
    Lucide(IconName),
    Svg(&'static str),
}

const CLOCK_PAUSE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20.942 13.018a9 9 0 1 0 -7.909 7.922"/><path d="M12 7v5l2 2"/><path d="M17 17v5"/><path d="M21 17v5"/></svg>"#;

const VIEW_ONCE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9" stroke-dasharray="3 3"/><path d="M10 9l2-1v8m-2 0h4"/></svg>"#;

const HEART_FILLED_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 9.5a5.5 5.5 0 0 1 9.591-3.676.56.56 0 0 0 .818 0A5.49 5.49 0 0 1 22 9.5c0 2.29-1.5 4-3 5.5l-5.492 5.313a2 2 0 0 1-3 .019L5 15c-1.5-1.5-3-3.2-3-5.5"/></svg>"#;

macro_rules! app_icons {
    ($($variant:ident => $tabler:literal, $glyph:expr, $fidelity:ident;)*) => {
        /// One variant per Tabler file in `ui/icons/` (illustrations excluded).
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum AppIcon {
            $($variant,)*
        }

        impl AppIcon {
            pub const ALL: &'static [AppIcon] = &[$(AppIcon::$variant,)*];

            /// File stem under `ui/icons/` this icon replaces.
            pub fn tabler_name(self) -> &'static str {
                match self { $(AppIcon::$variant => $tabler,)* }
            }

            pub fn glyph(self) -> Glyph {
                match self { $(AppIcon::$variant => $glyph,)* }
            }

            pub fn fidelity(self) -> Fidelity {
                match self { $(AppIcon::$variant => Fidelity::$fidelity,)* }
            }

            pub fn from_tabler_name(name: &str) -> Option<AppIcon> {
                match name { $($tabler => Some(AppIcon::$variant),)* _ => None }
            }
        }
    };
}

app_icons! {
    Archive => "archive", Glyph::Lucide(IconName::Archive), Lucide;
    ArrowLeft => "arrow-left", Glyph::Lucide(IconName::ArrowLeft), Lucide;
    At => "at", Glyph::Lucide(IconName::AtSign), Lucide;
    Bell => "bell", Glyph::Lucide(IconName::Bell), Lucide;
    BellOff => "bell-off", Glyph::Lucide(IconName::BellOff), Lucide;
    Check => "check", Glyph::Lucide(IconName::Check), Lucide;
    Checkbox => "checkbox", Glyph::Lucide(IconName::SquareCheckBig), Lucide;
    ChevronDown => "chevron-down", Glyph::Lucide(IconName::ChevronDown), Lucide;
    ChevronLeft => "chevron-left", Glyph::Lucide(IconName::ChevronLeft), Lucide;
    ChevronRight => "chevron-right", Glyph::Lucide(IconName::ChevronRight), Lucide;
    ChevronUp => "chevron-up", Glyph::Lucide(IconName::ChevronUp), Lucide;
    CircleDot => "circle-dot", Glyph::Lucide(IconName::CircleDot), Lucide;
    CircleMinus => "circle-minus", Glyph::Lucide(IconName::CircleMinus), Lucide;
    CircleX => "circle-x", Glyph::Lucide(IconName::CircleX), Lucide;
    ClockPause => "clock-pause", Glyph::Svg(CLOCK_PAUSE_SVG), Custom;
    Copy => "copy", Glyph::Lucide(IconName::Copy), Lucide;
    CornerUpRight => "corner-up-right", Glyph::Lucide(IconName::CornerUpRight), Lucide;
    Crown => "crown", Glyph::Lucide(IconName::Crown), Lucide;
    DotsVertical => "dots-vertical", Glyph::Lucide(IconName::EllipsisVertical), Lucide;
    Download => "download", Glyph::Lucide(IconName::Download), Lucide;
    Edit => "edit", Glyph::Lucide(IconName::SquarePen), Lucide;
    Eye => "eye", Glyph::Lucide(IconName::Eye), Lucide;
    FileText => "file-text", Glyph::Lucide(IconName::FileText), Lucide;
    Heart => "heart", Glyph::Lucide(IconName::Heart), Lucide;
    HeartFilled => "heart-filled", Glyph::Svg(HEART_FILLED_SVG), Custom;
    InfoCircle => "info-circle", Glyph::Lucide(IconName::Info), Lucide;
    ListDetails => "list-details", Glyph::Lucide(IconName::List), Lucide;
    Lock => "lock", Glyph::Lucide(IconName::Lock), Lucide;
    Logout => "logout", Glyph::Lucide(IconName::LogOut), Lucide;
    MessageCircle => "message-circle", Glyph::Lucide(IconName::MessageCircle), Lucide;
    Microphone => "microphone", Glyph::Lucide(IconName::Mic), Lucide;
    MoodSmile => "mood-smile", Glyph::Lucide(IconName::FaceSlightlySmiling), Alias;
    Music => "music", Glyph::Lucide(IconName::Music), Lucide;
    Phone => "phone", Glyph::Lucide(IconName::Phone), Lucide;
    Photo => "photo", Glyph::Lucide(IconName::Image), Lucide;
    Pin => "pin", Glyph::Lucide(IconName::Pin), Lucide;
    PlayerPause => "player-pause", Glyph::Lucide(IconName::Pause), Lucide;
    PlayerPlay => "player-play", Glyph::Lucide(IconName::Play), Lucide;
    PlayerStop => "player-stop", Glyph::Lucide(IconName::Square), Lucide;
    Plus => "plus", Glyph::Lucide(IconName::Plus), Lucide;
    Refresh => "refresh", Glyph::Lucide(IconName::RefreshCw), Lucide;
    RotateClockwise => "rotate-clockwise", Glyph::Lucide(IconName::RotateCw), Lucide;
    Search => "search", Glyph::Lucide(IconName::Search), Lucide;
    Send2 => "send-2", Glyph::Lucide(IconName::Send), Lucide;
    Settings => "settings", Glyph::Lucide(IconName::Settings), Lucide;
    Speakerphone => "speakerphone", Glyph::Lucide(IconName::Megaphone), Lucide;
    Star => "star", Glyph::Lucide(IconName::Star), Lucide;
    Sticker2 => "sticker-2", Glyph::Lucide(IconName::Sticker), Lucide;
    Translate => "translate", Glyph::Lucide(IconName::Languages), Lucide;
    Trash => "trash", Glyph::Lucide(IconName::Trash), Alias;
    UserPlus => "user-plus", Glyph::Lucide(IconName::UserPlus), Lucide;
    Users => "users", Glyph::Lucide(IconName::Users), Lucide;
    UsersGroup => "users-group", Glyph::Lucide(IconName::UsersRound), Lucide;
    Video => "video", Glyph::Lucide(IconName::Video), Lucide;
    ViewOnce => "view-once", Glyph::Svg(VIEW_ONCE_SVG), Custom;
    Volume => "volume", Glyph::Lucide(IconName::Volume2), Lucide;
    VolumeOff => "volume-off", Glyph::Lucide(IconName::VolumeOff), Lucide;
    X => "x", Glyph::Lucide(IconName::X), Lucide;
}

impl AppIcon {
    /// A themed GPUI icon element. Callers set size and colour
    /// (`.with_size`, `.text_color`) like any other `Icon`.
    pub fn icon(self) -> Icon {
        match self.glyph() {
            Glyph::Lucide(name) => Icon::new(name),
            Glyph::Svg(svg) => Icon::default().data(svg.as_bytes()),
        }
    }
}

impl From<AppIcon> for Icon {
    fn from(icon: AppIcon) -> Icon {
        icon.icon()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::path::Path;

    use gpui_kit::AssetSource;
    use gpui_kit::assets::AllAssets;

    use super::*;

    #[test]
    fn every_slint_icon_is_mapped() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui/icons");
        let mut on_disk = HashSet::new();
        for entry in std::fs::read_dir(&dir).expect("ui/icons") {
            let path = entry.expect("entry").path();
            if path.extension().and_then(|e| e.to_str()) == Some("svg") {
                let stem = path.file_stem().and_then(|s| s.to_str()).expect("stem");
                if stem != "home-illustration" {
                    on_disk.insert(stem.to_string());
                }
            }
        }
        let mapped: HashSet<String> =
            AppIcon::ALL.iter().map(|i| i.tabler_name().to_string()).collect();
        let missing: Vec<_> = on_disk.difference(&mapped).collect();
        let stale: Vec<_> = mapped.difference(&on_disk).collect();
        assert!(missing.is_empty(), "unmapped Tabler icons: {missing:?}");
        assert!(stale.is_empty(), "mapped names without a file: {stale:?}");
        assert_eq!(AppIcon::ALL.len(), mapped.len());
    }

    #[test]
    fn lucide_glyphs_exist_in_the_bundled_catalog() {
        for icon in AppIcon::ALL {
            if let Glyph::Lucide(name) = icon.glyph() {
                let loaded = AllAssets.load(&name.path()).expect("asset load");
                assert!(loaded.is_some(), "{} -> {:?} is not bundled", icon.tabler_name(), name);
            }
        }
    }

    #[test]
    fn custom_svgs_are_recolourable_svg_documents() {
        for icon in AppIcon::ALL {
            match (icon.fidelity(), icon.glyph()) {
                (Fidelity::Custom, Glyph::Svg(svg)) => {
                    assert!(svg.starts_with("<svg"), "{}", icon.tabler_name());
                    assert!(svg.ends_with("</svg>"), "{}", icon.tabler_name());
                    assert!(svg.contains("currentColor"), "{}", icon.tabler_name());
                }
                (Fidelity::Custom, Glyph::Lucide(_)) => {
                    panic!("{} is Custom but has a catalog glyph", icon.tabler_name())
                }
                (_, Glyph::Svg(_)) => panic!("{} embeds SVG but is not Custom", icon.tabler_name()),
                _ => {}
            }
        }
    }

    #[test]
    fn catalog_gaps_are_recorded() {
        assert_eq!(AppIcon::MoodSmile.fidelity(), Fidelity::Alias);
        assert_eq!(AppIcon::Trash.fidelity(), Fidelity::Alias);
        assert_eq!(AppIcon::ClockPause.fidelity(), Fidelity::Custom);
        assert_eq!(AppIcon::ViewOnce.fidelity(), Fidelity::Custom);
        assert_eq!(AppIcon::HeartFilled.fidelity(), Fidelity::Custom);
    }

    #[test]
    fn names_round_trip() {
        for icon in AppIcon::ALL {
            assert_eq!(AppIcon::from_tabler_name(icon.tabler_name()), Some(*icon));
        }
        assert_eq!(AppIcon::from_tabler_name("home-illustration"), None);
    }
}
