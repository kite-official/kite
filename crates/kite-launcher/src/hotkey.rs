//! System-wide Alt + Space hotkey implemented with the Win32 `RegisterHotKey`
//! API on a dedicated message-loop thread.
//!
//! GPUI itself has no global-hotkey abstraction; the hotkey thread simply
//! pushes an event into an async channel consumed by the UI's foreground task.

use std::sync::mpsc;
use std::time::Duration;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey, VK_SPACE};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};

const HOTKEY_ID: i32 = 0x4B49; // "KI"

/// Register Alt + Space and forward each press to `tx`.
/// Returns an error string when the combination is already taken.
pub fn spawn_alt_space_hotkey(tx: async_channel::Sender<()>) -> Result<(), String> {
    let (ready_tx, ready_rx) = mpsc::channel::<bool>();
    std::thread::Builder::new()
        .name("kite-hotkey".into())
        .spawn(move || unsafe {
            let registered = RegisterHotKey(
                std::ptr::null_mut(),
                HOTKEY_ID,
                (MOD_ALT | MOD_NOREPEAT) as u32,
                VK_SPACE as u32,
            );
            let _ = ready_tx.send(registered != 0);
            if registered == 0 {
                return;
            }

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                if msg.message == WM_HOTKEY && msg.wParam as i32 == HOTKEY_ID {
                    let _ = tx.send_blocking(());
                }
            }
            UnregisterHotKey(std::ptr::null_mut(), HOTKEY_ID);
        })
        .map_err(|err| format!("无法创建热键线程: {err}"))?;

    match ready_rx.recv_timeout(Duration::from_secs(2)) {
        Ok(true) => Ok(()),
        Ok(false) => Err("Alt + Space 已被其他程序占用".to_string()),
        Err(_) => Err("注册 Alt + Space 热键超时".to_string()),
    }
}
