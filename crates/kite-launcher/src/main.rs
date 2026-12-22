#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Kite — a fast, native, CPU-rendered launcher for Windows built with Rust and CPUI.
//!
//! Press Alt + Space (configurable) to summon the panel; type to search installed
//! applications, system settings and bundled commands; type an extension keyword
//! followed by a space to open a Kite 插件 ABI v1 plugin drawn on the CPU with CPUI.
//! Ctrl + D detaches the active extension into its own always-on-top-capable window.

use std::sync::mpsc::channel;
use std::time::Duration;

use cpui::{Locale, Options};
use kite_launcher::hotkey;
use kite_launcher::launcher::{AppMsg, LauncherApp};
use kite_launcher::settings::AppSettings;
use kite_launcher::sys;
use kite_launcher::{theme, tray};

const WAIT_PID_ARG: &str = "--wait-pid=";

fn help_text() -> String {
    format!(
        "\
Kite {} — 原生 Rust + CPUI 效率启动器

用法: kite [选项]
  --hidden      启动后不显示主面板，驻留托盘等待热键（别名 --tray）
  --show        启动后显示主面板（默认行为）
  --no-hotkey   不注册全局热键（用于排查热键冲突 / 隔离测试）
  --no-tray     不创建托盘图标（隔离测试用）
  --version     打印版本信息
  -h, --help    显示本帮助
  --wait-pid=N  等待 PID N 退出后再启动（重启替换用）

环境变量:
  KITE_DATA_DIR        配置与扩展数据目录（默认 %APPDATA%\\Kite）
  KITE_EXTENSIONS_DIR  优先扫描的扩展 DLL 目录
  KITE_PLUGIN_DIR      覆盖扩展发现目录（测试用）
  KITE_TEST_MODE       测试模式：不注册热键/托盘、跳过静默更新检查
  KITE_TEST_HOTKEY     测试模式下仍启用全局热键
  KITE_TEST_SETTINGS_TAB  测试用：打开设置时直接切到 installed / market
",
        env!("CARGO_PKG_VERSION")
    )
}

/// Wait for a previous Kite process to exit (used by the restart helper so
/// the fresh instance can take over the single-instance mutex).
fn wait_for_process_exit(pid: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject};

    // SYNCHRONIZE (0x00100000): wait-only access right for OpenProcess.
    const SYNCHRONIZE_ACCESS: u32 = 0x0010_0000;

    unsafe {
        let handle = OpenProcess(SYNCHRONIZE_ACCESS, 0, pid);
        if !handle.is_null() {
            WaitForSingleObject(handle, 8000);
            CloseHandle(handle);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("{}", kite_launcher::version_line());
        return;
    }
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{}", help_text());
        return;
    }

    // Test harness mode: no single-instance guard, no tray icon, no silent
    // update check, and the global hotkey stays off unless KITE_TEST_HOTKEY
    // opts in — so an automated run never interferes with a real Kite instance.
    let test_mode = std::env::var_os("KITE_TEST_MODE").is_some();
    let no_hotkey = args.iter().any(|a| a == "--no-hotkey");
    let no_tray = test_mode || args.iter().any(|a| a == "--no-tray");
    let start_hidden = args.iter().any(|a| a == "--hidden" || a == "--tray");

    // Restart helper: wait for the old process to exit so the single-instance
    // mutex is free by the time we try to acquire it.
    if let Some(pid) = args
        .iter()
        .skip_while(|a| !a.starts_with(WAIT_PID_ARG))
        .find_map(|arg| arg.strip_prefix(WAIT_PID_ARG)?.parse::<u32>().ok())
    {
        wait_for_process_exit(pid);
    }

    // Single instance: a second launch signals the named show event and exits;
    // the running instance toggles its main window.
    let _instance = if test_mode {
        None
    } else {
        match sys::acquire_single_instance() {
            Some(handle) => Some(handle),
            None => {
                eprintln!("[kite] 已有实例在运行，已请求其显示窗口。");
                return;
            }
        }
    };

    // Shell icons through SHGetFileInfoW are happier with COM initialized.
    unsafe {
        use windows_sys::Win32::System::Com::{
            COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx,
        };
        let _ = CoInitializeEx(
            std::ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
    }

    // Release builds run without a console, so keep panic reports on disk.
    {
        let log_path = kite_core::usage::config_dir().join("panic.log");
        std::panic::set_hook(Box::new(move |info| {
            let payload = info
                .payload()
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
                .unwrap_or("unknown panic");
            let location = info
                .location()
                .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                .unwrap_or_else(|| "unknown location".to_string());
            let thread = std::thread::current();
            let report = format!(
                "[{}] thread '{}' panicked at {location}:\n{payload}\n\n",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0),
                thread.name().unwrap_or("unnamed")
            );
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&log_path)
            {
                use std::io::Write;
                let _ = file.write_all(report.as_bytes());
            }
        }));
    }

    // Global hotkey. Registered before the window exists so a conflict is
    // surfaced inside the UI. A platform conflict does not abort the app.
    let (hk_tx, hk_rx) = async_channel::unbounded::<()>();
    hotkey::init(hk_tx);
    let hotkey_enabled = !no_hotkey && (!test_mode || std::env::var_os("KITE_TEST_HOTKEY").is_some());
    hotkey::set_enabled(hotkey_enabled);
    let hotkey_error = if hotkey_enabled {
        let configured = AppSettings::load().hotkey;
        hotkey::register_config(&configured).err()
    } else {
        None
    };
    if let Some(error) = &hotkey_error {
        eprintln!("[kite] 热键注册失败: {error}");
    }

    // Tray icon (left click shows, right click: show / settings / quit).
    let (tray_tx, tray_rx) = async_channel::unbounded::<tray::TrayCommand>();
    let (tray_icon, tray_error) = if no_tray {
        (None, None)
    } else {
        match tray::spawn(tray_tx) {
            Ok(icon) => (Some(icon), None),
            Err(error) => {
                eprintln!("[kite] 托盘图标不可用: {error}");
                (None, Some(error))
            }
        }
    };

    let (tx, rx) = channel::<AppMsg>();
    let app = LauncherApp::new(
        tx,
        rx,
        !start_hidden,
        hotkey_enabled,
        test_mode,
        Some(hk_rx),
        Some(tray_rx),
        tray_icon,
        tray_error,
        hotkey_error,
    );

    let (light, dark) = theme::themes();
    let shared = Options::new("Kite")
        .themes(light, dark)
        .appearance(app.appearance())
        .locale(Locale::zh_cn());

    let _ = Duration::from_secs(0);
    if let Err(err) = cpui::run_in_background(shared, app) {
        eprintln!("kite: {err}");
    }
}
