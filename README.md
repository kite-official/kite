# Kite

Kite 是一个用 **Rust + GPUI** 编写的 Windows 原生效率启动器：按下 `Alt + Space`（可在设置中自由修改）唤起面板，搜索应用、系统设置和内置命令，或者输入扩展关键字进入扩展提供的自定义原生界面。整个界面由 GPUI 直接通过 D3D11 绘制，**不使用 WebView**，常驻低占用。

官网：<https://kite-official.github.io/> · 扩展开发指南（GUIDE.md）：<https://kite-official.github.io/GUIDE.md>

![Kite 主界面](https://kite-official.github.io/assets/hero-search.png)

<p align="center">
  <img src="https://kite-official.github.io/assets/settings-general.png" width="49%" alt="设置 · 常规（可配置全局热键）" />
  <img src="https://kite-official.github.io/assets/store.png" width="49%" alt="设置 · 扩展商店" />
</p>

## 功能

- **全局唤起**：默认 `Alt + Space` 全局热键（`RegisterHotKey`），**可在 设置 → 常规 点击「修改」后直接按下新组合键替换**（支持 Ctrl / Alt / Shift / Win + 字母、数字、功能键、方向键等；冲突会即时提示并自动回退），也可点击「取消」或按 `Esc` 放弃；失焦自动隐藏（设置页除外）；无边框圆角卡片，去掉系统阴影与边框，可拖动标题栏移动、拖动任意边缘缩放（`WM_NCHITTEST` 自定义描边，最小 480 × 360）。
- **托盘与设置**：系统托盘图标（左键呼出 / 右键菜单：显示、设置、退出）；点击窗口关闭按钮即退出进程；内置设置页可开关「开机自动启动」（写入 `HKCU\...\Run`，以 `--hidden` 静默驻留托盘），设置保存于 `%APPDATA%\Kite\settings.json`。设置页以独立窗口打开（和 `Ctrl + D` 分离的扩展窗口一致：任务栏有入口，标题栏自带置顶 / 最小化 / 关闭按钮），切换到其他应用不会消失。
- **图标**：开始菜单快捷方式与 UWP 应用通过 `SHGetFileInfoW` 提取真实图标（缓存为 PNG 交给 GPUI 渲染），系统设置 / 工具 / 内置命令使用内嵌 SVG 图标（`assets/icons/*.svg`），不再使用文字占位。
- **异步独立启动**：启动应用、系统工具、打开文件位置、以管理员身份启动均在后台线程执行，不阻塞界面；启动期间面板保持可见并显示带脉动圆点的「正在启动 …」动效提示，启动成功后自动隐藏，失败时在面板内提示原因。启动统一交给系统 PowerShell 的 `Start-Process`（隐藏控制台窗口，与在资源管理器中双击走同一条 Shell 路径，完整保留快捷方式的目标 / 参数 / 工作目录，支持 `shell:AppsFolder` 商店应用、URI 协议与 `.cpl` / `.msc` 面板；管理员启动使用 `-Verb RunAs` 触发 UAC），被启动的应用独立运行，不作为 `kite.exe` 的子进程挂在进程树下，退出 Kite 也不影响已启动的应用。
- **搜索**：开始菜单快捷方式、UWP/商店应用（`Get-StartApps`）、约 58 个常用 Windows 设置页（`ms-settings:`）、22 个系统工具、内置命令。应用列表会在启动时以及每次唤起面板（或关闭设置页返回）时于后台重新扫描，运行期间新安装的程序无需重启即可搜到。
- **主界面网格与收藏**：空查询时展示主界面网格（仅图标 + 名称）：在搜索结果中右键即可「收藏 / 取消收藏」；收藏置顶并支持在主界面拖动图标手动调整顺序，其余按使用次数（次数相同按最近使用）排序，未使用过的条目按默认顺序排在后面，滚动到底自动加载下一页（无限向下滚动）。网格内支持方向键移动、回车启动，右键也可取消收藏或打开文件位置；收藏列表及手动顺序持久化在 `settings.json` 的 `favorites` 字段。
- **多语言匹配**：中文、英文、全拼、拼音首字母（如 `xianshi` / `xs` → 显示，`jsq` → 计算器），以及使用频率排序。
- **内置计算器**：直接输入算式（`12*(3+4)+2`），结果实时显示，回车即复制到剪贴板。
- **分类筛选**：`Tab` / `Shift + Tab` 在 全部 / 应用 / 工具 / 设置 / 扩展 间切换。
- **原生扩展系统**：扩展是 Rust 编写的原生 GPUI 界面，编译为 DLL 由启动器加载；扩展可自定义唤起关键字，搜索到扩展项后按 **回车** 才加载其自定义视图（`HostView`），显示任意自定义 UI（canvas 自绘、定时任务、点击交互、剪贴板等）。除扩展商店外，也可以直接把本地扩展的 `.zip` 安装包或 `.dll` 文件拖入 Kite 主窗口或设置窗口安装，拖入时窗口会显示「松开以安装扩展」提示。
- **独立窗口**：扩展打开后可随时按 `Ctrl + D` 把扩展视图分离为独立顶层窗口，自带标题栏（可拖动 / 缩放）与置顶、最小化、关闭按钮；置顶状态由宿主通过 `WS_EX_TOPMOST` 独立控制，不依赖启动器窗口。设置页（右上角齿轮、搜索「设置」或托盘「设置」）同样以独立窗口打开：任务栏显示入口、使用普通窗口层级（非置顶，可按需置顶），切到资源管理器等其他应用时保持打开，方便直接拖入扩展文件。
- **扩展商店**：启动器**不内置任何扩展**，所有扩展都是独立仓库，在 **设置 → 扩展商店**（GitHub `kite-ext` topic，按 Star / 最近更新排序，可搜索、分页加载）一键安装到 `%APPDATA%\Kite\extensions`，在 **设置 → 扩展管理** 里启用 / 禁用 / 卸载 / 搜索。扩展商店标题栏常驻「复制开发提示词」入口，搜索无结果时也会提供一键复制入口，复制托管在官网的 [GUIDE.md](https://kite-official.github.io/GUIDE.md) 配套提示词并粘贴给任意 AI Agent，即可按照指引开发自己的扩展。
- **官方扩展**（均已发布，可直接从商店安装）：
  - [kite-ext-focus](https://github.com/kite-official/kite-ext-focus) — `timer` 番茄钟（25 分钟专注 + 休息，环形进度 canvas、快捷键预设、复制进度、提示音）；
  - [kite-ext-monitor](https://github.com/kite-official/kite-ext-monitor) — `mon` 系统监控（CPU / 内存 / 磁盘 / 网络 / 进程 Top 列表，可暂停、复制报告）；
  - [kite-ext-json](https://github.com/kite-official/kite-ext-json) — `json` JSON 编辑器（格式化、折叠、去注释、压缩复制、转 XML / TypeScript、JS 路径过滤）；
  - [kite-ext-codehelper](https://github.com/kite-official/kite-ext-codehelper) — 编码小助手（时间戳、哈希、Base64、URL、Unicode、进制、HTML 转义）；
  - [kite-ext-color](https://github.com/kite-official/kite-ext-color) — 色彩编码转换与查看器，同时是创建新扩展的**模板仓库**。

## 下载与安装

从 [Releases](https://github.com/kite-official/kite/releases) 下载最新的 `KiteSetup-<版本>.exe`（Inno Setup 安装程序）：

- **当前用户安装**，无需管理员权限，默认装到 `%LOCALAPPDATA%\Programs\Kite`；
- 安装时可勾选「创建桌面快捷方式」「开机自动启动」，自带卸载程序（设置 → 应用 → Kite）。

也可以下载免安装的 `kite-windows-x64.zip` 并解压：

```text
kite.exe
README.md
LICENSE
```

双击 `kite.exe` 运行。**启动器不内置扩展**：打开 **设置 → 扩展商店** 搜索并安装即可（安装到 `%APPDATA%\Kite\extensions`）；也可以直接把扩展的 `.zip` 安装包或 `.dll` 文件从资源管理器拖入 Kite 主窗口或设置窗口安装（替换正在使用的扩展时需重启 Kite 生效）；还可以手动把扩展 Release 里的 `kite_ext_*.dll` 放进 `%APPDATA%\Kite\extensions`、`kite.exe` 同级的 `extensions/` 目录或 `kite.exe` 旁边，启动器会自动发现。

### 更新

Kite 启动时会在后台静默检查 [Releases](https://github.com/kite-official/kite/releases) 是否有新版本；也可以在 **设置 → 常规 → 关于** 点击「检查更新」。发现新版本后点击「下载并安装 vX.Y.Z」，Kite 会下载 `KiteSetup-<版本>.exe` 并静默运行（自动关闭当前实例、替换文件、安装完成后重新启动）。

> 扩展 DLL 与启动器必须在同一构建环境（同一 rustc、同一依赖与 profile）编译，框架会校验扩展的 ABI 版本。请从 CI 发布会话配对下载启动器与扩展；不要把本机自编译的 DLL 与 Release 启动器混用。

## 使用

| 操作 | 说明 |
| --- | --- |
| `Alt + Space`（可配置） | 唤起 / 隐藏面板；在 **设置 → 常规** 点击热键旁的「修改」可录制新的全局组合键 |
| 输入文字 | 搜索应用、设置、扩展；或输入算式实时计算 |
| 输入扩展关键字 | 安装扩展后输入其关键字，例如 `mon` 系统监控、`timer` 番茄钟、`json` JSON 编辑器、`color` 色彩转换；扩展项排在最前，按 `Enter` 进入 |
| `↑` / `↓` | 选择结果 |
| `Enter` | 打开选中项 / 进入扩展自定义界面；计算器模式下复制结果 |
| `Tab` / `Shift + Tab` | 切换分类筛选 |
| `Esc` | 关闭设置窗口回到搜索面板；扩展内返回搜索；搜索态隐藏面板 |
| 扩展内 `Backspace` | 删除关键字字符并退出扩展 |
| `Ctrl + D` | 扩展激活时将其分离为独立窗口（独立窗口内可置顶 / 最小化 / 关闭） |
| 拖动标题栏 / 拖动窗口边缘 | 移动窗口 / 调整窗口大小 |
| 拖入 `.zip` / `.dll` | 从资源管理器拖入 Kite 主窗口或独立设置窗口，安装本地扩展 |
| 右上角齿轮 | 以独立窗口打开设置（标题栏可置顶 / 最小化 / 关闭） |

若配置的全局热键已被其他程序占用，设置页热键一行会显示黄色提示（程序仍会启动并显示面板，便于排查或在设置页直接修改快捷键）。托盘右键菜单可完全退出进程；点击窗口关闭按钮直接退出。

### 更多截图

| 扩展商店无结果提示 | JSON 编辑器与独立窗口 |
| --- | --- |
| ![扩展商店空结果](https://kite-official.github.io/assets/store-empty.png) | ![JSON 编辑器](https://kite-official.github.io/assets/json-editor.png) |

| 色彩转换 | 系统监控 | 番茄钟 |
| --- | --- | --- |
| ![色彩转换](https://kite-official.github.io/assets/color.png) | ![系统监控](https://kite-official.github.io/assets/monitor.png) | ![番茄钟](https://kite-official.github.io/assets/focus.png) |

更多界面与截图见官网 <https://kite-official.github.io/>。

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
  --output dist/kite-windows-x64.zip
```

发布包只含启动器本身，扩展全部外置、通过扩展商店安装。

### CI

- `.github/workflows/build.yml` 调用独立仓库 [kite-build-actions](https://github.com/kite-official/kite-build-actions) 的可复用工作流 `build-launcher.yml`。
- 每次 push / PR 构建并上传 `kite-windows-x64` 工件；推送 `v*` 标签时自动创建/更新 GitHub Release 并附带 `kite-windows-x64.zip`。
- 开启 `build_setup: true` 后，CI 会用 Inno Setup 6 编译 `installer/kite.iss`，产出 `KiteSetup-<版本>.exe`（`kite-setup` 工件，标签构建时同样作为 Release 资产发布）；图标由 `python tools/make_ico.py assets/icon.png dist/kite.ico` 生成。
- CI 固定使用 `1.100.0-x86_64-pc-windows-msvc` 工具链，与扩展构建工作流保持一致，保证 ABI 匹配。

## 开发扩展

> **借助任意 AI Agent 快速开发**：官网托管了一份面向 Agent 的完整开发指南 [GUIDE.md](https://kite-official.github.io/GUIDE.md)（源文件 [`GUIDE.md`](https://github.com/kite-official/kite-official.github.io/blob/main/GUIDE.md)），涵盖模板仓库创建、`Extension` trait 与 `export_extension!` 写法、`kite-sdk` API、鼠标/键盘事件转发、本地联调、GitHub Actions 构建发布以及上架扩展商店的完整流程。把它交给 Claude Code、Codex、Cursor、WorkBuddy 等任意 Agent 即可从零完成一个扩展。
>
> 官网开发区块和扩展商店（标题栏按钮与搜索无结果提示）都提供「复制提示词」按钮，点击后会把下面这段提示词复制到剪贴板，粘贴给 Agent 并替换需求占位即可：
>
> ```text
> 根据 https://kite-official.github.io/GUIDE.md 指引，开发一款 kite 插件，需求如下。
> <你的需求写这里>
> ```

### 从模板开始

1. 打开模板仓库 [kite-official/kite-ext-color](https://github.com/kite-official/kite-ext-color)，点击 **Use this template** 创建你自己的仓库；
2. 修改 `Cargo.toml` 的包名（决定 DLL 文件名，例如 `kite-ext-color` → `kite_ext_color.dll`）；
3. 修改 `src/lib.rs`：实现 `Extension` trait（`new` + `render`），在 `export_extension!` 里声明 `id`、`name`、`icon`、`accent` 和命令的 `keyword` / `keywords` / `title` 等；`icon` 现在推荐填内嵌 SVG 资源路径（如 `icons/palette.svg`、`icons/timer.svg`、`icons/monitor.svg`），启动器会以对应强调色绘制，填单个字符则退化为文字字形图标；
4. 推送代码或标签 `v*`，仓库自带的 `.github/workflows/release.yml` 会调用 `kite-build-actions` 的 `build-extension.yml`：
   - 检出指定 `kite_ref` 的 Kite 工作区（与你要搭配的启动器版本一致）；
   - 把你的仓库拷入 `kite/extensions/ext-under-test`；
   - 用固定工具链执行测试、编译 `cdylib`，打包 `<包名>-windows-x64.zip`（内含 DLL）；
   - 上传 Actions 工件，标签触发时创建 GitHub Release 并附带 zip。

自己使用：在 Kite 的 **设置 → 扩展商店** 里搜索仓库（需要给仓库打上 `kite-ext` topic）并点击「安装」，或把扩展 Release 的 zip / DLL 直接拖入 Kite 窗口（也可下载扩展 Release 的 zip 后把 DLL 放进 `%APPDATA%\Kite\extensions`）；重启 Kite 后输入扩展关键字，扩展项会排在最前，按回车进入其自定义界面；在扩展界面内按 `Ctrl + D` 可分离为独立窗口。

### SDK 能力概览

`kite-sdk`（`crates/kite-sdk`）提供：

- `Extension` trait：`fn new(cx, host) -> Self`、`fn render(&mut self, window, cx) -> impl IntoElement`；
- `export_extension!` 宏：导出 `ExtensionDescriptor` 与 `kite_extension_entry_v1` 入口；
- `ExtensionHost`：`keyword()`、`args()`、`notify(cx)`（请求宿主重绘）、`close(cx)`（返回搜索；在独立窗口中则关闭该窗口）、`copy_to_clipboard(cx, text)`；宿主也可用 `HostView::set_on_close` 覆盖关闭行为（`Ctrl + D` 分离窗口即用此把 `close()` 接到窗口关闭）；
- `kite_sdk::gpui` 与 `prelude`：SDK 内置带补丁的 `gpui 0.3.0`（`crates/kite-sdk/gpui`，新增 `App::element_arena_handle` 解决扩展 DLL 元素 arena 泄漏，以及 `App::active_drag_is` 供宿主判断外部文件拖拽状态），扩展只需依赖 `kite-sdk` 一个 crate，不需要单独声明 `gpui`，在代码里通过 `kite_sdk::gpui::...` 或 `use kite_sdk::prelude::*;` 直接写 GPUI 风格代码。

图标约定：`assets/icons/` 下的 SVG 都通过 `assets.rs` 内嵌进启动器，可在设置项 / 工具 / 扩展声明中直接引用，例如 `icons/settings.svg`、`icons/wifi.svg`、`icons/palette.svg`（完整列表见 `assets/icons/`，可用名称另见 `crates/kite-launcher/src/assets.rs`）。

扩展是完整的 GPUI 实体：可以使用 `canvas` 自绘、`cx.spawn` 异步任务（`cx.background_executor().timer(...)`）、`on_click` / `on_hover`、滚动容器等。当前宿主独占搜索框的键盘焦点，因此依赖文本输入的组件暂不能在扩展内获得键入；鼠标交互控件不受影响。

> 版本与 ABI 说明：`kite-sdk` 使用独立 semver（当前 `0.1.x`），不跟随 Kite 启动器版本；Kite 频繁发版只要未改动 SDK/ABI 就保持同一 SDK 版本。ABI 兼容规则为「主版本相同且扩展次版本不高于启动器次版本」，补丁版本与向后兼容的次版本新增不要求扩展重编；但扩展 DLL 与启动器仍通过 Rust 类型（`AnyElement`、callback）直接交互，没有完全稳定的跨编译器 ABI，因此同一 ABI 线内启动器保持固定的 gpui/工具链/Cargo profile，破坏性变更会提升 ABI 主版本。请通过 Actions 构建（工作流会把扩展放入与启动器完全相同的 Cargo 工作区），或本地把扩展目录放到 Kite 仓库的 `extensions/` 下一起构建。

### 本地联调（可选）

```powershell
# 在 kite 仓库同级放置你的扩展，例如:
#   kite\extensions\kite-ext-color\...
cargo build -p kite-launcher -p kite-ext-color
# 运行 kite\target\debug 或 release 下的 kite.exe（与扩展 DLL 同目录/位于 extensions 下）
```

本地构建时，启动器会从 `target/<profile>/kite_ext_*.dll` 或 `target/<profile>/extensions/*.dll` 自动发现扩展。

## 仓库结构

> 官网、GUIDE.md 与截图托管在独立仓库 [`kite-official/kite-official.github.io`](https://github.com/kite-official/kite-official.github.io)：<https://kite-official.github.io/>

```text
crates/
  kite-core/      无 UI 依赖的核心：搜索与排序、拼音、计算器、设置/工具数据、
                  开始菜单索引、UWP 应用、使用统计、启动动作
  kite-sdk/       扩展 SDK（独立版本 0.1.x）：Extension trait、export_extension! 宏、HostView ABI、ExtensionHost；
                  gpui/ 为内置的带补丁 gpui 0.3.0，扩展只依赖 kite-sdk 即可写 GPUI 代码
  kite-launcher/  启动器 GUI（基于 gpui 0.3.0）：窗口、搜索输入（InputElement）、
                  结果列表、扩展宿主、热键、插件加载、主题；
                  另含设置页（settings.rs）、托盘（tray.rs）、Win32 窗口增强
                  （hitkit.rs：无边框缩放 / 拖动 / 置顶 / 窗口图标 / 零边框
                  WM_NCCALCSIZE）、真实图标提取（icons.rs）、独立窗口（detached.rs）、
                  GitHub 扩展市场（market.rs）、更新检查与安装（update.rs）
assets/
  icons/         内嵌 SVG 图标（应用设置 / 系统工具 / 扩展 / 窗口按钮）
  icon.png       应用图标（窗口 / 任务栏 / 托盘，64×64 PNG）
  kite.ico       由 icon.png 生成的多尺寸图标，build.rs 会把它嵌入 kite.exe 的 PE 资源
                 （开始菜单 / 桌面快捷方式、资源管理器与任务栏使用内嵌图标）
  shaders/       预编译的 GPUI D3D11 着色器（.cso）
tools/
  compile_shaders.py  用系统 d3dcompiler_47.dll 预编译着色器
  package.py          组装 Windows 发布 zip
  make_ico.py         把 assets/icon.png 转成多尺寸 Windows .ico（仅标准库）
installer/
  kite.iss            Inno Setup 安装脚本（当前用户安装、可选开机自启 / 桌面快捷方式）
.github/workflows/build.yml  调用 kite-build-actions 构建/发布
```

独立仓库：

- [kite-build-actions](https://github.com/kite-official/kite-build-actions) — 可复用构建工作流；
- [kite-ext-color](https://github.com/kite-official/kite-ext-color) — 模板仓库 + 色彩转换扩展；
- [kite-ext-json](https://github.com/kite-official/kite-ext-json) — JSON 编辑器扩展（格式化、折叠、去注释、压缩复制、转 XML / TypeScript、JS 路径过滤）；
- [kite-ext-codehelper](https://github.com/kite-official/kite-ext-codehelper) — 编码小助手扩展（时间戳、哈希、Base64、URL、Unicode、进制、HTML 转义）；
- [kite-ext-focus](https://github.com/kite-official/kite-ext-focus) — 番茄钟扩展；
- [kite-ext-monitor](https://github.com/kite-official/kite-ext-monitor) — 系统监控扩展。

本仓库的 `extensions/` 目录只用于本地开发时检出各个扩展仓库（已在 `.gitignore` 中忽略），发布包不包含任何扩展。

## 许可

MIT
