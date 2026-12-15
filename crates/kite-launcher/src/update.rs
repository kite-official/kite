//! Update check against the GitHub Releases of `kite-official/kite`.
//!
//! The launcher asks GitHub for the latest release once at startup (silently,
//! on a background thread) and exposes a manual "检查更新" action in
//! 设置 → 关于. When a newer version exists the setup asset
//! (`KiteSetup-<version>.exe`) is downloaded into `%TEMP%` and started
//! silently: Inno Setup closes the running launcher, replaces the files and
//! relaunches it.
//!
//! HTTP goes through [`crate::market`], which implements WinHTTP on top of the
//! Windows built-in client.

use crate::market;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Repository whose releases are checked.
pub const REPO: &str = "kite-official/kite";

/// Refuse to download anything absurdly large.
const MAX_SETUP_BYTES: u64 = 256 * 1024 * 1024;

/// Version of the running launcher (`Cargo.toml`).
pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// A newer release that can be installed.
#[derive(Clone, Debug)]
pub struct UpdateInfo {
    /// Release tag, e.g. `v0.3.1`.
    pub tag: String,
    /// Tag without the leading `v`, e.g. `0.3.1`.
    pub version: String,
    pub asset_name: String,
    pub asset_url: String,
    pub asset_size: u64,
}

#[derive(Clone)]
pub enum CheckOutcome {
    UpToDate,
    Available(UpdateInfo),
}

/// Ask GitHub for the latest release and compare it with the running version.
pub fn check() -> Result<CheckOutcome, String> {
    let release = market::latest_release(REPO)?;
    let version = normalize_version(&release.tag_name);
    if version.is_empty() {
        return Err("最新 Release 没有版本号".into());
    }
    if !is_newer(&version, current_version()) {
        return Ok(CheckOutcome::UpToDate);
    }
    let asset = pick_setup_asset(&release.assets).ok_or_else(|| {
        format!("最新 Release（v{version}）中没有找到安装程序 KiteSetup-*.exe")
    })?;
    if asset.size > MAX_SETUP_BYTES {
        return Err("安装程序超过 256 MB，已取消下载".into());
    }
    Ok(CheckOutcome::Available(UpdateInfo {
        tag: release.tag_name.clone(),
        version,
        asset_name: asset.name.clone(),
        asset_url: asset.browser_download_url.clone(),
        asset_size: asset.size,
    }))
}

/// Download the setup executable of `info` into `%TEMP%`.
pub fn download_setup(info: &UpdateInfo) -> Result<PathBuf, String> {
    let bytes = market::download(&info.asset_url)?;
    let path = std::env::temp_dir().join(format!("KiteSetup-{}.exe", info.version));
    fs::write(&path, &bytes).map_err(|error| format!("无法写入安装包：{error}"))?;
    Ok(path)
}

/// Start the downloaded setup silently.
///
/// No `/DIR=` is passed: the script uses the same `AppId` as the previous
/// installation, so Inno Setup reuses the recorded install directory.
/// `/CLOSEAPPLICATIONS` lets Inno shut Kite down if it is still running; the
/// launcher also quits on its own right after spawning the installer.
pub fn run_installer(path: &Path) -> Result<(), String> {
    Command::new(path)
        .args([
            "/VERYSILENT",
            "/SUPPRESSMSGBOXES",
            "/NORESTART",
            "/CLOSEAPPLICATIONS",
        ])
        .spawn()
        .map_err(|error| format!("无法启动安装程序：{error}"))?;
    Ok(())
}

/// Strip the leading `v` of a release tag.
pub fn normalize_version(tag: &str) -> String {
    tag.trim()
        .trim_start_matches(['v', 'V'])
        .trim()
        .to_string()
}

/// Compare dotted numeric versions (`0.3.1` > `0.3.0`).
pub fn is_newer(latest: &str, current: &str) -> bool {
    let parse = |text: &str| -> [u64; 3] {
        let mut parts = [0u64; 3];
        for (index, part) in normalize_version(text)
            .split(['.', '-', '+'])
            .take(3)
            .enumerate()
        {
            parts[index] = part.parse::<u64>().unwrap_or(0);
        }
        parts
    };
    let latest = parse(latest);
    let current = parse(current);
    for index in 0..3 {
        if latest[index] != current[index] {
            return latest[index] > current[index];
        }
    }
    false
}

fn pick_setup_asset(assets: &[market::Asset]) -> Option<&market::Asset> {
    let exes: Vec<&market::Asset> = assets
        .iter()
        .filter(|asset| asset.name.to_ascii_lowercase().ends_with(".exe"))
        .collect();
    exes.iter()
        .copied()
        .find(|asset| asset.name.to_ascii_lowercase().contains("setup"))
        .or_else(|| exes.first().copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(name: &str) -> market::Asset {
        market::Asset {
            name: name.to_string(),
            browser_download_url: format!("https://example.invalid/{name}"),
            size: 1024,
        }
    }

    #[test]
    fn compares_versions() {
        assert!(is_newer("0.3.1", "0.3.0"));
        assert!(is_newer("v0.4.0", "0.3.9"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(!is_newer("0.3.0", "0.3.0"));
        assert!(!is_newer("v0.3.0", "0.3.0"));
        assert!(!is_newer("0.2.9", "0.3.0"));
        assert!(!is_newer("0.3", "0.3.0"));
    }

    #[test]
    fn normalizes_tags() {
        assert_eq!(normalize_version(" v0.3.1 "), "0.3.1");
        assert_eq!(normalize_version("0.3.1"), "0.3.1");
    }

    #[test]
    fn prefers_the_setup_executable() {
        let assets = vec![
            asset("kite-windows-x64.zip"),
            asset("KiteSetup-0.3.1.exe"),
            asset("other.exe"),
        ];
        assert_eq!(pick_setup_asset(&assets).unwrap().name, "KiteSetup-0.3.1.exe");

        let assets = vec![asset("kite-windows-x64.zip")];
        assert!(pick_setup_asset(&assets).is_none());
    }
}
