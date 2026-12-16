//! Embeds the application icon into the Windows executable's PE resources.
//!
//! The window icon is also set at runtime (`hitkit::app_icon`), but the shell
//! uses the embedded resource for Start Menu / Desktop shortcuts, Explorer and
//! the taskbar button before the window exists. Without it installer
//! shortcuts fall back to the generic executable icon.
//!
//! No third-party crate is used: `build.rs` locates `rc.exe` (MSVC / Windows
//! SDK), `windres.exe` (GNU) or `llvm-rc.exe` and compiles a tiny `.rc`
//! script into a resource object passed to the linker. When no resource
//! compiler is available the build still succeeds, just without the embedded
//! icon.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn parse_version(value: &str) -> Vec<u64> {
    value
        .split('.')
        .filter_map(|part| part.parse::<u64>().ok())
        .collect()
}

/// Find `<root>\<versioned-subdir>\<relative>\<exe>`, preferring the newest
/// versioned subdirectory.
fn find_versioned(roots: &[PathBuf], relative: &str, exe: &str) -> Option<PathBuf> {
    let mut matches: Vec<(String, PathBuf)> = Vec::new();
    for root in roots {
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let candidate = entry.path().join(relative).join(exe);
            if candidate.is_file() {
                let key = entry.file_name().to_string_lossy().into_owned();
                matches.push((key, candidate));
            }
        }
    }
    matches.sort_by(|a, b| parse_version(&b.0).cmp(&parse_version(&a.0)));
    matches.into_iter().next().map(|(_, path)| path)
}

fn find_in_path(names: &[&str]) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    for dir in env::split_paths(&path) {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn locate_compiler() -> Option<(PathBuf, &'static str)> {
    if let Some(explicit) = env::var_os("KITE_RC") {
        let path = PathBuf::from(explicit);
        if path.is_file() {
            return Some((path, "rc"));
        }
    }

    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let arch_dir = match arch.as_str() {
        "x86" => "x86",
        "aarch64" => "arm64",
        _ => "x64",
    };

    let mut program_files_roots: Vec<PathBuf> = Vec::new();
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(program_files) = env::var_os(var) {
            program_files_roots.push(PathBuf::from(program_files));
        }
    }

    // Windows SDK: %ProgramFiles(x86)%\Windows Kits\10\bin\<ver>\<arch>\rc.exe
    let kits_roots: Vec<PathBuf> = program_files_roots
        .iter()
        .map(|root| root.join("Windows Kits").join("10").join("bin"))
        .collect();
    if let Some(path) = find_versioned(&kits_roots, arch_dir, "rc.exe") {
        return Some((path, "rc"));
    }

    // Visual Studio toolset: ...\VC\Tools\MSVC\<ver>\bin\Hostx64\<arch>\rc.exe
    let mut msvc_roots: Vec<PathBuf> = Vec::new();
    for root in &program_files_roots {
        let vs = root.join("Microsoft Visual Studio");
        let Ok(years) = fs::read_dir(&vs) else {
            continue;
        };
        for year in years.flatten() {
            let Ok(editions) = fs::read_dir(year.path()) else {
                continue;
            };
            for edition in editions.flatten() {
                let tools = edition.path().join("VC").join("Tools").join("MSVC");
                if tools.is_dir() {
                    msvc_roots.push(tools);
                }
            }
        }
    }
    let host_relative = format!("bin\\Hostx64\\{arch_dir}");
    if let Some(path) = find_versioned(&msvc_roots, &host_relative, "rc.exe") {
        return Some((path, "rc"));
    }

    if let Some(path) = find_in_path(&["rc.exe"]) {
        return Some((path, "rc"));
    }
    if let Some(path) = find_in_path(&["windres.exe"]) {
        return Some((path, "windres"));
    }
    if let Some(path) = find_in_path(&["llvm-rc.exe"]) {
        return Some((path, "llvm-rc"));
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../assets/kite.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    // The shared icon assets live at the workspace root, not inside the crate.
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let icon = manifest_dir.join("..").join("..").join("assets").join("kite.ico");
    if !icon.is_file() {
        println!(
            "cargo:warning={} is missing; executable icon not embedded",
            icon.display()
        );
        return;
    }
    let icon = icon.canonicalize().unwrap_or(icon);
    // `canonicalize()` yields a verbatim `\\?\C:\...` path, which rc.exe does
    // not accept in resource scripts. Forward slashes also avoid rc.exe
    // interpreting backslash sequences in the quoted filename as C escapes.
    let icon_display = icon
        .to_string_lossy()
        .replace("\\\\?\\", "")
        .replace('\\', "/");
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());

    // Generated in OUT_DIR so the source tree stays clean; the icon path is
    // absolute because rc.exe/windres resolve relative paths differently.
    let rc_path = out_dir.join("kite-icon.rc");
    let rc_contents = format!("1 ICON \"{}\"\n", icon_display);
    if let Err(error) = fs::write(&rc_path, rc_contents) {
        println!("cargo:warning=failed to write {}: {error}", rc_path.display());
        return;
    }

    let Some((compiler, kind)) = locate_compiler() else {
        println!(
            "cargo:warning=no Windows resource compiler (rc.exe / windres.exe) found; \
             executable icon not embedded"
        );
        return;
    };

    let res_path = out_dir.join("kite-icon.res");
    let output = match kind {
        "rc" => Command::new(&compiler)
            .arg("/nologo")
            .arg("/fo")
            .arg(&res_path)
            .arg(&rc_path)
            .output(),
        "windres" => Command::new(&compiler)
            .arg(&rc_path)
            .arg("-O")
            .arg("coff")
            .arg("-o")
            .arg(&res_path)
            .output(),
        _ => Command::new(&compiler)
            .arg("/fo")
            .arg(&res_path)
            .arg(&rc_path)
            .output(),
    };

    match output {
        Ok(output) if output.status.success() && res_path.is_file() => {
            println!("cargo:rustc-link-arg-bins={}", res_path.display());
        }
        Ok(output) => {
            println!(
                "cargo:warning=resource compiler {} failed ({}): {}{}",
                compiler.display(),
                output.status,
                String::from_utf8_lossy(&output.stdout).trim(),
                String::from_utf8_lossy(&output.stderr).trim(),
            );
        }
        Err(error) => {
            println!(
                "cargo:warning=failed to run resource compiler {}: {error}; \
                 executable icon not embedded",
                compiler.display()
            );
        }
    }
}
