//! Small Win32 helpers that GPUI does not expose on Windows:
//! borderless edge resizing, caption dragging, topmost toggling and the
//! embedded application icon used for the tray / taskbar.

use kite_sdk::gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicIsize, Ordering};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, ClientToScreen, CreateBitmap, CreateCompatibleDC,
    CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetMonitorInfoW, HGDIOBJ, HMONITOR,
    MONITORINFO, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint,
    MonitorFromWindow, ScreenToClient,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DefWindowProcW, DestroyIcon, GetClientRect,
    GetCursorPos, GetWindowLongPtrW, GetWindowRect, GWL_EXSTYLE, GWL_STYLE, GWLP_WNDPROC, HTBOTTOM,
    HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT,
    HWND_NOTOPMOST, HWND_TOPMOST, ICON_BIG, ICON_SMALL, ICONINFO, MINMAXINFO, SPI_SETWORKAREA,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOWNA,
    SendMessageW, SetWindowLongPtrW, SetWindowPos, ShowWindowAsync, WM_GETMINMAXINFO,
    WM_NCCALCSIZE, WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_SETICON,
    WM_SETTINGCHANGE, WNDPROC, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_MAXIMIZE,
    WS_THICKFRAME,
};

const MIN_W: f32 = 480.;
const MIN_H: f32 = 360.;
/// Logical height of the borderless caption strip at the very top of each
/// window. Every view keeps its top padding free of interactive controls, so
/// this strip can be a native `HTCAPTION` drag region even where the rest of
/// the header is covered by text fields or buttons. The detached window's
/// top-bar buttons start 8px below the edge.
const MAIN_TOP_DRAG_STRIP: f32 = 12.;
const DETACHED_TOP_DRAG_STRIP: f32 = 8.;

static OLD_PROC: AtomicIsize = AtomicIsize::new(0);
/// Per-window logical height of the caption strip handled directly in our
/// window procedure (see [`hit_test_caption_strip`]).
static TOP_DRAG_STRIPS: Mutex<Vec<(isize, f32)>> = Mutex::new(Vec::new());

fn set_top_drag_strip(hwnd: HWND, logical_height: f32) {
    let mut strips = TOP_DRAG_STRIPS.lock().unwrap();
    if let Some(entry) = strips.iter_mut().find(|(h, _)| *h == hwnd as isize) {
        entry.1 = logical_height;
    } else {
        strips.push((hwnd as isize, logical_height));
    }
}

fn top_drag_strip(hwnd: HWND) -> f32 {
    TOP_DRAG_STRIPS
        .lock()
        .unwrap()
        .iter()
        .find(|(h, _)| *h == hwnd as isize)
        .map(|(_, height)| *height)
        .unwrap_or(0.)
}

pub fn hwnd_of(window: &Window) -> Option<HWND> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get() as HWND),
        _ => None,
    }
}

/// Install the custom frame handling on a GPUI window: a thin `WS_THICKFRAME`
/// (so the system performs edge sizing) paired with a zero-inset
/// `WM_NCCALCSIZE` (so the whole window remains client area and GPUI's
/// layout / coordinate mapping stays untouched).
pub fn prepare_window(window: &Window, detached: bool) {
    let Some(hwnd) = hwnd_of(window) else {
        return;
    };
    set_top_drag_strip(
        hwnd,
        if detached {
            DETACHED_TOP_DRAG_STRIP
        } else {
            MAIN_TOP_DRAG_STRIP
        },
    );
    unsafe {
        // GPUI sizes the outer window rect as "requested client size + OS
        // frame border" while the title bar is hidden. Capture the real
        // client size before our zero-inset WM_NCCALCSIZE takes over, so we
        // can shrink the window rect back down to exactly the client area
        // GPUI asked for (otherwise the window ends up a few pixels larger).
        let mut window_rc = RECT::default();
        let mut client_rc = RECT::default();
        let has_rects =
            GetWindowRect(hwnd, &mut window_rc) != 0 && GetClientRect(hwnd, &mut client_rc) != 0;
        let client_size = (
            (client_rc.right - client_rc.left).max(0),
            (client_rc.bottom - client_rc.top).max(0),
        );
        let mut client_origin = POINT { x: 0, y: 0 };
        if has_rects && client_size.0 > 0 && client_size.1 > 0 {
            ClientToScreen(hwnd, &mut client_origin);
        }

        let our_proc = kite_wndproc as *const () as usize as isize;
        let current = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
        if current != our_proc {
            let previous = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, our_proc);
            if previous != 0 {
                OLD_PROC.store(previous, Ordering::SeqCst);
                let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
                if (style & WS_THICKFRAME as isize) == 0 {
                    SetWindowLongPtrW(hwnd, GWL_STYLE, style | WS_THICKFRAME as isize);
                }
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );

                if has_rects && client_size.0 > 0 && client_size.1 > 0 {
                    let outer_w = window_rc.right - window_rc.left;
                    let outer_h = window_rc.bottom - window_rc.top;
                    if outer_w != client_size.0 || outer_h != client_size.1 {
                        SetWindowPos(
                            hwnd,
                            std::ptr::null_mut(),
                            client_origin.x,
                            client_origin.y,
                            client_size.0,
                            client_size.1,
                            SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                }

                // GPUI caches the difference between window rect and client
                // rect at creation time and adds it back on every `resize`.
                // With our zero-inset WM_NCCALCSIZE that cached border offset
                // must be zero, otherwise GPUI-requested resizes would grow
                // the window again. A settings-change message makes GPUI
                // re-measure it.
                SendMessageW(hwnd, WM_SETTINGCHANGE, SPI_SETWORKAREA as WPARAM, 0);
            }
        }

        let icon = app_icon();
        if !icon.is_null() {
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as WPARAM, icon as LPARAM);
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL as WPARAM, icon as LPARAM);
        }

        if detached {
            // PopUp windows are tool windows pinned to the topmost band. A
            // detached extension behaves like a regular application window:
            // taskbar entry, normal z-order, individually pinnable.
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let updated = (ex & !(WS_EX_TOOLWINDOW as isize)) | WS_EX_APPWINDOW as isize;
            if updated != ex {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, updated);
            }
            SetWindowPos(
                hwnd,
                HWND_NOTOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
}

/// Hide the launcher window completely (`SW_HIDE`). Used for "close to tray"
/// and for putting the launcher away: unlike minimizing, a hidden tool window
/// never leaves an iconic frame behind and comes back at its exact size.
pub fn hide_window(window: &Window) {
    if let Some(hwnd) = hwnd_of(window) {
        unsafe {
            ShowWindowAsync(hwnd, SW_HIDE);
        }
    }
}

/// Show a window hidden with [`hide_window`] without stealing activation;
/// the caller follows up with GPUI's `activate_window`.
pub fn show_window(window: &Window) {
    if let Some(hwnd) = hwnd_of(window) {
        unsafe {
            ShowWindowAsync(hwnd, SW_SHOWNA);
        }
    }
}

/// Center the window on the work area of the monitor under the cursor.
///
/// `expected_height` is the logical (DPI independent) height the window will
/// have once the launcher re-renders: GPUI applies `Window::resize`
/// asynchronously and keeps the current origin, so centering on the *current*
/// height would leave the window off-centre after it shrinks back to the
/// compact search size.
pub fn center_on_cursor_monitor(window: &Window, expected_height: f32) {
    let Some(hwnd) = hwnd_of(window) else {
        return;
    };
    unsafe {
        let mut window_rc = RECT::default();
        if GetWindowRect(hwnd, &mut window_rc) == 0 {
            return;
        }
        let width = window_rc.right - window_rc.left;
        let dpi = GetDpiForWindow(hwnd);
        let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        let height = (expected_height * scale).round() as i32;

        let mut cursor = POINT { x: 0, y: 0 };
        let monitor: HMONITOR = if GetCursorPos(&mut cursor) != 0 {
            MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST)
        } else {
            MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY)
        };
        if monitor.is_null() {
            return;
        }
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return;
        }
        let work = info.rcWork;
        let x = work.left + ((work.right - work.left) - width) / 2;
        let y = work.top + ((work.bottom - work.top) - height) / 2;
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

/// Switch a window between the launcher-panel style (a tool window pinned to
/// the topmost band with no taskbar entry) and a regular standalone
/// application window (taskbar entry, normal z-order), matching the style a
/// detached extension window gets from [`prepare_window`].
///
/// Used when the settings page is opened: it turns the launcher window into
/// an independent window that stays visible while the user switches to other
/// applications (for example to drag an extension file in from Explorer).
pub fn set_standalone_window(window: &Window, standalone: bool) {
    let Some(hwnd) = hwnd_of(window) else {
        return;
    };
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let updated = if standalone {
            (ex & !(WS_EX_TOOLWINDOW as isize)) | WS_EX_APPWINDOW as isize
        } else {
            (ex & !(WS_EX_APPWINDOW as isize)) | WS_EX_TOOLWINDOW as isize
        };
        if updated != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, updated);
        }
        SetWindowPos(
            hwnd,
            if standalone {
                HWND_NOTOPMOST
            } else {
                HWND_TOPMOST
            },
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

pub fn set_topmost(window: &Window, pinned: bool) {
    let Some(hwnd) = hwnd_of(window) else {
        return;
    };
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let is_topmost = (ex & WS_EX_TOPMOST as isize) != 0;
        if is_topmost != pinned {
            SetWindowPos(
                hwnd,
                if pinned { HWND_TOPMOST } else { HWND_NOTOPMOST },
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

#[allow(dead_code)]
pub fn is_topmost(window: &Window) -> bool {
    let Some(hwnd) = hwnd_of(window) else {
        return false;
    };
    unsafe { (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST as isize) != 0 }
}

unsafe extern "system" fn kite_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCCALCSIZE => {
            // Maximized: let the original procedure compute the work-area
            // clamps so the window does not cover the taskbar.
            let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) };
            if (style & WS_MAXIMIZE as isize) == 0 {
                // Client area == full window rect: no OS frame insets, GPUI's
                // window bounds and the visible rounded card line up exactly.
                return 0;
            }
        }
        WM_NCHITTEST => {
            if let Some(hit) = unsafe { hit_test_border(hwnd, lparam) } {
                return hit as LRESULT;
            }
            if let Some(hit) = unsafe { hit_test_caption_strip(hwnd, lparam) } {
                return hit as LRESULT;
            }
        }
        WM_GETMINMAXINFO => {
            unsafe {
                let info = lparam as *mut MINMAXINFO;
                if !info.is_null() {
                    let dpi = GetDpiForWindow(hwnd) as f32;
                    let scale = dpi / 96.0;
                    (*info).ptMinTrackSize.x = (MIN_W * scale) as i32;
                    (*info).ptMinTrackSize.y = (MIN_H * scale) as i32;
                }
            }
            return 0;
        }
        WM_NCLBUTTONDBLCLK if wparam as u32 == HTCAPTION as u32 => {
            // GPUI's custom title bar regions (WindowControlArea::Drag) and our
            // caption strip give the system `HTCAPTION`. The default handler
            // would maximize the window on a double click, which makes no sense
            // for a compact launcher / detached panel. Treat it as the start of
            // another caption drag instead.
            unsafe {
                windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
                return DefWindowProcW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as WPARAM, lparam);
            }
        }
        _ => {}
    }

    let old = OLD_PROC.load(Ordering::SeqCst);
    if old == 0 {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let proc: WNDPROC = unsafe { std::mem::transmute::<isize, WNDPROC>(old) };
    match proc {
        Some(proc) => unsafe { proc(hwnd, msg, wparam, lparam) },
        None => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Return an `HT*` resize hit code when the cursor is within a thin border of
/// the window's client area.
unsafe fn hit_test_border(hwnd: HWND, lparam: LPARAM) -> Option<u32> {
    unsafe {
        let x = (lparam & 0xFFFF) as i16 as i32;
        let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
        let mut pt = POINT { x, y };
        if ScreenToClient(hwnd, &mut pt) == 0 {
            return None;
        }
        let mut rc = RECT::default();
        if GetClientRect(hwnd, &mut rc) == 0 {
            return None;
        }
        let dpi = GetDpiForWindow(hwnd) as i32;
        let border = ((6 * dpi) / 96).max(4);
        let left = pt.x < border;
        let right = pt.x >= rc.right - border;
        let top = pt.y < border;
        let bottom = pt.y >= rc.bottom - border;
        if !(left || right || top || bottom) {
            return None;
        }
        Some(match (left, right, top, bottom) {
            (true, _, true, _) => HTTOPLEFT,
            (_, true, true, _) => HTTOPRIGHT,
            (true, _, _, true) => HTBOTTOMLEFT,
            (_, true, _, true) => HTBOTTOMRIGHT,
            (true, ..) => HTLEFT,
            (_, true, ..) => HTRIGHT,
            (_, _, true, _) => HTTOP,
            (_, _, _, true) => HTBOTTOM,
            _ => return None,
        })
    }
}

/// Return `HTCAPTION` for the borderless caption strip at the top of the
/// window (between the resize border and the header's first interactive
/// control). Outside of the top strip the caption comes from GPUI's
/// `WindowControlArea::Drag` hitboxes instead; this strip only exists because
/// GPUI's own hit test gives the top ~8px to resizing and because a directly
/// computed `HTCAPTION` never depends on the stale mouse hit-test.
unsafe fn hit_test_caption_strip(hwnd: HWND, lparam: LPARAM) -> Option<u32> {
    unsafe {
        let strip = top_drag_strip(hwnd);
        if strip <= 0. {
            return None;
        }
        let x = (lparam & 0xFFFF) as i16 as i32;
        let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
        let mut pt = POINT { x, y };
        if ScreenToClient(hwnd, &mut pt) == 0 {
            return None;
        }
        let mut rc = RECT::default();
        if GetClientRect(hwnd, &mut rc) == 0 {
            return None;
        }
        let dpi = GetDpiForWindow(hwnd) as i32;
        let scale = dpi as f32 / 96.;
        let border = ((6 * dpi) / 96).max(4);
        let strip_px = (strip * scale).round() as i32;
        if pt.x < border || pt.x >= rc.right - border || pt.y < border || pt.y >= strip_px {
            return None;
        }
        Some(HTCAPTION)
    }
}

/// Application icon decoded from the embedded PNG, shared by the tray icon
/// and native window icons.
pub fn app_icon() -> windows_sys::Win32::UI::WindowsAndMessaging::HICON {
    use std::sync::OnceLock;
    static ICON: OnceLock<isize> = OnceLock::new();
    let handle = *ICON.get_or_init(|| {
        let bytes = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/icon.png"));
        create_icon_from_png(bytes) as isize
    });
    handle as windows_sys::Win32::UI::WindowsAndMessaging::HICON
}

#[allow(dead_code)]
pub fn destroy_app_icon() {
    let handle = app_icon();
    if !handle.is_null() {
        unsafe {
            DestroyIcon(handle);
        }
    }
}

fn create_icon_from_png(bytes: &[u8]) -> windows_sys::Win32::UI::WindowsAndMessaging::HICON {
    let Ok(image) = image::load_from_memory_with_format(bytes, image::ImageFormat::Png) else {
        return std::ptr::null_mut();
    };
    let rgba = image.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return std::ptr::null_mut();
    }
    unsafe {
        let hdc = CreateCompatibleDC(std::ptr::null_mut());
        if hdc.is_null() {
            return std::ptr::null_mut();
        }
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w as i32;
        bi.bmiHeader.biHeight = -(h as i32);
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut c_void = std::ptr::null_mut();
        let color = CreateDIBSection(
            hdc,
            &bi,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        if color.is_null() || bits.is_null() {
            DeleteDC(hdc);
            return std::ptr::null_mut();
        }
        let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
        for (index, pixel) in rgba.pixels().enumerate() {
            let [r, g, b, a] = pixel.0;
            let offset = index * 4;
            dst[offset] = b;
            dst[offset + 1] = g;
            dst[offset + 2] = r;
            dst[offset + 3] = a;
        }
        let mask = CreateBitmap(w as i32, h as i32, 1, 1, std::ptr::null());
        let info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&info);
        DeleteObject(color as HGDIOBJ);
        DeleteObject(mask as HGDIOBJ);
        DeleteDC(hdc);
        icon
    }
}
