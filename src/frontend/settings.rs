#![allow(dead_code)]

// Toolkit-neutral app settings (no slint/gpui). Same vault keys and defaults as
// `main.rs` / `bridge::session` / `bridge::settings`; values are read through a
// getter (e.g. `Vault::setting_get`) and written back as (key, value) pairs, so
// this module never touches the vault itself.
use super::i18n::{Locale, resolve_locale};
use super::privacy::PrivacySettings;

pub const KEY_LANGUAGE: &str = "language";
pub const KEY_THEME: &str = "theme";
pub const KEY_THEME_STYLE: &str = "theme_style";
pub const KEY_NOTIFICATIONS: &str = "notifications";
pub const KEY_NOTIFY_PREVIEWS: &str = "notify_previews";
pub const KEY_MESSAGE_SOUND: &str = "message_sound";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LanguageSetting {
    System,
    En,
    Pt,
}

impl LanguageSetting {
    pub fn parse(value: Option<&str>) -> Self {
        match value {
            Some("pt") => Self::Pt,
            Some("en") => Self::En,
            _ => Self::System,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::En => "en",
            Self::Pt => "pt",
        }
    }

    // `system` is the OS locale tag (e.g. "pt-BR").
    pub fn resolve(self, system: Option<&str>) -> Locale {
        resolve_locale(self.id(), system)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
    System,
}

impl ThemeMode {
    // Unset (or unknown) means dark, like the Slint startup.
    pub fn parse(value: Option<&str>) -> Self {
        match value {
            Some("light") => Self::Light,
            Some("system") => Self::System,
            _ => Self::Dark,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::System => "system",
        }
    }

    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            Self::Dark => true,
            Self::Light => false,
            Self::System => system_dark,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeStyle {
    // Translucent window material (Mica on Windows) with opaque fallback.
    Glass,
    Opaque,
}

impl ThemeStyle {
    pub fn parse(value: Option<&str>) -> Self {
        if value == Some("opaque") {
            Self::Opaque
        } else {
            Self::Glass
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Glass => "glass",
            Self::Opaque => "opaque",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppSettings {
    pub language: LanguageSetting,
    pub theme: ThemeMode,
    pub style: ThemeStyle,
    // On unless explicitly "0", so existing installs keep their banners.
    pub notifications: bool,
    // Off unless explicitly "1".
    pub notify_previews: bool,
    // On unless explicitly "0".
    pub message_sound: bool,
    pub privacy: PrivacySettings,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self::load(|_| None)
    }
}

impl AppSettings {
    pub fn load(mut get: impl FnMut(&str) -> Option<String>) -> Self {
        let language = get(KEY_LANGUAGE);
        let theme = get(KEY_THEME);
        let style = get(KEY_THEME_STYLE);
        let notifications = get(KEY_NOTIFICATIONS);
        let previews = get(KEY_NOTIFY_PREVIEWS);
        let sound = get(KEY_MESSAGE_SOUND);
        Self {
            language: LanguageSetting::parse(language.as_deref()),
            theme: ThemeMode::parse(theme.as_deref()),
            style: ThemeStyle::parse(style.as_deref()),
            notifications: notifications.as_deref() != Some("0"),
            notify_previews: previews.as_deref() == Some("1"),
            message_sound: sound.as_deref() != Some("0"),
            privacy: PrivacySettings::load(get),
        }
    }

    // What the demo shows: defaults with notifications, previews and sound on,
    // matching `demo::populate`.
    pub fn demo() -> Self {
        Self {
            notify_previews: true,
            ..Self::default()
        }
    }

    // (vault key, value) for each toggle, matching the bridge's writes.
    pub fn set_notifications(&mut self, enabled: bool) -> (&'static str, &'static str) {
        self.notifications = enabled;
        (KEY_NOTIFICATIONS, flag(enabled))
    }

    pub fn set_notify_previews(&mut self, enabled: bool) -> (&'static str, &'static str) {
        self.notify_previews = enabled;
        (KEY_NOTIFY_PREVIEWS, flag(enabled))
    }

    pub fn set_message_sound(&mut self, enabled: bool) -> (&'static str, &'static str) {
        self.message_sound = enabled;
        (KEY_MESSAGE_SOUND, flag(enabled))
    }

    pub fn set_theme(&mut self, theme: ThemeMode) -> (&'static str, &'static str) {
        self.theme = theme;
        (KEY_THEME, theme.id())
    }

    pub fn set_style(&mut self, style: ThemeStyle) -> (&'static str, &'static str) {
        self.style = style;
        (KEY_THEME_STYLE, style.id())
    }

    pub fn set_language(&mut self, language: LanguageSetting) -> (&'static str, &'static str) {
        self.language = language;
        (KEY_LANGUAGE, language.id())
    }

    pub fn locale(&self, system: Option<&str>) -> Locale {
        self.language.resolve(system)
    }

    pub fn is_dark(&self, system_dark: bool) -> bool {
        self.theme.is_dark(system_dark)
    }
}

fn flag(enabled: bool) -> &'static str {
    if enabled { "1" } else { "0" }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn load(pairs: &[(&str, &str)]) -> AppSettings {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        AppSettings::load(|k| map.get(k).cloned())
    }

    #[test]
    fn defaults_match_slint_startup() {
        let s = AppSettings::default();
        assert_eq!(s.language, LanguageSetting::System);
        assert_eq!(s.theme, ThemeMode::Dark);
        assert_eq!(s.style, ThemeStyle::Glass);
        assert!(s.notifications);
        assert!(!s.notify_previews);
        assert!(s.message_sound);
        assert!(!s.privacy.any());
    }

    #[test]
    fn explicit_values_are_read() {
        let s = load(&[
            ("language", "pt"),
            ("theme", "light"),
            ("theme_style", "opaque"),
            ("notifications", "0"),
            ("notify_previews", "1"),
            ("message_sound", "0"),
            ("privacy_blur_names", "1"),
        ]);
        assert_eq!(s.language, LanguageSetting::Pt);
        assert_eq!(s.theme, ThemeMode::Light);
        assert_eq!(s.style, ThemeStyle::Opaque);
        assert!(!s.notifications && s.notify_previews && !s.message_sound);
        assert!(s.privacy.names && !s.privacy.photos);
    }

    #[test]
    fn unknown_values_fall_back() {
        let s = load(&[
            ("language", "xx"),
            ("theme", "?"),
            ("theme_style", "acrylic"),
        ]);
        assert_eq!(s.language, LanguageSetting::System);
        assert_eq!(s.theme, ThemeMode::Dark);
        assert_eq!(s.style, ThemeStyle::Glass);
    }

    #[test]
    fn locale_and_dark_resolution() {
        let mut s = AppSettings::default();
        assert_eq!(s.locale(Some("pt-BR")), Locale::Pt);
        assert_eq!(s.locale(Some("en-US")), Locale::En);
        assert_eq!(s.locale(None), Locale::En);
        s.set_language(LanguageSetting::Pt);
        assert_eq!(s.locale(Some("en-US")), Locale::Pt);
        assert!(s.is_dark(false));
        s.set_theme(ThemeMode::System);
        assert!(!s.is_dark(false) && s.is_dark(true));
        s.set_theme(ThemeMode::Light);
        assert!(!s.is_dark(true));
    }

    #[test]
    fn setters_return_vault_writes() {
        let mut s = AppSettings::default();
        assert_eq!(s.set_notifications(false), ("notifications", "0"));
        assert_eq!(s.set_notify_previews(true), ("notify_previews", "1"));
        assert_eq!(s.set_message_sound(false), ("message_sound", "0"));
        assert_eq!(s.set_theme(ThemeMode::Light), ("theme", "light"));
        assert_eq!(s.set_style(ThemeStyle::Opaque), ("theme_style", "opaque"));
        assert_eq!(s.set_language(LanguageSetting::En), ("language", "en"));
        let reloaded = load(&[
            ("notifications", "0"),
            ("notify_previews", "1"),
            ("message_sound", "0"),
            ("theme", "light"),
            ("theme_style", "opaque"),
            ("language", "en"),
        ]);
        assert_eq!(reloaded, s);
    }

    #[test]
    fn demo_turns_previews_on() {
        let s = AppSettings::demo();
        assert!(s.notifications && s.notify_previews && s.message_sound);
    }
}
