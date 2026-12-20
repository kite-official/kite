//! Enumerates Start Menu apps that only exist in the shell namespace
//! (`Get-StartApps`, i.e. UWP / Store / packaged apps) and caches the result.
//!
//! Enumerating these through PowerShell takes a few hundred milliseconds, so
//! Kite reads a cache instantly and refreshes it on a background thread
//! whenever the launcher is summoned or starts up.

use crate::usage::cache_dir;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

/// Persist the latest `Get-StartApps` result so the next launch starts with
/// an up-to-date list before its background refresh finishes.
pub fn save_start_apps_cache(apps: &[StartApp]) {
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
    parse_start_apps(&String::from_utf8_lossy(&output.stdout))
}

/// Parse `Get-StartApps` output (`Name<TAB>AppID` per line).
fn parse_start_apps(text: &str) -> Vec<StartApp> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tab_separated_start_apps() {
        let text = "\u{feff}Calculator\tMicrosoft.WindowsCalculator_8wekyb3d8bbwe!App\n\n  微信\tWeChat!App\nbroken-line\n\tmissing\n";
        assert_eq!(
            parse_start_apps(text),
            vec![
                StartApp { name: "Calculator".into(), app_id: "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".into() },
                StartApp { name: "微信".into(), app_id: "WeChat!App".into() },
            ]
        );
    }
}
