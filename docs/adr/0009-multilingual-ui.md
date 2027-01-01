# 9. Compile TOML translations at build time, with per-locale system fonts

PickPic started with two interface languages written side by side at every call
site (`t(english, chinese)`), so a missing translation could not compile. Adding
Simplified Chinese, Japanese and Korean makes inline tuples unreadable, forces
translators to edit dozens of Rust files, and exposes word-order differences
(such as SOV sentences in Japanese and Korean) that string concatenation cannot
handle.

External i18n frameworks such as Fluent or gettext would solve that, but add
runtime dependencies, increase binary size, and push missing-key checks to
runtime or separate tooling. `pickpic-core` already depends on `toml` for user
settings.

## Decision

Keep all interface strings in `crates/pickpic-core/locales/{en,zh-TW,zh-CN,ja,ko}.toml`
and compile them in `crates/pickpic-core/build.rs` using `toml` as a build
dependency (adding zero new crates to `Cargo.lock` and zero runtime
dependencies):

- Static messages become variants of `i18n::Msg`, backed by a `static` table
  returning `&'static str` with zero heap allocation.
- Parameterized messages with `{placeholder}` variables become typed functions
  in `i18n::fmt` using Rust's own `format!`, eliminating runtime placeholder
  parsing and double-substitution bugs.
- The build fails if any locale misses a key, defines an extra key, has an empty
  string, uses invalid `{placeholder}` syntax, or disagrees with `en.toml` on
  placeholder names. Literal braces are escaped as `{{` and `}}`.
- `pickpic-core::text` discovers preferred system fonts per CJK script
  (`zh-TW`, `zh-CN`, `ja`, `ko`), deduplicates shared font files in memory, and
  reorders egui's fallback chain on language switch so the active locale gets
  its native glyph forms while every native language name remains readable in
  the picker.

## Consequences

- Adding or editing a translation keeps the original compile-time completeness
  guarantee without any runtime localization crate or external language files
  beside the binary.
- Languages that need complex plural rules beyond singular/plural or
  right-to-left / contextual text shaping (such as Arabic) remain out of scope
  of this design and `pickpic-core::text`.
- Adding a new language requires adding `<code>.toml`, registering it in
  `build.rs`, `i18n::Locale`, `config::Language`, and (if non-Latin) its font
  preference list in `text.rs`.
