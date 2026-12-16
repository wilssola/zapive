use rspolib::pofile;
use std::collections::HashMap;
use std::sync::OnceLock;

pub use crate::i18n::Locale;

struct Entry {
    forms: Vec<String>,
}

struct Catalogs {
    en: HashMap<String, Entry>,
    pt: HashMap<String, Entry>,
}

static CATALOGS: OnceLock<Catalogs> = OnceLock::new();

pub fn set_locale(locale: Locale) {
    crate::i18n::set_locale(locale);
}

pub fn current_locale() -> Locale {
    crate::i18n::current_locale()
}

pub fn resolve_locale(setting: &str, system: Option<&str>) -> Locale {
    let is_pt = |tag: &str| tag.trim().to_lowercase().starts_with("pt");
    match setting {
        "pt" => Locale::Pt,
        "system" if system.is_some_and(is_pt) => Locale::Pt,
        _ => Locale::En,
    }
}

pub fn tr(key: &str) -> String {
    format(key, None, &[], &[])
}

pub fn tr_args(key: &str, args: &[&str]) -> String {
    format(key, None, args, &[])
}

pub fn tr_n(key: &str, count: i64) -> String {
    format(key, Some(count), &[], &[])
}

#[allow(dead_code)]
pub fn tr_n_named(key: &str, count: i64, named: &[(&str, &str)]) -> String {
    format(key, Some(count), &[], named)
}

pub fn has_key(key: &str) -> bool {
    let catalogs = catalogs();
    catalogs.en.contains_key(key) || catalogs.pt.contains_key(key)
}

fn format(key: &str, count: Option<i64>, args: &[&str], named: &[(&str, &str)]) -> String {
    let Some(entry) = entry(key) else {
        return key.to_string();
    };
    let index = match count {
        Some(n) if entry.forms.len() > 1 => usize::from(n != 1),
        _ => 0,
    };
    let template = entry
        .forms
        .get(index)
        .or(entry.forms.first())
        .map_or("", String::as_str);
    interpolate(template, count, args, named)
}

fn entry(key: &str) -> Option<&'static Entry> {
    let catalogs = catalogs();
    let selected = match current_locale() {
        Locale::Pt => &catalogs.pt,
        Locale::En => &catalogs.en,
    };
    selected.get(key).or_else(|| catalogs.en.get(key))
}

fn catalogs() -> &'static Catalogs {
    CATALOGS.get_or_init(|| Catalogs {
        en: load(include_str!("../../i18n/en_US/LC_MESSAGES/zapive.po")),
        pt: load(include_str!("../../i18n/pt/LC_MESSAGES/zapive.po")),
    })
}

fn load(source: &str) -> HashMap<String, Entry> {
    let mut map = HashMap::new();
    let entries = pofile(source).map(|po| po.entries).unwrap_or_default();
    for entry in entries.into_iter().filter(|entry| !entry.msgid.is_empty()) {
        let plural = entry.msgid_plural.is_some();
        let forms = if plural {
            entry.msgstr_plural
        } else {
            vec![entry.msgstr.unwrap_or_default()]
        };
        if plural && let Some(base) = entry.msgid.strip_suffix(".one") {
            map.insert(
                base.to_string(),
                Entry {
                    forms: forms.clone(),
                },
            );
        }
        map.insert(entry.msgid, Entry { forms });
    }
    map
}

fn interpolate(message: &str, count: Option<i64>, args: &[&str], named: &[(&str, &str)]) -> String {
    let mut output = String::with_capacity(message.len());
    let mut remaining = message;
    let mut positional = 0;
    while let Some(start) = remaining.find('{') {
        output.push_str(&remaining[..start]);
        let Some(end) = remaining[start + 1..].find('}') else {
            output.push_str(&remaining[start..]);
            return output;
        };
        let name = &remaining[start + 1..start + 1 + end];
        let replacement = if name == "n" {
            count.map(|value| value.to_string())
        } else if let Some((_, value)) = named.iter().find(|(key, _)| *key == name) {
            Some((*value).to_string())
        } else if name.is_empty() {
            let value = args.get(positional).map(|value| (*value).to_string());
            if value.is_some() {
                positional += 1;
            }
            value
        } else {
            name.parse::<usize>()
                .ok()
                .and_then(|index| args.get(index).map(|value| (*value).to_string()))
        };
        match replacement {
            Some(value) => output.push_str(&value),
            None => output.push_str(&remaining[start..start + end + 2]),
        }
        remaining = &remaining[start + end + 2..];
    }
    output.push_str(remaining);
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::LOCALE_TEST_LOCK;

    struct LocaleGuard(Locale, std::sync::MutexGuard<'static, ()>);
    impl LocaleGuard {
        fn new(locale: Locale) -> Self {
            let lock = LOCALE_TEST_LOCK
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            let previous = current_locale();
            set_locale(locale);
            Self(previous, lock)
        }
    }
    impl Drop for LocaleGuard {
        fn drop(&mut self) {
            set_locale(self.0);
        }
    }

    #[test]
    fn simple_lookup_follows_the_locale() {
        let _guard = LocaleGuard::new(Locale::Pt);
        assert_eq!(tr("chat.search.chats_heading"), "Conversas");
        set_locale(Locale::En);
        assert_eq!(tr("chat.search.chats_heading"), "Chats");
    }

    #[test]
    fn runtime_switch_is_visible_to_the_legacy_module() {
        let _guard = LocaleGuard::new(Locale::En);
        set_locale(Locale::Pt);
        assert_eq!(crate::i18n::current_locale(), Locale::Pt);
        assert_eq!(
            tr("chat.search.chats_heading"),
            crate::i18n::t("chat.search.chats_heading")
        );
    }

    #[test]
    fn plurals_use_base_and_explicit_ids() {
        let _guard = LocaleGuard::new(Locale::Pt);
        assert_eq!(tr_n("ephemeral.days", 1), "1 dia");
        assert_eq!(tr_n("ephemeral.days", 3), "3 dias");
        assert_eq!(tr_n("ephemeral.days", 0), "0 dias");
        assert_eq!(tr_n("ephemeral.days.one", 1), "1 dia");
        set_locale(Locale::En);
        assert_eq!(tr_n("ephemeral.days", 1), "1 day");
        assert_eq!(tr_n("ephemeral.days", 2), "2 days");
    }

    #[test]
    fn positional_arguments_are_substituted() {
        let _guard = LocaleGuard::new(Locale::Pt);
        assert_eq!(tr_args("notice.added_you", &["Ana"]), "Ana adicionou você");
        assert_eq!(
            tr_args("notice.added", &["Ana", "Bia"]),
            "Ana adicionou Bia"
        );
    }

    #[test]
    fn sequential_placeholders_are_substituted_in_order() {
        let _guard = LocaleGuard::new(Locale::En);
        assert_eq!(
            tr_args("update.version.available", &["1.2.3"]),
            "Version 1.2.3 is available"
        );
        assert_eq!(interpolate("{} of {}", None, &["2", "5"], &[]), "2 of 5");
        assert_eq!(
            interpolate("{0} / {} / {n}", Some(7), &["a", "b"], &[]),
            "a / a / 7"
        );
        assert_eq!(interpolate("{} {}", None, &["x"], &[]), "x {}");
        assert_eq!(interpolate("{}", None, &[], &[]), "{}");
    }

    #[test]
    fn unresolved_placeholders_are_kept_and_never_panic() {
        let _guard = LocaleGuard::new(Locale::Pt);
        assert_eq!(tr("notice.added_you"), "{0} adicionou você");
        assert_eq!(tr_args("notice.added", &["Ana"]), "Ana adicionou {1}");
    }

    #[test]
    fn missing_key_returns_the_key() {
        let _guard = LocaleGuard::new(Locale::Pt);
        assert_eq!(tr("no.such.key"), "no.such.key");
        assert_eq!(tr_n("no.such.key", 2), "no.such.key");
        assert!(!has_key("no.such.key"));
        assert!(has_key("chat.search.chats_heading"));
    }

    #[test]
    fn named_arguments_are_substituted() {
        assert_eq!(
            interpolate("{n} of {total}", Some(2), &[], &[("total", "5")]),
            "2 of 5"
        );
        assert_eq!(interpolate("open { brace", None, &[], &[]), "open { brace");
    }

    #[test]
    fn resolve_locale_honours_setting_and_system() {
        assert_eq!(resolve_locale("pt", None), Locale::Pt);
        assert_eq!(resolve_locale("en", Some("pt-BR")), Locale::En);
        assert_eq!(resolve_locale("system", Some("pt-BR")), Locale::Pt);
        assert_eq!(resolve_locale("system", Some("PT")), Locale::Pt);
        assert_eq!(resolve_locale("system", Some("en-US")), Locale::En);
        assert_eq!(resolve_locale("system", None), Locale::En);
        assert_eq!(resolve_locale("fr", Some("pt-BR")), Locale::En);
    }

    #[test]
    fn every_plain_key_matches_the_legacy_module() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for (locale, path) in [
            (Locale::En, "i18n/en_US/LC_MESSAGES/zapive.po"),
            (Locale::Pt, "i18n/pt/LC_MESSAGES/zapive.po"),
        ] {
            let _guard = LocaleGuard::new(locale);
            let source = std::fs::read_to_string(root.join(path)).unwrap();
            let po = pofile(source.as_str()).unwrap();
            let mut checked = 0;
            for entry in po.entries.iter().filter(|e| !e.msgid.is_empty()) {
                let text = entry.msgstr.clone().unwrap_or_default();
                if entry.msgid_plural.is_some() || text.contains('{') {
                    continue;
                }
                assert_eq!(
                    tr(&entry.msgid),
                    crate::i18n::t(&entry.msgid),
                    "{}",
                    entry.msgid
                );
                checked += 1;
            }
            assert!(checked > 100, "only {checked} keys checked for {path}");
        }
    }

    #[test]
    fn every_plural_key_matches_the_legacy_module() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let _guard = LocaleGuard::new(Locale::Pt);
        let source = std::fs::read_to_string(root.join("i18n/pt/LC_MESSAGES/zapive.po")).unwrap();
        let po = pofile(source.as_str()).unwrap();
        for entry in po.entries.iter().filter(|e| e.msgid_plural.is_some()) {
            let Some(base) = entry.msgid.strip_suffix(".one") else {
                continue;
            };
            let named = entry
                .msgstr_plural
                .iter()
                .any(|form| form.replace("{n}", "").contains('{'));
            if named {
                continue;
            }
            for n in [0, 1, 2, 5] {
                assert_eq!(tr_n(base, n), crate::i18n::tp(base, n, &[]), "{base} {n}");
            }
        }
    }
}
