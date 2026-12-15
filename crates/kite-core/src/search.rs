//! Search item model, matching and ranking.

use crate::pinyin::{fuzzy_score, pinyin_parts};
use crate::usage::UsageStore;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Launch a `.lnk` shortcut through the Windows shell.
    LaunchShortcut(String),
    /// Launch an app exposed by `shell:AppsFolder` (UWP / Store / Start apps).
    LaunchAppId(String),
    /// Open a URI, `ms-settings:` page, `.msc` console or shell folder.
    OpenUri(String),
    /// Spawn an executable with arguments.
    Spawn { program: String, args: Vec<String> },
    /// Copy text to the clipboard (inline calculator).
    CopyText(String),
    /// Enter an extension's custom GPUI view.
    OpenExtension { ext_index: usize, command_index: usize },
    /// Open Kite's own settings page.
    OpenSettings,
    /// Hide the launcher window.
    Hide,
    /// Quit Kite.
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    App,
    Extension,
    Tool,
    Setting,
    Command,
    Calculator,
}

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Category::App => "应用",
            Category::Extension => "扩展",
            Category::Tool => "工具",
            Category::Setting => "设置",
            Category::Command => "命令",
            Category::Calculator => "计算",
        }
    }
}

/// A single launchable entry with pre-computed search keys.
#[derive(Clone, Debug)]
pub struct SearchItem {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub category: Category,
    /// Icon reference: either a single glyph shown inside the tinted tile or
    /// an embedded SVG asset path such as `icons/settings.svg`.
    pub icon: String,
    /// Accent colour as 0xRRGGBB.
    pub accent: u32,
    pub action: Action,

    /// Lower-cased primary + alternate names (Chinese, English, aliases).
    names: Vec<String>,
    /// Lower-cased extra keywords / phrases.
    keywords: Vec<String>,
    subtitle_lower: String,
    /// One entry per name, in the same order.
    full_keys: Vec<String>,
    initial_keys: Vec<String>,
}

impl SearchItem {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        subtitle: impl Into<String>,
        category: Category,
        icon: impl Into<String>,
        accent: u32,
        action: Action,
        alt_names: &[&str],
        keywords: &[&str],
    ) -> Self {
        let title = title.into();
        let subtitle = subtitle.into();
        let mut names = vec![title.to_lowercase()];
        // Keep the original casing for pinyin indexing so camelCase words such
        // as "WeChat" or "PowerShell" contribute an initial for each hump.
        let mut raw_names = vec![title.clone()];
        for alt in alt_names {
            let lower = alt.trim().to_lowercase();
            if !lower.is_empty() && !names.contains(&lower) {
                names.push(lower);
                raw_names.push(alt.trim().to_string());
            }
        }

        let mut full_keys = Vec::with_capacity(names.len());
        let mut initial_keys = Vec::with_capacity(names.len());
        for raw in &raw_names {
            let parts = pinyin_parts(raw);
            full_keys.push(parts.full);
            initial_keys.push(parts.initials);
        }

        let keywords: Vec<String> = keywords
            .iter()
            .flat_map(|raw| raw.split(','))
            .map(|raw| raw.trim().to_lowercase())
            .filter(|kw| !kw.is_empty())
            .collect();

        Self {
            id: id.into(),
            title,
            subtitle_lower: subtitle.to_lowercase(),
            subtitle,
            category,
            icon: icon.into(),
            accent,
            action,
            names,
            keywords,
            full_keys,
            initial_keys,
        }
    }

    /// Score the item against a (possibly multi-token) query.
    /// Returns `None` when any token fails to match.
    pub fn score(&self, query: &str) -> Option<i32> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return Some(0);
        }
        // Extension commands may be invoked with inline arguments after the
        // trigger keyword (`md5 hello`, `json {"a":1}`); match the trigger only
        // so the argument tokens don't have to match the search index.
        if self.category == Category::Extension {
            if let Some((head, rest)) = q.split_once(char::is_whitespace) {
                if !head.is_empty()
                    && !rest.trim().is_empty()
                    && self.names.iter().any(|name| name == head)
                {
                    return Some(900);
                }
            }
        }
        let mut total = 0;
        for token in q.split_whitespace() {
            total += self.token_score(token)?;
        }
        Some(total)
    }

    fn token_score(&self, token: &str) -> Option<i32> {
        let mut best: Option<i32> = None;
        let mut set = |value: i32| {
            best = Some(match best {
                Some(current) => current.max(value),
                None => value,
            });
        };
        let token_len = token.chars().count() as i32;
        let ascii_alnum = token.chars().all(|c| c.is_ascii_alphanumeric());

        // 1. Primary and alternate names.
        for (index, name) in self.names.iter().enumerate() {
            let penalty = if index == 0 { 0 } else { -6 };
            let name_len = name.chars().count() as i32;
            if name == token {
                set(1000 + penalty);
            } else if name.starts_with(token) {
                set(780 + penalty - (name_len - token_len).min(30));
            } else if starts_with_word(name, token) {
                set(730 + penalty);
            } else if name.contains(token) {
                set(540 + penalty);
            } else if ascii_alnum && token_len >= 3 {
                if let Some(bonus) = fuzzy_score(name, token) {
                    set(200 + bonus + penalty);
                }
            }
        }

        // 2. Pinyin full forms and initials of every name.
        if ascii_alnum && token_len >= 2 {
            for index in 0..self.names.len() {
                let full = &self.full_keys[index];
                let initials = &self.initial_keys[index];
                let penalty = if index == 0 { -6 } else { 0 };
                let full_len = full.chars().count() as i32;
                let initials_len = initials.chars().count() as i32;
                if initials == token {
                    set(900 + penalty);
                } else if full == token {
                    set(880 + penalty);
                } else if initials.starts_with(token) {
                    set(640 + penalty - (initials_len - token_len).min(30));
                } else if full.starts_with(token) {
                    set(620 + penalty - (full_len - token_len).min(30));
                } else if token_len >= 3 && full.contains(token) {
                    set(430 + penalty);
                } else if initials.contains(token) {
                    set(360 + penalty);
                }
            }
        }

        // 3. Extra keywords (aliases, related terms).
        for keyword in &self.keywords {
            if keyword == token {
                set(660);
            } else if keyword.starts_with(token) {
                set(520);
            } else if keyword.contains(token) {
                set(380);
            }
        }

        // 4. Subtitle fallback.
        if self.subtitle_lower.contains(token) {
            set(170);
        }

        best
    }
}

/// Does `token` match the start of any whitespace/punctuation separated word
/// in `name`? Handles e.g. "chrome" -> "google chrome".
fn starts_with_word(name: &str, token: &str) -> bool {
    name.split(|c: char| !c.is_alphanumeric())
        .any(|word| !word.is_empty() && word.starts_with(token))
}

/// Rank items for a query. Empty queries keep usage order (most used first)
/// while preserving the curated order for unused entries.
pub fn rank(items: &[SearchItem], query: &str, usage: &UsageStore) -> Vec<usize> {
    let q = query.trim();
    if q.is_empty() {
        let mut indices: Vec<usize> = (0..items.len()).collect();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        indices.sort_by(|&a, &b| {
            let score_a = usage.empty_query_score(&items[a].id, now);
            let score_b = usage.empty_query_score(&items[b].id, now);
            score_b.cmp(&score_a).then_with(|| a.cmp(&b))
        });
        return indices;
    }

    let mut scored: Vec<(i32, usize)> = Vec::new();
    for (index, item) in items.iter().enumerate() {
        if let Some(base) = item.score(q) {
            scored.push((base + usage.search_boost(&item.id), index));
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, index)| index).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> SearchItem {
        SearchItem::new(
            "setting:display",
            "显示",
            "系统设置 · Display",
            Category::Setting,
            "显",
            0x6C8CFF,
            Action::OpenUri("ms-settings:display".into()),
            &["Display"],
            &["屏幕", "brightness", "monitor"],
        )
    }

    #[test]
    fn matches_chinese_english_and_pinyin() {
        let item = sample();
        assert!(item.score("显示").unwrap() > 900);
        assert!(item.score("display").unwrap() > 900);
        assert!(item.score("xs").unwrap() > 800);
        assert!(item.score("xianshi").unwrap() > 800);
        assert!(item.score("屏幕").unwrap() > 600);
        assert!(item.score("brightness").is_some());
        assert!(item.score("br").is_some());
        assert!(item.score("zzz").is_none());
    }

    #[test]
    fn multi_token_requires_all_tokens() {
        let item = SearchItem::new(
            "app:chrome",
            "Google Chrome",
            "开始菜单",
            Category::App,
            "G",
            0x4285F4,
            Action::Hide,
            &[],
            &["browser"],
        );
        assert!(item.score("google chrome").is_some());
        assert!(item.score("gc").unwrap() > 800);
        assert!(item.score("gch").is_some());
        assert!(item.score("google firefox").is_none());
    }

    #[test]
    fn extension_commands_accept_inline_arguments() {
        let ext = SearchItem::new(
            "ext:kite.codehelper:base64decode",
            "Base64 解码",
            "Base64 字符串解码",
            Category::Extension,
            "icons/code.svg",
            0x60A5FA,
            Action::OpenExtension {
                ext_index: 0,
                command_index: 1,
            },
            &["编码小助手", "base64decode", "base64解码"],
            &["base64decode", "base64解码", "编码小助手"],
        );
        assert!(ext.score("base64decode SGVsbG8gV29ybGQ=").is_some());
        assert!(ext.score("base64decode").is_some());
        // Arguments are required after the trigger.
        assert!(ext.score("base64decode ").is_some());
        assert!(ext.score("SGVsbG8gV29ybGQ=").is_none());
    }
}
