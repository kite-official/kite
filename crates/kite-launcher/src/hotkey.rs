//! Configurable system-wide hotkey built on Win32 `RegisterHotKey`.
//!
//! CPUI has no global-hotkey abstraction, so the hotkey is registered on a
//! dedicated message-loop thread that pushes each press into an async channel
//! consumed (and forwarded into the app event queue) by the CPUI event loop.
//! Re-registering posts
//! `WM_QUIT` to the previous thread (which unregisters its hotkey before
//! exiting) and starts a fresh thread for the new combination.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey, UnregisterHotKey,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_HOTKEY, WM_QUIT,
};

const HOTKEY_ID: i32 = 0x4B49; // "KI"
const ERROR_HOTKEY_ALREADY_REGISTERED: u32 = 1409;

/// Default summon combination.
pub const DEFAULT_HOTKEY: &str = "alt+space";

/// A parsed global hotkey: modifiers plus one base key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    /// Normalized key name (`"space"`, `"a"`, `"f5"`, `` "`" `` …).
    pub key: String,
}

impl Default for Hotkey {
    fn default() -> Self {
        Self::parse(DEFAULT_HOTKEY).expect("default hotkey must parse")
    }
}

impl Hotkey {
    /// Parse a stored configuration such as `"ctrl+alt+space"`.
    pub fn parse(text: &str) -> Option<Self> {
        let mut hotkey = Self {
            ctrl: false,
            alt: false,
            shift: false,
            win: false,
            key: String::new(),
        };
        for token in text.split('+') {
            let token = token.trim().to_ascii_lowercase();
            if token.is_empty() {
                return None;
            }
            match token.as_str() {
                "ctrl" | "control" => hotkey.ctrl = true,
                "alt" => hotkey.alt = true,
                "shift" => hotkey.shift = true,
                "win" | "windows" | "super" | "meta" | "cmd" => hotkey.win = true,
                _ => {
                    if !hotkey.key.is_empty() {
                        return None;
                    }
                    hotkey.key = normalize_key(&token)?;
                }
            }
        }
        if hotkey.key.is_empty() || !hotkey.has_modifier() {
            return None;
        }
        Some(hotkey)
    }

    /// Build a hotkey from a CPUI shortcut captured in the recorder.
    /// `win` is the state of the Windows/Super key sampled with `GetAsyncKeyState`
    /// at capture time (CPUI 0.4.2 does not surface the Super modifier on Windows).
    /// Returns `None` when the key cannot be represented by `RegisterHotKey`.
    pub fn from_shortcut(shortcut: &cpui::Shortcut, win: bool) -> Option<Self> {
        use cpui::{Key, KeyCode};
        let raw = match shortcut.key {
            KeyCode::Char(c) => c.to_ascii_lowercase().to_string(),
            KeyCode::Named(key) => match key {
                Key::Backspace => "backspace",
                Key::Delete => "delete",
                Key::Insert => "insert",
                Key::Left => "left",
                Key::Right => "right",
                Key::Up => "up",
                Key::Down => "down",
                Key::Home => "home",
                Key::End => "end",
                Key::Enter => "enter",
                Key::Tab => "tab",
                Key::Space => "space",
                Key::Escape => "escape",
                Key::PageUp => "pageup",
                Key::PageDown => "pagedown",
                Key::F1 => "f1",
                Key::F2 => "f2",
                Key::F3 => "f3",
                Key::F4 => "f4",
                Key::F5 => "f5",
                Key::F6 => "f6",
                Key::F7 => "f7",
                Key::F8 => "f8",
                Key::F9 => "f9",
                Key::F10 => "f10",
                Key::F11 => "f11",
                Key::F12 => "f12",
                _ => return None,
            }
            .to_string(),
        };
        let key = normalize_key(&raw)?;
        Some(Self {
            ctrl: shortcut.mods.ctrl,
            alt: shortcut.mods.alt,
            shift: shortcut.mods.shift,
            win,
            key,
        })
    }

    pub fn has_modifier(&self) -> bool {
        self.ctrl || self.alt || self.shift || self.win
    }

    /// Canonical configuration string, e.g. `"ctrl+shift+space"`.
    pub fn to_config(&self) -> String {
        let mut parts: Vec<&str> = Vec::new();
        if self.ctrl {
            parts.push("ctrl");
        }
        if self.alt {
            parts.push("alt");
        }
        if self.shift {
            parts.push("shift");
        }
        if self.win {
            parts.push("win");
        }
        parts.push(&self.key);
        parts.join("+")
    }

    /// Key-cap labels for the settings UI, e.g. `["Ctrl", "Alt", "Space"]`.
    pub fn display_parts(&self) -> Vec<String> {
        let mut parts: Vec<String> = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        if self.win {
            parts.push("Win".to_string());
        }
        parts.push(display_key(&self.key));
        parts
    }

    /// Human-readable label, e.g. `"Ctrl + Alt + Space"`.
    pub fn display(&self) -> String {
        self.display_parts().join(" + ")
    }
}

fn normalize_key(raw: &str) -> Option<String> {
    let key = match raw {
        "return" => "enter",
        "esc" => "escape",
        "del" => "delete",
        "ins" => "insert",
        "pgup" | "page_up" => "pageup",
        "pgdn" | "pgdown" | "page_down" => "pagedown",
        "prtsc" | "print" => "printscreen",
        " " => "space",
        other => other,
    };
    if vk_for_key(key).is_some() {
        Some(key.to_string())
    } else {
        None
    }
}

fn display_key(key: &str) -> String {
    match key {
        "space" => "Space".to_string(),
        "tab" => "Tab".to_string(),
        "enter" => "Enter".to_string(),
        "escape" => "Esc".to_string(),
        "backspace" => "Backspace".to_string(),
        "delete" => "Del".to_string(),
        "insert" => "Ins".to_string(),
        "home" => "Home".to_string(),
        "end" => "End".to_string(),
        "pageup" => "PgUp".to_string(),
        "pagedown" => "PgDn".to_string(),
        "up" => "↑".to_string(),
        "down" => "↓".to_string(),
        "left" => "←".to_string(),
        "right" => "→".to_string(),
        "pause" => "Pause".to_string(),
        "printscreen" => "PrtSc".to_string(),
        "scrolllock" => "ScrLk".to_string(),
        "numlock" => "NumLk".to_string(),
        "capslock" => "CapsLock".to_string(),
        "menu" => "Menu".to_string(),
        other if other.len() == 1 || other.starts_with('f') => other.to_ascii_uppercase(),
        other => other.to_string(),
    }
}

/// Virtual-key code for a normalized key name.
fn vk_for_key(key: &str) -> Option<u32> {
    if key.len() == 1 {
        let byte = key.as_bytes()[0];
        return match byte {
            b'a'..=b'z' => Some((byte - 32) as u32),
            b'0'..=b'9' => Some(byte as u32),
            b'`' => Some(0xC0),
            b'-' => Some(0xBD),
            b'=' => Some(0xBB),
            b'[' => Some(0xDB),
            b']' => Some(0xDD),
            b'\\' => Some(0xDC),
            b';' => Some(0xBA),
            b'\'' => Some(0xDE),
            b',' => Some(0xBC),
            b'.' => Some(0xBE),
            b'/' => Some(0xBF),
            _ => None,
        };
    }
    match key {
        "space" => Some(0x20),
        "tab" => Some(0x09),
        "enter" => Some(0x0D),
        "escape" => Some(0x1B),
        "backspace" => Some(0x08),
        "delete" => Some(0x2E),
        "insert" => Some(0x2D),
        "home" => Some(0x24),
        "end" => Some(0x23),
        "pageup" => Some(0x21),
        "pagedown" => Some(0x22),
        "up" => Some(0x26),
        "down" => Some(0x28),
        "left" => Some(0x25),
        "right" => Some(0x27),
        "pause" => Some(0x13),
        "printscreen" => Some(0x2C),
        "scrolllock" => Some(0x91),
        "numlock" => Some(0x90),
        "capslock" => Some(0x14),
        "menu" => Some(0x5D),
        _ => {
            let number = key.strip_prefix('f')?.parse::<u32>().ok()?;
            if (1..=24).contains(&number) {
                Some(0x70 + number - 1)
            } else {
                None
            }
        }
    }
}

struct ActiveHotkey {
    thread_id: u32,
    join: JoinHandle<()>,
}

static ACTIVE: Mutex<Option<ActiveHotkey>> = Mutex::new(None);
static EVENT_SENDER: OnceLock<async_channel::Sender<()>> = OnceLock::new();
static ENABLED: AtomicBool = AtomicBool::new(false);

/// Install the channel that receives hotkey presses. Global registration is
/// disabled until [`set_enabled`] is called (the automated test harness keeps
/// it off so a test run never steals the user's hotkey).
pub fn init(tx: async_channel::Sender<()>) {
    let _ = EVENT_SENDER.set(tx);
}

pub fn set_enabled(enabled: bool) {
    ENABLED.store(enabled, Ordering::SeqCst);
}

/// Stop the thread owning the currently registered hotkey (if any).
pub fn unregister() {
    stop_active();
}

fn stop_active() {
    let active = ACTIVE.lock().ok().and_then(|mut guard| guard.take());
    if let Some(active) = active {
        unsafe {
            PostThreadMessageW(active.thread_id, WM_QUIT, 0, 0);
        }
        let _ = active.join.join();
    }
}

/// Register `spec` as the system-wide hotkey, replacing any previous one.
/// Returns an error string when the combination is invalid or already taken.
pub fn register(spec: &Hotkey) -> Result<(), String> {
    if !spec.has_modifier() {
        return Err("快捷键至少需要包含 Ctrl、Alt、Shift 或 Win 中的一个修饰键".to_string());
    }
    let vk = vk_for_key(&spec.key).ok_or_else(|| format!("不支持的按键：{}", spec.key))?;

    stop_active();
    if !ENABLED.load(Ordering::SeqCst) {
        return Ok(());
    }
    let tx = EVENT_SENDER
        .get()
        .ok_or_else(|| "热键通道尚未初始化".to_string())?
        .clone();

    let mut modifiers = MOD_NOREPEAT;
    if spec.ctrl {
        modifiers |= MOD_CONTROL;
    }
    if spec.alt {
        modifiers |= MOD_ALT;
    }
    if spec.shift {
        modifiers |= MOD_SHIFT;
    }
    if spec.win {
        modifiers |= MOD_WIN;
    }

    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<u32, u32>>();
    let join = std::thread::Builder::new()
        .name("kite-hotkey".into())
        .spawn(move || unsafe {
            // Force the thread message queue into existence before reporting
            // ready, so a later `PostThreadMessageW(WM_QUIT)` cannot race the
            // first `GetMessageW` call.
            let mut msg: MSG = std::mem::zeroed();
            PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
            if RegisterHotKey(std::ptr::null_mut(), HOTKEY_ID, modifiers as u32, vk) == 0 {
                let _ = ready_tx.send(Err(GetLastError()));
                return;
            }
            let _ = ready_tx.send(Ok(GetCurrentThreadId()));

            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                if msg.message == WM_HOTKEY && msg.wParam as i32 == HOTKEY_ID {
                    let _ = tx.send_blocking(());
                }
            }
            UnregisterHotKey(std::ptr::null_mut(), HOTKEY_ID);
        })
        .map_err(|error| format!("无法创建热键线程：{error}"))?;

    match ready_rx.recv_timeout(Duration::from_secs(2)) {
        Ok(Ok(thread_id)) => {
            if let Ok(mut guard) = ACTIVE.lock() {
                *guard = Some(ActiveHotkey { thread_id, join });
            }
            Ok(())
        }
        Ok(Err(code)) => {
            let _ = join.join();
            if code == ERROR_HOTKEY_ALREADY_REGISTERED {
                Err(format!("{} 已被其他程序占用", spec.display()))
            } else {
                Err(format!("无法注册 {}（错误 {code}）", spec.display()))
            }
        }
        Err(_) => Err(format!("注册 {} 超时", spec.display())),
    }
}

/// Parse a configuration string and register it.
pub fn register_config(text: &str) -> Result<Hotkey, String> {
    let spec =
        Hotkey::parse(text).ok_or_else(|| format!("无法解析快捷键配置：{text}"))?;
    register(&spec)?;
    Ok(spec)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_default_hotkey() {
        let hotkey = Hotkey::parse("alt+space").unwrap();
        assert!(hotkey.alt);
        assert!(!hotkey.ctrl);
        assert_eq!(hotkey.key, "space");
        assert_eq!(hotkey.to_config(), "alt+space");
        assert_eq!(hotkey.display(), "Alt + Space");
    }

    #[test]
    fn canonicalizes_modifier_order() {
        let hotkey = Hotkey::parse("shift+win+ctrl+a").unwrap();
        assert_eq!(hotkey.to_config(), "ctrl+shift+win+a");
        assert_eq!(hotkey.display_parts(), vec!["Ctrl", "Shift", "Win", "A"]);
    }

    #[test]
    fn rejects_modifier_only_or_unknown_keys() {
        assert!(Hotkey::parse("ctrl+alt").is_none());
        assert!(Hotkey::parse("space").is_none());
        assert!(Hotkey::parse("alt+notakey").is_none());
    }

    #[test]
    fn maps_keys_to_virtual_codes() {
        assert_eq!(vk_for_key("a"), Some(0x41));
        assert_eq!(vk_for_key("1"), Some(0x31));
        assert_eq!(vk_for_key("f1"), Some(0x70));
        assert_eq!(vk_for_key("f24"), Some(0x87));
        assert_eq!(vk_for_key("space"), Some(0x20));
        assert_eq!(vk_for_key("`"), Some(0xC0));
        assert_eq!(vk_for_key("f25"), None);
    }

    #[test]
    fn alias_keys_are_normalized() {
        assert_eq!(
            Hotkey::parse("ctrl+return").unwrap().to_config(),
            "ctrl+enter"
        );
        assert_eq!(
            Hotkey::parse("ctrl+esc").unwrap().to_config(),
            "ctrl+escape"
        );
        assert_eq!(
            Hotkey::parse("super+pgdown").unwrap().to_config(),
            "win+pagedown"
        );
    }

    /// Probe whether an unrelated thread can grab the same combination.
    fn probe_taken(mods: u32, vk: u32) -> bool {
        let taken = unsafe {
            RegisterHotKey(std::ptr::null_mut(), 0x4B4A, mods | MOD_NOREPEAT, vk) == 0
                && GetLastError() == ERROR_HOTKEY_ALREADY_REGISTERED
        };
        if !taken {
            unsafe {
                UnregisterHotKey(std::ptr::null_mut(), 0x4B4A);
            }
        }
        taken
    }

    #[test]
    #[ignore = "requires an interactive desktop session (real RegisterHotKey)"]
    fn registers_replaces_and_unregisters() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MSG, PM_REMOVE};

        let (tx, _rx) = async_channel::unbounded();
        init(tx);
        set_enabled(true);

        // Make sure the probe has a message queue before registering.
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE);
        }

        let first = Hotkey {
            ctrl: true,
            alt: true,
            shift: true,
            win: false,
            key: "f9".to_string(),
        };
        let second = Hotkey {
            ctrl: true,
            alt: true,
            shift: true,
            win: false,
            key: "f10".to_string(),
        };
        let mods = (MOD_CONTROL | MOD_ALT | MOD_SHIFT) as u32;

        register(&first).expect("first registration");
        assert!(probe_taken(mods, 0x78));

        register(&second).expect("replacement registration");
        assert!(!probe_taken(mods, 0x78), "old hotkey must be released");
        assert!(probe_taken(mods, 0x79));

        unregister();
        assert!(!probe_taken(mods, 0x79), "hotkey must be released");
    }
}
