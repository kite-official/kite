//! Persistent launcher settings plus Windows autostart integration.

use kite_core::usage::config_dir;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

fn default_hotkey() -> String {
    crate::hotkey::DEFAULT_HOTKEY.to_string()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PendingReplace {
    /// Staged DLL file downloaded by the marketplace.
    pub from: String,
    /// Destination DLL path that was locked while the launcher was running.
    pub to: String,
}

/// Where a user-installed extension DLL came from, so 扩展管理 can compare
/// the local version with the repository's latest release.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ExtensionSource {
    /// DLL file name inside `%APPDATA%\Kite\extensions`.
    pub file: String,
    /// GitHub repository `owner/name`.
    pub repo: String,
    /// Release tag recorded at install time.
    #[serde(default)]
    pub tag: String,
}

/// Appearance preference (settings → 常规 → 外观). Stored in `settings.json`
/// as `"system"`, `"light"` or `"dark"`; older files without the field follow
/// the system theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePref {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemePref {
    pub fn label(self) -> &'static str {
        match self {
            ThemePref::System => "跟随系统",
            ThemePref::Light => "浅色",
            ThemePref::Dark => "深色",
        }
    }

    pub fn to_appearance(self) -> cpui::Appearance {
        match self {
            ThemePref::System => cpui::Appearance::System,
            ThemePref::Light => cpui::Appearance::Light,
            ThemePref::Dark => cpui::Appearance::Dark,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppSettings {
    /// Launch Kite automatically at sign-in (HKCU Run entry).
    #[serde(default)]
    pub autostart: bool,
    /// Global summon hotkey, e.g. `"alt+space"`.
    #[serde(default = "default_hotkey")]
    pub hotkey: String,
    /// Extension ids the user has disabled in settings.
    #[serde(default)]
    pub disabled_extensions: Vec<String>,
    /// Extension DLL paths queued for deletion at the next launch (the file
    /// was still loaded by the running launcher when it was uninstalled).
    #[serde(default)]
    pub pending_delete: Vec<String>,
    /// Downloaded DLL updates waiting to replace locked files at next launch.
    #[serde(default)]
    pub pending_replace: Vec<PendingReplace>,
    /// Repository mapping for extensions installed from the marketplace.
    #[serde(default)]
    pub extension_sources: Vec<ExtensionSource>,
    /// Search item ids favorited by the user, in the order they were added.
    /// Shown first on the empty-query home grid.
    #[serde(default)]
    pub favorites: Vec<String>,
    /// Light/dark/system appearance preference (backward compatible: missing → system).
    #[serde(default)]
    pub appearance: ThemePref,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            autostart: false,
            hotkey: default_hotkey(),
            disabled_extensions: Vec::new(),
            pending_delete: Vec::new(),
            pending_replace: Vec::new(),
            extension_sources: Vec::new(),
            favorites: Vec::new(),
            appearance: ThemePref::System,
        }
    }
}

fn settings_path() -> PathBuf {
    config_dir().join("settings.json")
}

impl AppSettings {
    pub fn load() -> Self {
        let mut settings = fs::read_to_string(settings_path())
            .ok()
            .and_then(|text| serde_json::from_str::<AppSettings>(&text).ok())
            .unwrap_or_default();
        // The Run entry is what actually starts Kite at sign-in, and the
        // installer writes it too, so it wins over the stored flag.
        settings.autostart = autostart_registered();
        // Fall back to the default for hand-edited or stale invalid values.
        if crate::hotkey::Hotkey::parse(&settings.hotkey).is_none() {
            settings.hotkey = default_hotkey();
        }
        settings
    }

    pub fn save(&self) {
        let path = settings_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            if let Err(error) = fs::write(&path, text) {
                eprintln!("[kite] 无法保存设置: {error}");
            }
        }
    }
}

/// Whether the per-user Run entry currently exists (the installer can create
/// it as well, so this is the source of truth for the settings toggle).
pub fn autostart_registered() -> bool {
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
    };

    let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Run\0"
        .encode_utf16()
        .collect();
    let value_name: Vec<u16> = "Kite\0".encode_utf16().collect();

    unsafe {
        let mut hkey: HKEY = std::ptr::null_mut();
        let rc = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        );
        if rc != 0 {
            return false;
        }
        let mut data_type: u32 = 0;
        let mut size: u32 = 0;
        let found = RegQueryValueExW(
            hkey,
            value_name.as_ptr(),
            std::ptr::null(),
            &mut data_type,
            std::ptr::null_mut(),
            &mut size,
        ) == 0;
        RegCloseKey(hkey);
        found && size > 0
    }
}

/// Create or remove the per-user Run registry entry.
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    use windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegCreateKeyExW,
        RegDeleteValueW, RegOpenKeyExW, RegSetValueExW,
    };

    let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Run\0"
        .encode_utf16()
        .collect();
    let value_name: Vec<u16> = "Kite\0".encode_utf16().collect();

    unsafe {
        if enabled {
            let exe = std::env::current_exe().map_err(|error| format!("无法获取程序路径：{error}"))?;
            let command = format!("\"{}\" --hidden", exe.display());
            let data: Vec<u16> = command.encode_utf16().chain(std::iter::once(0)).collect();
            let mut hkey: HKEY = std::ptr::null_mut();
            let mut disposition = 0u32;
            let rc = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                std::ptr::null(),
                0,
                KEY_SET_VALUE,
                std::ptr::null(),
                &mut hkey,
                &mut disposition,
            );
            if rc != 0 {
                return Err(format!("无法打开开机启动注册表项（错误 {rc}）"));
            }
            let rc = RegSetValueExW(
                hkey,
                value_name.as_ptr(),
                0,
                REG_SZ,
                data.as_ptr() as *const u8,
                (data.len() * std::mem::size_of::<u16>()) as u32,
            );
            RegCloseKey(hkey);
            if rc != 0 {
                return Err(format!("无法写入开机启动项（错误 {rc}）"));
            }
        } else {
            let mut hkey: HKEY = std::ptr::null_mut();
            let rc = RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                KEY_SET_VALUE,
                &mut hkey,
            );
            if rc != 0 {
                return Ok(());
            }
            let rc = RegDeleteValueW(hkey, value_name.as_ptr());
            RegCloseKey(hkey);
            if rc != 0 && rc != ERROR_FILE_NOT_FOUND {
                return Err(format!("无法删除开机启动项（错误 {rc}）"));
            }
        }
    }
    Ok(())
}
