//! Kite launcher library: CPUI-based launcher application, Win32 integration and
//! the offscreen preview entry point (`kite-preview`) share these modules.

pub mod assets;
pub mod hotkey;
pub mod icons;
pub mod launcher;
pub mod market;
pub mod plugins;
pub mod settings;
pub mod sys;
pub mod theme;
pub mod tray;
pub mod ui;
pub mod ui_settings;
pub mod update;

use kite_sdk::CPUI_VERSION;

/// Spawn a fresh copy of the running launcher (without `--hidden`, so the
/// window is shown) and let the caller quit this process (settings → 重启).
pub fn relaunch() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|error| format!("无法获取程序路径：{error}"))?;
    std::process::Command::new(&exe)
        .arg(format!("--wait-pid={}", std::process::id()))
        .spawn()
        .map_err(|error| format!("无法启动新实例：{error}"))?;
    Ok(())
}

/// One-line version banner used by `kite --version` and the preview tool.
pub fn version_line() -> String {
    format!(
        "kite {} · cpui {} · plugin-abi {}",
        env!("CARGO_PKG_VERSION"),
        CPUI_VERSION,
        kite_sdk::ABI_VERSION
    )
}
