# Kite

Kite 是一个用 **Rust + GPUI** 编写的 Windows 原生效率启动器：按下 `Alt + Space` 唤起面板，搜索应用、系统设置和内置命令，或者输入扩展关键字进入扩展提供的自定义原生界面。整个界面由 GPUI 直接通过 D3D11 绘制，**不使用 WebView**，常驻低占用。

## 功能

- **全局唤起**：`Alt + Space` 全局热键（`RegisterHotKey`），失焦自动隐藏。
- **搜索**：开始菜单快捷方式、UWP/商店应用（`Get-StartApps`）、约 58 个常用 Windows 设置页（`ms-settings:`）、22 个系统工具、内置命令。
- **多语言匹配**：中文、英文、全拼、拼音首字母（如 `xianshi` / `xs` → 显示，`jsq` → 计算器），以及使用频率排序。
- **内置计算器**：直接输入算式（`12*(3+4)+2`），结果实时显示，回车即复制到剪贴板。
- **分类筛选**：`Tab` / `Shift + Tab` 在 全部 / 应用 / 工具 / 设置 / 扩展 间切换。
- **原生扩展系统**：扩展是 Rust 编写的原生 GPUI 界面，编译为 DLL 由启动器加载；扩展可自定义唤起关键字，进入后显示任意自定义 UI（canvas 自绘、定时任务、点击交互、剪贴板等）。
- **内置示例扩展**：
  - `mon` — 系统监控（CPU / 内存 / 磁盘 / 网络 / 进程 Top 列表，可暂停、复制报告）；
  - `timer` — 番茄钟（25 分钟专注 + 休息，环形进度 canvas、快捷键预设、复制进度、提示音）。
- **独立示例扩展 / 模板**：[kite-ext-color](https://github.com/kite-official/kite-ext-color)（色彩编码转换与查看器：HEX / RGB / HSL / HSV / CMYK、对比度、随机配色、色板）。

## 下载与安装

从 [Releases](https://github.com/kite-official/kite/releases) 下载最新的 `kite-windows-x64.zip` 并解压：

```text
kite.exe
README.md
LICENSE
extensions/
  kite_ext_focus.dll
  kite_ext_monitor.dll
```

双击 `kite.exe` 运行。也可以把任意扩展 DLL（例如 [kite-ext-color 的 Release](https://github.com/kite-official/kite-ext-color/releases)）放进 `extensions/` 目录或直接放在 `kite.exe` 旁边（`kite_ext_*.dll`），启动器会自动发现。

> 扩展 DLL 与启动器必须在同一构建环境（同一 rustc、同一依赖与 profile）编译，框架会校验扩展的 ABI 版本。请从 CI 发布会话配对下载启动器与扩展；不要把本机自编译的 DLL 与 Release 启动器混用。

## 使用

| 操作 | 说明 |
| --- | --- |
| `Alt + Space` | 唤起 / 隐藏面板 |
| 输入文字 | 搜索应用、设置、扩展；或输入算式实时计算 |
| 输入扩展关键字 | `mon` 系统监控，`timer` 番茄钟，`color` 色彩转换（安装 kite-ext-color 后） |
| `↑` / `↓` | 选择结果 |
| `Enter` | 打开选中项；计算器模式下复制结果 |
| `Tab` / `Shift + Tab` | 切换分类筛选 |
| `Esc` | 扩展内返回搜索；搜索态隐藏面板 |
| 扩展内 `Backspace` | 删除关键字字符并退出扩展 |

若 `Alt + Space` 已被其他程序占用，右上角会显示黄色提示（程序仍会启动并显示面板，便于排查或改快捷键）。搜索"退出 Kite"可完全退出进程。

## 从源码构建

前置条件：

- Rust（stable），本仓库默认不绑定特定工具链；本机开发时用 `RUSTUP_TOOLCHAIN` 指定即可；
- Windows 上推荐 MSVC 工具链 + Visual Studio C++ Build Tools + Windows SDK；
- 无 MSVC 环境时可用 `stable-x86_64-pc-windows-gnu`（需要 64 位 MinGW-w64 gcc 在 `PATH` 中）。

```powershell
# 常用命令（Windows PowerShell / bash 均可）
cargo test -p kite-core
cargo build --release --workspace
```

> 本仓库按当前开发机环境在 `.cargo/config.toml` 中通过 `GPUI_SHADERS_DIR = assets/shaders` 使用预编译的 GPUI 着色器（16 个 `.cso`，随仓库提交），因此**不需要安装 Windows SDK 的 `fxc.exe`**。这些 `.cso` 由 `tools/compile_shaders.py` 调用系统 `d3dcompiler_47.dll` 生成，仅在升级 GPUI 且其 `shaders.hlsl` 变化时才需要重新运行：
>
> ```powershell
> python tools/compile_shaders.py
> ```
>
> 若本机装有 Windows SDK，也可以删除 `.cargo/config.toml` 中的 `GPUI_SHADERS_DIR`，让 `gpui_renderer_d3d11` 的 `build.rs` 用 `fxc.exe` 现场编译。

打包发布包（在 `dist/` 生成 zip 与解压目录）：

```powershell
python tools/package.py `
  --launcher target/release/kite.exe `
  --extension target/release/kite_ext_focus.dll `
  --extension target/release/kite_ext_monitor.dll `
  --output dist/kite-windows-x64.zip
```

### CI

- `.github/workflows/build.yml` 调用独立仓库 [kite-build-actions](https://github.com/kite-official/kite-build-actions) 的可复用工作流 `build-launcher.yml`。
- 每次 push / PR 构建并上传 `kite-windows-x64` 工件；推送 `v*` 标签时自动创建/更新 GitHub Release 并附带 `kite-windows-x64.zip`。
- CI 固定使用 `1.100.0-x86_64-pc-windows-msvc` 工具链，与扩展构建工作流保持一致，保证 ABI 匹配。

## 开发扩展

### 从模板开始

1. 打开模板仓库 [kite-official/kite-ext-color](https://github.com/kite-official/kite-ext-color)，点击 **Use this template** 创建你自己的仓库；
2. 修改 `Cargo.toml` 的包名（决定 DLL 文件名，例如 `kite-ext-color` → `kite_ext_color.dll`）；
3. 修改 `src/lib.rs`：实现 `Extension` trait（`new` + `render`），在 `export_extension!` 里声明 `id`、`name`、`icon`、`accent` 和命令的 `keyword` / `keywords` / `title` 等；
4. 推送代码或标签 `v*`，仓库自带的 `.github/workflows/release.yml` 会调用 `kite-build-actions` 的 `build-extension.yml`：
   - 检出指定 `kite_ref`（模板默认 `v0.1.0`）的 Kite 工作区；
   - 把你的仓库拷入 `kite/extensions/ext-under-test`；
   - 用固定工具链执行测试、编译 `cdylib`，打包 `<包名>-windows-x64.zip`（内含 DLL）；
   - 上传 Actions 工件，标签触发时创建 GitHub Release 并附带 zip。

自己使用：下载扩展 Release 的 zip，把 DLL 放进 Kite 的 `extensions/` 目录（或 `kite.exe` 同级），重启 Kite 后输入扩展关键字即可。扩展在加载后自动进入其界面，也支持搜索扩展名/关键字后回车打开。

### SDK 能力概览

`kite-sdk`（`crates/kite-sdk`）提供：

- `Extension` trait：`fn new(cx, host) -> Self`、`fn render(&mut self, window, cx) -> impl IntoElement`；
- `export_extension!` 宏：导出 `ExtensionDescriptor` 与 `kite_extension_entry_v1` 入口；
- `ExtensionHost`：`keyword()`、`args()`、`notify(cx)`（请求宿主重绘）、`close(cx)`、`copy_to_clipboard(cx, text)`；
- `kite_sdk::gpui` 与 `prelude`：固定为 `gpui 0.3.0`，保证扩展与启动器使用同一套 UI 类型。

扩展是完整的 GPUI 实体：可以使用 `canvas` 自绘、`cx.spawn` 异步任务（`cx.background_executor().timer(...)`）、`on_click` / `on_hover`、滚动容器等。当前宿主独占搜索框的键盘焦点，因此依赖文本输入的组件暂不能在扩展内获得键入；鼠标交互控件不受影响。

> ABI 说明：扩展 DLL 与启动器通过 Rust 类型（`AnyElement`、callback）直接交互，没有稳定 ABI 层，所以必须版本严格一致。请通过 Actions 构建（工作流会把扩展放入与启动器完全相同的 Cargo 工作区），或本地把扩展目录放到 Kite 仓库的 `extensions/` 下一起构建。升级 Kite 后需要重新构建扩展。

### 本地联调（可选）

```powershell
# 在 kite 仓库同级放置你的扩展，例如:
#   kite\extensions\kite-ext-color\...
cargo build -p kite-launcher -p kite-ext-color
# 运行 kite\target\debug 或 release 下的 kite.exe（与扩展 DLL 同目录/位于 extensions 下）
```

本地构建时，启动器会从 `target/<profile>/kite_ext_*.dll` 或 `target/<profile>/extensions/*.dll` 自动发现扩展。

## 仓库结构

```text
crates/
  kite-core/      无 UI 依赖的核心：搜索与排序、拼音、计算器、设置/工具数据、
                  开始菜单索引、UWP 应用、使用统计、启动动作
  kite-sdk/       扩展 SDK（Extension trait、export_extension! 宏、HostView ABI、ExtensionHost）
  kite-launcher/  启动器 GUI（基于 gpui 0.3.0）：窗口、搜索输入（InputElement）、
                  结果列表、扩展宿主、热键、插件加载、主题
extensions/
  kite-ext-focus/   番茄钟示例扩展（cdylib）
  kite-ext-monitor/ 系统监控示例扩展（cdylib）
assets/
  icons/         内嵌 SVG 图标
  shaders/       预编译的 GPUI D3D11 着色器（.cso）
tools/
  compile_shaders.py  用系统 d3dcompiler_47.dll 预编译着色器
  package.py          组装 Windows 发布 zip
.github/workflows/build.yml  调用 kite-build-actions 构建/发布
```

独立仓库：

- [kite-build-actions](https://github.com/kite-official/kite-build-actions) — 可复用构建工作流；
- [kite-ext-color](https://github.com/kite-official/kite-ext-color) — 模板仓库 + 色彩转换示例扩展。

## 许可

MIT
