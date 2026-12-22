//! Kite plugin SDK (Kite plugin ABI v1).
//!
//! Plugins are ordinary Rust dynamic libraries (`cdylib`) built against **the same** `cpui`
//! version as Kite. At runtime Kite hands the plugin a `&mut cpui::Ui<'_>` that owns the
//! content region of the launcher; the plugin draws whatever it wants there with the full CPUI
//! widget set, and talks back to the host through [`PluginCtx`] (clipboard, opening links,
//! notifications, changing the search query, closing the launcher).
//!
//! This is the Kite plugin ABI v1, shipped under the `kite-sdk` crate name (crate path
//! `kite_sdk`). The old GPUI-based `kite-sdk` 0.1 extension ABI has been retired; existing
//! extensions must be rewritten against this trait and rebuilt.
//!
//! ```no_run
//! use cpui::{IconName, Ui};
//! use kite_sdk::{export_plugin, HostApi, Plugin, PluginCtx};
//!
//! struct Hello;
//!
//! impl Plugin for Hello {
//!     const ID: &'static str = "hello";
//!     const NAME: &'static str = "Hello";
//!     const KEYWORD: &'static str = "hello";
//!     const DESCRIPTION: &'static str = "A minimal extension";
//!
//!     fn new(_host: &HostApi) -> Self { Self }
//!
//!     fn ui(&mut self, ui: &mut Ui<'_>, ctx: &mut PluginCtx<'_>) {
//!         ui.heading(format_args!("Hello, {}", ctx.query()));
//!         if ui.button("Copy greeting").primary().icon(IconName::Copy).clicked() {
//!             ctx.copy_text("Hello from Kite");
//!         }
//!     }
//! }
//!
//! export_plugin!(Hello);
//! ```
//!
//! # ABI contract
//!
//! The boundary is a plain C ABI (`extern "C"` + `#[repr(C)]` structs). The only Rust type that
//! crosses it is `cpui::Ui`, passed as an opaque pointer and only valid for the duration of the
//! `ui` call. Because of that, a plugin must be compiled with the same CPUI release (0.4.2) and a
//! compatible Rust compiler as the host. [`ABI_VERSION`] is checked when a library is loaded.

use std::ffi::c_void;
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::slice;

use cpui::Ui;

/// Version of the C ABI between Kite and plugin libraries.
///
/// ABI v1 is the required set of `kite_plugin_*` entry points (`abi_version`,
/// `cpui_version`, `manifest`, `create`, `render`, `destroy`). Since kite-sdk
/// 0.3 a plugin may additionally export [`PluginMetadata`] via
/// `kite_plugin_metadata`; it is optional and does not change the ABI version,
/// so plugins built with kite-sdk 0.2 keep loading (with empty/default
/// author, icon, accent and homepage).
pub const ABI_VERSION: u32 = 1;

/// The CPUI release this SDK is built against. Must match the host.
pub const CPUI_VERSION: &str = "0.4.2";

/// A borrowed UTF-8 byte string that crosses the C ABI.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiStr {
    pub ptr: *const u8,
    pub len: usize,
}

impl FfiStr {
    pub const fn from_static(value: &'static str) -> Self {
        Self { ptr: value.as_ptr(), len: value.len() }
    }

    pub const fn empty() -> Self {
        Self { ptr: [].as_ptr(), len: 0 }
    }

    /// Copies the bytes into an owned `String`.
    ///
    /// # Safety
    /// `ptr` must point to `len` readable, initialized bytes (or `len` must be zero).
    pub unsafe fn to_string(self) -> String {
        if self.ptr.is_null() || self.len == 0 {
            return String::new();
        }
        let bytes = unsafe { slice::from_raw_parts(self.ptr, self.len) };
        String::from_utf8_lossy(bytes).into_owned()
    }
}

// SAFETY: `FfiStr` is an immutable (pointer, length) pair. The SDK only ever constructs it from
// `'static` byte slices that stay valid and unmodified for the lifetime of the library, so sharing
// it across threads (for example in a `static` manifest) is sound.
unsafe impl Send for FfiStr {}
unsafe impl Sync for FfiStr {}

impl fmt::Debug for FfiStr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.ptr.is_null() {
            return f.write_str("<null>");
        }
        let bytes = unsafe { slice::from_raw_parts(self.ptr, self.len) };
        write!(f, "{:?}", String::from_utf8_lossy(bytes))
    }
}

/// Callback: copy UTF-8 text to the system clipboard.
pub type CopyTextFn = unsafe extern "C" fn(host: *mut c_void, ptr: *const u8, len: usize);
/// Callback: open a URL or file with the system shell.
pub type OpenUrlFn = unsafe extern "C" fn(host: *mut c_void, ptr: *const u8, len: usize);
/// Callback: show a toast notification inside the launcher.
pub type NotifyFn = unsafe extern "C" fn(host: *mut c_void, ptr: *const u8, len: usize);
/// Callback: replace the text after the plugin keyword in the search box.
pub type SetQueryFn = unsafe extern "C" fn(host: *mut c_void, ptr: *const u8, len: usize);
/// Callback: leave the plugin and return to the launcher search.
pub type CloseFn = unsafe extern "C" fn(host: *mut c_void);
/// Callback: hide the launcher.
pub type HideFn = unsafe extern "C" fn(host: *mut c_void);

/// Services the host exposes to every plugin. Passed to [`Plugin::new`] and kept in [`PluginCtx`].
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HostApi {
    pub abi_version: u32,
    /// CPUI version the host was built with.
    pub cpui_version: FfiStr,
    /// Opaque pointer to the host bridge; pass it back to the callbacks unchanged.
    pub host: *mut c_void,
    pub copy_text: Option<CopyTextFn>,
    pub open_url: Option<OpenUrlFn>,
    pub notify: Option<NotifyFn>,
    pub set_query: Option<SetQueryFn>,
    pub close: Option<CloseFn>,
    pub hide: Option<HideFn>,
}

impl fmt::Debug for HostApi {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostApi")
            .field("abi_version", &self.abi_version)
            .field("cpui_version", &self.cpui_version)
            .finish_non_exhaustive()
    }
}

impl HostApi {
    fn call_str(&self, f: Option<unsafe extern "C" fn(*mut c_void, *const u8, usize)>, text: &str) {
        if let Some(f) = f {
            unsafe { f(self.host, text.as_ptr(), text.len()) };
        }
    }
}

/// Per-frame context handed to [`Plugin::ui`].
pub struct PluginCtx<'a> {
    query: &'a str,
    api: HostApi,
}

impl<'a> PluginCtx<'a> {
    /// The text the user typed after the plugin keyword (leading whitespace removed).
    pub fn query(&self) -> &'a str {
        self.query
    }

    /// Copy `text` to the clipboard. The host shows a confirmation toast.
    pub fn copy_text(&self, text: &str) {
        self.api.call_str(self.api.copy_text, text);
    }

    /// Open a URL or path with the system's default handler. The launcher hides when focus moves.
    pub fn open_url(&self, url: &str) {
        self.api.call_str(self.api.open_url, url);
    }

    /// Show a brief toast message at the bottom of the launcher.
    pub fn notify(&self, message: &str) {
        self.api.call_str(self.api.notify, message);
    }

    /// Replace the text after the plugin keyword in the search box (and keep focus there).
    pub fn set_query(&self, text: &str) {
        self.api.call_str(self.api.set_query, text);
    }

    /// Leave this plugin and return to normal search (clears the query).
    pub fn close(&self) {
        if let Some(f) = self.api.close {
            unsafe { f(self.api.host) };
        }
    }

    /// Hide the launcher. The next time it opens it starts fresh.
    pub fn hide(&self) {
        if let Some(f) = self.api.hide {
            unsafe { f(self.api.host) };
        }
    }

    /// Raw host services, for advanced use.
    pub fn host(&self) -> &HostApi {
        &self.api
    }
}

/// Metadata a plugin library exposes to the launcher. Filled in by [`export_plugin!`].
#[repr(C)]
pub struct PluginManifest {
    pub abi_version: u32,
    pub id: FfiStr,
    pub name: FfiStr,
    pub keyword: FfiStr,
    pub description: FfiStr,
    pub version: FfiStr,
}

impl PluginManifest {
    pub const fn of<P: Plugin>() -> Self {
        Self {
            abi_version: ABI_VERSION,
            id: FfiStr::from_static(P::ID),
            name: FfiStr::from_static(P::NAME),
            keyword: FfiStr::from_static(P::KEYWORD),
            description: FfiStr::from_static(P::DESCRIPTION),
            version: FfiStr::from_static(P::VERSION),
        }
    }
}

/// Optional presentation metadata exported as `kite_plugin_metadata`
/// (kite-sdk 0.3+): author, settings-tile icon/accent and project homepage.
///
/// The launcher reads it when the symbol is present and uses it in
/// 设置 → 扩展管理 (author line, icon tile, 「项目主页」 link). Plugins built
/// with kite-sdk 0.2 (no such export) still load; the host falls back to empty
/// author / generic plug icon / default accent / no homepage link.
#[repr(C)]
pub struct PluginMetadata {
    pub abi_version: u32,
    /// Accent colour for the extension tile: `0xRRGGBB`; `0` = host default.
    pub accent: u32,
    pub author: FfiStr,
    /// CPUI icon name, e.g. `"Timer"` / `"Braces"` / `"Palette"` (see
    /// [`cpui::IconName`]). Empty = host fallback (generic plug icon).
    pub icon: FfiStr,
    /// Project homepage URL (`https://…`); empty = no link.
    pub homepage: FfiStr,
}

impl PluginMetadata {
    pub const fn of<P: Plugin>() -> Self {
        Self {
            abi_version: ABI_VERSION,
            accent: P::ACCENT,
            author: FfiStr::from_static(P::AUTHOR),
            icon: FfiStr::from_static(P::ICON),
            homepage: FfiStr::from_static(P::HOMEPAGE),
        }
    }
}

/// A Kite extension.
///
/// Kite calls [`Plugin::ui`] on every frame while the user's query starts with
/// `KEYWORD` followed by a space. Draw into `ui` as if it were the body of a CPUI app: the region
/// is about 640 × 410 logical pixels, uses the launcher's active theme, and is placed between
/// the search header and the footer.
pub trait Plugin: 'static {
    /// Stable, unique identifier (lowercase, no spaces), e.g. `"qr"`.
    const ID: &'static str;
    /// Display name shown in the launcher and its settings.
    const NAME: &'static str;
    /// Invocation keyword (lowercase, no spaces). Typing `keyword` + space opens the plugin.
    const KEYWORD: &'static str;
    /// One-line description shown in search results and settings.
    const DESCRIPTION: &'static str;
    /// Plugin version.
    const VERSION: &'static str = "0.1.0";
    /// Author / publisher shown in 设置 → 扩展管理 (e.g. `"Kite"`).
    /// Empty = the host falls back to the DLL file name.
    const AUTHOR: &'static str = "";
    /// CPUI icon name for the settings tile, e.g. `"Timer"`, `"Braces"`,
    /// `"Palette"`. Use a variant name from [`cpui::IconName`] (case-insensitive;
    /// `IconName::ALL` lists them). Empty = host fallback (generic plug icon).
    const ICON: &'static str = "";
    /// Accent colour for the settings icon tile and enable switch, `0xRRGGBB`
    /// (e.g. `0x7C9CFF`). `0` = the host's accent colour.
    const ACCENT: u32 = 0;
    /// Project homepage / repository URL (`https://…`), shown as a link in
    /// 设置 → 扩展管理. Empty = no link. Only http/https URLs are opened.
    const HOMEPAGE: &'static str = "";

    /// Creates a fresh instance when the user opens the plugin (`KEYWORD` + space). It lives until
    /// the user leaves the plugin or the launcher hides, so idle plugins hold no resources.
    fn new(host: &HostApi) -> Self;

    /// Draws the plugin's UI region and handles its interactions.
    fn ui(&mut self, ui: &mut Ui<'_>, ctx: &mut PluginCtx<'_>);
}

/// Implementation details used by [`export_plugin!`]. Not a stable API.
#[doc(hidden)]
pub mod __private {
    use super::*;

    struct PluginCell<P: Plugin> {
        plugin: P,
        host: HostApi,
    }

    pub unsafe fn create<P: Plugin>(host: *const HostApi) -> *mut c_void {
        let Some(host) = (unsafe { host.as_ref() }) else {
            return std::ptr::null_mut();
        };
        let host = *host;
        match catch_unwind(AssertUnwindSafe(move || PluginCell { plugin: P::new(&host), host })) {
            Ok(cell) => Box::into_raw(Box::new(cell)) as *mut c_void,
            Err(_) => std::ptr::null_mut(),
        }
    }

    /// Returns 0 on success, 1 if the plugin panicked, 2 on invalid arguments.
    pub unsafe fn render<P: Plugin>(
        instance: *mut c_void,
        ui: *mut c_void,
        query_ptr: *const u8,
        query_len: usize,
    ) -> u32 {
        if instance.is_null() || ui.is_null() {
            return 2;
        }
        let query = if query_ptr.is_null() || query_len == 0 {
            ""
        } else {
            match std::str::from_utf8(unsafe { slice::from_raw_parts(query_ptr, query_len) }) {
                Ok(q) => q,
                Err(_) => return 2,
            }
        };
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let cell = unsafe { &mut *(instance as *mut PluginCell<P>) };
            let ui = unsafe { &mut *(ui as *mut Ui<'_>) };
            let mut ctx = PluginCtx { query, api: cell.host };
            cell.plugin.ui(ui, &mut ctx);
        }));
        match outcome {
            Ok(()) => 0,
            Err(_) => 1,
        }
    }

    pub unsafe fn destroy<P: Plugin>(instance: *mut c_void) {
        if !instance.is_null() {
            drop(unsafe { Box::from_raw(instance as *mut PluginCell<P>) });
        }
    }
}

/// Exports the C ABI entry points for a [`Plugin`] implementation.
///
/// ```ignore
/// export_plugin!(MyPlugin);
/// ```
#[macro_export]
macro_rules! export_plugin {
    ($plugin:ty) => {
        static __KITE_PLUGIN_MANIFEST: $crate::PluginManifest = $crate::PluginManifest::of::<$plugin>();
        static __KITE_PLUGIN_METADATA: $crate::PluginMetadata = $crate::PluginMetadata::of::<$plugin>();

        #[unsafe(no_mangle)]
        pub extern "C" fn kite_plugin_abi_version() -> u32 {
            $crate::ABI_VERSION
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn kite_plugin_cpui_version() -> $crate::FfiStr {
            $crate::FfiStr::from_static($crate::CPUI_VERSION)
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn kite_plugin_manifest() -> *const $crate::PluginManifest {
            &__KITE_PLUGIN_MANIFEST
        }

        /// Optional presentation metadata (kite-sdk 0.3+): author, icon,
        /// accent colour and project homepage.
        #[unsafe(no_mangle)]
        pub extern "C" fn kite_plugin_metadata() -> *const $crate::PluginMetadata {
            &__KITE_PLUGIN_METADATA
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn kite_plugin_create(
            host: *const $crate::HostApi,
        ) -> *mut ::core::ffi::c_void {
            unsafe { $crate::__private::create::<$plugin>(host) }
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn kite_plugin_render(
            instance: *mut ::core::ffi::c_void,
            ui: *mut ::core::ffi::c_void,
            query_ptr: *const u8,
            query_len: usize,
        ) -> u32 {
            unsafe { $crate::__private::render::<$plugin>(instance, ui, query_ptr, query_len) }
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn kite_plugin_destroy(instance: *mut ::core::ffi::c_void) {
            unsafe { $crate::__private::destroy::<$plugin>(instance) }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dummy;

    impl Plugin for Dummy {
        const ID: &'static str = "dummy";
        const NAME: &'static str = "Dummy";
        const KEYWORD: &'static str = "dummy";
        const DESCRIPTION: &'static str = "test plugin";
        const AUTHOR: &'static str = "Kite";
        const ICON: &'static str = "Timer";
        const ACCENT: u32 = 0x7C9CFF;
        const HOMEPAGE: &'static str = "https://example.com/dummy";

        fn new(_host: &HostApi) -> Self {
            Self
        }

        fn ui(&mut self, _ui: &mut Ui<'_>, _ctx: &mut PluginCtx<'_>) {}
    }

    /// A plugin that uses only the original ABI-v1 constants (kite-sdk 0.2 style).
    struct Minimal;

    impl Plugin for Minimal {
        const ID: &'static str = "minimal";
        const NAME: &'static str = "Minimal";
        const KEYWORD: &'static str = "minimal";
        const DESCRIPTION: &'static str = "minimal plugin";

        fn new(_host: &HostApi) -> Self {
            Self
        }

        fn ui(&mut self, _ui: &mut Ui<'_>, _ctx: &mut PluginCtx<'_>) {}
    }

    #[test]
    fn abi_constants_are_pinned() {
        assert_eq!(ABI_VERSION, 1);
        assert_eq!(CPUI_VERSION, "0.4.2");
    }

    #[test]
    fn manifest_reads_plugin_constants() {
        let manifest = PluginManifest::of::<Dummy>();
        assert_eq!(manifest.abi_version, ABI_VERSION);
        unsafe {
            assert_eq!(manifest.id.to_string(), "dummy");
            assert_eq!(manifest.name.to_string(), "Dummy");
            assert_eq!(manifest.keyword.to_string(), "dummy");
            assert_eq!(manifest.description.to_string(), "test plugin");
            assert_eq!(manifest.version.to_string(), "0.1.0");
        }
    }

    #[test]
    fn metadata_reads_author_icon_accent_and_homepage() {
        let metadata = PluginMetadata::of::<Dummy>();
        assert_eq!(metadata.abi_version, ABI_VERSION);
        assert_eq!(metadata.accent, 0x7C9CFF);
        unsafe {
            assert_eq!(metadata.author.to_string(), "Kite");
            assert_eq!(metadata.icon.to_string(), "Timer");
            assert_eq!(metadata.homepage.to_string(), "https://example.com/dummy");
        }
    }

    #[test]
    fn metadata_defaults_to_empty_for_minimal_plugins() {
        let metadata = PluginMetadata::of::<Minimal>();
        assert_eq!(metadata.abi_version, ABI_VERSION);
        assert_eq!(metadata.accent, 0);
        unsafe {
            assert_eq!(metadata.author.to_string(), "");
            assert_eq!(metadata.icon.to_string(), "");
            assert_eq!(metadata.homepage.to_string(), "");
        }
    }

    #[test]
    fn ffi_str_handles_empty_and_invalid_pointer() {
        assert_eq!(unsafe { FfiStr::empty().to_string() }, "");
        let null = FfiStr { ptr: std::ptr::null(), len: 4 };
        assert_eq!(unsafe { null.to_string() }, "");
        assert_eq!(format!("{:?}", null), "<null>");
    }

    #[test]
    fn render_reports_invalid_arguments() {
        unsafe {
            assert_eq!(__private::render::<Dummy>(std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null(), 0), 2);
            let mut instance = 0u8;
            let mut ui = 0u8;
            let ptr = &mut instance as *mut u8 as *mut c_void;
            let ui_ptr = &mut ui as *mut u8 as *mut c_void;
            let invalid = [0xFFu8];
            assert_eq!(__private::render::<Dummy>(ptr, ui_ptr, invalid.as_ptr(), invalid.len()), 2);
            __private::destroy::<Dummy>(std::ptr::null_mut());
        }
    }
}
