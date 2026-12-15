//! Real application icons extracted from the Windows shell.
//!
//! Start Menu `.lnk` shortcuts and `shell:AppsFolder` entries are resolved to
//! their `HICON`, converted to PNG bytes and cached as GPUI images. Loading is
//! lazy (only the rows actually rendered are inspected) and cached per key.

use kite_core::search::{Action, SearchItem};
use kite_sdk::gpui::{Image, ImageFormat};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::Arc;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, HGDIOBJ,
};
use windows_sys::Win32::System::Com::{CoTaskMemFree, CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::UI::Shell::Common::ITEMIDLIST;
use windows_sys::Win32::UI::Shell::{
    SHGetFileInfoW, SHParseDisplayName, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_PIDL,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

pub struct AppIcons {
    cache: HashMap<String, Option<Arc<Image>>>,
    next_id: u64,
}

impl AppIcons {
    pub fn new() -> Self {
        Self {
            cache: HashMap::new(),
            next_id: 0,
        }
    }

    /// Returns the real icon for app entries, or `None` for other items / when
    /// extraction fails (the tinted glyph tile is used as fallback).
    pub fn get(&mut self, item: &SearchItem) -> Option<Arc<Image>> {
        let (key, kind) = match &item.action {
            Action::LaunchShortcut(path) => (format!("lnk:{}", path.to_lowercase()), IconKind::Shortcut(path)),
            Action::LaunchAppId(app_id) => (format!("uwp:{}", app_id.to_lowercase()), IconKind::AppId(app_id)),
            _ => return None,
        };
        if let Some(cached) = self.cache.get(&key) {
            return cached.clone();
        }
        let bytes = match kind {
            IconKind::Shortcut(path) => icon_png_from_shortcut(path),
            IconKind::AppId(app_id) => icon_png_from_app_id(app_id),
        };
        let result = bytes.map(|png| {
            self.next_id += 1;
            Arc::new(Image {
                format: ImageFormat::Png,
                bytes: png,
                id: 0x4B49_5445_0000_0000 | self.next_id,
            })
        });
        self.cache.insert(key, result.clone());
        result
    }
}

enum IconKind<'a> {
    Shortcut(&'a str),
    AppId(&'a str),
}

fn ensure_com() {
    // Ignore RPC_E_CHANGED_MODE: another apartment model is already active.
    unsafe {
        CoInitializeEx(std::ptr::null_mut(), COINIT_APARTMENTTHREADED as u32);
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn icon_png_from_shortcut(path: &str) -> Option<Vec<u8>> {
    ensure_com();
    // Expand `%SystemRoot%`-style variables that occasionally appear in shell
    // paths before asking the shell for the icon.
    let expanded = expand_env(path);
    let wide_path = wide(&expanded);
    unsafe {
        let mut info: SHFILEINFOW = std::mem::zeroed();
        let ok = SHGetFileInfoW(
            wide_path.as_ptr(),
            0,
            &mut info,
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if ok == 0 || info.hIcon.is_null() {
            return None;
        }
        let png = hicon_to_png(info.hIcon);
        DestroyIcon(info.hIcon);
        png
    }
}

fn icon_png_from_app_id(app_id: &str) -> Option<Vec<u8>> {
    ensure_com();
    let target = wide(&format!("shell:AppsFolder\\{app_id}"));
    unsafe {
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        let hr = SHParseDisplayName(
            target.as_ptr(),
            std::ptr::null_mut(),
            &mut pidl,
            0,
            std::ptr::null_mut(),
        );
        if hr < 0 || pidl.is_null() {
            return None;
        }
        let mut info: SHFILEINFOW = std::mem::zeroed();
        let ok = SHGetFileInfoW(
            pidl as *const u16,
            0,
            &mut info,
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_PIDL | SHGFI_ICON | SHGFI_LARGEICON,
        );
        CoTaskMemFree(pidl as *mut c_void);
        if ok == 0 || info.hIcon.is_null() {
            return None;
        }
        let png = hicon_to_png(info.hIcon);
        DestroyIcon(info.hIcon);
        png
    }
}

fn expand_env(path: &str) -> String {
    if !path.contains('%') {
        return path.to_string();
    }
    let mut out = String::with_capacity(path.len());
    let mut rest = path;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let name = &after[..end];
            if let Some(value) = std::env::var_os(name) {
                out.push_str(&value.to_string_lossy());
            } else {
                out.push('%');
                out.push_str(name);
                out.push('%');
            }
            rest = &after[end + 1..];
        } else {
            out.push_str(&rest[start..]);
            return out;
        }
    }
    out.push_str(rest);
    out
}

/// Convert an `HICON` into PNG bytes (32-bit BGRA DIB -> RGBA -> PNG).
unsafe fn hicon_to_png(hicon: HICON) -> Option<Vec<u8>> {
    unsafe {
        let mut info: ICONINFO = std::mem::zeroed();
        if GetIconInfo(hicon, &mut info) == 0 {
            return None;
        }
        let result = convert_icon_bitmaps(&info);

        if !info.hbmColor.is_null() {
            DeleteObject(info.hbmColor as HGDIOBJ);
        }
        if !info.hbmMask.is_null() {
            DeleteObject(info.hbmMask as HGDIOBJ);
        }
        result
    }
}

unsafe fn convert_icon_bitmaps(info: &ICONINFO) -> Option<Vec<u8>> {
    unsafe {
        if info.hbmColor.is_null() {
            return None;
        }
        let mut bitmap: BITMAP = std::mem::zeroed();
        let got = GetObjectW(
            info.hbmColor as HGDIOBJ,
            std::mem::size_of::<BITMAP>() as i32,
            &mut bitmap as *mut BITMAP as *mut c_void,
        );
        if got == 0 {
            return None;
        }
        let width = bitmap.bmWidth;
        let height = bitmap.bmHeight;
        if width <= 0 || height <= 0 || width > 512 || height > 512 {
            return None;
        }
        let pixel_count = (width * height) as usize;
        let hdc = CreateCompatibleDC(std::ptr::null_mut());
        if hdc.is_null() {
            return None;
        }
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = width;
        bi.bmiHeader.biHeight = -height;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;
        let mut buffer = vec![0u8; pixel_count * 4];
        let lines = GetDIBits(
            hdc,
            info.hbmColor,
            0,
            height as u32,
            buffer.as_mut_ptr() as *mut c_void,
            &mut bi,
            DIB_RGB_COLORS,
        );
        if lines == 0 {
            DeleteDC(hdc);
            return None;
        }
        // BGRA -> RGBA and detect whether the icon carries real alpha.
        let mut has_alpha = false;
        for pixel in buffer.chunks_exact_mut(4) {
            pixel.swap(0, 2);
            if pixel[3] != 0 {
                has_alpha = true;
            }
        }
        if !has_alpha {
            // Legacy icon: transparency lives in the AND mask (white = clear).
            let mut mask_buffer = vec![0u8; pixel_count * 4];
            let mask_lines = if !info.hbmMask.is_null() {
                let mut mask_bi = bi;
                GetDIBits(
                    hdc,
                    info.hbmMask,
                    0,
                    height as u32,
                    mask_buffer.as_mut_ptr() as *mut c_void,
                    &mut mask_bi,
                    DIB_RGB_COLORS,
                )
            } else {
                0
            };
            if mask_lines > 0 {
                for index in 0..pixel_count {
                    let transparent = mask_buffer[index * 4] != 0;
                    buffer[index * 4 + 3] = if transparent { 0 } else { 255 };
                }
            } else {
                for index in 0..pixel_count {
                    buffer[index * 4 + 3] = 255;
                }
            }
        }
        DeleteDC(hdc);

        let image = image::RgbaImage::from_raw(width as u32, height as u32, buffer)?;
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .ok()?;
        Some(png)
    }
}
