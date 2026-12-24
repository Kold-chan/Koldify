//! UI language: system detection, persistence and a small JSON catalog.
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    English,
    Russian,
    Polish,
    German,
    Spanish,
}

impl Language {
    pub const ALL: [Self; 5] = [
        Self::English,
        Self::Russian,
        Self::Polish,
        Self::German,
        Self::Spanish,
    ];

    /// Name shown in the language picker, always in that language.
    pub fn native_name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Russian => "Русский",
            Self::Polish => "Polski",
            Self::German => "Deutsch",
            Self::Spanish => "Español",
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::English => 0,
            Self::Russian => 1,
            Self::Polish => 2,
            Self::German => 3,
            Self::Spanish => 4,
        }
    }

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or_default()
    }

    pub fn from_locale(locale: &str) -> Self {
        let code = locale
            .trim()
            .split(['_', '-', '.', '@'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        match code.as_str() {
            "ru" | "be" | "kk" => Self::Russian,
            "pl" => Self::Polish,
            "de" => Self::German,
            "es" | "ca" | "gl" => Self::Spanish,
            _ => Self::English,
        }
    }

    /// Best-effort system UI locale on a first launch.
    pub fn detect() -> Self {
        if cfg!(test) {
            return Self::English;
        }
        #[cfg(windows)]
        {
            #[link(name = "kernel32")]
            extern "system" {
                fn GetUserDefaultUILanguage() -> u16;
            }
            let lang = unsafe { GetUserDefaultUILanguage() };
            return match lang & 0x03ff {
                0x19 => Self::Russian,
                0x15 => Self::Polish,
                0x07 => Self::German,
                0x0a => Self::Spanish,
                _ => Self::English,
            };
        }
        #[cfg(not(windows))]
        {
            let env = ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"]
                .iter()
                .find_map(|k| std::env::var(k).ok())
                .unwrap_or_default();
            let locale = if env.is_empty() || env == "C" || env == "POSIX" {
                #[cfg(target_os = "macos")]
                {
                    std::process::Command::new("defaults")
                        .args(["read", "-g", "AppleLocale"])
                        .output()
                        .ok()
                        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
                        .unwrap_or_default()
                }
                #[cfg(not(target_os = "macos"))]
                String::new()
            } else {
                env
            };
            Self::from_locale(&locale)
        }
    }
}

type Catalog = HashMap<String, String>;

fn catalog(lang: Language) -> Option<&'static Catalog> {
    static RU: OnceLock<Catalog> = OnceLock::new();
    static PL: OnceLock<Catalog> = OnceLock::new();
    static DE: OnceLock<Catalog> = OnceLock::new();
    static ES: OnceLock<Catalog> = OnceLock::new();
    let (cell, a, b) = match lang {
        Language::English => return None,
        Language::Russian => (&RU, include_str!("ru_a.json"), include_str!("ru_b.json")),
        Language::Polish => (&PL, include_str!("pl_a.json"), include_str!("pl_b.json")),
        Language::German => (&DE, include_str!("de_a.json"), include_str!("de_b.json")),
        Language::Spanish => (&ES, include_str!("es_a.json"), include_str!("es_b.json")),
    };
    Some(cell.get_or_init(|| {
        let mut map: Catalog = serde_json::from_str(a).expect("language catalog a");
        let more: Catalog = serde_json::from_str(b).expect("language catalog b");
        map.extend(more);
        map
    }))
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn current() -> Language {
    Language::from_index(CURRENT.load(Ordering::Relaxed) as usize)
}

pub fn set(language: Language) {
    CURRENT.store(language.index() as u8, Ordering::Relaxed);
}

pub fn lookup(language: Language, key: &str) -> Option<&'static str> {
    catalog(language)?.get(key).map(String::as_str)
}

/// Translates a static UI key in the current language.
pub fn tr<'a>(key: &'a str) -> &'a str {
    match lookup(current(), key) {
        Some(s) => s,
        None => key,
    }
}

/// Translates a template key containing `{name}` placeholders and fills them.
pub fn tf(pattern: &str, args: &[(&str, &str)]) -> String {
    let mut out = tr(pattern).to_owned();
    for (name, value) in args {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

/// Translates a generic label that `rustify_core` produces in English in place
/// of Spotify metadata. Any other text is a real name and stays untouched.
pub fn label(text: &str) -> &str {
    match text {
        "Album" | "Artist" | "Audiobook" | "Author" | "Chapter" | "Collection" | "Compilation"
        | "EP" | "Episode" | "Genre" | "Item" | "Listen now" | "Other" | "Playlist" | "Podcast"
        | "Profile" | "Show" | "Single" | "Track" | "Unavailable" | "Unknown"
        | "Unknown artist" | "You" => tr(text),
        _ => text,
    }
}

/// Translates the generic part of a card subtitle: `Album`, `Track · Artist`
/// or `2024 · Single`.
pub fn subtitle(text: &str) -> String {
    match text.split_once(" · ") {
        Some((year, kind)) if year.bytes().all(|b| b.is_ascii_digit()) => {
            format!("{year} · {}", label(kind))
        }
        Some((kind, detail)) => format!("{} · {detail}", label(kind)),
        None => label(text).to_owned(),
    }
}

/// Groups thousands the way the current language does.
pub fn format_count(n: u64) -> String {
    let text = rustify_core::catalog::format_count(n);
    match current() {
        Language::English => text,
        // Spanish and Polish leave four-digit numbers ungrouped.
        Language::Spanish | Language::Polish if n < 10_000 => n.to_string(),
        Language::German | Language::Spanish => text.replace(',', "."),
        Language::Russian | Language::Polish => text.replace(',', "\u{a0}"),
    }
}

pub fn format_duration_long(ms: u64) -> String {
    let minutes = ms / 60_000;
    let (h, m) = ((minutes / 60).to_string(), (minutes % 60).to_string());
    if minutes >= 60 {
        tf("{h} hr {m} min", &[("h", &h), ("m", &m)])
    } else {
        tf("{m} min", &[("m", &m)])
    }
}

fn stored_language() -> Option<Language> {
    let path = rustify_core::user_data::data_dir().join("interface.json");
    let bytes = std::fs::read(path).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    serde_json::from_value(value.get("language")?.clone()).ok()
}

/// Called once when the app starts, before the login screen is drawn.
pub fn init_for_launch() -> Language {
    let language = stored_language().unwrap_or_else(Language::detect);
    set(language);
    language
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locales_map_to_supported_languages() {
        assert_eq!(Language::from_locale("ru_RU.UTF-8"), Language::Russian);
        assert_eq!(Language::from_locale("pl-PL"), Language::Polish);
        assert_eq!(Language::from_locale("de_DE"), Language::German);
        assert_eq!(Language::from_locale("es_ES"), Language::Spanish);
        assert_eq!(Language::from_locale("en_US"), Language::English);
        assert_eq!(Language::from_locale("ja_JP"), Language::English);
    }

    #[test]
    fn native_names_and_indices_round_trip() {
        assert_eq!(Language::Russian.native_name(), "Русский");
        assert_eq!(Language::Polish.native_name(), "Polski");
        for (i, language) in Language::ALL.into_iter().enumerate() {
            assert_eq!(language.index(), i);
            assert_eq!(Language::from_index(i), language);
        }
    }

    #[test]
    fn every_language_has_translations() {
        let base = catalog(Language::Russian).expect("catalog");
        for language in Language::ALL {
            if language == Language::English {
                continue;
            }
            let map = catalog(language).expect("catalog");
            assert!(map.len() > 100, "{language:?} catalog too small");
            assert_eq!(map.len(), base.len(), "{language:?} key count");
            for (key, translation) in base {
                let value = map
                    .get(key)
                    .unwrap_or_else(|| panic!("{language:?} missing {key:?}"));
                assert!(!value.trim().is_empty(), "{language:?} empty {key:?}");
                let placeholders = |s: &str| {
                    let mut found: Vec<String> = s
                        .split('{')
                        .skip(1)
                        .filter_map(|p| p.split('}').next().map(str::to_owned))
                        .collect();
                    found.sort();
                    found
                };
                assert_eq!(
                    placeholders(key),
                    placeholders(translation),
                    "{language:?} placeholders for {key:?}"
                );
            }
        }
    }

    #[test]
    fn generic_labels_are_translated_but_names_are_not() {
        for language in Language::ALL.into_iter().skip(1) {
            for key in [
                "Album",
                "Artist",
                "Audiobook",
                "Author",
                "Chapter",
                "Collection",
                "Compilation",
                "EP",
                "Episode",
                "Genre",
                "Item",
                "Listen now",
                "Other",
                "Playlist",
                "Podcast",
                "Profile",
                "Show",
                "Single",
                "Track",
                "Unavailable",
                "Unknown",
                "Unknown artist",
                "You",
            ] {
                assert!(lookup(language, key).is_some(), "{language:?} {key:?}");
            }
        }
        // Tests run in English, so this checks the shape is preserved.
        for text in ["Track · Rock", "2024 · Single", "Rock", "Profile · bob", ""] {
            assert_eq!(subtitle(text), text);
        }
        assert_eq!(format_duration_long(3_720_000), "1 hr 2 min");
        assert_eq!(format_duration_long(120_000), "2 min");
        assert_eq!(format_count(1_234_567), "1,234,567");
    }

    #[test]
    fn translates_core_labels_and_templates() {
        assert_eq!(lookup(Language::Russian, "Settings"), Some("Настройки"));
        assert_eq!(lookup(Language::Polish, "Language"), Some("Język"));
        assert_eq!(lookup(Language::German, "Settings"), Some("Einstellungen"));
        assert_eq!(lookup(Language::Spanish, "Settings"), Some("Ajustes"));
        let map = catalog(Language::Russian).expect("catalog");
        assert_eq!(
            map["Welcome to Koldify"],
            lookup(Language::Russian, "Welcome to Koldify").unwrap()
        );
    }
}
