//! 旧版 GPUI 协议扩展的测试替身（仅用于验证宿主报错，不是新扩展的模板）。
//!
//! 旧版 Kite（`kite-sdk` 0.1，GPUI 时代）的扩展 DLL 只导出 [`kite_extension_entry_v1`] 作为
//! 入口，由它返回一个内含 GPUI 回调的 `ExtensionDescriptor`；之后宿主再按需解析
//! `kite_extension_input_v1` / `kite_extension_mouse_v1` / `kite_extension_caret_v1` 等可选符号。
//!
//! 新版 Kite 改用 CPUI + Lumen 插件 ABI v1，只认 `lumen_plugin_*` 导出符号。这个 crate 故意
//! **只导出旧的 `kite_extension_entry_v1`**（返回空指针），不导出任何 `lumen_plugin_*` 符号：
//! 把它编译成 DLL 放进扩展目录后，宿主应当明确识别出这是旧版 GPUI 协议，并报告
//! 「旧版 GPUI 协议不兼容」，而不是静默忽略或崩溃。
//!
//! 真实旧版扩展的入口会返回一个有效的 `ExtensionDescriptor`；这里返回空指针即可，因为新版
//! 宿主在检测到旧入口后根本不会调用它。本 crate 不依赖 `kite-sdk` 或 `cpui`，也不需要
//! `kite_extension_input_v1` 之类的桩符号——只有旧入口才用于触发兼容性错误路径。

/// 旧版 GPUI 扩展协议的入口符号（旧宿主通过 `libloading` 解析它）。
///
/// 新版 Kite 不会调用这个函数；返回空指针即可，旧版加载器在探测到该符号后就会停止加载并
/// 报告「旧版 GPUI 协议不兼容」。
#[unsafe(no_mangle)]
pub extern "C" fn kite_extension_entry_v1() -> *const core::ffi::c_void {
    core::ptr::null()
}
