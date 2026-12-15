//! Pinyin and word-initial indexing used for fuzzy search.
//!
//! A title is indexed in two compact forms:
//! * `full`:    "计算器" -> "jisuanqi", "Visual Studio Code" -> "visualstudiocode"
//! * `initials`: "计算器" -> "jsq", "Visual Studio Code" -> "vsc"
//!
//! Both forms are derived automatically, so Chinese names can be found by
//! typing pinyin initials, full pinyin, English words or any prefix of them.

use pinyin::ToPinyin;

#[derive(Clone, Debug, Default)]
pub struct PinyinParts {
    pub full: String,
    pub initials: String,
    pub has_cjk: bool,
}

pub fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x2A6DF | 0x2A700..=0x2EBEF
    )
}

/// Build the compact pinyin + initials representation of a name.
pub fn pinyin_parts(text: &str) -> PinyinParts {
    let mut parts = PinyinParts::default();
    // Start a new "word" so the first ASCII letter after a separator or a
    // Chinese character contributes to the initials.
    let mut ascii_word_start = true;

    for ch in text.chars() {
        if is_cjk(ch) {
            parts.has_cjk = true;
            match ch.to_pinyin() {
                Some(py) => {
                    parts.full.push_str(py.plain());
                    parts.initials.push_str(py.first_letter());
                }
                None => {
                    parts.full.push(ch);
                    parts.initials.push(ch);
                }
            }
            ascii_word_start = true;
        } else if ch.is_ascii_alphanumeric() {
            let lower = ch.to_ascii_lowercase();
            parts.full.push(lower);
            // Start a new initial at word boundaries and at camelCase humps
            // ("WeChat" -> w + c, "PowerShell" -> p + s).
            if ascii_word_start || ch.is_ascii_uppercase() {
                parts.initials.push(lower);
            }
            ascii_word_start = false;
        } else {
            ascii_word_start = true;
        }
    }

    parts
}

/// Score a subsequence match (e.g. "gch" in "google chrome").
/// Returns a small positive bonus when every query character is found in
/// order; consecutive hits score higher than scattered ones.
pub fn fuzzy_score(haystack: &str, needle: &str) -> Option<i32> {
    let mut matched = 0;
    let mut gaps = 0i32;
    let mut streak = 0i32;
    let mut bonus = 0i32;
    let needle_chars: Vec<char> = needle.chars().collect();
    if needle_chars.is_empty() {
        return None;
    }

    for ch in haystack.chars() {
        if matched >= needle_chars.len() {
            break;
        }
        if ch == needle_chars[matched] {
            matched += 1;
            streak += 1;
            bonus += streak * 6;
        } else if matched > 0 {
            gaps += 1;
            streak = 0;
        }
    }

    if matched == needle_chars.len() {
        Some((110 + bonus - gaps * 2).max(40))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chinese_full_and_initials() {
        let p = pinyin_parts("计算器");
        assert_eq!(p.full, "jisuanqi");
        assert_eq!(p.initials, "jsq");
        assert!(p.has_cjk);
    }

    #[test]
    fn mixed_chinese_english_words() {
        let p = pinyin_parts("微信 WeChat");
        assert_eq!(p.initials, "wxwc");
        assert!(p.full.starts_with("weixin"));
        assert!(p.full.ends_with("wechat"));
    }

    #[test]
    fn english_word_initials() {
        let p = pinyin_parts("Visual Studio Code");
        assert_eq!(p.full, "visualstudiocode");
        assert_eq!(p.initials, "vsc");
        assert!(!p.has_cjk);
    }

    #[test]
    fn fuzzy_subsequence() {
        assert!(fuzzy_score("google chrome", "gch").is_some());
        assert!(fuzzy_score("google chrome", "xyz").is_none());
    }
}
