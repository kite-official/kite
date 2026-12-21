//! Process launching for the non-UI actions.
//!
//! Launches run on a background thread (the launcher keeps its window visible
//! with a launching indicator until the job finishes). Every action is handed
//! directly to `ShellExecuteExW` — the same shell path as double-clicking in
//! Explorer: `.lnk` shortcuts keep their target, arguments and working
//! directory, packaged apps (`shell:AppsFolder\…`) and URI protocols work, and
//! the shell resolves shortcuts, file associations and executable names itself
//! (no hand-written `.lnk` or PE parser). There is no PowerShell helper process:
//! the call returns as soon as the shell has accepted the request, so the
//! fixed ~0.2–0.4 s PowerShell startup cost is gone. UAC elevation
//! (`-Verb RunAs` → the `runas` verb) still waits for the consent prompt.

use crate::search::Action;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};

/// Quote one argument for a Windows command line (`lpParameters`).
///
/// Follows the `CommandLineToArgvW` rules: an argument without whitespace or
/// quotes is passed through; otherwise it is wrapped in double quotes, embedded
/// quotes are escaped with backslashes, and backslashes before a quote (or
/// before the closing quote) are doubled. Needed for `Action::Spawn` entries
/// such as `rundll32.exe sysdm.cpl,EditEnvironmentVariables`.
fn quote_windows_arg(arg: &str) -> String {
    if arg.is_empty() {
        return "\"\"".to_string();
    }
    if !arg.chars().any(|c| matches!(c, ' ' | '\t' | '\n' | '\r' | '"')) {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                if backslashes > 0 {
                    out.push_str(&"\\".repeat(backslashes));
                    backslashes = 0;
                }
                out.push(ch);
            }
        }
    }
    if backslashes > 0 {
        out.push_str(&"\\".repeat(backslashes * 2));
    }
    out.push('"');
    out
}

/// Human-readable text for the error code `ShellExecuteExW` leaves in
/// `GetLastError` (Win32 errors and the legacy `SE_ERR_*` shell codes).
fn shell_error_text(code: u32) -> String {
    match code {
        2 | 3 => "找不到目标文件或路径".to_string(),
        5 | 26 => "拒绝访问（可能没有权限，或文件被占用）".to_string(),
        8 => "内存不足".to_string(),
        27 => "文件关联不完整".to_string(),
        28 | 29 | 30 => "系统忙或 DDE 通信失败".to_string(),
        31 | 1155 => "没有关联的应用程序".to_string(),
        32 => "找不到所需的 DLL".to_string(),
        740 => "需要管理员权限".to_string(),
        1223 => "操作已被用户取消".to_string(),
        0 => "ShellExecuteEx 失败（未知错误）".to_string(),
        _ => {
            let os = std::io::Error::from_raw_os_error(code as i32).to_string();
            format!("{os}（错误码 {code}）")
        }
    }
}

/// Start `file` (optionally with arguments and a shell verb) with
/// `ShellExecuteExW`.
#[cfg(windows)]
fn shell_execute(file: &str, args: &[String], verb: Option<&str>) -> Result<(), String> {
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::UI::Shell::{
        SEE_MASK_FLAG_NO_UI, SHELLEXECUTEINFOW, ShellExecuteExW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let wide = |text: &str| -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    };
    let file_w = wide(file);
    let verb_w = verb.map(wide);
    let params = if args.is_empty() {
        None
    } else {
        Some(
            args.iter()
                .map(|arg| quote_windows_arg(arg))
                .collect::<Vec<_>>()
                .join(" "),
        )
    };
    let params_w = params.as_deref().map(wide);

    // SAFETY: the struct is fully initialized below; the wide buffers outlive
    // the ShellExecuteExW call.
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_FLAG_NO_UI;
    info.lpVerb = verb_w.as_ref().map_or(std::ptr::null(), |v| v.as_ptr());
    info.lpFile = file_w.as_ptr();
    info.lpParameters = params_w.as_ref().map_or(std::ptr::null(), |v| v.as_ptr());
    info.nShow = SW_SHOWNORMAL;
    let ok = unsafe { ShellExecuteExW(&mut info) };
    if ok != 0 {
        return Ok(());
    }
    let code = unsafe { GetLastError() };
    Err(format!("无法启动 {file}: {}", shell_error_text(code)))
}

#[cfg(not(windows))]
fn shell_execute(file: &str, args: &[String], verb: Option<&str>) -> Result<(), String> {
    let _ = (file, args, verb);
    Err("仅支持 Windows".into())
}

/// `Get-StartApps` reports classic desktop apps with their full executable path
/// as the AppID (for example `D:\.scoop\apps\geekuninstaller\current\geek.exe`)
/// while packaged apps use AUMIDs such as `Microsoft.WindowsCalculator_...!App`.
/// A path-like AppID is a real file on disk, so it can be revealed in Explorer
/// and elevated just like a shortcut.
pub fn app_id_path(app_id: &str) -> Option<&std::path::Path> {
    let path = std::path::Path::new(app_id);
    if path.is_absolute() && path.is_file() {
        Some(path)
    } else {
        None
    }
}

/// Shell target for a StartApps AppID. Classic desktop apps given as a full
/// path launch directly; packaged apps go through `shell:AppsFolder\<AUMID>`,
/// which `ShellExecuteExW` resolves for us (the shell does the AppID parsing;
/// there is no manual `.lnk` / PE-header handling anywhere).
fn app_id_shell_target(app_id: &str) -> String {
    if app_id_path(app_id).is_some() {
        app_id.to_string()
    } else {
        format!("shell:AppsFolder\\{app_id}")
    }
}

/// Whether `打开文件位置` / `以管理员身份启动` make sense for this action.
pub fn supports_file_actions(action: &Action) -> bool {
    match action {
        Action::LaunchShortcut(_) | Action::Spawn { .. } => true,
        Action::LaunchAppId(app_id) => app_id_path(app_id).is_some(),
        _ => false,
    }
}

/// Launch an action that maps to an external process or URI.
/// UI-only actions (copy, extension, hide, settings) return a descriptive error.
pub fn execute(action: &Action) -> Result<(), String> {
    match action {
        Action::LaunchShortcut(path) => shell_execute(path, &[], None),
        Action::LaunchAppId(app_id) => shell_execute(&app_id_shell_target(app_id), &[], None),
        Action::OpenUri(uri) => shell_execute(uri, &[], None),
        Action::Spawn { program, args } => shell_execute(program, args, None),
        Action::CopyText(_) => Err("copy actions are handled by the launcher".into()),
        Action::OpenExtension { .. } => Err("extension actions are handled by the launcher".into()),
        Action::Hide | Action::OpenSettings => {
            Err("launcher actions are handled by the launcher".into())
        }
    }
}

/// Launch the action elevated: the `runas` verb shows the standard UAC prompt
/// and starts the target as administrator.
pub fn run_as_admin(action: &Action) -> Result<(), String> {
    #[cfg(windows)]
    {
        match action {
            Action::LaunchShortcut(path) => shell_execute(path, &[], Some("runas")),
            Action::Spawn { program, args } => shell_execute(program, args, Some("runas")),
            Action::LaunchAppId(app_id) => match app_id_path(app_id) {
                Some(path) => shell_execute(&path.to_string_lossy(), &[], Some("runas")),
                None => Err("商店应用不支持以管理员身份启动".into()),
            },
            _ => Err("该项目不支持以管理员身份启动".into()),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = action;
        Err("仅支持 Windows".into())
    }
}

/// Open the file's location in Explorer with the file selected.
pub fn reveal_in_explorer(action: &Action) -> Result<(), String> {
    let path = match action {
        Action::LaunchShortcut(path) => path.clone(),
        Action::Spawn { program, .. } => program.clone(),
        Action::LaunchAppId(app_id) => match app_id_path(app_id) {
            Some(path) => path.to_string_lossy().into_owned(),
            None => return Err("商店应用不支持打开文件位置".into()),
        },
        _ => return Err("该项目没有可在资源管理器中定位的文件".into()),
    };
    #[cfg(windows)]
    {
        // `explorer.exe /select,"<path>"` opens the containing folder with the
        // item highlighted. raw_arg keeps the literal quoting intact.
        Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", path))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|err| format!("无法打开文件位置：{err}"))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("仅支持 Windows".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reveal_and_admin_reject_non_file_actions() {
        let open_uri = Action::OpenUri("ms-settings:display".into());
        assert!(reveal_in_explorer(&open_uri).is_err());
        assert!(run_as_admin(&open_uri).is_err());
        let app_id = Action::LaunchAppId("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".into());
        assert!(reveal_in_explorer(&app_id).is_err());
        assert!(run_as_admin(&app_id).is_err());
    }

    #[test]
    fn path_like_start_app_ids_support_file_actions() {
        // Classic desktop apps from `Get-StartApps` carry the full exe path as
        // their AppID (e.g. Geek Uninstaller via Scoop); packaged apps use an
        // AUMID and must keep rejecting reveal / elevation.
        let exe = std::env::current_exe().expect("current exe");
        let exe_id = exe.to_string_lossy().to_string();
        assert!(app_id_path(&exe_id).is_some());
        assert!(supports_file_actions(&Action::LaunchAppId(exe_id)));
        let packaged = Action::LaunchAppId("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".into());
        assert!(app_id_path("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App").is_none());
        assert!(!supports_file_actions(&packaged));
        assert!(!supports_file_actions(&Action::LaunchAppId(r"relative\app.exe".into())));
        assert!(supports_file_actions(&Action::LaunchShortcut("x.lnk".into())));
        assert!(supports_file_actions(&Action::Spawn {
            program: "cmd.exe".into(),
            args: Vec::new()
        }));
        assert!(!supports_file_actions(&Action::OpenUri("ms-settings:display".into())));
    }

    #[test]
    fn start_app_targets_use_shell_apps_folder_for_packaged_ids() {
        let exe = std::env::current_exe().expect("current exe");
        let exe_id = exe.to_string_lossy().to_string();
        assert_eq!(app_id_shell_target(&exe_id), exe_id, "path-like AppIDs launch directly");
        let aumid = "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App";
        assert_eq!(app_id_shell_target(aumid), format!("shell:AppsFolder\\{aumid}"));
    }

    #[test]
    fn execute_rejects_ui_actions() {
        assert!(execute(&Action::Hide).is_err());
        assert!(execute(&Action::OpenSettings).is_err());
        assert!(execute(&Action::CopyText("x".into())).is_err());
    }

    #[test]
    fn quotes_windows_arguments_for_shell_execute() {
        assert_eq!(quote_windows_arg("--flag"), "--flag");
        assert_eq!(quote_windows_arg("sysdm.cpl,EditEnvironmentVariables"), "sysdm.cpl,EditEnvironmentVariables");
        assert_eq!(quote_windows_arg("two words"), "\"two words\"");
        assert_eq!(quote_windows_arg(""), "\"\"");
        assert_eq!(quote_windows_arg("a\"b"), "\"a\\\"b\"");
        // A backslash before the closing quote must be doubled so it does not
        // escape the quote.
        assert_eq!(quote_windows_arg("C:\\dir with space\\"), "\"C:\\dir with space\\\\\"");
        assert_eq!(
            quote_windows_arg("C:\\path with space\\file.txt"),
            "\"C:\\path with space\\file.txt\""
        );
    }

    #[test]
    fn maps_shell_error_codes_to_messages() {
        assert!(shell_error_text(2).contains("找不到"));
        assert!(shell_error_text(3).contains("找不到"));
        assert!(shell_error_text(5).contains("拒绝访问"));
        assert!(shell_error_text(31).contains("没有关联"));
        assert!(shell_error_text(32).contains("DLL"));
        assert!(shell_error_text(740).contains("管理员"));
        assert!(shell_error_text(1223).contains("取消"));
        assert!(!shell_error_text(12345).is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn missing_shortcut_returns_a_descriptive_error() {
        let missing = r"C:\definitely-missing-kite-launch-test.lnk";
        let err = execute(&Action::LaunchShortcut(missing.into())).expect_err("missing shortcut must fail");
        assert!(err.contains("无法启动"), "error was: {err}");
        assert!(err.contains(missing), "error was: {err}");
        assert!(err.contains("找不到"), "error was: {err}");
    }
}
