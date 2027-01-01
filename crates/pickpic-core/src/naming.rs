//! File name patterns, using the same `%token` vocabulary as ShareX.

use crate::timezone::Zone;
use chrono::{DateTime, Datelike, FixedOffset, Timelike};
use std::hash::{BuildHasher, Hasher};

/// Everything a pattern may refer to.
#[derive(Clone, Debug)]
pub struct Context {
    pub time: DateTime<FixedOffset>,
    pub width: u32,
    pub height: u32,
    pub window_title: String,
    pub process: String,
    pub user: String,
    pub host: String,
    pub counter: u64,
}

impl Context {
    pub fn now(width: u32, height: u32, zone: Zone) -> Self {
        let env = |names: [&str; 2]| names.iter().find_map(|n| std::env::var(n).ok()).unwrap_or_default();
        Self {
            time: zone.now(),
            width,
            height,
            window_title: String::new(),
            process: String::new(),
            user: env(["USERNAME", "USER"]),
            host: env(["COMPUTERNAME", "HOSTNAME"]),
            counter: 0,
        }
    }
}

/// Tokens shown in the settings window, with their localized description keys.
pub const TOKENS: &[(&str, crate::i18n::Key)] = &[
    ("%y", crate::i18n::Key::NamingYear4),
    ("%yy", crate::i18n::Key::NamingYear2),
    ("%mo", crate::i18n::Key::NamingMonth),
    ("%d", crate::i18n::Key::NamingDay),
    ("%h", crate::i18n::Key::NamingHour),
    ("%mi", crate::i18n::Key::NamingMinute),
    ("%s", crate::i18n::Key::NamingSecond),
    ("%ms", crate::i18n::Key::NamingMillisecond),
    ("%unix", crate::i18n::Key::NamingUnix),
    ("%i", crate::i18n::Key::NamingIncrement),
    ("%rn", crate::i18n::Key::NamingRandomDigit),
    ("%ra", crate::i18n::Key::NamingRandomAlnum),
    ("%rx", crate::i18n::Key::NamingRandomHex),
    ("%guid", crate::i18n::Key::NamingGuid),
    ("%width", crate::i18n::Key::NamingWidth),
    ("%height", crate::i18n::Key::NamingHeight),
    ("%t", crate::i18n::Key::NamingWindowTitle),
    ("%pn", crate::i18n::Key::NamingProcess),
    ("%un", crate::i18n::Key::NamingUser),
    ("%cn", crate::i18n::Key::NamingHost),
];

/// Expands `pattern`. The result may contain `/` only where the pattern itself
/// did; substituted values are always sanitised.
pub fn expand(pattern: &str, ctx: &Context) -> String {
    // Longest first, so that `%mi` is not read as `%m` + `i`, nor `%yy` as `%y`.
    let mut names: Vec<&str> = TOKENS.iter().map(|t| &t.0[1..]).collect();
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));

    let mut out = String::new();
    let mut rest = pattern;
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let Some(name) = names.iter().find(|n| after.starts_with(**n)) else {
            out.push('%');
            rest = after;
            continue;
        };
        rest = &after[name.len()..];
        let mut arg = None;
        if let Some(body) = rest.strip_prefix('{') {
            if let Some((digits, tail)) = body.split_once('}') {
                if let Ok(n) = digits.parse::<usize>() {
                    arg = Some(n.clamp(1, 64));
                    rest = tail;
                }
            }
        }
        out.push_str(&sanitize(&value(name, arg, ctx)));
    }
    out.push_str(rest);
    out
}

fn value(name: &str, arg: Option<usize>, ctx: &Context) -> String {
    let t = &ctx.time;
    let count = arg.unwrap_or(1);
    match name {
        "y" => format!("{:04}", t.year()),
        "yy" => format!("{:02}", t.year().rem_euclid(100)),
        "mo" => format!("{:02}", t.month()),
        "d" => format!("{:02}", t.day()),
        "h" => format!("{:02}", t.hour()),
        "mi" => format!("{:02}", t.minute()),
        "s" => format!("{:02}", t.second()),
        "ms" => format!("{:03}", t.timestamp_subsec_millis()),
        "unix" => t.timestamp().to_string(),
        "i" => format!("{:0width$}", ctx.counter, width = arg.unwrap_or(0)),
        "rn" => random_chars(b"0123456789", count),
        "ra" => random_chars(b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz", count),
        "rx" => random_chars(b"0123456789abcdef", count),
        "guid" => {
            let hex = random_chars(b"0123456789abcdef", 32);
            format!("{}-{}-4{}-a{}-{}", &hex[..8], &hex[8..12], &hex[13..16], &hex[17..20], &hex[20..])
        }
        "width" => ctx.width.to_string(),
        "height" => ctx.height.to_string(),
        "t" => ctx.window_title.clone(),
        "pn" => ctx.process.clone(),
        "un" => ctx.user.clone(),
        "cn" => ctx.host.clone(),
        _ => String::new(),
    }
}

/// Random characters for file names. `RandomState` is seeded by the OS; this is
/// for avoiding collisions, not for secrets.
pub fn random_chars(alphabet: &[u8], count: usize) -> String {
    let state = std::collections::hash_map::RandomState::new();
    (0..count)
        .map(|i| {
            let mut hasher = state.build_hasher();
            hasher.write_usize(i);
            alphabet[(hasher.finish() % alphabet.len() as u64) as usize] as char
        })
        .collect()
}

/// Replaces characters that Windows or POSIX reject in a file name.
pub fn sanitize(name: &str) -> String {
    let cleaned: String =
        name.chars().map(|c| if c.is_control() || "\\/:*?\"<>|".contains(c) { '_' } else { c }).take(120).collect();
    cleaned.trim().to_owned()
}

pub fn file_stem(pattern: &str, ctx: &Context) -> String {
    safe(&expand(pattern, ctx))
}

/// Finalises a whole name for a file or folder: sanitised, never empty, and never a
/// reserved Windows device name.
pub fn safe(name: &str) -> String {
    let stem = sanitize(name);
    let stem = stem.trim_end_matches(['.', ' ']);
    let base = stem.split('.').next().unwrap_or("").to_ascii_uppercase();
    let numbered =
        |prefix: &str| base.strip_prefix(prefix).is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit());
    if stem.is_empty() {
        "screenshot".to_owned()
    } else if ["CON", "PRN", "AUX", "NUL"].contains(&base.as_str()) || numbered("COM") || numbered("LPT") {
        format!("_{stem}")
    } else {
        stem.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn ctx() -> Context {
        Context {
            time: FixedOffset::east_opt(8 * 3600).unwrap().with_ymd_and_hms(2026, 3, 7, 9, 5, 2).unwrap(),
            width: 640,
            height: 480,
            window_title: "a/b: c?".into(),
            process: "editor".into(),
            user: "user".into(),
            host: "host".into(),
            counter: 42,
        }
    }

    #[test]
    fn expands_date_tokens_longest_first() {
        assert_eq!(expand("%y-%mo-%d_%h-%mi-%s", &ctx()), "2026-03-07_09-05-02");
        assert_eq!(expand("%yy%mo", &ctx()), "2603");
    }

    #[test]
    fn names_use_the_chosen_zone() {
        // 14 hours apart, so both never show the same day and hour.
        let name = |zone| expand("%d_%h", &Context::now(1, 1, Zone::of(zone)));
        assert_ne!(name("Pacific/Kiritimati"), name("UTC"));
        assert_eq!(expand("%unix", &ctx()), "1772845502");
    }

    #[test]
    fn expands_counter_size_and_window() {
        assert_eq!(expand("%i{5}_%widthx%height", &ctx()), "00042_640x480");
        assert_eq!(expand("%i", &ctx()), "42");
        assert_eq!(expand("%pn %t", &ctx()), "editor a_b_ c_");
    }

    #[test]
    fn random_tokens_have_requested_length() {
        let out = expand("%ra{10}", &ctx());
        assert_eq!(out.len(), 10);
        assert!(out.chars().all(|c| c.is_ascii_alphanumeric()));
        assert_ne!(out, expand("%ra{10}", &ctx()));
        assert_eq!(expand("%guid", &ctx()).len(), 36);
    }

    #[test]
    fn leaves_unknown_tokens_and_malformed_arguments_alone() {
        assert_eq!(expand("100% %z", &ctx()), "100% %z");
        assert_eq!(expand("%i{x}", &ctx()), "42{x}");
        assert_eq!(expand("%", &ctx()), "%");
    }

    #[test]
    fn file_stem_is_always_usable() {
        assert_eq!(file_stem("", &ctx()), "screenshot");
        assert_eq!(file_stem("nul", &ctx()), "_nul");
        assert_eq!(file_stem("COM1.x", &ctx()), "_COM1.x");
        assert_eq!(file_stem("../../etc", &ctx()), ".._.._etc");
        assert_eq!(file_stem("name. ", &ctx()), "name");
        assert_eq!(file_stem("%t", &Context { window_title: "視窗".into(), ..ctx() }), "視窗");
    }
}
