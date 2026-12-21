//! Persistent usage statistics that make frequently used entries float up.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn config_dir() -> PathBuf {
    // Launcher-level data directory override (used by isolated test runs and
    // portable setups). Only takes effect when the variable is set and
    // non-empty; the default remains `%APPDATA%\Kite`.
    if let Some(dir) = std::env::var_os("KITE_DATA_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("Kite");
    }
    home_dir().join(".config").join("kite")
}

pub fn cache_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("KITE_DATA_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir).join("cache");
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local).join("Kite").join("cache");
    }
    config_dir().join("cache")
}

fn home_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct UsageEntry {
    pub count: u32,
    pub last_used: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct UsageFile {
    entries: HashMap<String, UsageEntry>,
}

#[derive(Clone, Debug, Default)]
pub struct UsageStore {
    entries: HashMap<String, UsageEntry>,
    path: Option<PathBuf>,
}

impl UsageStore {
    pub fn load() -> Self {
        let path = config_dir().join("usage.json");
        let entries = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<UsageFile>(&text).ok())
            .map(|file| file.entries)
            .unwrap_or_default();
        Self {
            entries,
            path: Some(path),
        }
    }

    /// Record one activation of `id` and persist asynchronously-friendly (small
    /// JSON, written on the calling thread; a few hundred bytes).
    pub fn record(&mut self, id: &str) {
        let now = unix_now();
        let entry = self.entries.entry(id.to_string()).or_default();
        entry.count = entry.count.saturating_add(1);
        entry.last_used = now;
        self.save();
    }

    fn save(&self) {
        let Some(path) = &self.path else { return };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let file = UsageFile {
            entries: self.entries.clone(),
        };
        if let Ok(json) = serde_json::to_string_pretty(&file) {
            // Write to a temp file first so a crash can never corrupt usage data.
            let tmp = path.with_extension("json.tmp");
            if fs::write(&tmp, json).is_ok() {
                let _ = fs::rename(&tmp, path);
            }
        }
    }

    /// Small bonus applied to matching entries during search.
    pub fn search_boost(&self, id: &str) -> i32 {
        let Some(entry) = self.entries.get(id) else {
            return 0;
        };
        let count_bonus = ((entry.count as f32).ln_1p() * 14.0).min(42.0) as i32;
        let age = unix_now().saturating_sub(entry.last_used);
        let recency_bonus = if age < 3 * 24 * 3600 { 14 } else if age < 14 * 24 * 3600 { 7 } else { 0 };
        count_bonus + recency_bonus
    }

    /// Sort key for the empty-query "recently used" list. Unused entries get 0
    /// so the curated index order is preserved for first-time users.
    pub fn empty_query_score(&self, id: &str, now: u64) -> u64 {
        let Some(entry) = self.entries.get(id) else {
            return 0;
        };
        let age = now.saturating_sub(entry.last_used);
        let recency = 1_000_000u64.saturating_sub(age);
        (entry.count as u64) * 10_000_000 + recency
    }

    pub fn uses(&self, id: &str) -> u32 {
        self.entries.get(id).map(|e| e.count).unwrap_or(0)
    }

    pub fn last_used(&self, id: &str) -> u64 {
        self.entries.get(id).map(|e| e.last_used).unwrap_or(0)
    }

    /// Seed an entry directly; only used by ordering tests that need a
    /// deterministic `last_used` timestamp.
    #[cfg(test)]
    pub(crate) fn insert_for_test(&mut self, id: &str, count: u32, last_used: u64) {
        self.entries.insert(id.to_string(), UsageEntry { count, last_used });
    }

    pub fn has_history(&self) -> bool {
        self.entries.values().any(|e| e.count > 0)
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
