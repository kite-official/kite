//! Process launching for the non-UI actions.
//!
//! Launches run on a background thread (the launcher keeps its window visible
//! with a launching indicator until the job finishes). Every action is handed
//! to Windows PowerShell's `Start-Process`, which goes through the shell just
//! like double-clicking in Explorer: `.lnk` shortcuts keep their target,
//! arguments and working directory, packaged apps (`shell:AppsFolder\…`) and
//! URI protocols work, console programs get their own window, and the started
//! application runs independently of Kite.
//!
//! PowerShell is spawned through `std::process::Command` with a hidden console
//! (`CREATE_NO_WINDOW`) and waited for: `Start-Process` returns as soon as the
//! target has been handed to the shell, so the wait reports launch failures
//! without ever flashing a console window.

use crate::search::Action;
use std::process::{Command, Stdio};

/// Quote a PowerShell single-quoted string literal (`'` is doubled).
#[cfg(windows)]
fn ps_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

#[cfg(windows)]
fn start_process_script(file: &str, args: &[String], verb: Option<&str>) -> String {
    let mut script = String::from(
        "$OutputEncoding=[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; Start-Process -FilePath ",
    );
    script.push_str(&ps_quote(file));
    if !args.is_empty() {
        script.push_str(" -ArgumentList ");
        for (index, arg) in args.iter().enumerate() {
            if index > 0 {
                script.push(',');
            }
            script.push_str(&ps_quote(arg));
        }
    }
    if let Some(verb) = verb {
        script.push_str(" -Verb ");
        script.push_str(verb);
    }
    script
}

/// Start `file` (optionally with arguments and a shell verb) through the shell.
#[cfg(windows)]
fn launch_via_shell(file: &str, args: &[String], verb: Option<&str>) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let script = start_process_script(file, args, verb);
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|err| format!("无法启动 {file}: {err}"))?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let detail = stderr
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| {
            line.strip_prefix("Start-Process : ")
                .unwrap_or(line)
                .trim_end_matches('。')
                .to_string()
        })
        .filter(|line| !line.is_empty())
        .unwrap_or_else(|| format!("退出码 {}", output.status.code().unwrap_or(-1)));
    Err(format!("无法启动 {file}: {detail}"))
}

#[cfg(not(windows))]
fn launch_via_shell(file: &str, args: &[String], verb: Option<&str>) -> Result<(), String> {
    let _ = (file, args, verb);
    Err("仅支持 Windows".into())
}

/// Launch an action that maps to an external process or URI.
/// UI-only actions (copy, extension, hide, settings) return a descriptive error.
pub fn execute(action: &Action) -> Result<(), String> {
    match action {
        Action::LaunchShortcut(path) => launch_via_shell(path, &[], None),
        Action::LaunchAppId(app_id) => {
            let target = format!("shell:AppsFolder\\{}", app_id);
            launch_via_shell(&target, &[], None)
        }
        Action::OpenUri(uri) => launch_via_shell(uri, &[], None),
        Action::Spawn { program, args } => launch_via_shell(program, args, None),
        Action::CopyText(_) => Err("copy actions are handled by the launcher".into()),
        Action::OpenExtension { .. } => Err("extension actions are handled by the launcher".into()),
        Action::Hide | Action::OpenSettings => {
            Err("launcher actions are handled by the launcher".into())
        }
    }
}

/// Launch the action elevated: `Start-Process -Verb RunAs` shows the standard
/// UAC prompt and starts the target as administrator.
pub fn run_as_admin(action: &Action) -> Result<(), String> {
    #[cfg(windows)]
    {
        match action {
            Action::LaunchShortcut(path) => launch_via_shell(path, &[], Some("RunAs")),
            Action::Spawn { program, args } => launch_via_shell(program, args, Some("RunAs")),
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
    fn execute_rejects_ui_actions() {
        assert!(execute(&Action::Hide).is_err());
        assert!(execute(&Action::OpenSettings).is_err());
        assert!(execute(&Action::CopyText("x".into())).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn builds_start_process_script() {
        assert_eq!(ps_quote("it's"), "'it''s'");
        let script = start_process_script(
            "C:\\Apps\\demo.exe",
            &["--flag".into(), "two words".into()],
            None,
        );
        assert!(script.ends_with(
            "Start-Process -FilePath 'C:\\Apps\\demo.exe' -ArgumentList '--flag','two words'"
        ));
        let elevated = start_process_script("C:\\Apps\\it's.lnk", &[], Some("RunAs"));
        assert!(elevated.ends_with("Start-Process -FilePath 'C:\\Apps\\it''s.lnk' -Verb RunAs"));
    }
}
