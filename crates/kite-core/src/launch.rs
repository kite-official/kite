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
    if (result as isize) > 32 {
        Ok(())
    } else {
        Err(format!(
            "ShellExecuteW failed for {:?} (code {})",
            target, result as isize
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
