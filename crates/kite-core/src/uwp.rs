//! Enumerates Start Menu apps that only exist in the shell namespace
//! (`Get-StartApps`, i.e. UWP / Store / packaged apps) and caches the result.
//!
//! Enumerating these through PowerShell takes a few hundred milliseconds, so
//! Kite reads a cache instantly and refreshes it on a background thread.

use crate::usage::cache_dir;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, SystemTime};
#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StartApp {
    pub name: String,
    pub app_id: String,
}

fn cache_path() -> PathBuf {
    cache_dir().join("start_apps.json")
}

pub fn load_start_apps_cache() -> Option<Vec<StartApp>> {
    let text = fs::read_to_string(cache_path()).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn cache_is_stale(max_age: Duration) -> bool {
    let Ok(meta) = fs::metadata(cache_path()) else {
        return true;
    };
    let Ok(modified) = meta.modified() else {
        return true;
    };
    SystemTime::now()
        .duration_since(modified)
        .map(|age| age > max_age)
        .unwrap_or(true)
}

fn save_cache(apps: &[StartApp]) {
    let path = cache_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string(apps) {
        let tmp = path.with_extension("json.tmp");
        if fs::write(&tmp, json).is_ok() {
            let _ = fs::rename(&tmp, &path);
        }
    }
}

/// Blocking call to Windows PowerShell's `Get-StartApps`.
pub fn fetch_start_apps() -> Vec<StartApp> {
    let script = r#"[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; Get-StartApps | ForEach-Object { "$($_.Name)`t$($_.AppID)" }"#;
    let mut command = Command::new("powershell.exe");
    command.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        script,
    ]);
    #[cfg(windows)]
    {
        // CREATE_NO_WINDOW: never flash a console window from the launcher.
        command.creation_flags(0x0800_0000);
    }
    let Ok(output) = command.output() else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut apps = Vec::new();
    for line in text.lines() {
        let line = line.trim_start_matches('\u{feff}').trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.splitn(2, '\t');
        let name = parts.next().unwrap_or("").trim().to_string();
        let app_id = parts.next().unwrap_or("").trim().to_string();
        if !name.is_empty() && !app_id.is_empty() {
            apps.push(StartApp { name, app_id });
        }
    }
    apps
}

/// Refresh the Start Menu app list on a worker thread; the result arrives on
/// the returned channel so the UI never blocks.
pub fn spawn_start_apps_refresh() -> async_channel::Receiver<Vec<StartApp>> {
    let (tx, rx) = async_channel::unbounded();
    std::thread::spawn(move || {
        let apps = fetch_start_apps();
        if !apps.is_empty() {
            save_cache(&apps);
        }
        let _ = tx.send_blocking(apps);
    });
    rx
}
