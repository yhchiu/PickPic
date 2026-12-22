//! Two-language UI strings. Both languages sit side by side at the call site,
//! so a missing translation is impossible.

use std::sync::atomic::{AtomicBool, Ordering};

static CHINESE: AtomicBool = AtomicBool::new(false);

pub fn set_chinese(on: bool) {
    CHINESE.store(on, Ordering::Relaxed);
}

pub fn is_chinese() -> bool {
    CHINESE.load(Ordering::Relaxed)
}

/// Picks the string for the active language.
pub fn t<'a>(english: &'a str, chinese: &'a str) -> &'a str {
    if is_chinese() {
        chinese
    } else {
        english
    }
}

/// Whether a POSIX or Windows locale name denotes Chinese.
pub fn locale_is_chinese(locale: &str) -> bool {
    locale.to_ascii_lowercase().starts_with("zh")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_chinese_locales() {
        assert!(locale_is_chinese("zh_TW.UTF-8"));
        assert!(locale_is_chinese("zh-Hant-TW"));
        assert!(!locale_is_chinese("en_US.UTF-8"));
        assert!(!locale_is_chinese("C"));
    }
}
