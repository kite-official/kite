# kite-ext-hello

Kite 的 CPUI 示例扩展（Lumen 插件 ABI v1），关键字 **`hello `**。

它演示了 `kite-sdk` 的最小用法：

- `HelloPlugin` 实现 `Plugin` trait，`ui()` 用 CPUI 即时模式绘制标题、计数器和按钮；
- 「点我 +1」修改实例内的 `clicks` 状态并重绘；
- 「复制问候」调用 `ctx.copy_text("Hello from Kite")`；
- 「打开文档」调用 `ctx.open_url("https://kite-official.github.io/GUIDE.md")`；
- 「关闭扩展」调用 `ctx.close()` 返回普通搜索；
- 查询中包含 `panic`（例如输入 `hello panic`）时在 `ui()` 中故意 `panic!`，用于验证宿主的
  panic 隔离：`lumen_plugin_render` 返回 `1`，宿主安全拦截并提示错误。

## 构建

```bash
cargo build --release --manifest-path examples/hello-plugin/Cargo.toml
```

产物：`<target-dir>/release/kite_ext_hello.dll`（默认 target 目录为 `target/`；若设置了
`CARGO_TARGET_DIR`，则位于 `$CARGO_TARGET_DIR/release/`）。

## 安装

把 `kite_ext_hello.dll` 复制到 Kite 的扩展目录（如 `%APPDATA%\Kite\extensions\` 或
`kite.exe` 同级的 `extensions\`），或设置环境变量 `KITE_PLUGIN_DIR` 指向 DLL 所在目录
（设置后宿主只扫描该目录；也可用 `KITE_EXTENSIONS_DIR` 作为优先扫描目录），重启 Kite 后在
搜索框输入 `hello ` 即可进入扩展。

> 这是针对新版 CPUI 宿主（Lumen 插件 ABI v1）的示例；旧版 GPUI `kite-sdk` 扩展的 DLL 无法在
> 新宿主中运行，必须按下 [`crates/kite-sdk/README.md`](../../crates/kite-sdk/README.md) 的
> 新旧对照表重写并重新编译。

## 导出符号

由 `export_plugin!(HelloPlugin)` 生成：`lumen_plugin_abi_version`、`lumen_plugin_cpui_version`、
`lumen_plugin_manifest`、`lumen_plugin_create`、`lumen_plugin_render`、`lumen_plugin_destroy`。
