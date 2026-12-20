//! Start Menu shortcut indexing and item decoration helpers.

use crate::search::{Action, Category, SearchItem};
use crate::uwp::StartApp;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Curated accent palette used for Start Menu entries (which have no metadata
/// colour of their own). Chosen to stay legible on a dark surface.
pub const APP_PALETTE: &[u32] = &[
    0x5B8CFF, 0x8B5CF6, 0xEC4899, 0xF97316, 0x22C55E, 0x06B6D4, 0xEAB308, 0x14B8A6, 0x6366F1,
    0xEF4444, 0x0EA5E9, 0xA855F7,
];

pub fn accent_for(title: &str) -> u32 {
    let mut hash: u32 = 2166136261;
    for byte in title.bytes() {
        hash ^= byte as u32;
        hash = hash.wrapping_mul(16777619);
    }
    APP_PALETTE[(hash as usize) % APP_PALETTE.len()]
}

/// Pick a single-character glyph for the tinted icon tile.
pub fn glyph_for(title: &str) -> String {
    let trimmed = title.trim();
    let mut chars = trimmed.chars().skip_while(|c| !c.is_alphanumeric());
    match chars.next() {
        Some(c) if c.is_ascii_lowercase() => c.to_ascii_uppercase().to_string(),
        Some(c) => c.to_string(),
        None => "?".to_string(),
    }
}

fn start_menu_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        dirs.push(
            PathBuf::from(appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    if let Some(program_data) = std::env::var_os("ProgramData") {
        dirs.push(
            PathBuf::from(program_data)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    dirs
}

fn is_noise(title: &str) -> bool {
    let lower = title.to_lowercase();
    const NOISE: &[&str] = &[
        "uninstall",
        "卸载",
        "readme",
        "release notes",
        "更新日志",
        "license",
        "许可",
        "documentation",
        "帮助",
        "help",
        "website",
        "官网",
        "safe mode",
        "remove ",
    ];
    NOISE.iter().any(|needle| lower.contains(needle))
}

fn walk_dir(root: &Path, dir: &Path, depth: usize, out: &mut Vec<(String, String, PathBuf)>) {
    if depth > 6 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            // Skip empty maintenance folders and recurse into program groups.
            walk_dir(root, &path, depth + 1, out);
            continue;
        }
        let is_lnk = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"));
        if !is_lnk {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        let title = stem.trim().trim_end_matches(" - 快捷方式").trim().to_string();
        if title.is_empty() || is_noise(&title) {
            continue;
        }
        let folder = path
            .parent()
            .and_then(|parent| parent.strip_prefix(root).ok())
            .map(|rel| {
                rel.components()
                    .filter_map(|c| c.as_os_str().to_str())
                    .collect::<Vec<_>>()
                    .join(" / ")
            })
            .unwrap_or_default();
        out.push((title, folder, path));
    }
}

/// Index `.lnk` shortcuts from the per-user and all-users Start Menu folders.
pub fn start_menu_shortcuts() -> Vec<SearchItem> {
    let mut found = Vec::new();
    for root in start_menu_dirs() {
        if root.is_dir() {
            walk_dir(&root, &root, 0, &mut found);
        }
    }

    let mut seen = HashSet::new();
    let mut items = Vec::new();
    for (title, folder, path) in found {
        let key = title.to_lowercase();
        if !seen.insert(key) {
            continue;
        }
        let subtitle = if folder.is_empty() {
            "开始菜单 · 应用".to_string()
        } else {
            format!("开始菜单 · {}", folder)
        };
        let id = format!(
            "app:lnk:{}",
            path.to_string_lossy().to_lowercase()
        );
        let folder_terms = folder.replace(" / ", ",");
        let mut extra = Vec::new();
        if !folder_terms.is_empty() {
            extra.push(folder_terms.as_str());
        }
        items.push(SearchItem::new(
            id,
            &title,
            subtitle,
            Category::App,
            glyph_for(&title),
            accent_for(&title),
            Action::LaunchShortcut(path.to_string_lossy().to_string()),
            &[],
            &extra,
        ));
    }

    items.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
    items
}

/// Convert `Get-StartApps` entries into search items (UWP / Store / packaged
/// Start Menu apps that have no `.lnk` on disk).
pub fn start_apps_to_items(apps: &[StartApp]) -> Vec<SearchItem> {
    let mut items: Vec<SearchItem> = apps
        .iter()
        .filter(|app| !app.name.trim().is_empty() && !app.app_id.trim().is_empty())
        .map(|app| {
            SearchItem::new(
                format!("app:uwp:{}", app.app_id.to_lowercase()),
                app.name.trim(),
                "开始菜单 · 商店应用",
                Category::App,
                glyph_for(&app.name),
                accent_for(&app.name),
                Action::LaunchAppId(app.app_id.clone()),
                &[],
                &[],
            )
        })
        .collect();
    items.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
    items
}

/// Append UWP apps that are not already covered by `.lnk` shortcuts or other
/// indexed entries. Returns how many items were added.
pub fn merge_start_apps(existing: &mut Vec<SearchItem>, apps: &[StartApp]) -> usize {
    let mut names: HashSet<String> = existing.iter().map(|item| item.title.to_lowercase()).collect();
    let mut added = 0;
    for item in start_apps_to_items(apps) {
        if names.insert(item.title.to_lowercase()) {
            existing.push(item);
            added += 1;
        }
    }
    added
}

/// Build the complete app section of the search index from a Start Menu
/// shortcut scan and the Store/packaged app list: Store entries already
/// covered by a shortcut with the same title are dropped, and the result is
/// sorted by title.
pub fn compose_apps(shortcuts: &[SearchItem], apps: &[StartApp]) -> Vec<SearchItem> {
    let mut items = shortcuts.to_vec();
    merge_start_apps(&mut items, apps);
    items.sort_by_key(|item| item.title.to_lowercase());
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyph_handles_latin_chinese_and_digits() {
        assert_eq!(glyph_for("google chrome"), "G");
        assert_eq!(glyph_for("微信"), "微");
        assert_eq!(glyph_for("7-Zip"), "7");
        assert_eq!(glyph_for("  《测试》"), "测");
    }

    #[test]
    fn accents_are_stable() {
        assert_eq!(accent_for("Google Chrome"), accent_for("Google Chrome"));
        assert!(APP_PALETTE.contains(&accent_for("WeChat")));
    }

    #[test]
    fn compose_apps_merges_dedupes_and_sorts() {
        let shortcuts = vec![
            SearchItem::new(
                "app:lnk:z",
                "微信",
                "开始菜单 · 应用",
                Category::App,
                "微",
                accent_for("微信"),
                Action::LaunchShortcut("z.lnk".into()),
                &[],
                &[],
            ),
            SearchItem::new(
                "app:lnk:a",
                "App A",
                "开始菜单 · 应用",
                Category::App,
                "A",
                accent_for("App A"),
                Action::LaunchShortcut("a.lnk".into()),
                &[],
                &[],
            ),
        ];
        let apps = vec![
            StartApp { name: "微信".into(), app_id: "WeChat!App".into() },
            StartApp { name: "Calculator".into(), app_id: "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".into() },
        ];
        let composed = compose_apps(&shortcuts, &apps);
        let titles: Vec<&str> = composed.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(titles, vec!["App A", "Calculator", "微信"]);
        // The Store duplicate of 微信 must not shadow the Start Menu shortcut.
        let wechat = composed.iter().find(|item| item.title == "微信").unwrap();
        assert_eq!(wechat.id, "app:lnk:z");
    }
}
