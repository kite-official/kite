//! Kite launcher library: CPUI-based launcher application, Win32 integration and
//! the offscreen preview entry point (`kite-preview`) share these modules.

use kite_sdk::CPUI_VERSION;

/// One-line version banner used by `kite --version` and the preview tool.
pub fn version_line() -> String {
    format!(
        "kite {} · cpui {} · plugin-abi {}",
        env!("CARGO_PKG_VERSION"),
        CPUI_VERSION,
        kite_sdk::ABI_VERSION
    )
}
