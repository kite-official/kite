//! System tray icon running on its own Win32 message loop thread.
//!
//! Left click shows the launcher; right click opens a small menu with
//! show / settings / quit. Commands are forwarded to the CPUI event loop
//! through an `async_channel`.

use std::sync::mpsc;
use std::thread::JoinHandle;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GWLP_USERDATA, GetCursorPos, GetMessageW, GetWindowLongPtrW, IDI_APPLICATION,
    LoadIconW, MF_SEPARATOR, MF_STRING, MSG, PostMessageW, PostQuitMessage, RegisterClassExW,
    SetForegroundWindow, SetWindowLongPtrW, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu,
    TranslateMessage, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_LBUTTONDBLCLK, WM_LBUTTONUP,
    WM_NULL, WM_RBUTTONUP, WNDCLASSEXW,
};

#[derive(Clone, Copy, Debug)]
pub enum TrayCommand {
    Show,
    Settings,
    Quit,
}

const TRAY_UID: u32 = 1;
const TRAY_CALLBACK: u32 = WM_APP + 1;
const CMD_SHOW: u32 = 1;
const CMD_SETTINGS: u32 = 2;
const CMD_QUIT: u32 = 3;

pub struct TrayIcon {
    hwnd: isize,
    join: Option<JoinHandle<()>>,
}

// The raw HWND is only used with thread-safe Win32 message APIs.
unsafe impl Send for TrayIcon {}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        if self.hwnd != 0 {
            unsafe {
                PostMessageW(self.hwnd as HWND, WM_CLOSE, 0, 0);
            }
        }
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

struct TrayState {
    tx: async_channel::Sender<TrayCommand>,
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Spawn the tray thread and wait until the icon has been added.
pub fn spawn(tx: async_channel::Sender<TrayCommand>) -> Result<TrayIcon, String> {
    let (ready_tx, ready_rx) = mpsc::channel::<Result<isize, String>>();
    let join = std::thread::Builder::new()
        .name("kite-tray".into())
        .spawn(move || tray_thread(tx, ready_tx))
        .map_err(|error| format!("无法启动托盘线程：{error}"))?;
    match ready_rx.recv_timeout(std::time::Duration::from_secs(3)) {
        Ok(Ok(hwnd)) => Ok(TrayIcon {
            hwnd,
            join: Some(join),
        }),
        Ok(Err(error)) => {
            let _ = join.join();
            Err(error)
        }
        Err(_) => Err("托盘图标初始化超时".into()),
    }
}

fn tray_thread(
    tx: async_channel::Sender<TrayCommand>,
    ready_tx: mpsc::Sender<Result<isize, String>>,
) {
    unsafe {
        let hinstance = GetModuleHandleW(std::ptr::null());
        let class_name = wide("KiteTrayIconWindow");
        let window_name = wide("KiteTray");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(tray_wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: std::ptr::null_mut(),
        };
        RegisterClassExW(&wc);

        let state = Box::into_raw(Box::new(TrayState { tx }));
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            window_name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            drop(Box::from_raw(state));
            let _ = ready_tx.send(Err("无法创建托盘消息窗口".into()));
            return;
        }
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize);

        let mut nid = NOTIFYICONDATAW::default();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = TRAY_UID;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = TRAY_CALLBACK;
        let icon = crate::icons::app_icon();
        nid.hIcon = if icon.is_null() {
            LoadIconW(std::ptr::null_mut(), IDI_APPLICATION)
        } else {
            icon
        };
        let tip: Vec<u16> = "Kite — Alt + Space 呼出".encode_utf16().collect();
        for (slot, code) in nid.szTip.iter_mut().take(127).zip(tip) {
            *slot = code;
        }
        if Shell_NotifyIconW(NIM_ADD, &nid) == 0 {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            DestroyWindow(hwnd);
            drop(Box::from_raw(state));
            let _ = ready_tx.send(Err("添加托盘图标失败".into()));
            return;
        }
        let _ = ready_tx.send(Ok(hwnd as isize));

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        drop(Box::from_raw(state));
    }
}

unsafe fn send_command(hwnd: HWND, command: TrayCommand) {
    unsafe {
        let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TrayState;
        if !state.is_null() {
            // `Sender::send` is an async future in async_channel; for the
            // unbounded channel `try_send` is the synchronous equivalent and
            // actually enqueues the command without awaiting.
            let _ = (*state).tx.try_send(command);
        }
    }
}

unsafe fn remove_icon(hwnd: HWND) {
    unsafe {
        let mut nid = NOTIFYICONDATAW::default();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = TRAY_UID;
        Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

unsafe fn show_menu(hwnd: HWND) {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let show_text = wide("显示 Kite");
        let settings_text = wide("设置");
        let quit_text = wide("退出 Kite");
        AppendMenuW(menu, MF_STRING, CMD_SHOW as usize, show_text.as_ptr());
        AppendMenuW(menu, MF_STRING, CMD_SETTINGS as usize, settings_text.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(menu, MF_STRING, CMD_QUIT as usize, quit_text.as_ptr());

        let mut pt = POINT::default();
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        let selected = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            0,
            hwnd,
            std::ptr::null(),
        ) as u32;
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);

        match selected {
            CMD_SHOW => send_command(hwnd, TrayCommand::Show),
            CMD_SETTINGS => send_command(hwnd, TrayCommand::Settings),
            CMD_QUIT => send_command(hwnd, TrayCommand::Quit),
            _ => {}
        }
    }
}

unsafe extern "system" fn tray_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        TRAY_CALLBACK => {
            let event = (lparam & 0xFFFF) as u32;
            match event {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => unsafe { send_command(hwnd, TrayCommand::Show) },
                WM_RBUTTONUP | WM_CONTEXTMENU => unsafe { show_menu(hwnd) },
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            unsafe {
                remove_icon(hwnd);
                DestroyWindow(hwnd);
            }
            0
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
