//! Multi-language UI strings compiled from `locales/*.toml`.
//!
//! `build.rs` validates at compile time that every locale defines the exact same keys
//! and matching `{placeholder}` sets, then generates [`Msg`], the static lookup table,
//! and typed formatters in [`fmt`].

use std::sync::atomic::{AtomicU8, Ordering};

include!(concat!(env!("OUT_DIR"), "/i18n_generated.rs"));

/// Supported interface languages. Discriminant order matches `build.rs::LOCALES`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Locale {
    #[default]
    En = 0,
    ZhTw = 1,
    ZhCn = 2,
    Ja = 3,
    Ko = 4,
}

impl Locale {
    pub const COUNT: usize = 5;
    pub const ALL: [Locale; Self::COUNT] = [Locale::En, Locale::ZhTw, Locale::ZhCn, Locale::Ja, Locale::Ko];

    fn from_u8(v: u8) -> Locale {
        match v {
            1 => Locale::ZhTw,
            2 => Locale::ZhCn,
            3 => Locale::Ja,
            4 => Locale::Ko,
            _ => Locale::En,
        }
    }

    /// BCP 47 language tag, e.g. for `{language}` in lookup URLs.
    pub const fn code(self) -> &'static str {
        match self {
            Locale::En => "en",
            Locale::ZhTw => "zh-TW",
            Locale::ZhCn => "zh-CN",
            Locale::Ja => "ja",
            Locale::Ko => "ko",
        }
    }

    /// How the language calls itself in the language picker.
    pub const fn native_name(self) -> &'static str {
        match self {
            Locale::En => "English",
            Locale::ZhTw => "繁體中文",
            Locale::ZhCn => "简体中文",
            Locale::Ja => "日本語",
            Locale::Ko => "한국어",
        }
    }

    /// Picks the closest supported locale for a POSIX or Windows locale name.
    pub fn from_system_locale(raw: &str) -> Locale {
        let tag = raw.split(['.', '@']).next().unwrap_or("");
        let mut parts = tag.split(['-', '_']).filter(|s| !s.is_empty());
        let Some(lang) = parts.next() else { return Locale::En };
        if lang.eq_ignore_ascii_case("zh") {
            let rest: Vec<String> = parts.map(|p| p.to_ascii_lowercase()).collect();
            if rest.iter().any(|p| matches!(p.as_str(), "hant" | "cht")) {
                return Locale::ZhTw;
            }
            if rest.iter().any(|p| matches!(p.as_str(), "hans" | "chs")) {
                return Locale::ZhCn;
            }
            if rest.iter().any(|p| matches!(p.as_str(), "tw" | "hk" | "mo")) {
                return Locale::ZhTw;
            }
            return Locale::ZhCn;
        }
        if lang.eq_ignore_ascii_case("ja") {
            return Locale::Ja;
        }
        if lang.eq_ignore_ascii_case("ko") {
            return Locale::Ko;
        }
        Locale::En
    }
}

static ACTIVE: AtomicU8 = AtomicU8::new(Locale::En as u8);

pub fn set_locale(locale: Locale) {
    ACTIVE.store(locale as u8, Ordering::Relaxed);
}

pub fn locale() -> Locale {
    Locale::from_u8(ACTIVE.load(Ordering::Relaxed))
}

/// Returns the static string for `key` in the active language.
pub fn tr(key: Msg) -> &'static str {
    tr_in(locale(), key)
}

/// Returns the static string for `key` in a specific `locale`.
pub fn tr_in(loc: Locale, key: Msg) -> &'static str {
    TABLE[key as usize][loc as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_system_locales() {
        for (raw, expected) in [
            ("zh_TW.UTF-8", Locale::ZhTw),
            ("zh-Hant-TW", Locale::ZhTw),
            ("zh-Hant", Locale::ZhTw),
            ("zh_HK.UTF-8", Locale::ZhTw),
            ("zh-MO", Locale::ZhTw),
            ("zh-Hant-SG", Locale::ZhTw),
            ("zh_CN.UTF-8", Locale::ZhCn),
            ("zh-Hans-CN", Locale::ZhCn),
            ("zh-Hans", Locale::ZhCn),
            ("zh_SG.UTF-8", Locale::ZhCn),
            ("zh-Hans-HK", Locale::ZhCn),
            ("zh", Locale::ZhCn),
            ("ja_JP.UTF-8", Locale::Ja),
            ("ja-JP", Locale::Ja),
            ("ja", Locale::Ja),
            ("ko_KR.UTF-8", Locale::Ko),
            ("ko-KR", Locale::Ko),
            ("ko", Locale::Ko),
            ("en_US.UTF-8", Locale::En),
            ("fr_FR.UTF-8", Locale::En),
            ("C", Locale::En),
            ("POSIX", Locale::En),
            ("", Locale::En),
        ] {
            assert_eq!(Locale::from_system_locale(raw), expected, "{raw}");
        }
    }

    #[test]
    fn all_keys_and_formatters_work_across_locales() {
        for loc in Locale::ALL {
            assert!(!loc.code().is_empty());
            assert!(!loc.native_name().is_empty());
            for &key in Msg::ALL {
                assert!(!tr_in(loc, key).is_empty(), "{loc:?} {key:?}");
            }
            // Literal braces in static strings are unescaped at build time.
            let lookup_hint = tr_in(loc, Msg::MainLookupSitesHint);
            assert!(lookup_hint.contains("{text}") && lookup_hint.contains("{language}"), "{loc:?}: {lookup_hint}");
            assert!(!lookup_hint.contains("{{") && !lookup_hint.contains("}}"), "{loc:?}: {lookup_hint}");
            let inc_hint = tr_in(loc, Msg::NamingIncrement);
            assert!(inc_hint.contains("%i{4}") && !inc_hint.contains("{{"), "{loc:?}: {inc_hint}");

            // Parameterized formatters substitute arguments without leaking placeholders
            // and never double-substitute placeholder-like user input.
            let msg = fmt::config_missing_program_in(loc, "optipng");
            assert!(msg.contains("optipng") && !msg.contains("{name}"), "{loc:?}: {msg}");
            let sent = fmt::uploads_cancelled_sent_maybe_on_in(loc, "{destination}.png", "Server");
            assert!(sent.contains("{destination}.png") && sent.contains("Server"), "{loc:?}: {sent}");
            let wait = fmt::transfers_waiting_in(loc, "SFTP");
            assert!(wait.contains("SFTP") && !wait.contains("{place}"), "{loc:?}: {wait}");
            let rem = fmt::transfers_remaining_in(loc, "5 s");
            assert!(rem.contains("5 s") && !rem.contains("{time}"), "{loc:?}: {rem}");
            let skipped = fmt::auto_skipped_in(loc, 3);
            assert!(skipped.contains('3') && !skipped.contains("{count}"), "{loc:?}: {skipped}");
            let deb = fmt::reading_missing_models_deb_in(loc, "models.deb");
            assert_eq!(deb.matches("models.deb").count(), 2, "{loc:?}: {deb}");
            let zip = fmt::reading_missing_models_zip_in(loc, "models.zip", "/opt/pickpic");
            assert!(zip.contains("models.zip") && zip.contains("/opt/pickpic"), "{loc:?}: {zip}");
            let run = fmt::options_run_program_in(loc, "oxipng");
            assert!(run.contains("oxipng") && !run.contains("{name}"), "{loc:?}: {run}");
        }
        assert_eq!(tr_in(Locale::En, Msg::LookupTranslate), "Translate");
        assert_eq!(tr_in(Locale::ZhTw, Msg::LookupTranslate), "翻譯");
        assert_eq!(tr_in(Locale::ZhCn, Msg::LookupTranslate), "翻译");
        assert_eq!(tr_in(Locale::Ja, Msg::LookupTranslate), "翻訳");
        assert_eq!(tr_in(Locale::Ko, Msg::LookupTranslate), "번역");
    }
}
