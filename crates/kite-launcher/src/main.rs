#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Kite — a fast, native launcher for Windows built with Rust and GPUI.
//!
//! Press Alt + Space anywhere to summon the panel; type to search installed
//! applications, system settings and bundled commands; type an extension
//! keyword (for example `mon` or `timer`) and press Enter to open a native
//! GPUI view loaded from a DLL. Ctrl + D detaches an open extension into its
//! own always-on-top-capable window.

mod actions;
mod assets;
mod detached;
mod hitkit;
mod hotkey;
mod icons;
mod input_element;
mod launcher;
mod market;
mod plugins;
mod settings;
mod theme;
mod tray;
mod update;

use assets::Assets;
use kite_sdk::gpui::{
    App, AppContext, Bounds, KeyBinding, TitlebarOptions, WindowBackgroundAppearance, WindowBounds,
    WindowKind, WindowOptions, point, px, size,
};
use launcher::{Launcher, WIN_H_COMPACT, WIN_W};
use std::cell::RefCell;
use std::process::Command;
use std::rc::Rc;

/// Argument passed to the freshly spawned instance so it waits for this
/// process to release the single-instance mutex before starting.
const WAIT_PID_ARG: &str = "--wait-pid=";

/// A single running instance is enforced with a named mutex so repeated
/// launches do not spawn a second tray-less process.
fn acquire_single_instance() -> bool {
    use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows_sys::Win32::System::Threading::CreateMutexW;

    let name: Vec<u16> = "Local\\KiteLauncher.SingleInstance.v1\0".encode_utf16().collect();
    unsafe {
        let handle = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if handle.is_null() {
            return true;
        }
        GetLastError() != ERROR_ALREADY_EXISTS
    }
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

/// Spawn a fresh copy of the running launcher (without `--hidden`, so the
/// window is shown) and let the caller quit this process.
pub(crate) fn relaunch() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|error| format!("无法获取程序路径：{error}"))?;
    Command::new(&exe)
        .arg(format!("{WAIT_PID_ARG}{}", std::process::id()))
        .spawn()
        .map_err(|error| format!("无法启动新实例：{error}"))?;
    Ok(())
}

fn register_key_bindings(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", actions::Up, None),
        KeyBinding::new("down", actions::Down, None),
        KeyBinding::new("enter", actions::Activate, None),
        KeyBinding::new("escape", actions::Dismiss, None),
        KeyBinding::new("backspace", actions::Backspace, None),
        KeyBinding::new("delete", actions::Delete, None),
        KeyBinding::new("left", actions::Left, None),
        KeyBinding::new("right", actions::Right, None),
        KeyBinding::new("shift-left", actions::SelectLeft, None),
        KeyBinding::new("shift-right", actions::SelectRight, None),
        KeyBinding::new("home", actions::Home, None),
        KeyBinding::new("end", actions::End, None),
        KeyBinding::new("ctrl-a", actions::SelectAll, None),
        KeyBinding::new("ctrl-v", actions::Paste, None),
        KeyBinding::new("ctrl-c", actions::Copy, None),
        KeyBinding::new("ctrl-x", actions::Cut, None),
        KeyBinding::new("ctrl-d", actions::Detach, None),
    ]);
}

fn main() {
    // Test harness mode: no single-instance guard, no global hotkey and no
    // tray icon, so an automated run never interferes with a Kite instance
    // the user is already running.
    let test_mode = std::env::var_os("KITE_TEST_MODE").is_some();

    // Restart helper: wait for the old process to exit so the single-instance
    // mutex is free by the time we try to acquire it.
    if let Some(pid) = std::env::args().skip(1).find_map(|arg| {
        arg.strip_prefix(WAIT_PID_ARG)
            .and_then(|value| value.parse::<u32>().ok())
    }) {
        wait_for_process_exit(pid);
    }

    if !test_mode && !acquire_single_instance() {
        eprintln!("[kite] 已有实例在运行，退出。");
        return;
    }

    // Started by the autostart entry: live in the tray without popping up.
    let start_hidden = std::env::args().any(|arg| arg == "--hidden" || arg == "--tray");

    // Register the global hotkey before creating any window so a conflict is
    // surfaced inside the UI rather than silently ignored. Test mode keeps
    // the hotkey off unless KITE_TEST_HOTKEY opts in (with an isolated
    // settings file holding a dedicated combination), so a test can drive the
    // real summon toggle via the hotkey message loop.
    let (hotkey_tx, hotkey_rx) = async_channel::unbounded::<()>();
    hotkey::init(hotkey_tx);
    let hotkey_enabled = !test_mode || std::env::var_os("KITE_TEST_HOTKEY").is_some();
    hotkey::set_enabled(hotkey_enabled);
    let hotkey_error = if hotkey_enabled {
        let configured = settings::AppSettings::load().hotkey;
        hotkey::register_config(&configured).err()
    } else {
        None
    };
    if let Some(error) = &hotkey_error {
        eprintln!("[kite] 热键注册失败: {error}");
    }

    let (tray_tx, tray_rx) = async_channel::unbounded::<tray::TrayCommand>();
    let (mut tray_icon, tray_error) = if test_mode {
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

    gpui_platform::application()
        .with_assets(Assets)
        .run(move |cx| {
            register_key_bindings(cx);

            let window_slot: Rc<RefCell<Option<kite_sdk::gpui::AnyWindowHandle>>> =
                Rc::new(RefCell::new(None));

            let bounds = cx
                .primary_display()
                .map(|display| {
                    // Start centered on the work area; every later summon
                    // re-centers on the monitor under the cursor.
                    let visible = display.visible_bounds();
                    let x = visible.origin.x + (visible.size.width - px(WIN_W)) / 2.0;
                    let y = visible.origin.y + (visible.size.height - px(WIN_H_COMPACT)) / 2.0;
                    Bounds::new(point(x, y), size(px(WIN_W), px(WIN_H_COMPACT)))
                })
                .unwrap_or_else(|| {
                    Bounds::new(point(px(240.0), px(92.0)), size(px(WIN_W), px(WIN_H_COMPACT)))
                });

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Kite".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                kind: WindowKind::PopUp,
                focus: true,
                show: true,
                is_resizable: true,
                is_minimizable: true,
                is_movable: true,
                window_background: WindowBackgroundAppearance::Transparent,
                window_min_size: Some(size(px(480.), px(360.))),
                ..Default::default()
            };

            let slot_for_window = window_slot.clone();
            let hotkey_rx_for_window = hotkey_rx.clone();
            let hotkey_error_for_window = hotkey_error.clone();
            let tray_rx_for_window = tray_rx.clone();
            let tray_error_for_window = tray_error.clone();
            let opening = cx.open_window(options, move |window, cx| {
                *slot_for_window.borrow_mut() = Some(window.window_handle());
                let slot = slot_for_window.clone();
                let rx = hotkey_rx_for_window.clone();
                let error = hotkey_error_for_window.clone();
                let tray_rx = tray_rx_for_window.clone();
                let tray_error = tray_error_for_window.clone();
                cx.new(|cx| {
                    Launcher::new(
                        cx,
                        slot,
                        rx,
                        error,
                        tray_rx,
                        tray_icon.take(),
                        tray_error,
                        start_hidden,
                    )
                })
            });

            cx.spawn(async move |cx| {
                if let Err(error) = opening.await {
                    eprintln!("[kite] 无法创建窗口: {error}");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();

            if !start_hidden {
                cx.activate(true);
            }
        });
}
