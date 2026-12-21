# kite-ext-legacy-extension（测试替身）

这是一个**故意过时**的扩展 DLL，用于验证新版 Kite 对旧版 GPUI 协议扩展的报错路径，不是新扩展的
模板，请不要把它当示例学习。

- 旧版 Kite（`kite-sdk` 0.1 / GPUI）的扩展只导出 `kite_extension_entry_v1`（以及可选的
  `kite_extension_input_v1` / `kite_extension_mouse_v1` / `kite_extension_caret_v1`），由入口
  返回一个包含 GPUI 回调的 `ExtensionDescriptor`。
- 新版 Kite 改用 CPUI + Lumen 插件 ABI v1，只认 `lumen_plugin_*` 符号。本 crate **只导出**
  `kite_extension_entry_v1`（返回空指针），不依赖 `kite-sdk` / `cpui`，也不提供任何其他桩符号。
- 预期行为：把 `kite_ext_legacy_extension.dll` 放进扩展目录后，Kite 明确报告
  「旧版 GPUI 协议不兼容」，既不会加载它，也不会静默忽略或崩溃。

## 构建

```bash
cargo build --release --manifest-path examples/legacy-extension/Cargo.toml
```

产物：`<target-dir>/release/kite_ext_legacy_extension.dll`。

## 迁移

旧版 GPUI 扩展 DLL 无法在新版 CPUI 宿主中运行，必须基于 `kite-sdk` 0.2（Lumen 插件 ABI v1）
重写 `Plugin` 并重新编译；完整对照见 [`crates/kite-sdk/README.md`](../../crates/kite-sdk/README.md)。
