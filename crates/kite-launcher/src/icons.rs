//! Real application icons extracted from the Windows shell.
//!
//! Start Menu `.lnk` shortcuts and `shell:AppsFolder` entries are resolved to
//! their `HICON`, converted to raw RGBA (32-bit BGRA DIB → RGBA, box-filtered
//! to 64 px when larger) and cached as [`cpui::Bitmap`] values. Loading is lazy
//! (only the rows actually rendered are inspected) and cached per key.

use cpui::Bitmap;
use kite_core::search::{Action, SearchItem};
use std::collections::HashMap;
use std::ffi::c_void;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, HGDIOBJ,
};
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
use windows_sys::core::GUID;

/// Embedded copy of `assets/kite.ico` so the tray icon also works when the
/// packaged `kite.exe` is shipped without an `assets/` directory beside it.
const EMBEDDED_ICO: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/kite.ico"));

fn load_icon_file(path: &std::path::Path) -> windows_sys::Win32::UI::WindowsAndMessaging::HICON {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IMAGE_ICON, LR_LOADFROMFILE, LoadImageW};
    let w = wide(&path.to_string_lossy());
    unsafe {
        LoadImageW(
            std::ptr::null_mut(),
            w.as_ptr(),
            IMAGE_ICON,
            0,
            0,
            LR_LOADFROMFILE,
        )
    }
}

/// The application icon (tray icon / window icon) loaded from `assets/kite.ico`
/// next to the executable or in the repository `assets/` directory, falling
/// back to the copy embedded in the binary.
pub fn app_icon() -> windows_sys::Win32::UI::WindowsAndMessaging::HICON {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for rel in [
                "assets/kite.ico",
                "kite.ico",
                "../assets/kite.ico",
                "../../assets/kite.ico",
            ] {
                candidates.push(dir.join(rel));
            }
        }
    }
    candidates.push(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/kite.ico"));
    for path in candidates {
        if !path.exists() {
            continue;
        }
        let handle = load_icon_file(&path);
        if !handle.is_null() {
            return handle;
        }
    }
    // Packaged layout (kite.exe without sibling assets): write the embedded
    // ICO to a temp file once and let the shell load it from there.
    let fallback = std::env::temp_dir().join("kite-tray-icon.ico");
    if std::fs::write(&fallback, EMBEDDED_ICO).is_ok() {
        let handle = load_icon_file(&fallback);
        if !handle.is_null() {
            return handle;
        }
    }
    std::ptr::null_mut()
}

pub struct AppIcons {
    cache: HashMap<String, Option<Bitmap>>,
}

impl Default for AppIcons {
    fn default() -> Self {
        Self::new()
    }
}

impl AppIcons {
    pub fn new() -> Self {
        Self {
            cache: HashMap::new(),
        }
    }

    /// Returns the real icon for app entries, or `None` for other items / when
    /// extraction fails (the tinted glyph tile is used as fallback).
    pub fn get(&mut self, item: &SearchItem) -> Option<&Bitmap> {
        let (key, kind) = match &item.action {
            Action::LaunchShortcut(path) => {
                (format!("lnk:{}", path.to_lowercase()), IconKind::Shortcut(path))
            }
            Action::LaunchAppId(app_id) => {
                (format!("uwp:{}", app_id.to_lowercase()), IconKind::AppId(app_id))
            }
            _ => return None,
        };
        if !self.cache.contains_key(&key) {
            let bitmap = match kind {
                IconKind::Shortcut(path) => icon_from_shortcut(path),
                IconKind::AppId(app_id) => icon_from_app_id(app_id),
            };
            self.cache.insert(key.clone(), bitmap);
        }
        self.cache.get(&key).and_then(|entry| entry.as_ref())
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

/// Edge length of cached app-icon bitmaps. The UI draws icons at ~36 logical
/// pixels; 64 px keeps detailed icons crisp on high-DPI displays.
const ICON_SIZE: u32 = 64;
const IID_IIMAGE_LIST: GUID = GUID::from_u128(0x46EB5926_582E_4017_9FDF_E8998DAA0950);
const ILD_TRANSPARENT: u32 = 1;

/// Bounding box of visible pixels `(min_x, min_y, max_x, max_y, opaque_count)`.
/// Some shell image lists hand back a large canvas with a tiny 16 px glyph
/// squatting in one corner (classic `.chm` help files, for example). Such a
/// bitmap looks minuscule when drawn at 44 px, so candidate icons are compared
/// by how much of their canvas is actually painted.
fn icon_bbox(bitmap: &Bitmap) -> (u32, u32, u32, u32, usize) {
    let (w, h) = bitmap.size();
    let rgba = bitmap.rgba();
    let (mut min_x, mut min_y, mut max_x, mut max_y, mut opaque) = (w, h, 0, 0, 0usize);
    for y in 0..h {
        for x in 0..w {
            let alpha = rgba[((y * w + x) * 4 + 3) as usize];
            if alpha > 8 {
                opaque += 1;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    (min_x, min_y, max_x, max_y, opaque)
}

/// Ranking used to pick the most convincing icon among several shell sources:
/// visible glyph size first, then the number of painted pixels.
fn icon_score(bitmap: &Bitmap) -> (u32, usize) {
    if bitmap.size().0 == 0 || bitmap.size().1 == 0 {
        return (0, 0);
    }
    let (min_x, min_y, max_x, max_y, opaque) = icon_bbox(bitmap);
    if opaque == 0 {
        return (0, 0);
    }
    let width = max_x.saturating_sub(min_x) + 1;
    let height = max_y.saturating_sub(min_y) + 1;
    (width.max(height), opaque)
}

fn keep_better_icon(best: &mut Option<Bitmap>, candidate: Option<Bitmap>) {
    let Some(candidate) = candidate else {
        return;
    };
    if best
        .as_ref()
        .is_none_or(|current| icon_score(&candidate) > icon_score(current))
    {
        *best = Some(candidate);
    }
}

/// Fetch `index` from the shell's system image lists. The jumbo (256 px) list
/// is preferred, but its icon is only used when it actually beats the
/// extra-large (48 px) one: for `.chm` files the jumbo entry is a 64 px canvas
/// holding a ~10 px glyph in the corner, while extra-large draws the full
/// 48 px icon. Returns the best converted bitmap.
unsafe fn bitmap_from_image_list(index: i32) -> Option<Bitmap> {
    if index < 0 {
        return None;
    }
    let mut best: Option<Bitmap> = None;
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
                let bitmap = hicon_to_bitmap(hicon);
                DestroyIcon(hicon);
                keep_better_icon(&mut best, bitmap);
            }
        }
    }
    best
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
fn icon_from_file(path: &str, icon_index: i32) -> Option<Bitmap> {
    let wide_path = wide(path);
    unsafe {
        let mut best: Option<Bitmap> = None;
        // Ask for a 64 px icon directly so multi-resolution resources (most
        // modern apps ship 48/64/256 px entries) are decoded at native detail.
        let mut large: HICON = std::ptr::null_mut();
        let mut icon_id = 0u32;
        let count = PrivateExtractIconsW(
            wide_path.as_ptr(),
            icon_index,
            ICON_SIZE as i32,
            ICON_SIZE as i32,
            &mut large,
            &mut icon_id,
            1,
            0,
        );
        if count > 0 && !large.is_null() {
            let bitmap = hicon_to_bitmap(large);
            DestroyIcon(large);
            keep_better_icon(&mut best, bitmap);
        }
        if icon_index == 0 {
            if let Some(index) = shell_system_index(&wide_path, 0) {
                keep_better_icon(&mut best, bitmap_from_image_list(index));
            }
        }
        if icon_index > 0 {
            let mut large: HICON = std::ptr::null_mut();
            let count = ExtractIconExW(wide_path.as_ptr(), icon_index, &mut large, std::ptr::null_mut(), 1);
            if count > 0 && !large.is_null() {
                let bitmap = hicon_to_bitmap(large);
                DestroyIcon(large);
                keep_better_icon(&mut best, bitmap);
            }
        }
        if best.is_some() {
            return best;
        }
        shell_icon(&wide_path)
    }
}

unsafe fn shell_icon(wide_path: &[u16]) -> Option<Bitmap> {
    unsafe {
        let mut best: Option<Bitmap> = None;
        if let Some(index) = shell_system_index(wide_path, 0) {
            keep_better_icon(&mut best, bitmap_from_image_list(index));
        }
        let mut info: SHFILEINFOW = std::mem::zeroed();
        let ok = SHGetFileInfoW(
            wide_path.as_ptr(),
            0,
            &mut info,
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if ok != 0 && !info.hIcon.is_null() {
            let bitmap = hicon_to_bitmap(info.hIcon);
            DestroyIcon(info.hIcon);
            keep_better_icon(&mut best, bitmap);
        }
        best
    }
}

fn icon_from_shortcut(path: &str) -> Option<Bitmap> {
    ensure_com();
    // Expand `%SystemRoot%`-style variables that occasionally appear in shell
    // paths before asking the shell for the icon.
    let expanded = expand_env(path);
    // A .lnk icon returned by the shell carries the shortcut arrow overlay;
    // resolve the shortcut and extract the icon from its target (or custom
    // icon location) instead so app icons stay clean.
    if let Some((target, icon_location, icon_index)) = resolve_shortcut(&expanded) {
        let icon_location = expand_env(icon_location.trim());
        if !icon_location.is_empty() && !std::path::Path::new(&icon_location).is_dir() {
            if let Some(bitmap) = icon_from_file(&icon_location, icon_index) {
                return Some(bitmap);
            }
        }
        let target = expand_env(target.trim());
        if !target.is_empty() && std::path::Path::new(&target).exists() {
            if let Some(bitmap) = icon_from_file(&target, 0) {
                return Some(bitmap);
            }
        }
    }
    unsafe { shell_icon(&wide(&expanded)) }
}

fn icon_from_app_id(app_id: &str) -> Option<Bitmap> {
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
        let mut best: Option<Bitmap> = None;
        // Prefer the shell's high-resolution system image list so the icon is
        // crisp on high-DPI displays; keep the 32 px shell icon as fallback
        // when the image list entry is tiny/empty.
        if let Some(index) = shell_system_index_ptr(pidl as *const u16, SHGFI_PIDL) {
            keep_better_icon(&mut best, bitmap_from_image_list(index));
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
        if ok != 0 && !info.hIcon.is_null() {
            let bitmap = hicon_to_bitmap(info.hIcon);
            DestroyIcon(info.hIcon);
            keep_better_icon(&mut best, bitmap);
        }
        best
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

/// Convert an `HICON` into a CPUI [`Bitmap`] (32-bit BGRA DIB → RGBA).
unsafe fn hicon_to_bitmap(hicon: HICON) -> Option<Bitmap> {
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

unsafe fn convert_icon_bitmaps(info: &ICONINFO) -> Option<Bitmap> {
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

        let (w, h) = (width as u32, height as u32);
        // Downscale 256 px jumbo icons to the cached size; never upscale.
        let longest = w.max(h);
        if longest > ICON_SIZE {
            let scale = ICON_SIZE as f32 / longest as f32;
            let new_w = ((w as f32 * scale).round() as u32).max(1);
            let new_h = ((h as f32 * scale).round() as u32).max(1);
            let resized = box_resize_rgba(&buffer, w, h, new_w, new_h);
            Bitmap::from_rgba(new_w, new_h, resized)
        } else {
            Bitmap::from_rgba(w, h, buffer)
        }
    }
}

/// Simple area-average downscale for RGBA buffers (no external image crate).
fn box_resize_rgba(src: &[u8], w: u32, h: u32, new_w: u32, new_h: u32) -> Vec<u8> {
    let mut out = vec![0u8; (new_w * new_h * 4) as usize];
    for y in 0..new_h {
        let sy0 = (y as u64 * h as u64 / new_h as u64) as u32;
        let sy1 = (((y + 1) as u64 * h as u64 / new_h as u64) as u32).max(sy0 + 1);
        for x in 0..new_w {
            let sx0 = (x as u64 * w as u64 / new_w as u64) as u32;
            let sx1 = (((x + 1) as u64 * w as u64 / new_w as u64) as u32).max(sx0 + 1);
            let mut sum = [0u32; 4];
            let mut count = 0u32;
            for sy in sy0..sy1.min(h) {
                for sx in sx0..sx1.min(w) {
                    let idx = ((sy * w + sx) * 4) as usize;
                    for c in 0..4 {
                        sum[c] += src[idx + c] as u32;
                    }
                    count += 1;
                }
            }
            let count = count.max(1);
            let dst = ((y * new_w + x) * 4) as usize;
            for c in 0..4 {
                out[dst + c] = (sum[c] / count) as u8;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_the_icon_that_fills_its_canvas() {
        // A 64 px canvas holding a 10 px glyph in the corner (the shell's
        // jumbo entry for `.chm` files looks like this).
        let mut tiny = vec![0u8; 64 * 64 * 4];
        for y in 1..11 {
            for x in 1..11 {
                tiny[((y * 64 + x) * 4)..((y * 64 + x) * 4) + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        let tiny = Bitmap::from_rgba(64, 64, tiny).unwrap();
        // A 48 px canvas with a proper 35 x 40 glyph.
        let mut proper = vec![0u8; 48 * 48 * 4];
        for y in 3..43 {
            for x in 7..42 {
                proper[((y * 48 + x) * 4)..((y * 48 + x) * 4) + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        let proper = Bitmap::from_rgba(48, 48, proper).unwrap();

        // Order must not matter: the filled canvas wins either way.
        let mut best: Option<Bitmap> = None;
        keep_better_icon(&mut best, Some(tiny.clone()));
        keep_better_icon(&mut best, Some(proper.clone()));
        assert_eq!(best.unwrap().size(), (48, 48));

        let mut best: Option<Bitmap> = None;
        keep_better_icon(&mut best, Some(proper.clone()));
        keep_better_icon(&mut best, Some(tiny));
        assert_eq!(best.unwrap().size(), (48, 48));
    }

    #[test]
    fn box_resize_averages_blocks() {
        let src = vec![
            255, 0, 0, 255, 0, 255, 0, 255, 100, 100, 100, 255, 200, 200, 200, 255,
        ];
        let out = box_resize_rgba(&src, 2, 2, 1, 1);
        assert_eq!(out, vec![138u8, 138, 75, 255]);
    }
}
