//! Win32 integration that sits beside CPUI: the single-instance mutex plus the
//! named auto-reset event a second launch uses to wake the running instance.
//!
//! The global hotkey lives in [`crate::hotkey`], the tray icon in
//! [`crate::tray`] and shell icon extraction in [`crate::icons`].

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr::null;
use std::sync::mpsc::Sender;
use std::thread;

use cpui::Waker;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, OpenEventW, SetEvent, WaitForSingleObject,
};

use crate::launcher::AppMsg;

/// Named mutex kept by the primary instance (same name as the GPUI build so
/// old and new versions still recognise each other during an upgrade).
pub const MUTEX_NAME: &str = "Local\\KiteLauncher.SingleInstance.v1";
/// Named auto-reset event signalled by a second launch to wake this instance.
pub const EVENT_NAME: &str = "Local\\KiteLauncher.Show.v1";

const SYNCHRONIZE: u32 = 0x0010_0000;

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

/// Optional isolation suffix for the mutex/event names (`KITE_INSTANCE_SUFFIX`),
/// used by automated tests so they never touch a real running Kite instance.
fn instance_suffix() -> String {
    std::env::var("KITE_INSTANCE_SUFFIX")
        .ok()
        .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
        .map(|s| format!("-{s}"))
        .unwrap_or_default()
}

/// The wide mutex and show-event names in effect for this process.
pub fn instance_names() -> (Vec<u16>, Vec<u16>) {
    let suffix = instance_suffix();
    (
        wide(format!("{MUTEX_NAME}{suffix}")),
        wide(format!("{EVENT_NAME}{suffix}")),
    )
}

/// Acquires the single-instance mutex. If another Kite is already running,
/// signals its show event and returns `None`. The returned handle is kept for
/// the lifetime of the process.
pub fn acquire_single_instance() -> Option<HANDLE> {
    let (name, ev_name) = instance_names();
    unsafe {
        let handle = CreateMutexW(null(), 0, name.as_ptr());
        let err = GetLastError();
        if err == ERROR_ALREADY_EXISTS {
            if !handle.is_null() {
                CloseHandle(handle);
            }
            let ev = OpenEventW(EVENT_MODIFY_STATE, 0, ev_name.as_ptr());
            if !ev.is_null() {
                SetEvent(ev);
                CloseHandle(ev);
            }
            return None;
        }
        // The auto-reset event lets a second launch ask this instance to show
        // itself. Intentionally kept open for the process lifetime.
        let ev = CreateEventW(null(), 0, 0, ev_name.as_ptr());
        if !ev.is_null() {
            // Leaked on purpose: a second launch can signal it until we exit.
        }
        Some(handle)
    }
}

/// Spawns the listener thread that waits on the show event and posts
/// [`AppMsg::Toggle`] to the CPUI app. Sleeps in the kernel while idle.
pub fn spawn_show_listener(tx: Sender<AppMsg>, waker: Waker) {
    let (_, ev_name) = instance_names();
    thread::Builder::new()
        .name("kite-second-instance".into())
        .spawn(move || unsafe {
            let ev = OpenEventW(SYNCHRONIZE | EVENT_MODIFY_STATE, 0, ev_name.as_ptr());
            if ev.is_null() {
                return;
            }
            loop {
                if WaitForSingleObject(ev, u32::MAX) == WAIT_OBJECT_0 {
                    let _ = tx.send(AppMsg::Toggle);
                    waker.wake();
                }
            }
        })
        .ok();
}
