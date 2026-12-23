//! Traditional and simplified letters that look alike.

use super::Fragment;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

struct Letters {
    /// Not used in simplified Chinese.
    traditional: HashSet<char>,
    /// Not used in traditional Chinese, with what is written there.
    simplified: HashMap<char, char>,
}

/// Made by `tools/chinese_variants.py`.
static LETTERS: LazyLock<Letters> = LazyLock::new(|| {
    let (traditional, pairs) = include_str!("chinese.txt").split_once('\n').unwrap_or_default();
    let mut pairs = pairs.trim_end().chars();
    Letters {
        traditional: traditional.chars().collect(),
        simplified: std::iter::from_fn(|| Some((pairs.next()?, pairs.next()?))).collect(),
    }
});

/// The model knows both kinds, and takes some letters for their relatives, such as
/// 鍵 for 键. In a text that is clearly traditional, those are put right.
pub fn keep_traditional(fragments: &mut [Fragment]) {
    let all = || fragments.iter().flat_map(|fragment| fragment.text.chars());
    // Japanese uses some of both.
    if all().any(|c| matches!(c, '\u{3040}'..='\u{30ff}')) {
        return;
    }
    let traditional = all().filter(|c| LETTERS.traditional.contains(c)).count();
    let simplified = all().filter(|c| LETTERS.simplified.contains_key(c)).count();
    if simplified == 0 || traditional < 2 * simplified {
        return;
    }
    for fragment in fragments {
        fragment.text = fragment.text.chars().map(|c| *LETTERS.simplified.get(&c).unwrap_or(&c)).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_traditional_text_is_put_right() {
        let fixed = |lines: &[&str]| -> Vec<String> {
            let mut fragments: Vec<_> =
                lines.iter().map(|text| Fragment { area: [0.0; 4], text: (*text).to_owned() }).collect();
            keep_traditional(&mut fragments);
            fragments.into_iter().map(|fragment| fragment.text).collect()
        };
        assert_eq!(fixed(&["已複製 QR Code 内容", "删除選取的檔案"]), ["已複製 QR Code 內容", "刪除選取的檔案"]);
        // 台, 里 and 后 are used in both.
        assert_eq!(fixed(&["開啟後台設定，三里外"]), ["開啟後台設定，三里外"]);
        assert_eq!(fixed(&["删除已复制的内容，打開"]), ["删除已复制的内容，打開"], "simplified");
        let mixed = "繁體與简体对照";
        assert_eq!(fixed(&[mixed]), [mixed], "both on purpose");
        assert_eq!(fixed(&["開発環境の内容を選択"]), ["開発環境の内容を選択"], "Japanese");
        assert_eq!(fixed(&["Plain text"]), ["Plain text"]);
    }
}
