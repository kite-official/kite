//! Persistent launcher settings plus Windows autostart integration.

use kite_core::usage::config_dir;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

fn default_close_to_tray() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppSettings {
    /// Closing the launcher window hides it to the tray instead of quitting.
    #[serde(default = "default_close_to_tray")]
    pub close_to_tray: bool,
    /// Launch Kite automatically at sign-in (HKCU Run entry).
    #[serde(default)]
    pub autostart: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            close_to_tray: true,
            autostart: false,
        }
    }
}

fn settings_path() -> PathBuf {
    config_dir().join("settings.json")
}

impl AppSettings {
    pub fn load() -> Self {
        fs::read_to_string(settings_path())
            .ok()
            .and_then(|text| serde_json::from_str::<AppSettings>(&text).ok())
            .unwrap_or_default()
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
