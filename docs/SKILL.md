---
name: kite-extension-developer
description: 指导用户或任意 AI Agent 从零完成一个 Kite 原生扩展（Rust + GPUI DLL）的创建、实现、本地联调、发布到 GitHub 扩展商店。当用户想在 Kite 中开发插件/扩展、集成自己的工具界面、或把扩展上架到 Kite 扩展商店时使用本指南。
---

# Kite 扩展开发指南（SKILL.md）

本文件面向 **用户本人或任意 AI Agent**（Claude Code、Codex、Cursor、ChatGPT、WorkBuddy 等）：按本文档的步骤，你就可以把一个想法做成可被 Kite 扩展商店发现、安装、运行的正式扩展。

> 在线地址：<https://kite-official.github.io/kite/SKILL.md>
> 官网：<https://kite-official.github.io/kite/> · 主仓库：<https://github.com/kite-official/kite>
> 模板仓库：<https://github.com/kite-official/kite-ext-color>

---

## 1. 你需要知道的三件事

1. **扩展是原生 Rust `cdylib`（DLL），不是 Web 页面**。它直接返回 GPUI 元素树，由 Kite 启动器绘制进原生窗口，没有 WebView、HTML 或 JS 运行时。
2. **扩展必须与启动器用同一套 SDK / gpui / 工具链 / Cargo profile 编译**。Rust 没有跨编译器稳定的类型 ABI，所以不能像普通 crate 一样在任意目录 `cargo build` 后塞给启动器。正确做法是：**以 `kite-ext-color` 为模板仓库，让 GitHub Actions（`kite-build-actions`）把扩展放进对应版本的 Kite 工作区里编译**（推荐），或在本地把扩展放进 Kite 仓库的 `extensions/` 目录一起构建。
3. **扩展通过 GitHub topic `kite-ext` 被扩展商店发现**。仓库推上 GitHub、打上 topic、推送 `v*` 标签并由 CI 生成 Release zip 后，用户就能在 Kite 的 **设置 → 扩展商店** 里搜索并一键安装。

---

## 2. 最快路径：从模板仓库开始

模板仓库：[`kite-official/kite-ext-color`](https://github.com/kite-official/kite-ext-color)（色彩转换扩展，同时就是新扩展的脚手架）。

### 2.1 创建仓库

```bash
# 方式 A：GitHub CLI（推荐，Agent 可直接执行）
gh repo create <你的用户名>/kite-ext-<名称> \
  --template kite-official/kite-ext-color --public --clone

# 方式 B：在网页上打开模板仓库，点击 "Use this template" → "Create a new repository"
```

仓库命名建议 `kite-ext-<名称>`（小写、连字符）。安装到 Kite 时，商店期望的 DLL 文件名由仓库名推导：`kite-ext-foo-bar` → `kite_ext_foo_bar.dll`，与 Cargo 包名的默认 `cdylib` 产物一致。

### 2.2 修改 Cargo.toml

```toml
[package]
name = "kite-ext-my-tool"        # 决定 DLL 产物名：kite_ext_my_tool.dll
version = "0.1.0"
edition = "2024"
license = "MIT"
publish = false
description = "一句话介绍你的扩展"

[lib]
crate-type = ["cdylib"]

[dependencies]
kite-sdk = { path = "../../crates/kite-sdk" }  # 构建工作区里指向 Kite 的 SDK，保持原样
# 需要额外依赖可直接添加（会编译进 DLL），例如：
# serde = { version = "1", features = ["derive"] }
```

### 2.3 实现 `src/lib.rs`

一个扩展最少只需要三部分：状态结构体、`Extension` trait 实现、`export_extension!` 元数据导出。

```rust
use kite_sdk::gpui::{ClickEvent, FontWeight, Rgba, Window, div, prelude::*, px, rgb, rgba};
use kite_sdk::prelude::*;
use kite_sdk::{Extension, ExtensionHost, export_extension};

fn text_primary() -> Rgba { rgb(0xF2F5FB) }
fn text_muted() -> Rgba { rgb(0x8D96AD) }
fn white(alpha: u8) -> Rgba { rgba((0xFFFFFF << 8) | alpha as u32) }

const ACCENT: u32 = 0x7C9CFF;

struct MyExtension {
    host: ExtensionHost,
    count: u32,
}

impl Extension for MyExtension {
    fn new(_cx: &mut Context<Self>, host: &ExtensionHost) -> Self {
        Self { host: host.clone(), count: 0 }
    }

    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(16.))
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(text_primary())
                    .child(format!("点击了 {} 次", self.count)),
            )
            .child(
                div()
                    .id("inc")
                    .px(px(12.))
                    .h(px(30.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .bg(white(0x0C))
                    .hover(|s| s.bg(white(0x18)))
                    .text_color(text_muted())
                    .on_click(cx.listener(|this: &mut MyExtension, _: &ClickEvent, _window, cx| {
                        this.count += 1;
                        this.host.notify(cx); // 通知宿主重绘，必须调用！
                    }))
                    .child("加一"),
            )
    }
}

export_extension! {
    extension: MyExtension,
    id: "com.example.mytool",          // 全局唯一 id，建议反向域名或 kite.xxx
    name: "我的工具",                    // 设置 → 扩展管理 中显示的名称
    version: "0.1.0",                  // 与 Cargo.toml 保持一致
    author: "你的名字",
    description: "一句话描述扩展功能，会显示在扩展管理与商店中",
    icon: "icons/wrench.svg",          // 启动器内嵌 SVG 图标名（见第 4 节）
    accent: ACCENT,                    // 主题强调色 0xRRGGBB
    commands: [
        {
            keyword: "mytool",         // 主关键字：输入它并按回车进入扩展
            keywords: "my tool,我的工具,工具", // 逗号分隔的别名 / 搜索词
            title: "我的工具",
            subtitle: "一句话说明这个关键字能做什么",
            icon: "icons/wrench.svg",
            accent: ACCENT,
        }
    ],
}
```

要点：

- `render` 返回 `impl IntoElement`，根元素建议 `.size_full()` 占满扩展区域（Kite 主窗口高度约 684 逻辑像素，宽约 780 逻辑像素；在 `Ctrl + D` 独立窗口中随窗口缩放）。
- 交互事件用 `cx.listener(|this, event, window, cx| ...)`；**修改状态后一定要调用 `self.host.notify(cx)`**，否则宿主不会重绘（`cx.notify()` 只标记扩展自己的实体）。
- 可选关键字后面直接跟参数：`self.host.keyword()` 是实际触发它别名（如 `color`），`self.host.args()` 是关键字后面的剩余文本（如输入 `json {"a":1}` 时 args 为 `{"a":1}`）。
- `export_extension!` 支持 `commands: [...]` 多个命令，每个命令有自己的 `keyword` / `keywords` / `title` / `subtitle` / `icon` / `accent`，共用同一个 `Extension` 实体（可用 `host.keyword()` 或 `host.args()` 区分入口）。参见 `kite-ext-codehelper`。
- 需要新增 crate 依赖时，直接写进 `[dependencies]` 即可（CI 会在工作区里解析 crates.io 依赖并一起编进 DLL）。

---

## 3.`kite-sdk` API 速查

### 3.1 `Extension` trait

```rust
pub trait Extension: Sized + 'static {
    fn new(cx: &mut Context<Self>, host: &ExtensionHost) -> Self;
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement;
}
```

`Self` 就是一个普通 GPUI 实体，可以使用 `cx.spawn` 异步任务、`cx.background_executor().timer(...)`、`on_click` / `on_hover` / `on_mouse_down` / 滚动容器等 GPUI 能力（依赖的 GPUI 版本由 `kite_sdk::gpui` 统一导出，**不要**在 `Cargo.toml` 里单独声明 `gpui` 版本）。

### 3.2 `ExtensionHost`

| 方法 | 说明 |
| --- | --- |
| `host.keyword()` | 触发本次打开的关键字（含别名，例如输入 `颜色` 打开 `color` 时返回 `颜色`） |
| `host.args()` | 关键字后面输入的参数原文（未 trim） |
| `host.notify(cx)` | 请求 Kite 重绘当前扩展视图（状态变化后必须调用） |
| `host.close(cx)` | 关闭扩展并返回搜索（在 `Ctrl + D` 独立窗口中则关闭该窗口） |
| `host.copy_to_clipboard(cx, text)` | 写入系统剪贴板 |

### 3.3 鼠标与键盘

- **鼠标**：`on_click`、`on_hover`、`on_mouse_down`、`on_mouse_move`、滚轮等元素级事件由启动器通过 SDK 导出的 `kite_extension_mouse_v1` 自动转发，扩展侧不需要写任何额外代码。
- **键盘 / 文本输入**：Kite 宿主默认把方向键、回车、Esc、Backspace 等按键当作宿主自己的搜索/导航操作；如果扩展需要接收完整文本编辑（输入框），需要像 `kite-ext-json` / `kite-ext-codehelper` 那样额外导出可选符号：

```rust
// 事件类型编号（与 kite-launcher 的 input_element 常量一致）
// 0 文本, 1 退格, 2 删除, 3 左, 4 右, 5 Shift+左, 6 Shift+右,
// 7 上, 8 下, 9 Home, 10 End, 11 全选, 12 粘贴, 13 复制, 14 剪切, 15 回车
#[unsafe(no_mangle)]
pub extern "C" fn kite_extension_input_v1(
    instance: *mut std::ffi::c_void,
    kind: u32,
    text_ptr: *const u8,
    text_len: usize,
    cx: &mut kite_sdk::gpui::App,
) {
    // `instance` 就是 export_extension! 生成的 __KiteInstance 指针；
    // 在同一模块内可直接 unsafe { &*(instance as *const __KiteInstance) } 取到
    // 扩展实体并 update（参考 kite-ext-json / kite-ext-codehelper 的完整实现）。
}
```

> 如果扩展只有按钮/色块/定时器等交互、不需要键入文本，可以完全忽略这一节。

### 3.4 图标

`export_extension!` 与命令描述里的 `icon` 推荐使用**启动器内嵌 SVG 资源名**（启动器会按 `accent` 着色绘制），例如 `icons/palette.svg`、`icons/timer.svg`、`icons/monitor.svg`、`icons/code.svg`、`icons/terminal.svg`、`icons/clock.svg`、`icons/wrench.svg`、`icons/keyboard.svg`、`icons/database.svg`、`icons/globe.svg`、`icons/clipboard.svg` 等；完整列表见主仓库 `assets/icons/` 目录（60 余个，均为 `icons/<name>.svg`）。填单个字符也可，但会退化为文字字形图标。

扩展界面内部也可以使用 `kite_sdk::gpui::svg().path("icons/xxx.svg")` 引用同一套内嵌图标，或使用 `canvas` 自绘（参考 `kite-ext-focus` 的环形进度、`kite-ext-json` 的矢量图标绘制）。

### 3.5 主题与视觉建议

Kite 没有强制的主题 API，扩展可直接按官方扩展的配色习惯绘制，保证与启动器风格一致：

- 文字：主文字 `rgb(0xF2F5FB)`、次要 `rgb(0x8D96AD)`、弱化 `rgb(0x5F6880)`；
- 分隔/描边：`rgba((0xFFFFFF << 8) | 0x14)` 或 `0x1E`；
- 卡片背景：`rgba((0xFFFFFF << 8) | 0x05)` ~ `0x0A`，圆角 8~12；
- 选中/强调：扩展自己的 `accent` 色（如 `0x7C9CFF`、`0x22D3EE`、`0x34D399`、`0xFBBF24`、`0xFB7185`）；
- 字体：默认 Segoe UI / 系统字体；等宽内容可用 `font_family("Consolas")`（JSON 编辑器）。
- 交互元素加 `.cursor_pointer()` 与 `.hover(|s| s.bg(white(0x16)))`，按钮高度常见 24~30px，圆角 5~8px。

---

## 4. 本地联调（可选，但提交前建议至少跑一次测试）

扩展依赖 `../../crates/kite-sdk`，所以本地需要一份对应版本的 Kite 源码，把扩展放进 `extensions/` 下构建：

```bash
# 1. 获取与目标启动器版本匹配的 Kite 源码（把 v0.3.4 换成你使用的版本）
git clone --branch v0.3.4 https://github.com/kite-official/kite.git ../kite
cd ../kite

# 2. 把你的扩展放到 extensions/ 下（或直接在该目录开发）
git clone https://github.com/<你>/kite-ext-my-tool.git extensions/kite-ext-my-tool

# 3. 让 Cargo 把扩展注册为工作区成员（只在本机提交前不要提交这行改动）
#    在根 Cargo.toml 的 members 只追加扩展路径，例如：
#    members = ["crates/*", "extensions/kite-ext-my-tool"]
#    （extensions/ext-under-test 是 CI 使用的暂存目录名，本地任意目录名均可）

# 4. 测试并构建（debug 或 release 均可）
cargo test -p kite-ext-my-tool
cargo build -p kite-launcher -p kite-ext-my-tool
# 产物：target/debug/kite_ext_my_tool.dll 与 target/debug/kite.exe

# 5. 运行启动器（扩展 DLL 与 kite.exe 在同一 target 目录会被自动发现）
target\debug\kite.exe
```

- 在搜索框输入你的 `keyword`，扩展项会排在最前，按 **回车** 打开自定义界面；`Ctrl + D` 可分离为独立窗口。
- 启动器也支持从 `target/<profile>/extensions/*.dll` 或 `kite.exe` 同级的 `extensions/` 加载 DLL。
- **调试注意**：debug 启动器只能配 debug 扩展 DLL、release 配 release（`debug_assertions` 会改变 gpui 的布局，混用会在打开扩展时 `0xc000041d` 崩溃）。CI 发布产物是 release，本地联调时请整套用同一 profile。
- 自动化测试启动器时设置环境变量 `KITE_TEST_MODE=1`：不占单实例锁、不注册全局热键、不创建托盘，方便无干扰运行。

也可以不配置本地环境，直接推到 GitHub 让 Actions 编译（见下一节）。

---

## 5. 发布到 GitHub 并上架扩展商店

### 5.1 保留 CI 工作流

模板仓库自带 `.github/workflows/release.yml`：

```yaml
name: Release

on:
  push:
    branches: [main]
    tags: ["v*"]
  pull_request:
  workflow_dispatch:

permissions:
  contents: write

jobs:
  build:
    uses: kite-official/kite-build-actions/.github/workflows/build-extension.yml@main
    with:
      kite_ref: v0.3.4            # 与你的扩展搭配的 Kite 版本，升级 Kite 时同步修改
      extension_path: "."
      run_tests: true
      publish_release: ${{ startsWith(github.ref, 'refs/tags/v') }}
```

工作流会：检出 `kite_ref` 指定的 Kite 工作区 → 把仓库拷入 `extensions/ext-under-test` 并注册为成员 → 用固定工具链执行 `cargo test --release -p <包名>` 与 `cargo build --release` → 打包 `<包名>-windows-x64.zip`（DLL 在 zip 根目录）→ 推送 `v*` 标签时创建/更新 GitHub Release 并上传该 zip。

> 如果你在新增扩展时改了 `kite_ref`，请确认它对应一个已经发布的 Kite tag；`main` 是最新开发版，日常开发可以先用 `main` 验证，正式发布建议固定到 tag。

### 5.2 上架步骤

1. 把代码推到 GitHub `main` 分支；确认 Actions 的 `Release` 工作流通过。
2. 给仓库加 topic（扩展商店只搜索 `kite-ext` 主题的仓库）：

   ```bash
   gh repo edit <你>/kite-ext-my-tool --add-topic kite-ext
   # 或网页：仓库主页 → 右上角 ⚙ → Topics → 添加 kite-ext
   ```

3. 更新版本号（`Cargo.toml` 的 `version` 与 `export_extension!` 里的 `version` 保持一致），提交并打标签：

   ```bash
   git add -A && git commit -m "release: v0.1.0"
   git tag v0.1.0 && git push origin main --tags
   ```

4. 等待 Actions 完成，确认 GitHub Release 里有 `<包名>-windows-x64.zip`（文件名包含 `windows` 的 zip 会被商店安装逻辑优先选择）。
5. 打开 Kite → **设置 → 扩展商店**，刷新即可看到你的仓库，点击「安装」自动下载 zip、解压出 DLL 到 `%APPDATA%\Kite\extensions` 并加载；之后在搜索框输入 `keyword` 回车即可使用。

> 商店排序支持「最热 / 最近更新」，搜索词会匹配仓库名、描述、作者。安装时会读取仓库最新 Release 的 zip，并期望压缩包里的 DLL 名为 `kite_ext_xxx.dll`（与仓库名 `kite-ext-xxx` 对应）；只要按模板的包名规则即可匹配。

### 5.3 README 建议

在仓库 README 里写清楚：扩展名称与一句话简介、**关键字列表**（含别名）、功能说明、截图（建议 780 宽左右的界面截图）、安装方式（商店安装 + Release 手动安装）、本地开发与 CI 说明、许可。README 的简介也会作为 GitHub 仓库描述出现在扩展商店里，记得在仓库设置里填写 Description 并打 `kite-ext` topic。

---

## 6. 提交前检查清单

- [ ] `cargo test -p <包名>` 通过（模板自带测试，纯逻辑尽量写单元测试）。
- [ ] `export_extension!` 的 `id` 全局唯一、`version` 与 `Cargo.toml` 一致、`keyword` 简短好记且不与系统命令/其它扩展冲突。
- [ ] `render()` 根元素 `.size_full()`，窗口变高/变窄（设置页 780×684、独立窗口可缩放）时布局不溢出；长文本用 `.overflow_hidden()` / 截断 / 滚动容器。
- [ ] 所有交互回调在修改状态后调用 `host.notify(cx)`。
- [ ] 鼠标点击能触发（`on_click`），需要复制时用 `host.copy_to_clipboard`，需要返回搜索时用 `host.close(cx)`。
- [ ] `export_extension!` 的 `icon` 使用真实存在的 `assets/icons/*.svg` 名称（如 `icons/palette.svg`）。
- [ ] `.github/workflows/release.yml` 的 `kite_ref` 指向与目标 Kite 匹配的 tag；推送 `v*` 标签后 Release 有 `*-windows-x64.zip`。
- [ ] GitHub 仓库已加 topic `kite-ext`，仓库 Description 已填写，README 有截图与关键字说明。

---

## 7. 常见问题

| 现象 | 原因 / 解决 |
| --- | --- |
| 打开扩展时进程崩溃（`0xc000041d`） | 扩展 DLL 与启动器的构建 profile / 工具链 / SDK 不一致（例如 debug 启动器配 release 扩展）。请在同一工作区用同一 profile 重新构建，或直接用商店安装 CI 构建的配对版本。 |
| 扩展列表里能看到，但输入关键字回车没反应 / 打开报错 | 检查 `export_extension!` 的 `Extension` 实现是否 panic（`new`/`render` 内不要 `unwrap` 外部资源）；查看启动器 stderr 日志。 |
| 点击按钮没反应 | 是否忘了 `host.notify(cx)`？或者点击回调里直接修改字段但没有通知宿主；鼠标事件已由 SDK 自动转发，无需额外导出。 |
| 输入文字无效 | 扩展没有导出 `kite_extension_input_v1`，或 `render` 中没有把输入焦点/事件路由到自己的编辑状态；参考 `kite-ext-json` 的实现（完整键盘/粘贴/IME 支持）。 |
| 图标显示成文字或空白 | `icon` 必须是启动器 `assets/icons/` 里存在的 SVG 名称，例如 `icons/palette.svg`；拼写错误会退化为字符图标。 |
| 商店搜不到仓库 | 仓库尚未打 `kite-ext` topic，或仓库不是 public；GitHub 搜索有几分钟缓存，必要时多刷新几次。 |
| 商店「安装」失败 | 仓库没有 Release / Release 里没有 `*-windows-x64.zip`；或最新 tag 的 CI 尚未跑完。确认资产名包含 `windows`。 |
| CI 报找不到 package 或编译失败 | 检查 `kite_ref` 是否有效、`Cargo.toml` 的 `[lib] crate-type = ["cdylib"]` 是否保留、`kite-sdk = { path = "../../crates/kite-sdk" }` 是否被改动。 |
| 升级 Kite 后扩展打不开 | 扩展需与启动器 ABI 匹配：把 `release.yml` 的 `kite_ref` 升到新版本并升 `version` 重打 tag，让 CI 重新编译发布。 |

---

## 8. 参考实现

| 扩展 | 关键字 | 亮点 | 适合参考 |
| --- | --- | --- | --- |
| [kite-ext-color](https://github.com/kite-official/kite-ext-color) | `color` | 模板仓库；色值换算、预设色板、点击复制、随机配色 | **新扩展起点**、配色与布局 |
| [kite-ext-json](https://github.com/kite-official/kite-ext-json) | `json` | 自绘文本编辑器、语法高亮、折叠、JS 过滤表达式、输入桥接 | 完整键盘/文本输入、`canvas`/自定义 `Element` |
| [kite-ext-monitor](https://github.com/kite-official/kite-ext-monitor) | `mon` | `sysinfo` 实时采集、仪表盘、异步刷新、复制报告 | 后台采集 + `cx.spawn` 定时刷新 |
| [kite-ext-focus](https://github.com/kite-official/kite-ext-focus) | `timer` | 番茄钟、`canvas` 环形进度、状态机、提示音 | `canvas` 绘图、定时器 |
| [kite-ext-codehelper](https://github.com/kite-official/kite-ext-codehelper) | `timestamp` / `md5` / `base64` / … | 多命令扩展、10 个工具页签、输入框 | 多 `commands`、多标签界面、文本输入 |

祝你做出好用的扩展！完成后欢迎在 GitHub 上打 `kite-ext` topic，让所有 Kite 用户都能在扩展商店里一键安装。
