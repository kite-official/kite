//! Process launching for the non-UI actions.

use crate::search::Action;
use std::process::Command;
#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
fn wide(text: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(text)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

#[cfg(windows)]
fn shell_open(verb: &str, target: &str, parameters: Option<&str>) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let verb_w = wide(verb);
    let target_w = wide(target);
    let params_w = parameters.map(wide);
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb_w.as_ptr(),
            target_w.as_ptr(),
            params_w
                .as_ref()
                .map_or(std::ptr::null(), |params| params.as_ptr()),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecute returns a value > 32 on success.
    let code = result as isize;
    if code > 32 {
        Ok(())
    } else if verb == "runas" && code == 5 {
        Err("未获得管理员权限（已取消或权限不足）".into())
    } else {
        Err(format!(
            "ShellExecuteW failed for {:?} (code {})",
            target, code
        ))
    }
}

fn spawn_detached(program: &str, args: &[String]) -> Result<(), String> {
    let mut command = Command::new(program);
    command.args(args);
    #[cfg(windows)]
    {
        // CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS so console tools do not
        // tie their lifetime to Kite.
        command.creation_flags(0x0000_0200 | 0x0000_0008);
    }
    command
        .spawn()
        .map(|_| ())
        .map_err(|err| format!("无法启动 {}: {}", program, err))
}

/// Open the file's location in Explorer with the file selected.
pub fn reveal_in_explorer(action: &Action) -> Result<(), String> {
    let path = match action {
        Action::LaunchShortcut(path) => path.clone(),
        Action::Spawn { program, .. } => program.clone(),
        Action::LaunchAppId(_) => return Err("商店应用不支持打开文件位置".into()),
        _ => return Err("该项目没有可在资源管理器中定位的文件".into()),
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // `explorer.exe /select,"<path>"` opens the containing folder with the
        // item highlighted. raw_arg keeps the literal quoting intact.
        Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", path))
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

/// Launch the action elevated via the `runas` shell verb (UAC prompt).
pub fn run_as_admin(action: &Action) -> Result<(), String> {
    #[cfg(windows)]
    {
        match action {
            Action::LaunchShortcut(path) => shell_open("runas", path, None),
            Action::Spawn { program, args } => {
                let joined = args
                    .iter()
                    .map(|arg| {
                        if arg.contains(' ') && !arg.starts_with('"') {
                            format!("\"{arg}\"")
                        } else {
                            arg.clone()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                shell_open("runas", program, if joined.is_empty() { None } else { Some(&joined) })
            }
            Action::LaunchAppId(_) => Err("商店应用不支持以管理员身份启动".into()),
            _ => Err("该项目不支持以管理员身份启动".into()),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = action;
        Err("仅支持 Windows".into())
    }
}

/// Launch an action that maps to an external process or URI.
/// UI-only actions (copy, extension, hide, quit) return a descriptive error.
pub fn execute(action: &Action) -> Result<(), String> {
    match action {
        Action::LaunchShortcut(path) => {
            #[cfg(windows)]
            {
                if shell_open("open", path, None).is_ok() {
                    return Ok(());
                }
            }
            spawn_detached("explorer.exe", std::slice::from_ref(path))
        }
        Action::LaunchAppId(app_id) => {
            let target = format!("shell:AppsFolder\\{}", app_id);
            spawn_detached("explorer.exe", &[target])
        }
        Action::OpenUri(uri) => {
            #[cfg(windows)]
            {
                if shell_open("open", uri, None).is_ok() {
                    return Ok(());
                }
            }
            spawn_detached("explorer.exe", std::slice::from_ref(uri))
        }
        Action::Spawn { program, args } => spawn_detached(program, args),
        Action::CopyText(_) => Err("copy actions are handled by the launcher".into()),
        Action::OpenExtension { .. } => Err("extension actions are handled by the launcher".into()),
        Action::Hide | Action::Quit | Action::OpenSettings => {
            Err("launcher actions are handled by the launcher".into())
        }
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
}
