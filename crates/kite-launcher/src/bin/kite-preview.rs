//! Offscreen preview renderer for Kite (placeholder — filled in by the UI phase).

use std::process::ExitCode;

fn main() -> ExitCode {
    eprintln!("kite-preview: {}", kite_launcher::version_line());
    ExitCode::from(2)
}
