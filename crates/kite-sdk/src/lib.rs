//! Kite extension SDK — build native GPUI extensions as `cdylib` DLLs.
//!
//! An extension is a Rust crate that depends on `kite-sdk`, implements the
//! [`Extension`] trait (a GPUI entity) and exposes itself with
//! [`export_extension!`]. Kite loads `*.dll` files from its `extensions/`
//! folder, reads the exported [`ExtensionDescriptor`] and hosts the extension's
//! GPUI view inside the launcher window.
//!
//! # ABI notes
//!
//! Extension views are native GPUI elements created by the DLL. The DLL and
//! the launcher must therefore be built with the same `kite-sdk` + `gpui`
//! versions and a compatible Rust toolchain. Rebuild extensions after
//! upgrading Kite; the loader rejects descriptors with a different
//! [`ABI_VERSION`].

use gpui::prelude::*;
use gpui::{AnyElement, App, ClipboardItem, Context, Entity, IntoElement, Render, WeakEntity, Window, div};
use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::Arc;

/// Version of the descriptor / callback ABI. Bump whenever the layout of
/// [`ExtensionDescriptor`] or the host/plugin contract changes.
pub const ABI_VERSION: u32 = 0x0001_0002;

/// A simple `(ptr, len)` UTF-8 string usable in `#[repr(C)]` descriptors.
#[derive(Clone, Copy, Debug)]
pub struct KiteStr {
    ptr: *const u8,
    len: usize,
}

// KiteStr only ever points to immutable, valid UTF-8 data.
unsafe impl Send for KiteStr {}
unsafe impl Sync for KiteStr {}

impl KiteStr {
    /// Create from a `'static` string (used by [`export_extension!`]).
    pub const fn from_static(text: &'static str) -> Self {
        Self {
            ptr: text.as_ptr(),
            len: text.len(),
        }
    }

    /// Create a transient view of `text`. The resulting `KiteStr` must not
    /// outlive `text`.
    pub fn from_str(text: &str) -> Self {
        Self {
            ptr: text.as_ptr(),
            len: text.len(),
        }
    }

    /// Borrow the string. Only valid while the backing memory is alive (DLL
    /// static data for descriptors, or the caller's string for transient use).
    pub fn as_str(&self) -> &str {
        if self.ptr.is_null() || self.len == 0 {
            return "";
        }
        // SAFETY: callers only construct KiteStr from valid UTF-8 that
        // outlives this borrow.
        unsafe {
            let bytes = std::slice::from_raw_parts(self.ptr, self.len);
            std::str::from_utf8_unchecked(bytes)
        }
    }
}

/// One searchable command exposed by an extension. The primary `keyword`
/// is matched in search (typing it lists the command first) and pressing
/// Enter opens the custom extension view; `keywords` holds comma separated
/// aliases and extra search terms.
#[repr(C)]
pub struct CommandDescriptor {
    pub keyword: KiteStr,
    pub keywords: KiteStr,
    pub title: KiteStr,
    pub subtitle: KiteStr,
    pub icon: KiteStr,
    pub accent: u32,
}

/// Host-side view of a running extension instance. The launcher owns this
/// entity; the DLL's generated callbacks drive it.
pub struct HostView {
    instance: *mut c_void,
    render: RenderFn,
    destroy: DestroyFn,
    init_error: Option<String>,
    /// Invoked when the extension calls [`ExtensionHost::close`]. Shared with
    /// [`HostCtx`] so the host can re-bind it (for example after detaching the
    /// view into its own window).
    on_close: Option<Rc<RefCell<Box<dyn Fn(&mut App)>>>>,
    /// Keeps the callback context alive while the DLL holds a `HostHandle`.
    #[allow(dead_code)]
    host_ctx: Option<Arc<HostCtx>>,
}

/// State shared between the launcher and a DLL through [`HostHandle`]. It is
/// allocated by the launcher and only accessed through the C-style callbacks
/// below, so the DLL never needs to know the launcher's Rust `TypeId`s.
struct HostCtx {
    view: WeakEntity<HostView>,
    on_close: Rc<RefCell<Box<dyn Fn(&mut App)>>>,
}

unsafe extern "C" fn host_ctx_add_ref(ctx: *mut c_void) {
    unsafe { Arc::increment_strong_count(ctx as *const HostCtx) };
}

unsafe extern "C" fn host_ctx_release(ctx: *mut c_void) {
    unsafe { Arc::decrement_strong_count(ctx as *const HostCtx) };
}

unsafe extern "C" fn host_ctx_notify(ctx: *mut c_void, cx: &mut App) {
    let ctx = unsafe { &*(ctx as *const HostCtx) };
    if let Some(view) = ctx.view.upgrade() {
        view.update(cx, |_view, cx| cx.notify());
    }
}

unsafe extern "C" fn host_ctx_close(ctx: *mut c_void, cx: &mut App) {
    let ctx = unsafe { &*(ctx as *const HostCtx) };
    // Temporarily swap in a no-op so the callback can be invoked without
    // holding the borrow and repeated close calls cannot recurse forever.
    let callback = {
        let mut slot = ctx.on_close.borrow_mut();
        std::mem::replace(&mut *slot, Box::new(|_| {}))
    };
    callback(cx);
    *ctx.on_close.borrow_mut() = callback;
}

/// Opaque, versioned handle to the host services owned by the launcher.
///
/// Passed by value in [`ExtensionDescriptor`]'s create callback. It holds one
/// reference to the launcher's [`HostCtx`]; [`ExtensionHost`] clones/drops it
/// with `add_ref` / `release`. All calls cross the DLL boundary as plain
/// pointers and GPUI references, never as launcher-owned Rust type identity.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HostHandle {
    ctx: *mut c_void,
    add_ref: unsafe extern "C" fn(*mut c_void),
    release: unsafe extern "C" fn(*mut c_void),
    notify: unsafe extern "C" fn(*mut c_void, &mut App),
    close: unsafe extern "C" fn(*mut c_void, &mut App),
}

impl HostHandle {
    fn from_ctx(ctx: &Arc<HostCtx>) -> Self {
        Self {
            ctx: Arc::into_raw(Arc::clone(ctx)) as *mut c_void,
            add_ref: host_ctx_add_ref,
            release: host_ctx_release,
            notify: host_ctx_notify,
            close: host_ctx_close,
        }
    }
}

type CreateFn = unsafe fn(&mut App, HostHandle, KiteStr, KiteStr) -> *mut c_void;
type RenderFn = unsafe fn(*mut c_void, &mut Window, &mut Context<HostView>) -> AnyElement;
type DestroyFn = unsafe fn(*mut c_void);

/// Static metadata + callbacks exported by every extension DLL through
/// `kite_extension_entry_v1`.
#[repr(C)]
pub struct ExtensionDescriptor {
    pub abi_version: u32,
    pub id: KiteStr,
    pub name: KiteStr,
    pub version: KiteStr,
    pub author: KiteStr,
    pub description: KiteStr,
    pub icon: KiteStr,
    pub accent: u32,
    pub commands: *const CommandDescriptor,
    pub command_count: usize,
    #[doc(hidden)]
    pub create: CreateFn,
    #[doc(hidden)]
    pub render: RenderFn,
    #[doc(hidden)]
    pub destroy: DestroyFn,
}

// The descriptor is immutable static data inside the DLL.
unsafe impl Send for ExtensionDescriptor {}
unsafe impl Sync for ExtensionDescriptor {}

impl ExtensionDescriptor {
    pub fn id(&self) -> &str {
        self.id.as_str()
    }
    pub fn name(&self) -> &str {
        self.name.as_str()
    }
    pub fn version(&self) -> &str {
        self.version.as_str()
    }
    pub fn author(&self) -> &str {
        self.author.as_str()
    }
    pub fn description(&self) -> &str {
        self.description.as_str()
    }
    pub fn icon(&self) -> &str {
        self.icon.as_str()
    }
    pub fn commands(&self) -> &[CommandDescriptor] {
        if self.commands.is_null() || self.command_count == 0 {
            return &[];
        }
        // SAFETY: the descriptor owns a static array of `command_count` items.
        unsafe { std::slice::from_raw_parts(self.commands, self.command_count) }
    }
}

impl CommandDescriptor {
    pub fn keyword(&self) -> &str {
        self.keyword.as_str()
    }
    pub fn keywords(&self) -> &str {
        self.keywords.as_str()
    }
    pub fn title(&self) -> &str {
        self.title.as_str()
    }
    pub fn subtitle(&self) -> &str {
        self.subtitle.as_str()
    }
    pub fn icon(&self) -> &str {
        self.icon.as_str()
    }
}

impl HostView {
    /// Instantiate an extension command. Returns a host entity that renders the
    /// extension's native GPUI view. `desc` must stay valid for the lifetime of
    /// the returned entity (the launcher keeps its library loaded).
    pub fn open(
        cx: &mut App,
        desc: &'static ExtensionDescriptor,
        command_index: usize,
        args: &str,
        on_close: impl Fn(&mut App) + 'static,
    ) -> Entity<HostView> {
        let create = desc.create;
        let render = desc.render;
        let destroy = desc.destroy;
        let on_close: Rc<RefCell<Box<dyn Fn(&mut App)>>> =
            Rc::new(RefCell::new(Box::new(on_close)));
        let keyword = desc
            .commands()
            .get(command_index)
            .map(|command| command.keyword().to_string());
        let args_owned = args.to_string();

        cx.new(move |cx| {
            let Some(keyword) = keyword else {
                return HostView {
                    instance: std::ptr::null_mut(),
                    render,
                    destroy,
                    init_error: Some(format!(
                        "命令索引 {} 超出范围（desc: {}）",
                        command_index,
                        desc.id()
                    )),
                    on_close: None,
                    host_ctx: None,
                };
            };

            let host_view = cx.entity();
            let host_ctx = Arc::new(HostCtx {
                view: host_view.downgrade(),
                on_close: Rc::clone(&on_close),
            });
            let handle = HostHandle::from_ctx(&host_ctx);
            let created = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
                create(
                    cx,
                    handle,
                    KiteStr::from_str(&keyword),
                    KiteStr::from_str(&args_owned),
                )
            }));

            match created {
                Ok(instance) if !instance.is_null() => HostView {
                    instance,
                    render,
                    destroy,
                    init_error: None,
                    on_close: Some(on_close),
                    host_ctx: Some(host_ctx),
                },
                Ok(_) => HostView {
                    instance: std::ptr::null_mut(),
                    render,
                    destroy,
                    init_error: Some("扩展初始化返回了空指针".into()),
                    on_close: None,
                    host_ctx: None,
                },
                Err(payload) => HostView {
                    instance: std::ptr::null_mut(),
                    render,
                    destroy,
                    init_error: Some(format!(
                        "扩展初始化失败：{}",
                        panic_message(payload.as_ref())
                    )),
                    on_close: None,
                    host_ctx: None,
                },
            }
        })
    }

    pub fn is_ok(&self) -> bool {
        self.init_error.is_none() && !self.instance.is_null()
    }

    /// Raw pointer to the DLL-side extension instance. It stays valid for as
    /// long as this host view is alive. The launcher uses it to invoke optional
    /// extension exports (for example `kite_extension_input_v1`) that are not
    /// part of the versioned descriptor layout.
    pub fn instance_ptr(&self) -> *mut c_void {
        self.instance
    }

    /// Replace the callback invoked by [`ExtensionHost::close`].
    ///
    /// The launcher uses this when an extension view is detached into its own
    /// window: closing then removes that window instead of returning to search.
    pub fn set_on_close(&mut self, on_close: impl Fn(&mut App) + 'static) {
        if let Some(slot) = &self.on_close {
            *slot.borrow_mut() = Box::new(on_close);
        }
    }

    fn error_view(&self, title: &str, detail: &str) -> AnyElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_1()
            .text_color(gpui::rgb(0xFF8A8A))
            .child(title.to_string())
            .child(
                div()
                    .text_size(gpui::px(12.))
                    .text_color(gpui::rgb(0x9AA3B8))
                    .child(detail.to_string()),
            )
            .into_any_element()
    }
}

impl Render for HostView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(error) = &self.init_error {
            return self.error_view("扩展初始化失败", error);
        }
        if self.instance.is_null() {
            return div().into_any_element();
        }

        let render = self.render;
        let instance = self.instance;
        let rendered = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            render(instance, window, cx)
        }));

        match rendered {
            Ok(element) => element,
            Err(payload) => {
                let message = panic_message(payload.as_ref());
                self.init_error = Some(message.clone());
                self.error_view("扩展渲染时发生错误", &message)
            }
        }
    }
}

impl Drop for HostView {
    fn drop(&mut self) {
        if !self.instance.is_null() {
            let destroy = self.destroy;
            let instance = self.instance;
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
                destroy(instance);
            }));
            self.instance = std::ptr::null_mut();
        }
    }
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_string()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "未知 panic".to_string()
    }
}

/// Handle passed to every extension instance. It exposes the trigger keyword,
/// typed arguments and safe host services such as clipboard access, closing
/// the extension view and requesting a re-render.
pub struct ExtensionHost {
    handle: HostHandle,
    keyword: Arc<str>,
    args: Arc<str>,
}

impl ExtensionHost {
    #[doc(hidden)]
    pub fn new(handle: HostHandle, keyword: String, args: String) -> Self {
        Self {
            handle,
            keyword: Arc::from(keyword),
            args: Arc::from(args),
        }
    }

    /// The keyword or alias that opened this command (e.g. `"timer"`).
    pub fn keyword(&self) -> &str {
        &self.keyword
    }

    /// Arguments typed after the keyword when the command was activated.
    pub fn args(&self) -> &str {
        &self.args
    }

    /// Ask Kite to re-render the host view. Call this after mutating state
    /// from an event handler or a background task.
    pub fn notify(&self, cx: &mut App) {
        unsafe { (self.handle.notify)(self.handle.ctx, cx) };
    }

    /// Close the extension view and return to search.
    pub fn close(&self, cx: &mut App) {
        unsafe { (self.handle.close)(self.handle.ctx, cx) };
    }

    /// Copy text to the system clipboard.
    pub fn copy_to_clipboard(&self, cx: &mut App, text: impl AsRef<str>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text.as_ref().to_string()));
    }
}

impl Clone for ExtensionHost {
    fn clone(&self) -> Self {
        unsafe { (self.handle.add_ref)(self.handle.ctx) };
        Self {
            handle: self.handle,
            keyword: Arc::clone(&self.keyword),
            args: Arc::clone(&self.args),
        }
    }
}

impl Drop for ExtensionHost {
    fn drop(&mut self) {
        unsafe { (self.handle.release)(self.handle.ctx) };
    }
}

/// Trait implemented by every native extension. It is a regular GPUI view:
/// `Self` is stored in an `Entity`, `render` returns GPUI elements and event
/// handlers use `cx.listener(...)`.
///
/// Call [`ExtensionHost::notify`] whenever state changes so the launcher's
/// host view re-renders (a plain `cx.notify()` only marks your own entity).
pub trait Extension: Sized + 'static {
    /// Create the extension state. `cx` is the entity context, `host` provides
    /// keyword/args and host services.
    fn new(cx: &mut Context<Self>, host: &ExtensionHost) -> Self;

    /// Render the custom UI. It is placed inside Kite's extension area and
    /// should fill the available space (`size_full`).
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement;
}

/// Re-exported GPUI so extensions and the launcher are guaranteed to compile
/// against the exact same version and feature set.
pub use gpui;

/// Convenience prelude for extension crates.
pub mod prelude {
    pub use crate::{Extension, ExtensionHost};
    pub use gpui::prelude::*;
    pub use gpui::{
        AnyElement, App, Entity, SharedString, Task, Window, canvas, div, hsla, linear_color_stop,
        linear_gradient, point, px, rgb, rgba, size, transparent_black,
    };
}

/// Export an extension DLL. See the `kite-ext-color` template repository for
/// a complete example. The macro generates `kite_extension_entry_v1` plus the native
/// create/render/destroy callbacks.
#[macro_export]
macro_rules! export_extension {
    (
        extension: $ty:ty,
        id: $id:literal,
        name: $name:literal,
        version: $version:literal,
        author: $author:literal,
        description: $description:literal,
        icon: $icon:literal,
        accent: $accent:expr,
        commands: [
            $(
                {
                    keyword: $keyword:literal,
                    keywords: $keywords:literal,
                    title: $title:literal,
                    subtitle: $subtitle:literal,
                    icon: $cmd_icon:literal,
                    accent: $cmd_accent:expr $(,)?
                }
            ),+ $(,)?
        ] $(,)?
    ) => {
        const __KITE_COMMANDS: &[$crate::CommandDescriptor] = &[
            $(
                $crate::CommandDescriptor {
                    keyword: $crate::KiteStr::from_static($keyword),
                    keywords: $crate::KiteStr::from_static($keywords),
                    title: $crate::KiteStr::from_static($title),
                    subtitle: $crate::KiteStr::from_static($subtitle),
                    icon: $crate::KiteStr::from_static($cmd_icon),
                    accent: $cmd_accent,
                }
            ),+
        ];

        struct __KiteInstance {
            entity: $crate::gpui::Entity<$ty>,
            _host: $crate::ExtensionHost,
        }

        unsafe fn __kite_create(
            cx: &mut $crate::gpui::App,
            host_handle: $crate::HostHandle,
            keyword: $crate::KiteStr,
            args: $crate::KiteStr,
        ) -> *mut ::core::ffi::c_void {
            let keyword = keyword.as_str().to_string();
            let args = args.as_str().to_string();
            let host = $crate::ExtensionHost::new(host_handle, keyword, args);
            let host_for_new = host.clone();
            let entity = cx.new(move |cx| <$ty as $crate::Extension>::new(cx, &host_for_new));
            let instance = __KiteInstance {
                entity,
                _host: host,
            };
            ::std::boxed::Box::into_raw(::std::boxed::Box::new(instance)) as *mut ::core::ffi::c_void
        }

        unsafe fn __kite_render(
            instance: *mut ::core::ffi::c_void,
            window: &mut $crate::gpui::Window,
            cx: &mut $crate::gpui::Context<$crate::HostView>,
        ) -> $crate::gpui::AnyElement {
            let instance = unsafe { &*(instance as *const __KiteInstance) };
            instance.entity.update(cx, |ext, cx| {
                use $crate::gpui::IntoElement as _;
                <$ty as $crate::Extension>::render(ext, window, cx).into_any_element()
            })
        }

        unsafe fn __kite_destroy(instance: *mut ::core::ffi::c_void) {
            if !instance.is_null() {
                unsafe {
                    ::std::mem::drop(::std::boxed::Box::from_raw(instance as *mut __KiteInstance));
                }
            }
        }

        static __KITE_DESCRIPTOR: $crate::ExtensionDescriptor = $crate::ExtensionDescriptor {
            abi_version: $crate::ABI_VERSION,
            id: $crate::KiteStr::from_static($id),
            name: $crate::KiteStr::from_static($name),
            version: $crate::KiteStr::from_static($version),
            author: $crate::KiteStr::from_static($author),
            description: $crate::KiteStr::from_static($description),
            icon: $crate::KiteStr::from_static($icon),
            accent: $accent,
            commands: __KITE_COMMANDS.as_ptr(),
            command_count: __KITE_COMMANDS.len(),
            create: __kite_create,
            render: __kite_render,
            destroy: __kite_destroy,
        };

        #[unsafe(no_mangle)]
        pub extern "C" fn kite_extension_entry_v1() -> *const $crate::ExtensionDescriptor {
            &__KITE_DESCRIPTOR
        }
    };
}
