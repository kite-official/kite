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
use windows_sys::core::GUID;
use windows_sys::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};
use windows_sys::Win32::UI::Shell::Common::ITEMIDLIST;
use windows_sys::Win32::UI::Shell::{
    ExtractIconExW, SHGetFileInfoW, SHGetImageList, SHParseDisplayName, SHFILEINFOW, SHGFI_ICON,
    SHGFI_LARGEICON, SHGFI_PIDL, SHGFI_SYSICONINDEX, SHIL_EXTRALARGE, SHIL_JUMBO,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetIconInfo, HICON, ICONINFO, PrivateExtractIconsW,
};
use std::path::Path;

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

const CLSID_SHELL_LINK: GUID = GUID::from_u128(0x00021401_0000_0000_C000_000000000046);
const IID_ISHELL_LINK_W: GUID = GUID::from_u128(0x000214F9_0000_0000_C000_000000000046);
const IID_IPERSIST_FILE: GUID = GUID::from_u128(0x0000010b_0000_0000_C000_000000000046);

/// Raw COM vtable call helpers for `IShellLinkW` / `IPersistFile` (only the
/// few methods needed to resolve a `.lnk` target and its custom icon).
unsafe fn com_release(obj: *mut c_void) {
    if obj.is_null() {
        return;
    }
    unsafe {
        let vtable = *(obj as *const *const *const c_void);
        let release: unsafe extern "system" fn(*mut c_void) -> u32 =
            std::mem::transmute(*vtable.add(2));
        release(obj);
    }
}

unsafe fn com_query_interface(obj: *mut c_void, iid: &GUID) -> *mut c_void {
    unsafe {
        let vtable = *(obj as *const *const *const c_void);
        let query: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32 =
            std::mem::transmute(*vtable.add(0));
        let mut out: *mut c_void = std::ptr::null_mut();
        if query(obj, iid, &mut out) == 0 {
            out
        } else {
            std::ptr::null_mut()
        }
    }
}

/// Resolve a `.lnk` file into `(target, icon_location, icon_index)`.
fn resolve_shortcut(path: &str) -> Option<(String, String, i32)> {
    ensure_com();
    let wide_path = wide(path);
    unsafe {
        let mut link: *mut c_void = std::ptr::null_mut();
        let hr = CoCreateInstance(
            &CLSID_SHELL_LINK,
            std::ptr::null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_ISHELL_LINK_W,
            &mut link,
        );
        if hr != 0 || link.is_null() {
            return None;
        }
        let persist = com_query_interface(link, &IID_IPERSIST_FILE);
        if persist.is_null() {
            com_release(link);
            return None;
        }
        let vtable_p = *(persist as *const *const *const c_void);
        let load: unsafe extern "system" fn(*mut c_void, *const u16, u32) -> i32 =
            std::mem::transmute(*vtable_p.add(5));
        let hr = load(persist, wide_path.as_ptr(), 0);
        com_release(persist);
        if hr != 0 {
            com_release(link);
            return None;
        }

        let vtable_l = *(link as *const *const *const c_void);
        let get_path: unsafe extern "system" fn(*mut c_void, *mut u16, i32, *mut c_void, u32) -> i32 =
            std::mem::transmute(*vtable_l.add(3));
        let get_icon_location: unsafe extern "system" fn(*mut c_void, *mut u16, i32, *mut i32) -> i32 =
            std::mem::transmute(*vtable_l.add(16));

        let mut path_buf = vec![0u16; 1024];
        let mut target = String::new();
        if get_path(link, path_buf.as_mut_ptr(), path_buf.len() as i32, std::ptr::null_mut(), 0) == 0 {
            target = utf16_to_string(&path_buf);
        }
        let mut icon_buf = vec![0u16; 1024];
        let mut icon_index = 0i32;
        let mut icon_location = String::new();
        if get_icon_location(link, icon_buf.as_mut_ptr(), icon_buf.len() as i32, &mut icon_index) == 0 {
            icon_location = utf16_to_string(&icon_buf);
        }
        com_release(link);
        Some((target, icon_location, icon_index))
    }
}

fn utf16_to_string(buffer: &[u16]) -> String {
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..len])
}

/// Edge length of cached app-icon PNGs. The UI draws icons at 36 logical
/// pixels; 64 px keeps detailed icons (Zed, IDEA, ...) crisp on high-DPI
/// displays instead of upscaling the shell's 32×32 large icon.
const ICON_PNG_SIZE: u32 = 64;
const IID_IIMAGE_LIST: GUID = GUID::from_u128(0x46EB5926_582E_4017_9FDF_E8998DAA0950);
const ILD_TRANSPARENT: u32 = 1;

/// Fetch `index` from the shell's jumbo (256 px) system image list, falling
/// back to the extra-large (48 px) list. Returned HICON must be destroyed.
unsafe fn hicon_from_image_list(index: i32) -> Option<HICON> {
    if index < 0 {
        return None;
    }
    unsafe {
        for shil in [SHIL_JUMBO, SHIL_EXTRALARGE] {
            let mut list: *mut c_void = std::ptr::null_mut();
            let hr = SHGetImageList(shil as i32, &IID_IIMAGE_LIST, &mut list);
            if hr < 0 || list.is_null() {
                continue;
            }
            // IImageList::GetIcon is slot 10 after IUnknown and the 7 list
            // mutation/draw methods (see commctrl.h).
            let vtable = *(list as *const *const *const c_void);
            let get_icon: unsafe extern "system" fn(*mut c_void, i32, u32, *mut HICON) -> i32 =
                std::mem::transmute(*vtable.add(10));
            let mut hicon: HICON = std::ptr::null_mut();
            let hr = get_icon(list, index, ILD_TRANSPARENT, &mut hicon);
            com_release(list);
            if hr == 0 && !hicon.is_null() {
                return Some(hicon);
            }
        }
    }
    None
}

unsafe fn shell_system_index_ptr(path: *const u16, flags: u32) -> Option<i32> {
    unsafe {
        let mut info: SHFILEINFOW = std::mem::zeroed();
        let ok = SHGetFileInfoW(
            path,
            0,
            &mut info,
            std::mem::size_of::<SHFILEINFOW>() as u32,
            flags | SHGFI_SYSICONINDEX,
        );
        if ok != 0 {
            Some(info.iIcon)
        } else {
            None
        }
    }
}

unsafe fn shell_system_index(wide_path: &[u16], flags: u32) -> Option<i32> {
    unsafe { shell_system_index_ptr(wide_path.as_ptr(), flags) }
}

/// Icon for a regular file (exe / dll / ico / ...), without the shortcut
/// overlay badge that the shell adds to `.lnk` icons.
fn icon_png_from_file(path: &str, icon_index: i32) -> Option<Vec<u8>> {
    let wide_path = wide(path);
    unsafe {
        // Ask for a 64 px icon directly so multi-resolution resources (most
        // modern apps ship 48/64/256 px entries) are decoded at their native
        // detail. `PrivateExtractIconsW` also honours explicit icon indexes.
        let mut large: HICON = std::ptr::null_mut();
        let mut icon_id = 0u32;
        let count = PrivateExtractIconsW(
            wide_path.as_ptr(),
            icon_index,
            ICON_PNG_SIZE as i32,
            ICON_PNG_SIZE as i32,
            &mut large,
            &mut icon_id,
            1,
            0,
        );
        if count > 0 && !large.is_null() {
            let png = hicon_to_png(large);
            DestroyIcon(large);
            if png.is_some() {
                return png;
            }
        }
        if icon_index == 0 {
            if let Some(index) = shell_system_index(&wide_path, 0) {
                if let Some(hicon) = hicon_from_image_list(index) {
                    let png = hicon_to_png(hicon);
                    DestroyIcon(hicon);
                    if png.is_some() {
                        return png;
                    }
                }
            }
        }
        if icon_index > 0 {
            let mut large: HICON = std::ptr::null_mut();
            let count = ExtractIconExW(wide_path.as_ptr(), icon_index, &mut large, std::ptr::null_mut(), 1);
            if count > 0 && !large.is_null() {
                let png = hicon_to_png(large);
                DestroyIcon(large);
                if png.is_some() {
                    return png;
                }
            }
        }
        shell_icon_png(&wide_path)
    }
}

unsafe fn shell_icon_png(wide_path: &[u16]) -> Option<Vec<u8>> {
    unsafe {
        if let Some(index) = shell_system_index(wide_path, 0) {
            if let Some(hicon) = hicon_from_image_list(index) {
                let png = hicon_to_png(hicon);
                DestroyIcon(hicon);
                if png.is_some() {
                    return png;
                }
            }
        }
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

fn icon_png_from_shortcut(path: &str) -> Option<Vec<u8>> {
    ensure_com();
    // Expand `%SystemRoot%`-style variables that occasionally appear in shell
    // paths before asking the shell for the icon.
    let expanded = expand_env(path);
    // A .lnk icon returned by the shell carries the shortcut arrow overlay;
    // resolve the shortcut and extract the icon from its target (or custom
    // icon location) instead so app icons stay clean.
    if let Some((target, icon_location, icon_index)) = resolve_shortcut(&expanded) {
        let icon_location = expand_env(icon_location.trim());
        if !icon_location.is_empty() && !Path::new(&icon_location).is_dir() {
            if let Some(png) = icon_png_from_file(&icon_location, icon_index) {
                return Some(png);
            }
        }
        let target = expand_env(target.trim());
        if !target.is_empty() && Path::new(&target).exists() {
            if let Some(png) = icon_png_from_file(&target, 0) {
                return Some(png);
            }
        }
    }
    unsafe { shell_icon_png(&wide(&expanded)) }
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
        // Prefer the shell's high-resolution system image list so the icon is
        // crisp on high-DPI displays.
        if let Some(index) = shell_system_index_ptr(pidl as *const u16, SHGFI_PIDL) {
            if let Some(hicon) = hicon_from_image_list(index) {
                let png = hicon_to_png(hicon);
                DestroyIcon(hicon);
                CoTaskMemFree(pidl as *mut c_void);
                if png.is_some() {
                    return png;
                }
                return None;
            }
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

        let mut image = image::RgbaImage::from_raw(width as u32, height as u32, buffer)?;
        // Downscale 256 px jumbo icons to the cached size; never upscale a
        // 32 px fallback (the UI scales it itself).
        let longest = image.width().max(image.height());
        if longest > ICON_PNG_SIZE {
            let scale = ICON_PNG_SIZE as f32 / longest as f32;
            let new_width = ((image.width() as f32 * scale).round() as u32).max(1);
            let new_height = ((image.height() as f32 * scale).round() as u32).max(1);
            image = image::imageops::resize(
                &image,
                new_width,
                new_height,
                image::imageops::FilterType::Lanczos3,
            );
        }
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .ok()?;
        Some(png)
    }
}
