//! Sites that text can be sent to, such as for a translation or a search.

use crate::i18n::{is_chinese, t};
use crate::upload::is_http;
use serde::{Deserialize, Serialize};

/// What the text replaces in an address.
pub const TEXT: &str = "{text}";
/// The language of this program, as sites write it.
pub const LANGUAGE: &str = "{language}";

/// What programs still take as an address. Browsers would take more.
const LONGEST: usize = if cfg!(windows) { 2000 } else { 8000 };

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Site {
    pub name: String,
    /// With [`TEXT`] and perhaps [`LANGUAGE`] in it.
    pub url: String,
}

/// What to open for a text.
#[derive(Debug, PartialEq)]
pub enum Visit {
    WithText(String),
    /// The text does not fit into the address and has to be pasted there.
    Paste(String),
}

impl Site {
    pub fn usual() -> Vec<Self> {
        let site = |name: &str, url: &str| Self { name: name.into(), url: url.into() };
        vec![
            site("Translate", "https://translate.google.com/?sl=auto&tl={language}&op=translate&text={text}"),
            site("Search", "https://www.google.com/search?q={text}"),
        ]
    }

    /// The name for the user. The usual ones are kept in English.
    pub fn label(&self) -> &str {
        match self.name.as_str() {
            "Translate" => t("Translate", "翻譯"),
            "Search" => t("Search", "搜尋"),
            "" => self.host(),
            name => name,
        }
    }

    /// Who gets to see the text.
    pub fn host(&self) -> &str {
        let after = self.url.split_once("://").map_or("", |(_, rest)| rest);
        let host = after.split(['/', '?', '#']).next().unwrap_or_default();
        // Not what is only made to look like one: "bank.example@evil.example".
        host.rsplit('@').next().unwrap_or_default()
    }

    /// Whether something can be opened, and its owner is known beforehand.
    pub fn is_usable(&self) -> bool {
        is_http(&self.url) && !self.host().is_empty() && !self.host().contains('{')
    }

    pub fn visit(&self, text: &str) -> Visit {
        let language = if is_chinese() { "zh-TW" } else { "en" };
        let url = self.url.trim().replace(LANGUAGE, language);
        let full = url.replace(TEXT, &encoded(text.trim()));
        if url.contains(TEXT) && full.len() <= LONGEST {
            Visit::WithText(full)
        } else {
            Visit::Paste(url.replace(TEXT, ""))
        }
    }
}

/// Everything that could mean something in an address is written as its bytes.
fn encoded(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(byte as char);
        } else {
            out += &format!("%{byte:02X}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(url: &str) -> Site {
        Site { url: url.into(), ..Site::default() }
    }

    #[test]
    fn text_cannot_change_the_address() {
        let visit = site("https://find.example/?q={text}&page=1").visit(" a&b=c #1/2\n100% 文 {language}\n");
        let expected = "https://find.example/?q=a%26b%3Dc%20%231%2F2%0A100%25%20%E6%96%87%20%7Blanguage%7D&page=1";
        assert_eq!(visit, Visit::WithText(expected.into()));
    }

    #[test]
    fn what_does_not_fit_has_to_be_pasted() {
        let site = site("https://find.example/{language}?q={text}");
        let Visit::Paste(url) = site.visit(&"文".repeat(LONGEST / 9 + 1)) else { panic!() };
        assert!(url.starts_with("https://find.example/") && url.ends_with("?q="), "{url}");
        assert!(matches!(site.visit(&"文".repeat(LONGEST / 9 - 10)), Visit::WithText(_)));
        // A site that takes no text in its address.
        let other = Site { url: "https://find.example".into(), ..site };
        assert_eq!(other.visit("a"), Visit::Paste("https://find.example".into()));
    }

    #[test]
    fn it_is_known_who_gets_the_text() {
        let host = |url: &str| site(url).host().to_owned();
        assert_eq!(host("https://find.example/a@b?q={text}"), "find.example");
        assert_eq!(host("http://bank.example@evil.example:81?q={text}"), "evil.example:81");
        assert!(Site::usual().iter().all(|site| site.is_usable() && site.label() != site.host()));
        for url in ["", "find.example/{text}", "file:///etc/{text}", "https://{text}.example", "https:///{text}"] {
            assert!(!site(url).is_usable(), "{url}");
        }
    }
}
