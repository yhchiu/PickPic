//! The time zone for file names, folders and the history: the system's own one
//! unless the settings name another.

use chrono::{DateTime, FixedOffset, Local, Offset, TimeZone, Utc};
use chrono_tz::Tz;

/// A time zone from the settings. Named zones come with the program, because
/// Windows does not know these names.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Zone {
    /// Whatever the computer is set to, also after it changes.
    System,
    Named(Tz),
    Fixed(FixedOffset),
}

impl Zone {
    /// Understands names such as `Asia/Taipei` and offsets such as `UTC+8`,
    /// `+08:00` or `-0330`. Empty text is the system's zone.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.is_empty() {
            return Some(Zone::System);
        }
        let named = chrono_tz::TZ_VARIANTS.iter().find(|zone| zone.name().eq_ignore_ascii_case(text));
        named.map(|zone| Zone::Named(*zone)).or_else(|| parse_offset(text).map(Zone::Fixed))
    }

    /// Like [`Self::parse`], but falls back to the system's zone.
    pub fn of(text: &str) -> Self {
        Self::parse(text).unwrap_or(Zone::System)
    }

    pub fn at(self, time: DateTime<Utc>) -> DateTime<FixedOffset> {
        let offset = match self {
            Zone::System => time.with_timezone(&Local).offset().fix(),
            Zone::Named(zone) => time.with_timezone(&zone).offset().fix(),
            Zone::Fixed(offset) => offset,
        };
        time.with_timezone(&offset)
    }

    pub fn now(self) -> DateTime<FixedOffset> {
        self.at(Utc::now())
    }

    /// `millis` counts from 1970, as in the history.
    pub fn at_millis(self, millis: i64) -> Option<DateTime<FixedOffset>> {
        Utc.timestamp_millis_opt(millis).single().map(|time| self.at(time))
    }
}

fn parse_offset(text: &str) -> Option<FixedOffset> {
    let has_prefix = text.get(..3).is_some_and(|p| p.eq_ignore_ascii_case("UTC") || p.eq_ignore_ascii_case("GMT"));
    let text = if has_prefix { text[3..].trim() } else { text };
    if has_prefix && text.is_empty() {
        return FixedOffset::east_opt(0);
    }
    let (sign, digits) = match text.split_at_checked(1)? {
        ("+", rest) => (1, rest),
        ("-", rest) => (-1, rest),
        _ => return None,
    };
    let (hours, minutes) = match digits.split_once(':') {
        Some((hours, minutes)) if minutes.len() == 2 => (hours, minutes),
        Some(_) => return None,
        None if digits.len() > 2 => digits.split_at_checked(digits.len() - 2)?,
        None => (digits, "0"),
    };
    let number = |text: &str| text.bytes().all(|b| b.is_ascii_digit()).then(|| text.parse::<i32>().ok()).flatten();
    let (hours, minutes) = (number(hours)?, number(minutes)?);
    // The zones in use reach from -12 to +14.
    (hours <= 14 && minutes < 60).then(|| FixedOffset::east_opt(sign * (hours * 3600 + minutes * 60))).flatten()
}

/// Names that contain every word of the search, ignoring case; those with parts
/// that begin with the words come first.
pub fn search(words: &str) -> Vec<&'static str> {
    let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
    let mut found = Vec::new();
    for zone in chrono_tz::TZ_VARIANTS {
        let name = zone.name().to_lowercase();
        if words.iter().all(|word| name.contains(word.as_str())) {
            let begins = |word: &String| name.split(['/', '_']).any(|part| part.starts_with(word.as_str()));
            found.push((!words.iter().all(begins), zone.name()));
        }
    }
    found.sort_unstable();
    found.into_iter().map(|(_, name)| name).collect()
}

/// `UTC+08:00`
pub fn offset_label(time: &DateTime<FixedOffset>) -> String {
    format!("UTC{}", time.format("%:z"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offset(zone: &str, month: u32) -> String {
        let time = Utc.with_ymd_and_hms(2026, month, 1, 12, 0, 0).unwrap();
        offset_label(&Zone::parse(zone).unwrap().at(time))
    }

    #[test]
    fn empty_means_the_system_zone() {
        assert_eq!(Zone::parse("  "), Some(Zone::System));
        let time = Utc.with_ymd_and_hms(2026, 7, 1, 12, 0, 0).unwrap();
        assert_eq!(Zone::System.at(time).naive_local(), time.with_timezone(&Local).naive_local());
    }

    #[test]
    fn named_zones_know_summer_time() {
        assert_eq!((offset("Asia/Taipei", 1), offset("Asia/Taipei", 7)), ("UTC+08:00".into(), "UTC+08:00".into()));
        assert_eq!(offset("america/new_york", 1), "UTC-05:00");
        assert_eq!(offset("America/New_York", 7), "UTC-04:00");
    }

    #[test]
    fn offsets_in_several_spellings() {
        for text in ["UTC+8", "utc+08:00", "+08:00", "+8", "+0800", "GMT +8"] {
            assert_eq!(offset(text, 1), "UTC+08:00", "{text}");
        }
        assert_eq!(offset("-0330", 1), "UTC-03:30");
        assert_eq!(offset("UTC", 1), "UTC+00:00");
        for text in ["+15", "+8:5", "8", "+", "+a", "Nowhere/City", "UTC+08:60", "台北"] {
            assert_eq!(Zone::parse(text), None, "{text}");
            assert_eq!(Zone::of(text), Zone::System);
        }
    }

    #[test]
    fn a_moment_near_midnight_changes_the_date() {
        let time = Zone::of("Asia/Taipei").at_millis(1_798_732_800_000).unwrap(); // 2026-12-31 16:00 UTC
        assert_eq!(time.format("%F %R").to_string(), "2027-01-01 00:00");
    }

    #[test]
    fn search_finds_all_words() {
        assert!(search("").len() > 400);
        assert_eq!(search("asia taip"), ["Asia/Taipei"]);
        assert_eq!(search("Asia ta")[..2], ["Asia/Taipei", "Asia/Tashkent"]);
        assert_eq!(search("new york"), ["America/New_York"]);
        assert!(search("nowhere").is_empty());
    }
}
