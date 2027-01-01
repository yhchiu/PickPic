//! Compiles `locales/*.toml` into strongly-typed translation tables and formatters.
//!
//! Fails the build if any locale is missing a key, has extra keys, contains an empty
//! string, uses malformed `{placeholder}` syntax, or disagrees with `en.toml` on
//! placeholders.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

/// Locales in the exact order of `i18n::Locale` discriminants.
const LOCALES: &[(&str, &str)] = &[("en", "En"), ("zh-TW", "ZhTw"), ("zh-CN", "ZhCn"), ("ja", "Ja"), ("ko", "Ko")];

const RUST_KEYWORDS: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern", "false", "fn",
    "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return", "self", "Self",
    "static", "struct", "super", "trait", "true", "type", "unsafe", "use", "where", "while",
];

fn main() {
    let manifest_dir = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let locales_dir = manifest_dir.join("locales");
    println!("cargo::rerun-if-changed={}", locales_dir.display());

    let mut catalogs: Vec<(&str, &str, BTreeMap<String, String>)> = Vec::with_capacity(LOCALES.len());
    for &(code, variant) in LOCALES {
        let path = locales_dir.join(format!("{code}.toml"));
        println!("cargo::rerun-if-changed={}", path.display());
        let map = load_catalog(&path, code);
        catalogs.push((code, variant, map));
    }

    let (_, _, base) = &catalogs[0];
    for &(code, _, ref map) in &catalogs[1..] {
        let missing: Vec<&str> = base.keys().filter(|k| !map.contains_key(*k)).map(String::as_str).collect();
        let extra: Vec<&str> = map.keys().filter(|k| !base.contains_key(*k)).map(String::as_str).collect();
        assert!(missing.is_empty(), "locales/{code}.toml is missing keys: {}", missing.join(", "));
        assert!(extra.is_empty(), "locales/{code}.toml has unknown keys: {}", extra.join(", "));
    }

    let mut static_entries: Vec<(String, String, Vec<String>)> = Vec::new();
    let mut format_entries: Vec<(String, String, Vec<String>, Vec<String>)> = Vec::new();
    let mut seen_variants = BTreeSet::new();
    let mut seen_fns = BTreeSet::new();

    for (key, en_raw) in base {
        let (en_params, en_static) = parse_template("en.toml", key, en_raw);
        let en_set: BTreeSet<&str> = en_params.iter().map(String::as_str).collect();

        let mut locale_values = Vec::with_capacity(catalogs.len());
        if en_params.is_empty() {
            locale_values.push(en_static);
            for &(code, _, ref map) in &catalogs[1..] {
                let raw = &map[key];
                let (params, unescaped) = parse_template(&format!("{code}.toml"), key, raw);
                assert!(
                    params.is_empty(),
                    "locales/{code}.toml key '{key}' has placeholders {:?}, but en.toml has none",
                    params
                );
                locale_values.push(unescaped);
            }
            let variant = to_pascal_case(key);
            assert!(
                seen_variants.insert(variant.clone()),
                "duplicate Msg variant '{variant}' generated for key '{key}'"
            );
            static_entries.push((key.clone(), variant, locale_values));
        } else {
            locale_values.push(en_raw.clone());
            for &(code, _, ref map) in &catalogs[1..] {
                let raw = &map[key];
                let (params, _) = parse_template(&format!("{code}.toml"), key, raw);
                let set: BTreeSet<&str> = params.iter().map(String::as_str).collect();
                assert!(
                    set == en_set,
                    "locales/{code}.toml key '{key}' placeholders {:?} do not match en.toml {:?}",
                    set,
                    en_set
                );
                locale_values.push(raw.clone());
            }
            let fn_name = to_snake_case(key);
            assert!(seen_fns.insert(fn_name.clone()), "duplicate fmt function '{fn_name}' generated for key '{key}'");
            format_entries.push((key.clone(), fn_name, en_params, locale_values));
        }
    }

    let generated = emit(&static_entries, &format_entries);
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("i18n_generated.rs");
    fs::write(&out, generated).unwrap_or_else(|e| panic!("cannot write {}: {e}", out.display()));
}

fn load_catalog(path: &Path, code: &str) -> BTreeMap<String, String> {
    let content = fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    let table: toml::Table =
        toml::from_str(&content).unwrap_or_else(|e| panic!("invalid TOML in locales/{code}.toml: {e}"));
    let mut out = BTreeMap::new();
    flatten_table(&table, "", code, &mut out);
    out
}

fn flatten_table(table: &toml::Table, prefix: &str, code: &str, out: &mut BTreeMap<String, String>) {
    for (k, v) in table {
        assert!(
            !k.is_empty() && k.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-'),
            "locales/{code}.toml has invalid key segment '{k}' (use lowercase ASCII, digits, '_' or '-')"
        );
        let full = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
        match v {
            toml::Value::String(s) => {
                assert!(!s.is_empty(), "locales/{code}.toml key '{full}' must not be empty");
                assert!(out.insert(full.clone(), s.clone()).is_none(), "duplicate key '{full}' in locales/{code}.toml");
            }
            toml::Value::Table(sub) => flatten_table(sub, &full, code, out),
            other => panic!("locales/{code}.toml key '{full}' must be a string or table, found {}", other.type_str()),
        }
    }
}

/// Validates `{placeholder}` syntax (with `{{` and `}}` escaping literal braces).
/// Returns `(ordered_unique_params, unescaped_string_for_static_use)`.
fn parse_template(file: &str, key: &str, raw: &str) -> (Vec<String>, String) {
    let mut params = Vec::new();
    let mut seen = BTreeSet::new();
    let mut unescaped = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '{' => {
                if chars.peek() == Some(&'{') {
                    chars.next();
                    unescaped.push('{');
                } else {
                    let mut name = String::new();
                    let mut closed = false;
                    for nc in chars.by_ref() {
                        if nc == '}' {
                            closed = true;
                            break;
                        }
                        name.push(nc);
                    }
                    assert!(closed, "locales/{file} key '{key}' has unclosed '{{'");
                    assert!(
                        is_valid_ident(&name),
                        "locales/{file} key '{key}' has invalid placeholder '{{{name}}}' \
                         (use lowercase ASCII identifiers, or escape literal braces as '{{{{...}}}}')"
                    );
                    if seen.insert(name.clone()) {
                        params.push(name);
                    }
                }
            }
            '}' => {
                assert!(chars.peek() == Some(&'}'), "locales/{file} key '{key}' has unmatched '}}'");
                chars.next();
                unescaped.push('}');
            }
            _ => unescaped.push(c),
        }
    }

    (params, unescaped)
}

fn is_valid_ident(s: &str) -> bool {
    let mut bytes = s.bytes();
    let Some(first) = bytes.next() else { return false };
    first.is_ascii_lowercase()
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        && !RUST_KEYWORDS.contains(&s)
}

fn to_pascal_case(key: &str) -> String {
    let mut out = String::new();
    for part in key.split(['.', '_', '-']).filter(|s| !s.is_empty()) {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            out.extend(chars);
        }
    }
    assert!(!out.is_empty() && !RUST_KEYWORDS.contains(&out.as_str()), "cannot form Rust variant from '{key}'");
    out
}

fn to_snake_case(key: &str) -> String {
    let out: String = key.chars().map(|c| if c == '.' || c == '-' { '_' } else { c }).collect();
    assert!(is_valid_ident(&out), "cannot form Rust function name '{out}' from '{key}'");
    out
}

fn emit(
    static_entries: &[(String, String, Vec<String>)],
    format_entries: &[(String, String, Vec<String>, Vec<String>)],
) -> String {
    let mut out = String::new();
    writeln!(out, "// @generated by crates/pickpic-core/build.rs from locales/*.toml").unwrap();
    writeln!(out).unwrap();

    writeln!(out, "/// Static translated strings (zero placeholders).").unwrap();
    writeln!(out, "#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]").unwrap();
    writeln!(out, "pub enum Msg {{").unwrap();
    for (_, variant, _) in static_entries {
        writeln!(out, "    {variant},").unwrap();
    }
    writeln!(out, "}}").unwrap();
    writeln!(out).unwrap();

    writeln!(out, "impl Msg {{").unwrap();
    writeln!(out, "    pub const COUNT: usize = {};", static_entries.len()).unwrap();
    writeln!(out, "    pub const ALL: &'static [Msg] = &[").unwrap();
    for (_, variant, _) in static_entries {
        writeln!(out, "        Msg::{variant},").unwrap();
    }
    writeln!(out, "    ];").unwrap();
    writeln!(out, "}}").unwrap();
    writeln!(out).unwrap();

    writeln!(out, "static TABLE: [[&str; {}]; Msg::COUNT] = [", LOCALES.len()).unwrap();
    for (_, _, values) in static_entries {
        write!(out, "    [").unwrap();
        for (i, v) in values.iter().enumerate() {
            if i > 0 {
                write!(out, ", ").unwrap();
            }
            write!(out, "{v:?}").unwrap();
        }
        writeln!(out, "],").unwrap();
    }
    writeln!(out, "];").unwrap();
    writeln!(out).unwrap();

    writeln!(out, "/// Parameterized translated strings with compile-time verified placeholders.").unwrap();
    writeln!(out, "pub mod fmt {{").unwrap();
    if !format_entries.is_empty() {
        writeln!(out, "    use super::{{locale, Locale}};").unwrap();
    }
    for (_, fn_name, params, values) in format_entries {
        let sig_params: Vec<String> = params.iter().map(|p| format!("{p}: impl ::core::fmt::Display")).collect();
        let call_args = params.join(", ");
        let named_args: Vec<String> = params.iter().map(|p| format!("{p} = {p}")).collect();
        let named_args = named_args.join(", ");

        writeln!(out).unwrap();
        writeln!(out, "    pub fn {fn_name}({}) -> String {{", sig_params.join(", ")).unwrap();
        writeln!(out, "        {fn_name}_in(locale(), {call_args})").unwrap();
        writeln!(out, "    }}").unwrap();

        writeln!(out).unwrap();
        writeln!(out, "    pub fn {fn_name}_in(loc: Locale, {}) -> String {{", sig_params.join(", ")).unwrap();
        writeln!(out, "        match loc {{").unwrap();
        for ((_, variant), template) in LOCALES.iter().zip(values.iter()) {
            writeln!(out, "            Locale::{variant} => format!({template:?}, {named_args}),").unwrap();
        }
        writeln!(out, "        }}").unwrap();
        writeln!(out, "    }}").unwrap();
    }
    writeln!(out, "}}").unwrap();

    out
}
