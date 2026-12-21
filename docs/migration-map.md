# Kite → CPUI 迁移映射（Phase 0 基线清单）

> **基线**：`main` @ `920c8d4`（tag `v0.3.8`）；迁移分支 `migrate/cpui` 与 `main` 同一提交。
> **依据**：`MIGRATE_TO_CPUI_PROMPT.md` §3、§4、§8、§10；基线源码一律通过 `git show main:<path>` 读取，**不引用迁移中的工作树**。
> **范围**：`crates/kite-launcher/src` 全部 15 个文件（其中 `launcher.rs` 6178 行）、`crates/kite-sdk/src/lib.rs`、Cargo 清单与构建配置。
> **约定**：`launcher.rs:123` 这类行号均指 **main@920c8d4** 的原始文件；迁移后行号会变化，请以“函数名 + 语义”为准。第 6 节的“目标模块”是 Phase 0 的拆分计划，最终名称以实现代码和 `docs/migration-decisions.md` 为准，但职责不得丢失。

---

## 0. 速览：先看这几条

1. **旧版没有“分类 Tab / 筛选”**。`launcher.rs` 里出现的 `Tab` 只有设置页的三个标签（`SettingsTab`）和扩展视图顶部的标题 chip；`main.rs:85-105` 的 17 个 `KeyBinding` 没有任何 `tab` / `shift-tab`，`actions.rs` 也没有对应 action。结果行只画一个只读分类 chip（`Category::label()`，`render_body` 5001-5016）。README 第 24、67 行宣称的“Tab / Shift+Tab 切换 全部/应用/工具/设置/扩展”是**文档漂移**；§8 的这项是**净新增功能**，需先定“命令 / 计算”两类怎么归类、是否保留“全部”。
2. **旧版设置页不是新的 GPUI 窗口**：它是在**同一个窗口**里切换 `settings_open`，再用 `hitkit::set_standalone_window(true)` 把该窗口改成“任务栏有入口、普通 z-order、失焦不隐藏”的独立窗口样式，并把高度从 514 拉到 684（`open_settings` 2068-2097、`close_settings` 2099-2118、`hitkit.rs:260-288`）。旧版**唯一**新建顶层窗口的路径是扩展的 `Ctrl+D`（`on_detach` 2378-2432，`DetachedExtension` 实体）。
3. **旧版只有一套深色主题**（`theme.rs`，冷色 navy + 紫→青 accent），没有浅色主题/主题切换；§8 与目标架构要求的深浅双主题是新工作。
4. **旧扩展是“进程内 GPUI 实体 + 跨 DLL 的 Rust 类型”**：ABI 1.2（`0x0001_0002`），导出 `kite_extension_entry_v1` 与可选的 `kite_extension_input_v1` / `_caret_v1` / `_mouse_v1`，通过 `&mut App` / `&mut Window` 回调直接在宿主窗口里渲染 `AnyElement`。旧 DLL 无法在新 CPUI 宿主运行；新加载器必须对“只有旧入口、没有 `lumen_plugin_*`”的 DLL 报“旧版 GPUI 协议，请升级到 CPUI 版本”（prompt §2/§4）。
5. **旧版所有键盘逻辑都是 GPUI action + `KeyBinding`**（`main.rs:85-105` → `actions.rs:5-26` → `launcher.rs` 的 `on_up` / `on_down` / `on_activate` / `on_dismiss` / `on_backspace` / `on_delete` / `on_left` / `on_right` / `on_select_left` / `on_select_right` / `on_select_all` / `on_home` / `on_end` / `on_paste` / `on_copy` / `on_cut` / `on_detach`）；搜索框由自定义 `InputElement` + `EntityInputHandler`（`input_element.rs:405-588`、`launcher.rs:5530-5812`）实现。CPUI 下要全部改为 `ui.take_key` / 输入框 `Response` 的显式处理。
6. **基线数据精确计数**（`kite-core/src/settings_data.rs`，main）：`settings_pages()` 共 **58** 条 = **57** 个 `ms-settings:` URI + 1 个 `msinfo32.exe`；`system_tools()` **22** 条；`builtin_commands()` **2** 条（“打开 Kite 设置”“隐藏 Kite 到托盘”）。README/提示词里的“约 58 个 `ms-settings:`、22 个系统工具”是四舍五入后的说法。
7. **基线测试 hook 只有**：`KITE_TEST_MODE`、`KITE_TEST_HOTKEY`、`KITE_TEST_DROP`、`KITE_TEST_OPEN_SETTINGS`、`KITE_EXTENSIONS_DIR`；参数只有 `--hidden`、`--tray`、`--wait-pid=`。`--no-hotkey`、`--version`、`KITE_DATA_DIR`、`KITE_PLUGIN_DIR` 都是 prompt 新增要求，旧代码里没有。`KITE_EXTENSIONS_DIR` 在旧版是**独占**发现（设了就**只**扫该目录，`plugins.rs:214-226`），不是“再加一个目录”。
8. **单实例旧版只有互斥，没有唤醒事件**：`main.rs:42-54` 用 `Local\KiteLauncher.SingleInstance.v1` 互斥；第二个实例直接 `eprintln!("[kite] 已有实例在运行，退出。")` 后返回（不显示首实例）。命名事件唤醒是 Phase 2 新工作。

---

## 1. 基线记录（Phase 0）

### 1.1 分支与版本

| 项 | 记录 |
| --- | --- |
| 仓库 | `D:\Desktop\kite-official\kite` |
| 基线提交 | `920c8d4` — `v0.3.8`（`main`、`origin/main`、tag `v0.3.8` 为同一提交；`migrate/cpui` 从它创建） |
| 基线工作区 | 干净（创建分支时无未提交改动） |
| 版本 | `workspace.package.version = 0.3.8`；`kite-sdk` 独立 semver `0.1.0`；旧扩展 ABI `1.2`（`0x0001_0002`） |
| 工具链 | 仓库内无 `rust-toolchain.toml`；README:126 记录 CI 固定 `1.100.0-x86_64-pc-windows-msvc`（与扩展构建工作流一致）。迁移后是否沿用/放宽见 prompt Phase 5 |
| 基线日志 | 仓库外：`D:\Desktop\kite-official\baseline-test.log`、`D:\Desktop\kite-official\baseline-release.log`（未提交） |

### 1.2 基线测试：`cargo test --workspace`

执行环境：`CARGO_TARGET_DIR=D:\.cache\cargo`（日志里的测试产物路径为 `D:\.cache\cargo\debug\build\...`）。
日志显示 **`Finished \`test\` profile [unoptimized + debuginfo] target(s) in 1m 17s`**（含全量重新编译）；日志中未见 `warning:` / `error:` 行。

| 目标 | 结果 | 用例数 | 用时 |
| --- | --- | --- | --- |
| `kite-core`（unittests src\lib.rs） | `ok` | **21 passed**, 0 failed, 0 ignored | 0.00s |
| `kite-launcher`（unittests src\main.rs） | `ok` | **15 passed**, 0 failed, **1 ignored** | 0.01s |
| `kite-sdk`（unittests src\lib.rs） | `ok` | **2 passed**, 0 failed, 0 ignored | 0.00s |
| Doc-tests `kite_core` | `ok` | 0 tests | 0.00s |
| Doc-tests `kite_sdk` | `ok` | 0 tests | 0.00s |

- 唯一被 ignored 的用例：`hotkey::tests::registers_replaces_and_unregisters`，忽略原因 `requires an interactive desktop session (real RegisterHotKey)`（`hotkey.rs:468-470`）。它真的调用 `RegisterHotKey`，按 prompt §7 属于“待真机确认”，基线保持 ignored。
- 用例分布（`#[test]` 计数）：`kite-launcher` = `hotkey.rs` 6（1 ignored）+ `market.rs` 7 + `update.rs` 3 → 15 passed + 1 ignored；`kite-sdk` 2（ABI 编码、兼容规则）；`kite-core` 21（`calc`/`home`/`indexer`/`launch`/`pinyin`/`search`/`uwp`）。`launcher.rs` 本身没有 `#[test]`。
- **迁移硬约束**：`kite-core` 的 21 个测试不得删除/削弱（prompt §7）；`kite-launcher` / `kite-sdk` 的既有纯逻辑测试应保留（`hotkey` 的 `from_keystroke` 测试在新键类型下需改写，但解析/映射/规范化断言应保留）。

### 1.3 基线 release 构建：`cargo build --release --workspace`

- 环境：**`CARGO_TARGET_DIR=D:\.cache\cargo`**（日志内产物与依赖路径均为 `D:\.cache\cargo`；由 lead 在基线时设置）。
- 日志：**`Finished \`release\` profile [optimized] target(s) in 2m 37s`**。
- 该次构建编译了 `gpui v0.3.0 (crates/kite-sdk/gpui)`、`gpui_renderer_d3d11 v0.3.0`、`gpui_platform v0.3.0`、`gpui_platform_windows v0.3.0` 等，证明基线确实是“补丁 GPUI + D3D11”链路；日志中未见 `warning:` / `error:`（PowerShell `Tee-Object` 把 cargo 的 stderr 编译进度记成了 `NativeCommandError`，那是采集噪声，不是编译错误）。
- 产物：`kite.exe`（bin 名 `kite`，`crates/kite-launcher/Cargo.toml:7-9`）。

### 1.4 基线仓库事实（便于 Phase 1 清理核对）

| 项 | 基线状态 |
| --- | --- |
| 根 `Cargo.toml` | `[patch.crates-io] gpui = { path = "crates/kite-sdk/gpui" }`；`exclude = ["extensions", "crates/kite-sdk/gpui"]`；workspace deps 含 `gpui`、`gpui_platform = "=0.3.0"`、`image`、`raw-window-handle`、`async-channel`、`libloading`、`serde`、`serde_json`、`windows-sys = "0.61"`（features 见 5.4）；release profile `lto="thin"`, `codegen-units=1`, `strip=true` |
| `crates/kite-sdk/gpui/` | 补丁 GPUI 0.3.0（新增 `App::element_arena_handle`、`App::active_drag_is` 等） |
| `crates/kite-sdk/Cargo.toml` | 仅依赖 `gpui = { path = "gpui", default-features = false, features = ["font-kit"] }`，edition 2024，publish=false |
| `assets/shaders/` | 16 个 `.cso`；`.cargo/config.toml` 仅设 `GPUI_SHADERS_DIR = assets/shaders` |
| `assets/icons/*.svg` | **70** 个；`assets/icon.png` 用于窗口/托盘 HICON |
| 其它 | `tools/compile_shaders.py`、`tools/make_ico.py`、`tools/package.py`、`installer/kite.iss`、`.github/workflows/build.yml`（复用 `kite-official/kite-build-actions`）、`README.md` |

---

## 2. 旧架构概览

### 2.1 顶层关系

```
crates/kite-core     ← 纯逻辑（零 UI 依赖）：搜索/拼音/计算器/usage/设置数据/开始菜单索引/UWP/启动/收藏排序
crates/kite-sdk      ← 旧扩展 SDK（ABI 1.2，GPUI 实体 + 宏导出）+ 内嵌补丁 gpui
crates/kite-launcher ← bin `kite`：main.rs（进程/GPUI 启动）+ launcher.rs（单实体 Launcher，全部 UI）
                        15 个 src 文件，见 §2.3 与 §5
```

数据流（旧）：

```
main.rs
 ├─ 单实例互斥 CreateMutexW
 ├─ hotkey::init/register（独立 RegisterHotKey 线程）──async_channel──▶ Launcher._hotkey_task ──▶ on_hotkey
 ├─ tray::spawn（独立 Win32 托盘线程）──────────────async_channel──▶ Launcher._tray_task   ──▶ on_tray_command
 └─ gpui_platform::application().with_assets(Assets).run ─▶ open_window ─▶ Launcher::new
        │
        ├─ Launcher::_apps_task：refresh_installed_apps（线程扫描 .lnk / Get-StartApps）──async_channel──▶ apply_app_list
        ├─ Launcher::_update_task：update::check（线程）──async_channel──▶ apply_update_check
        ├─ 商店/安装/启动：cx.spawn + std::thread + async_channel（market/search/install/launch）
        ├─ 扩展：plugins::load_extensions（libloading）→ HostView Entity（在 Launcher 的 Element 树里渲染）
        └─ 渲染：impl Render for Launcher → div 树；输入：impl EntityInputHandler + input_element.rs
```

### 2.2 启动流程（`main.rs`，240 行）

1. `KITE_TEST_MODE` 判定（111）：测试模式**跳过**单实例、托盘、热键（除非 `KITE_TEST_HOTKEY`）、启动时静默更新检查（`launcher.rs:487`）。
2. 解析 `--wait-pid=<pid>`（38, 115-120）：`OpenProcess(SYNCHRONIZE)` + `WaitForSingleObject(8000ms)`（58-72），等旧进程释放互斥。
3. `!test_mode` 时 `CreateMutexW("Local\\KiteLauncher.SingleInstance.v1")` 单实例（42-54）；失败仅 `eprintln!` 退出，**不唤醒首实例**。
4. `--hidden` 或 `--tray` → `start_hidden`（128）。
5. `hotkey::init(tx)` + `set_enabled(!test_mode || KITE_TEST_HOTKEY)`；`hotkey::register_config(settings.hotkey)`，失败存入 `hotkey_error`（135-147）。
6. 非测试模式 `tray::spawn(tx)`，失败记 `tray_error`（149-160）。
7. `gpui_platform::application().with_assets(Assets).run(...)`：`register_key_bindings(cx)`（85-105）、创建 `window_slot`、按主显示器工作区居中计算 `WindowOptions`（PopUp、透明标题栏、透明背景、可缩放/最小化/移动、最小 480×360、标题 “Kite”；170-200）、`cx.open_window` 里 `cx.new(|cx| Launcher::new(...))`（207-226）、失败则退出（228-234）、非隐藏时 `cx.activate(true)`（236-238）。

`relaunch()`（76-83）：`current_exe --wait-pid=<当前 pid>` 启动新实例（**不带 `--hidden`**，所以重启后窗口会显示）。`restart_launcher`（`launcher.rs:1493-1502`）成功后 `cx.quit()`。

### 2.3 旧文件职责一览

| 文件 | 行数 | 旧职责 | 关键位置 |
| --- | --- | --- | --- |
| `main.rs` | 240 | 进程入口：单实例互斥、`--wait-pid`、`--hidden/--tray`、hotkey/tray 启动、GPUI `application` + KeyBinding 表 + 主窗口创建 | 38-240 |
| `launcher.rs` | 6178 | **单实体 `Launcher`**：状态、全部业务（索引/搜索/启动/扩展/设置/商店/热键录制/更新/拖入/测试 hook）与全部界面树（Render）、`EntityInputHandler`、`Focusable`；常量；辅助类型 `ActiveExtension` / `ContextMenuState` / `ContextAction` / `FavoriteDrag*` / `MarketState` / `SettingsTab` / `SettingsField` / `UpdateState` / `AppScanEvent` | 66-6178 |
| `actions.rs` | 26 | 旧键盘动作定义（`actions!` 宏，17 个 action） | 3-26 |
| `assets.rs` | 101 | 内嵌 70 个 `assets/icons/*.svg` 的 GPUI `AssetSource`（`include_bytes!`） | 6-101 |
| `input_element.rs` | 747 | 自绘单行输入：`InputElement`、`ExtensionInputElement`、`ExtensionMouseElement`、`SettingsSearchElement`；扩展鼠标转发 payload；`INPUT_*` 常量 | 26-747 |
| `plugins.rs` | 409 | 旧扩展加载器：`libloading`、`kite_extension_entry_v1`、ABI 校验、命令/搜索条目、`KITE_EXTENSIONS_DIR` 发现、pending 文件操作、`HostView::open` 与可选导出符号 | 1-409 |
| `detached.rs` | 305 | `Ctrl+D` 分离窗口实体 `DetachedExtension`：顶栏（图标/名称/关键字/置顶/最小化/关闭）、`HostView` 托管、`set_on_close` 改写 | 21-305 |
| `hitkit.rs` | 530 | Win32 外框：`WS_THICKFRAME` + `WM_NCCALCSIZE` 零边距、`WM_NCHITTEST` 边缘缩放/标题栏拖动、最小尺寸、`WM_NCLBUTTONDBLCLK` 防最大化；隐藏/显示/居中/独立窗口/置顶；从 `assets/icon.png` 生成 HICON | 30-530 |
| `hotkey.rs` | 509 | 热键解析/显示/VK 映射/`from_keystroke`；`RegisterHotKey` 专用线程 + `PostThreadMessageW(WM_QUIT)` 重注册；`async_channel<()>` 广播；5 单测 + 1 ignored | 23-508 |
| `tray.rs` | 256 | 独立 Win32 消息循环线程 + `Shell_NotifyIconW`；左键显示、右键菜单（显示 Kite / 设置 / 退出 Kite）；`TrayCommand` 广播 | 23-255 |
| `settings.rs` | 212 | `AppSettings`（autostart/hotkey/disabled_extensions/pending_delete/pending_replace/extension_sources/favorites）JSON 持久化；注册表 `HKCU\...\Run` 读写（`Kite` = `"exe" --hidden`） | 12-212 |
| `icons.rs` | 538 | `AppIcons`：`.lnk`（IShellLinkW/IPersistFile 手写 COM vtable）/UWP AppId 的 HICON 提取，转 PNG（64px）缓存成 GPUI `Image` | 30-538 |
| `theme.rs` | 95 | 深色主题 tokens：颜色常量、`text/text_muted/text_dim/accent/white/black/tint`、`card_background/accent_gradient/hairline_gradient/selected_row_gradient/panel_background`、`card_shadows` | 7-95 |
| `market.rs` | 690 | GitHub 商店：WinHTTP GET、`topic:kite-ext` 搜索（分页 30/页，Star/最近更新排序）、latest release、zip 下载/`tar.exe` 解压/校验/安装、延迟替换、`InstallOutcome`；7 单测 | 17-690 |
| `update.rs` | 182 | GitHub Releases 更新：`kite-official/kite`，`is_newer`/`normalize_version`、挑选 `KiteSetup-*.exe`、下载到 `%TEMP%`、静默运行 Inno Setup；3 单测 | 19-182 |

### 2.4 扩展旧 ABI（`crates/kite-sdk/src/lib.rs`，818 行）

- 常量：`SDK_VERSION = env!("CARGO_PKG_VERSION")`（0.1.0）；`ABI_MAJOR=1`, `ABI_MINOR=2`, `ABI_VERSION=0x0001_0002`（34-48）；兼容规则 `(ext>>16)==(host>>16) && (ext&0xFFFF)<=(host&0xFFFF)`（53-55）。
- `KiteStr{ptr,len}`（59-99）；`CommandDescriptor{keyword, keywords(逗号分隔), title, subtitle, icon, accent}`（105-113）；`ExtensionDescriptor{abi_version,id,name,version,author,description,icon,accent,commands*,command_count,create,render,destroy}`（332-350）。
- `HostView`（117-129）：持有 DLL 实例指针 + `render`/`destroy` 函数指针；`HostView::open`（406-485）`catch_unwind` 调用 `create(cx, host, keyword, args)`；`Render for HostView`（529-553）`catch_unwind` 调 `render(instance, window, cx)` 返回 `AnyElement`，失败显示错误视图（“扩展初始化失败”/“扩展渲染时发生错误”）；`Drop` 调 `destroy`（555-566）；`set_on_close`（503-507）供分离窗口改写关闭行为。
- 宿主服务：`ExtensionHost`（581-...）：`keyword()`/`args()`/`notify(cx)`/`close(cx)`/`copy_to_clipboard(cx,text)`；`HostHandle`/`HostCtx` 通过 C 回调 `add_ref/release/notify/close` 跨 DLL（139-...）。旧版**没有** `open_url` / `notify` toast / `set_query` 等新 HostApi 能力。
- `extension trait`（647-655）：`new(cx: &mut Context<Self>, host: &ExtensionHost)`、`render(&mut self, window, cx) -> impl IntoElement`；`pub use gpui`（659）；`prelude`（662-669）。
- 导出宏 `export_extension!`（675-798）：生成 `kite_extension_entry_v1() -> *const ExtensionDescriptor`（778-780）与 `kite_extension_mouse_v1`（785-796）；实例是 `gpui::Entity<T>`，在 `__kite_render` 中用 `App::element_arena_handle` 分配元素（739-750）——这正是“两套 gpui 类型不能互通”的根因。
- 旧宿主侧可选导出：`kite_extension_input_v1(instance, kind, text_ptr, text_len, &mut App)`（`plugins.rs:323`）、`kite_extension_caret_v1(instance, &mut App, out: *mut [f32;4]) -> bool`（344）、`kite_extension_mouse_v1(*const MouseEventPayload, &mut Window, &mut App)`（365-366）。
- 加载校验（`plugins.rs:40-114`）：`Library::new` → 取 `kite_extension_entry_v1` → 描述符非空 → `abi_is_compatible` → `id` 非空 → 至少一个命令关键字（`keyword.trim()` 非空）；命令 `keywords` 逗号分隔转小写；`icon/accent` 缺省回退到描述符。错误信息见附录 A.6。

### 2.5 旧版与提示词/README 的已知差异（速查）

| 主题 | 旧代码事实 | 提示词/README 说法 | 处理 |
| --- | --- | --- | --- |
| 分类筛选 | **不存在**（无 Tab 绑定、无过滤状态、无过滤 UI） | README 24/67 行、prompt §3/§8 说 Tab/Shift+Tab 切换 全部/应用/工具/设置/扩展 | 净新增；在 `docs/migration-decisions.md` 定语义（见 §7 第 6 项） |
| 设置“独立窗口” | 同一窗口 + `WS_EX_APPWINDOW`/非 topmost + 高度 684；只有 `Ctrl+D` 才 `open_window` | “设置独立窗口/和 Ctrl+D 一致” | 新实现按 Phase 2 决策（多窗口或页面模式），但需保留“失焦不隐藏、可拖入文件、置顶/最小化/关闭”的行为 |
| 设置标签名 | 标签：“通用 / 扩展管理 {N} / 扩展商店”；“常规”只是通用页内的小节标题 | prompt §8 写“常规” | 新 UI 保持既有文案，至少不应无谓改名 |
| 主题 | 只有深色 | 目标要深浅双主题（Lumen 暖纸/深锌） | 新主题需设计浅色；旧截图仅作深色对照 |
| `KITE_EXTENSIONS_DIR` | 设置后**独占**发现 | prompt §4 写成“目录顺序保留：`KITE_EXTENSIONS_DIR` → `%APPDATA%` → ...”，可能被理解为叠加 | 建议保留“设了就只看它”的隔离语义（测试需要），在 decisions 记录 |
| `KITE_DATA_DIR` / `KITE_PLUGIN_DIR` / `--no-hotkey` / `--version` | 不存在 | prompt §2/§4 新要求 | 新增；`KITE_DATA_DIR` 需决定在 launcher 层覆盖 `kite_core::usage::config_dir()` 的方式（kite-core 尽量不动） |
| 旧扩展 | 只有 `kite_extension_*` | 必须报“旧版 GPUI 协议，请升级到 CPUI 版本” | 新加载器专门检测旧入口，不能报“缺少 lumen_plugin_abi_version” |

---

## 3. `Launcher` 状态字段清单（`launcher.rs:277-386`，共 66 个字段）

> 说明：`Launcher` 是 GPUI `Entity`（`pub struct Launcher`，277）。字段按源码分组列出，行号为声明行。**66** 个字段中：第一段 1 个（`active_extension` 单独置顶，保证先 drop 扩展实例再 drop DLL 库）、文本输入/IME 14 个、搜索 15 个、扩展与运行时 19 个、图标/设置/托盘 17 个。

### 3.1 文本输入 / IME 状态（14 + 1 个置顶的 `active_extension`）

| 行 | 字段 | 类型 | 用途 |
| --- | --- | --- | --- |
| 279 | `active_extension` | `Option<ActiveExtension>` | 当前激活的扩展；声明在首位确保先于 DLL 库 drop。保存 HostView、可选 input/caret/mouse 函数指针、name/icon/accent/keyword/trigger（66-83） |
| 282 | `focus_handle` | `FocusHandle` | 根实体焦点；输入元素 `track_focus`/`handle_input`，键盘 action 与 IME 路由；`refocus_requested` 时 defer 聚焦 |
| 283 | `content` | `SharedString` | 搜索框文本（唯一查询源） |
| 284 | `placeholder` | `SharedString` | 搜索框占位符，固定 `"搜索应用、设置，或输入关键字…"`（525） |
| 285 | `selected_range` | `Range<usize>` | 搜索框选区（UTF-8 字节下标） |
| 286 | `selection_reversed` | `bool` | 选区方向（Shift+方向键；`cursor_offset` 1825-1831） |
| 287 | `marked_range` | `Option<Range<usize>>` | 搜索框 IME 组合区间（UTF-8 字节；绘制下划线） |
| 288 | `is_selecting` | `bool` | 鼠标拖选进行中 |
| 289 | `last_layout` | `Option<ShapedLine>` | 上次 shaping 的搜索文本，用于鼠标命中（`index_for_mouse_position`）与 IME 候选定位（`bounds_for_range`） |
| 290 | `last_bounds` | `Option<Bounds<Pixels>>` | 搜索文本区域 bounds |
| 292 | `market_marked_range` | `Option<Range<usize>>` | 扩展商店搜索框的 IME 组合区间 |
| 294 | `market_last_bounds` | `Option<Bounds<Pixels>>` | 扩展商店搜索框 bounds（放置 IME 候选窗） |
| 296 | `installed_query` | `String` | “扩展管理”已安装扩展过滤词（不是 GPUI 文本框，手写编辑） |
| 298 | `installed_marked_range` | `Option<Range<usize>>` | 已安装扩展搜索框 IME 组合区间 |
| 300 | `installed_last_bounds` | `Option<Bounds<Pixels>>` | 已安装扩展搜索框 bounds |

### 3.2 搜索 / 主界面 / 导航状态（15）

| 行 | 字段 | 类型 | 用途 |
| --- | --- | --- | --- |
| 303 | `all_items` | `Vec<SearchItem>` | 搜索索引全量：apps（前 `app_count` 项）→ 启用扩展的命令 → `system_tools` → `settings_pages` → `builtin_commands`（418-426、851-863） |
| 304 | `app_count` | `usize` | `all_items` 前多少项是 apps；`rebuild_index` 用 `all_items[..app_count]` 保留 app 段并重加其它段（852） |
| 307 | `app_shortcuts` | `Vec<SearchItem>` | 最近一次开始菜单 `.lnk` 扫描结果（`indexer::start_menu_shortcuts`） |
| 309 | `uwp_apps` | `Vec<uwp::StartApp>` | 最近一次 `Get-StartApps` 结果（含缓存回填） |
| 311 | `apps_refresh_in_flight` | `bool` | 后台重扫进行中（防重入） |
| 313 | `apps_refresh_pending` | `bool` | 重扫进行中又收到请求 → 结束后 trailing 再扫一次（754-757、796） |
| 315 | `last_start_apps_fetch` | `Option<Instant>` | 上次 `Get-StartApps` 时间；间隔 `< 3s` 不重跑 PowerShell（44、760-765） |
| 316 | `results` | `Vec<SearchItem>` | 当前展示项：空查询=首页分页子集；查询=calc + rank 截断（80） |
| 317 | `cursor` | `usize` | 选中/悬停索引：结果列表、首页网格共用 |
| 318 | `context_menu` | `Option<ContextMenuState>` | 右键菜单（`index` + 右击位置 `Point<Pixels>`，90-93） |
| 319 | `usage` | `UsageStore` | 使用次数/最近使用；从 `usage.json` 加载；启动、复制、扩展打开时 `record` |
| 320 | `scroll_handle` | `ScrollHandle` | 首页网格与结果列表共用滚动句柄（同一时刻只显示一种）；键盘导航 `scroll_to_item` |
| 322 | `home_limit` | `usize` | 首页已物化条数；初始 `HOME_PAGE_SIZE`，滚动到底 `+48`（690、740） |
| 324 | `home_total` | `usize` | 首页总条数（`home_items` 长度） |
| 326 | `grid_cols` | `usize` | 上次首页渲染算出的列数（上下方向键步长）；初值 6（550），每帧更新（4773-4775） |

### 3.3 扩展 / 商店 / 运行时状态（19）

| 行 | 字段 | 类型 | 用途 |
| --- | --- | --- | --- |
| 329 | `extensions` | `Vec<LoadedExtension>` | 已加载扩展（lib、descriptor、path、commands、enabled、user_installed；`plugins.rs:24-37`） |
| 333 | `retired_extensions` | `Vec<LoadedExtension>` | 卸载/重载后**保持 DLL 映射**的旧扩展，防 descriptor/旧视图悬垂；进程内不释放（868-871、931-933） |
| 334 | `market` | `MarketState` | 商店状态（排序/查询/加载/错误/repos/分页/总数/busy/版本缓存；145-166） |
| 337 | `market_generation` | `Arc<AtomicU64>` | 商店请求代际 token，丢弃旧查询/排序/页的迟到响应（1200、1232、1436） |
| 338 | `update` | `UpdateState` | 更新检查状态（checking/checked/available/error/downloading/installing；209-222） |
| 339 | `suppressed_trigger` | `Option<String>` | 关闭扩展时记录的触发词；`refresh_after_edit` 只在文本变化时清掉。旧版“输入关键字自动打开”已不在，`match_trigger` 为 `#[allow(dead_code)]`（831-844），该字段属历史遗留 |
| 340 | `hotkey_error` | `Option<String>` | 热键注册/恢复失败信息；通用页显示“注册失败：...”并作为 toast 兜底 |
| 342 | `hotkey_recording` | `bool` | 正在录制新热键（设置页 + 吞键拦截） |
| 344 | `hotkey_record_sub` | `Option<Subscription>` | 录制期间 `cx.intercept_keystrokes` 的订阅；取消/成功时置 None |
| 346 | `hotkey_before_record` | `Option<String>` | 录制前的配置串；取消或注册失败时据此恢复注册 |
| 347 | `extension_errors` | `Vec<String>` | 扩展加载错误（启动/重载收集、`eprintln`）；“扩展管理”红条 + toast 兜底 |
| 348 | `hidden` | `bool` | 窗口当前是否隐藏（热键/托盘/启动联动） |
| 349 | `size_dirty` | `bool` | 下次渲染时按 514/684 调整窗口高度（`render_card` 5458-5474） |
| 350 | `refocus_requested` | `bool` | 下次渲染 `window.defer` 聚焦搜索框（5475-5481） |
| 351 | `bootstrapped` | `bool` | 首次渲染已做 `hitkit::prepare_window`、hidden/居中、激活订阅（5855-5878） |
| 352 | `start_hidden` | `bool` | 启动时是否隐藏（`--hidden` / `--tray`） |
| 353 | `notice` | `Option<String>` | 底部 toast（设置页时在 footer 左侧）的操作结果/错误文案；不自动消失 |
| 359 | `launching` | `Option<String>` | 异步启动中的状态文字（如 `正在启动 终端`）；非 None 时显示脉动 toast 并**阻止重复启动**（2522） |
| 362 | `restart_hint` | `bool` | 高亮设置 footer 的“重启 Kite”按钮；只在 906/962/1048/1497 置 true，**进程内不重置** |

### 3.4 图标 / 设置 / 托盘 / 任务订阅（17）

| 行 | 字段 | 类型 | 用途 |
| --- | --- | --- | --- |
| 365 | `app_icons` | `AppIcons` | 真实应用图标 PNG 缓存（`.lnk` / AppId → `Option<Arc<Image>>`；`icons.rs:30-69`） |
| 366 | `settings` | `AppSettings` | 持久化设置（不透明字段见 `settings.rs:33-58`） |
| 367 | `settings_open` | `bool` | 设置页打开：同窗口独立化 + 高度 684 + 失焦不隐藏 + 屏蔽主界面 action |
| 369 | `settings_pinned` | `bool` | 设置窗口置顶态（`hitkit::set_topmost`） |
| 370 | `settings_tab` | `SettingsTab` | `General` / `Extensions` / `Market`（187-194） |
| 371 | `settings_scroll` | `ScrollHandle` | 设置页滚动（`id="settings-scroll"`） |
| 373 | `market_search_focused` | `bool` | 商店搜索框是否接收键入（仅 `SettingsTab::Market` 生效） |
| 375 | `installed_search_focused` | `bool` | 已安装搜索框是否接收键入（仅 `SettingsTab::Extensions`） |
| 376 | `tray_error` | `Option<String>` | 托盘初始化失败原因（通用页黄色警告条） |
| 377 | `_tray` | `Option<TrayIcon>` | 托盘线程句柄；Drop 时发 `WM_CLOSE` 并 join |
| 378 | `_window_slot` | `Rc<RefCell<Option<AnyWindowHandle>>>` | 窗口句柄槽：hotkey/tray/apps/update/test 任务据此 `downcast::<Launcher>()` 回到实体 |
| 379 | `_activation_sub` | `Option<Subscription>` | `cx.observe_window_activation` 订阅：失焦隐藏（`settings_open` 除外） |
| 380 | `_hotkey_task` | `Task<()>` | 热键通道 → `on_hotkey` |
| 381 | `_tray_task` | `Task<()>` | 托盘通道 → `on_tray_command`（`Quit` 直接 `cx.quit`） |
| 382 | `_apps_task` | `Option<Task<()>>` | 启动时后台 app 重扫（`Launcher::new` 466-483） |
| 383 | `_update_task` | `Option<Task<()>>` | 启动时静默更新检查（`KITE_TEST_MODE` 时 None；485-518） |
| 385 | `_test_drop_task` | `Option<Task<()>>` | `KITE_TEST_DROP` 注入任务（590-678） |

### 3.5 关联辅助类型（非 `Launcher` 字段，但同属状态机）

| 类型 | 行 | 说明 |
| --- | --- | --- |
| `ToggleKind` | 57-60 | 仅 `Autostart` |
| `ActiveExtension` | 66-83 | `view: Entity<HostView>`、`input: Option<ExtensionInputFn>`、`caret: Option<ExtensionCaretFn>`、`mouse: Option<ExtensionMouseFn>`、`name`、`icon`、`accent`、`keyword`、`trigger`（用户实际输入的小写触发词） |
| `ContextMenuState` / `ContextAction` | 89-100 | 菜单索引+位置；动作 `ToggleFavorite` / `Reveal` / `RunAsAdmin` |
| `FavoriteDrag` / `FavoriteDragPreview` | 104-119 | 拖拽 payload（`from` = favorites 下标、title/icon/accent/image）与跟随光标的预览实体 |
| `VersionState` | 135-143 | `Loading` / `Ready(String)`（无前导 v）/ `Unavailable` |
| `MarketState` | 145-166 | 见 3.3；`versions: HashMap<String, VersionState>` 会话级缓存 |
| `SettingsTab` / `SettingsField` | 187-203 | 设置标签；搜索框归属 `Installed` / `Market` |
| `UpdateState` | 209-222 | `checking` / `checked` / `available` / `error` / `downloading` / `installing` |
| `AppScanEvent` | 228-233 | 后台扫描两步事件：`Shortcuts(Vec<SearchItem>)`、`StartApps(Vec<uwp::StartApp>)` |

### 3.6 构造与初始化要点（`Launcher::new` 389-680）

1. `AppSettings::load()` → `plugins::process_pending_ops(&mut settings)`（上一会话遗留的延迟删除/替换）→ `plugins::load_extensions(&disabled, &[])`，错误 `eprintln!`（404-409）。
2. 初始索引：`start_menu_shortcuts()` + `uwp::load_start_apps_cache().unwrap_or_default()` → `compose_apps` → `all_items` = apps + 启用扩展 `search_items(index)` + `system_tools` + `settings_pages` + `builtin_commands`（412-426）。
3. 创建 4 个 `cx.spawn` 任务：热键循环（430-440）、托盘循环（444-459）、启动重扫（467-483）、静默更新检查（487-518，测试模式跳过；`std::thread::spawn(update::check)` + channel）。
4. 构造字段（521-587），`cursor` 初始 0、`grid_cols` 6、`home_limit=48`、`home_total=0`、`settings_tab=General`、`hidden=start_hidden`；`launcher.recompute()`（588）。
5. 测试注入 `KITE_TEST_DROP`（597-678，见附录 A.2）。

---

## 4. 界面区块清单（旧版渲染树）

> 渲染入口：`impl Render for Launcher::render`（5853-6016）→ `render_card`（5457-5527）→ `render_search` / `render_body`（或设置三件套），再叠加 overlays。旧版是**保留式 GPUI 元素树**；CPUI 下应变为“状态 + 立即模式 `ui()`”，但区块与行为按下表逐项对齐。

### 4.1 区块索引

| # | 区块 | 原函数 / 行号 | 一句话 |
| --- | --- | --- | --- |
| 1 | 窗口根 / 卡片 / 遮罩层 | `render` 5853-6016、`render_card` 5457-5527 | 全窗根（字体/焦点/17 actions）+ 12px 圆角卡片 + 拖拽条 + overlays；按 `settings_open` 切设置或主视图 |
| 2 | 搜索框（普通态） | `render_search` 4649-4717 + `InputElement` 405-588 | 46 高搜索条：放大镜、自绘文本/选区/光标/IME 下划线、清除按钮、`Alt` + `Space` 提示、齿轮 |
| 3 | 搜索框（扩展激活态） | `render_search` 4574-4648 | 扩展 tab（图标+名称+keyword+关闭）、`Esc 返回搜索`、齿轮；不显示文本输入 |
| 4 | 结果列表 / 选中 / 滚动 | `render_body` 4989-5148 | 54 高行：图标/标题/副标题/分类 chip/选中渐变/左侧 accent 条/回车图标；滚动 |
| 5 | 计算器 inline 结果 | `recompute` 698-711 + 结果列表渲染 | `= 结果` 行（Category::Calculator，青色）排第一，回车复制 |
| 6 | 空查询主界面网格 | `render_home` 4723-4914 | 仅图标+名称的 112 宽 cell；收藏置顶可拖拽；无限滚动 48/页；方向键/悬停/右键 |
| 7 | 空态（首页空 / 无结果） | 4735-4771、4947-4987 | “主界面还是空的” / “没有找到「x」” |
| 8 | 搜索框下方：无结果 | 同上 | 仅当 content trim 非空且 results 空 |
| 9 | 扩展视图容器 | `render_body` 4917-4941 + `ExtensionInputElement` 309-396 | 隐形输入/转发层 + 圆角边框面板托 `HostView` |
| 10 | `Ctrl+D` 分离窗口 | `on_detach` 2378-2432 + `detached.rs` 236-305 | 新 PopUp 窗口 920×680：顶栏（图标/名/keyword/pin/min/close）+ `HostView` |
| 11 | 设置页框架（标题/标签/footer） | `render_settings` 2967-2990、`header` 4428-4571、`footer` 4326-4391 | 高 66 标题 + 3 标签 + pinned 徽标 + pin/min/close；36 高 footer（Esc 提示/notice/重启） |
| 12 | 设置 → 通用（常规 + 关于） | `render_settings_general` 3120-3305、`about_row` 2992-3116 | 开机自启、热键录制、托盘警告；Kite 版本/SDK/更新状态/按钮 |
| 13 | 设置 → 扩展管理（已安装） | `render_settings_installed` 3641-3754、`render_extension_row` 3309-3538 | 搜索框、计数、行（图标/名/版本/作者/描述/keyword chips/开关/更新/重启/卸载）、加载错误红条、空态 |
| 14 | 设置 → 扩展商店 | `render_settings_market` 3758-4324 | 标题/复制提示词/排序/刷新 + 搜索框 + 仓库行（星标/版本/安装按钮/状态）+ 分页 footer |
| 15 | 设置搜索框 | `settings_search_box` 3571-3637 + `SettingsSearchElement` 612-746 | 34 高搜索条，点选聚焦，清除按钮，手写 IME/caret |
| 16 | 右键菜单 | `render_context_menu` 5229-5364 + `run_context_action` 5150-5184 | 188 宽浮层：收藏/取消收藏、打开文件位置、以管理员身份启动 |
| 17 | 启动中提示（脉动） | `render_launching_toast` 5369-5412 + `launch_in_background` 2514-2565 | 右下角深色胶囊：3 个脉动点（900ms 循环）+ “正在启动 …”；同时是防重复启动锁 |
| 18 | notice toast | `render_toast` 5414-5455 | 右下角深色胶囊：状态点 + 文案；设置页时改为 footer 内展示 |
| 19 | 拖入安装提示 | 5915-5984 | 文件拖入时全窗 accent 遮罩 + 居中卡片“松开以安装扩展 / 支持 .zip 安装包或 .dll 扩展文件” |
| 20 | 收藏拖拽预览 | 4828-4858、`FavoriteDragPreview` 5814-5845 | 拖动收藏 cell 时的半透明跟随卡片；目标 cell 高亮 accent |
| 21 | 小控件 helper | `kbd` 6023-6039、`hint` 6042-6054、`icon_tile` 6058-6085、`section_title` 6088-6096、`settings_button` 6099-6149、`setting_toggle_row` 2895-2965 | key 胶囊、图标砖、分组标题、设置按钮、开关行 |

### 4.2 逐区块细节

#### 4.2.1 窗口根、卡片与 overlays（`render` 5853-6016）

- 首次渲染（5855-5878）：`bootstrapped=true` → `hitkit::prepare_window(window, false)`；`start_hidden` 则 `hidden=true` + `hitkit::hide_window`，否则 `center_on_cursor_monitor(window, WIN_H_COMPACT)`；注册 `observe_window_activation`：`!is_window_active && !hidden && !settings_open` → `hide()`（设置页不自动隐藏）；`refocus_requested=true`。
- `render_card`（5457-5527）：`size_dirty` 时目标高 = `active_extension.is_some() || settings_open ? WIN_H_EXT(684) : WIN_H_COMPACT(514)`；宽度保留当前（>200 时）否则 780；高差 >1 则 `window.resize(size(width, target))`。`refocus_requested` 时 `window.defer` 聚焦。卡片：`rounded(12)`、`overflow_hidden`、`card_background()` 渐变、`border 1 white(0x16)`；顶部绝对定位 `#title-drag`（`WindowControlArea::Drag`）高 = 设置 66 / 扩展 58 / 普通 66（5487-5515）；所有可交互控件都 `.occlude()`，空白处拖窗。`settings_open` → `header + body + footer`；否则 `search + body`。
- 根（5986-6015）：`#kite-root` 全屏、纵向、字体 `"Microsoft YaHei UI"`、14px、`theme::text()`、`track_focus`、17 个 `on_action`；`child(card)` + `children(overlay)`。
- overlay 顺序（5883-5984）：① 右键菜单的 `#ctx-backdrop`（全窗、`black(0x01)`、左/右键关闭菜单）+ 菜单；② `context_menu.is_none()` 时才渲染 toast（launching / notice / 扩展错误 / 热键错误）；③ **最后**是透明全窗 `#ext-drop-overlay`（始终存在，不抢点击，仅当 `cx.active_drag_is::<ExternalPaths>()` 时显示遮罩）。
- 注意：右键菜单打开时 toast 不画；toast 在设置页不画（`render_toast` 5415-5417）；`launching` 只在主面板可见时显示（设置页打开时同样不显示）。

#### 4.2.2 搜索框（普通态，`render_search` 4649-4717 + `input_element.rs`）

- 外框：`#search-box` 46 高、圆角 8、`white(0x08)`、边框 `white(0x10)`、px 12、gap 10；左放大镜 17px；文本区 flex-1，19px / 行高 28 / `"Microsoft YaHei UI"`；清除按钮（内容非空才出现，`icons/close.svg` 10px，点击 `clear_query`）；右侧 `kbd("Alt")` + `kbd("Space")`；最右齿轮 `settings_button`（24×24，激活时 accent 底/边）。
- `InputElement`（`input_element.rs:405-588`）：`request_layout` 宽 100%、高 = `window.line_height()`；`prepaint` 读取 `content`/`selected_range`/`marked_range`/`placeholder`，用 `window.text_system().shape_line` 生成 `ShapedLine`：空内容画占位符（`theme::text_dim()`）；IME marked 区间加 `UnderlineStyle`（1.5px 实线）；有选区画 `rgba(0x7C9CFF44)` 选区块；无选区画 2px accent 光标（仅聚焦时）。`paint` 注册鼠标按下/拖动/松开做选区、`window.handle_input(&focus_handle, ElementInputHandler::new(bounds, launcher), cx)`，绘制选区/文字/光标，并把 `ShapedLine`/`Bounds` 写回 `last_layout`/`last_bounds`（592-603）。
- 鼠标选字：`begin_selection`（6154-6166）左键按下设 `is_selecting`、`request_virtual_keyboard`、按 Shift 扩展否则定位；`update_selection`（6168-6173）拖动扩展；`end_selection`（6175-6177）复位。`index_for_mouse_position`（1872-1886）按 `last_layout` 的 `closest_index_for_x` 定位。
- 输入处理（`impl EntityInputHandler` 5530-5812）：UTF-16 ↔ UTF-8 互转；`replace_text_in_range` 替换选区/IME 区间、换行/回车替换为空格、移动 caret、`refresh_after_edit`；`replace_and_mark_text_in_range` 记录 IME 组合区间并调用 `refresh_after_edit`；`marked_text_range`/`unmark_text`/`text_for_range`/`selected_text_range`/`set_selected_text_range`/`text_length_utf16`/`bounds_for_range`/`character_index_for_point`。按扩展/设置态分别路由（扩展转发、设置搜索框、主输入）。
- 清除按钮 `clear_query`（1960-1976）：清空 content/选区/IME/关闭扩展/清 suppressed/notice/cursor、通知输入变更、请求聚焦、重算。

#### 4.2.3 搜索框（扩展激活态，`render_search` 4574-4648）

- 不再画文本输入框；左侧 `#extension-tab` 圆角 10 的 chip：`icon_tile(icon, accent, 22, 6, 12)` + 扩展名（13.5 semibold）+ keyword（11.5 dim）+ `#extension-close`（22×22，点 X 走 `close_extension_by_user`）。
- 右侧：`kbd("Esc")` + “返回搜索”（11px dim）+ 齿轮。整条顶部区域 pt 12 / px 12 / pb 8。
- 该状态下 `render_body` 走扩展容器（见 4.2.8）。

#### 4.2.4 结果列表与选中/滚动（`render_body` 4989-5148）

- 仅当 `content.trim()` 非空且 `results` 非空。容器 `#results-scroll`：纵向、gap 2、`overflow_y_scroll`、`track_scroll(&scroll_handle)`、px 10 / pb 10。
- 行（每项）：高 **54**、圆角 8、px 10、gap 12、`cursor_pointer`、边框 1；选中：`selected_row_gradient()`（95°，`0x2C3450FF`→`0x1D2335FF`）+ `tint(ACCENT,0x50)` 边框 + 左侧 3×22 的 accent 渐变竖条（5032-5054）+ 右侧 `icons/enter.svg` 15px；未选中透明边框、hover `white(0x07)`。
- 内容：真实图标（`app_icons.get(item)`，36px 圆角 6）否则 `icon_tile(icon, accent, 36, 6, 15)`；标题 14.5 semibold 截断；副标题 11.5 muted 截断；分类 chip 高 20 / px 8 / 圆角 4 / 10.5px：`Category::label()` 文本（应用/扩展/工具/设置/命令/计算），计算器 chip 用 `tint(accent,0x22)` + accent 文字，其余 `white(0x07)` + dim 字。
- 交互：hover 即更新 `cursor`（5055-5060，仅 `active_extension.is_none()`）；左键：若主界面（非扩展非设置）关菜单后 `activate_index`（5061-5066）；右键：`supports_context_menu` 才开菜单，否则关菜单；开时先 `cursor=index`（5067-5086）。
- 滚动：`on_up/on_down` 改 `cursor` 后 `scroll_handle.scroll_to_item(cursor)`；`recompute` 后滚到 0。
- **分类筛选/Tab：不存在**。只有上面的只读 chip。

#### 4.2.5 计算器 inline 结果（`recompute` 698-711）

- 每次 `recompute` 先 `kite_core::calc::evaluate(&query)`；`Some(value)` 时在候选最前插入一条：
  - `id = "calc:inline"`、`title = "= {value}"`、`subtitle = "{query}  ·  回车复制结果"`、`Category::Calculator`、`icon = "="`、`accent = ACCENT_CYAN (0x22D3EE)`、`Action::CopyText(value)`、无别名/关键字。
- 之后才 `rank(&all_items, &query, &usage)`，合并后 `truncate(MAX_RESULTS=80)` → 所以计算器行占 1 个名额；`cursor` 超界夹到 `len-1`；滚到 0。
- 回车（`activate_item` 2447-2452）：写剪贴板、`usage.record`、`notice = "已复制计算结果：{text}"`，**不隐藏窗口**（留在原地）；右键不会出菜单（Calculator 不可收藏且 action 非 Launch/Spawn）。

#### 4.2.6 空查询主界面网格（`render_home` 4723-4914）

- 进入条件：`content.trim().is_empty()` 且未打开设置、无激活扩展（`render_body` 4943-4945；`is_home_mode` 744-746）。数据 `reload_home`（727-734）：`kite_core::home::home_items(&all_items, &settings.favorites, &usage)` 取前 `home_limit` 条；`home_total` = 全部可用数。
- `home_items` 排序（`kite-core/src/home.rs`）：① `favorites` 按保存顺序（去重、跳过失效 id）；② 其余按使用次数降序 → 最近使用时间降序 → 索引原顺序；未使用过的按默认顺序排在最后。
- 无限滚动：渲染前若 `results.len() < home_total` 且 `max_offset().y > 0` 且 `max_offset().y + offset().y <= 140` → `load_more_home()`（`home_limit += 48`，保留滚动位置；4724-4733、736-742）。`recompute` 在空查询时把 `home_limit` 重置为 48（690）。
- 网格：容器 `#home-scroll` 横向 wrap、居中、gap 8、`overflow_y_scroll`、px 12 / pb 10；每 cell 宽 **112**、pt 10 / pb 9 / px 4、圆角 10、纵向居中 gap 7；列数 `cols = floor((viewport_w - 24 + 8) / (112 + 8)).max(1)`（4773-4775，780 宽 → **6** 列），存 `grid_cols`。
- cell 内容：仅图标 + 名称。图标：真实图标 44px 圆角 9 或 `icon_tile(icon, accent, 44, 9, 18)`；名称 12px medium、居中、截断。选中：`selected_row_gradient()` + `tint(ACCENT,0x50)` 边框；否则透明边框、hover `white(0x07)`。**不显示副标题/分类**。
- 交互：
  - hover → `cursor = index`（4816-4821，仅主界面）；
  - 左键 → 若非扩展非设置且查询为空：关菜单、`activate_index`（4822-4827）；
  - 右键 → 与结果列表同样的 `supports_context_menu` 门控；开菜单前 `cursor=index`（4859-4878）；
  - 收藏 cell（`settings.favorites` 中 id 命中，`favorite_position`）额外挂 GPUI 拖拽：`on_drag(FavoriteDrag{from: fav_pos, title, icon, accent, image})` → 生成 `FavoriteDragPreview`；`drag_over` 给目标 cell accent 底/边（`from == fav_pos` 时不亮）；`on_drop` → `move_favorite(from, fav_pos)`（4828-4858）。**非收藏项不可拖**；拖拽只在首页且仅收藏之间重排。
  - 方向键：`Up` = `cursor.saturating_sub(grid_cols)`；`Down` = `min(cursor+grid_cols, len-1)`；`Left` = `cursor-1`（若不是 0）；`Right` = `cursor+1`（若未到末尾）；都 `scroll_to_item`（2578-2640、2730-2778 的 home 分支）。
- 首页空态（4735-4771）：52px 圆角图标块（apps.svg）+ “主界面还是空的” + “在搜索结果中右键收藏，或使用过的应用和工具，都会出现在这里”。

#### 4.2.7 空结果态（`render_body` 4947-4987）

- 仅当查询非空且 `results` 空。居中：44px 搜索图标块 + 标题 + 提示。
  - 正常：标题 `没有找到「{query}」`；提示 `试试应用名、拼音首字母，或输入 mon / timer 后按回车打开扩展`。
  - `query.is_empty()` 分支（`这里空空如也` / `输入其它关键字试试`）在 `content.trim().is_empty()` 已走首页后实际不可达，属防御分支。

#### 4.2.8 扩展视图容器（`render_body` 4917-4941）

- 若有 `active_extension`：容器 `flex_1`/px 12/pb 10；先放 `ExtensionInputElement`（`input_element.rs:309-396`，高 1px 的隐形元素：强制聚焦、注册鼠标转发、`window.handle_input` 注册 `ElementInputHandler`，使字符/IME/按键转发到扩展；`INPUT_*` tag 见 5.2 与附录 A.6）；下面是有边框圆角 8 的面板（`white(0x0C)` 边框、`panel_background()` 渐变），里面直接 `child(view)`（`Entity<HostView>`，由旧 SDK 渲染 `AnyElement`）。
- 扩展容器不滚；`scroll_handle` 仍归列表/网格。`open_extension` 把 `size_dirty=true` 拉到 684；关闭后回 514。

#### 4.2.9 `Ctrl+D` 分离窗口（`on_detach` 2378-2432 + `detached.rs`）

- 触发：`on_detach` 仅在 `!settings_open` 且 `active_extension` 存在时生效（否则静默）。
- 取走 `active_extension`，`DetachedMeta{name, icon, accent, keyword}`；`detached_bounds`（2364-2376）：目标 920×680，取主显示器 `visible_bounds()`，宽 `min(920, max(visible.w-48, 480))`、高 `min(680, max(visible.h-64, 360))`，水平居中、垂直 `max(24)`；无显示器时 `(320,120)` 920×680。
- `WindowOptions`：`Windowed(bounds)`、透明标题栏（`TitlebarOptions{title=扩展名, appears_transparent:true}`）、`WindowKind::PopUp`、focus/show、可缩放/最小化/移动、透明背景、**最小 460×340**（2395-2411）。
- 在 `open_window` 里创建 `DetachedExtension::new(cx, view, meta, slot, mouse)`；`DetachedExtension::new`（detached.rs:42-78）把 HostView 的 `on_close` 改为“移除该窗口”（不再回到搜索）；`on_detach` 随后 `close_extension_state(false)` 并 `hide(launcher)`。
- `DetachedExtension`（detached.rs:29-305）：首帧 `hitkit::prepare_window(window, true)`（普通应用窗口：`WS_EX_APPWINDOW`、非 toolwindow、非 topmost）；顶栏高 44：`#detached-drag` 全条 caption 拖动区、`icon_tile` 24、名称 13.5 semibold、keyword chip、置顶时“已顶置”徽标、`#detached-pin`、`#detached-min`（`window.minimize_window`）、`#detached-close`（`window.remove_window`）；Esc（`Dismiss`）→ `remove_window`；pin → `hitkit::set_topmost`；内容区：若有 `mouse` 则挂 `ExtensionMouseElement`（零高，转发鼠标到 DLL），再是圆角边框面板托 `HostView`（283-301）。
- 旧版注意：分离窗口**收不到**新的扩展输入（没有 `ExtensionInputElement`，键盘不转发）；`HostView` 被 move 到新实体后，原扩展视图不再在主窗口。此行为在新 CPUI 插件模型中由宿主统一输入，应重新设计（见 §6）。

#### 4.2.10 设置页框架（`render_settings` 2967-2990、`render_settings_header` 4428-4571、`render_settings_footer` 4326-4391）

- `render_settings` 按 `settings_tab` 分派 `General` / `Extensions` / `Market`，每页内容包在 `#settings-scroll`（纵向、`overflow_y_scroll`、`track_scroll(&settings_scroll)`）。
- 标题栏高 66（pt 12 / px 24 / pb 8），gap 10：标题“设置”16px semibold → 三个标签（高 28 / px 12 / 圆角 7 / 12.5 semibold；激活 accent 底 `0x26` + 边 `0x50` + accent 字；否则 `white(0x06)`/`white(0x0E)`/muted）：**“通用”**、**“扩展管理 {extension_count}”**、**“扩展商店”**；spacer；`pinned` 时“已顶置”徽标；`#settings-pin`、`#settings-min`、`#settings-close`（各 28×28；close 调 `hide`，min 调 `window.minimize_window`）。
- 页脚高 36：左侧 `kbd("Esc")` + “取消录制”（录制中）或“返回搜索”；右侧：状态 + “重启 Kite”按钮（`#settings-restart`，`restart_hint` 时 accent 高亮）。
- 状态区（4327-4343）：有 `notice` → 状态点（错误=WARN 否则 SUCCESS）+ 文案；`is_error = notice.contains("失败") || contains("无法") || contains("错误")`；无 notice → 暗色“更改会自动保存”。注意：这里**不含**“取消/不支持”（toast 的错误判定才含）。
- 重置按钮点击 `restart_launcher`；重启失败 `restart_hint=true` + `notice="重启失败：{error}"`。
- 设置页打开时的键盘：`Esc` → `close_settings`（回到搜索）；标题栏关闭按钮 → `hide`（隐藏整窗）；`Enter/Up/Down/Left/Right/Home/End/Delete/Ctrl+A/C/X` 全部直接忽略；`Backspace`/`Paste`/文本输入路由到当前聚焦的设置搜索框（若该标签有焦点）。“修改/取消/安装/卸载/刷新/标签”等按钮只能鼠标点击。

#### 4.2.11 设置 → 通用（`render_settings_general` 3120-3305）

- 顶部小节标题“常规”；随后依次：
  1. **开机自动启动**（`setting_toggle_row` 58 高，图标 `icons/power.svg` WARN 色）：标题“开机自动启动”，副标题“登录 Windows 后自动在托盘运行 Kite，不弹出窗口”，右侧 38×22 开关；点击行即 `toggle_setting(Autostart)`（2895-2965、3127-3136）。
  2. **全局呼出热键**（58 高，`icons/keyboard.svg` ACCENT_CYAN）：标题“全局呼出热键”，副标题常态“在任意应用中呼出或隐藏 Kite”、录制中“请按下新的快捷键（Esc 取消）”；右侧 `Hotkey::display_parts()` 的 kbd 胶囊 + “修改”按钮；状态文字：“录制中…”（青色）/“注册失败：{error}”（WARN）/“已注册”（SUCCESS）（3138-3270）。录制中按钮换成“请按下新快捷键…”徽标 + “取消”（3179-3195）。
  3. 可选托盘警告条（`tray_error`）：`tint(WARN,0x14)` 底、`tint(WARN,0x40)` 边、“托盘图标不可用：{error}”（3272-3289）。
  4. 小节标题“关于” + `about_row`（见 4.2.12）。
- 布局：padding px 20 / pb 12，gap 8（3291-3304）。

#### 4.2.12 关于 / 更新行（`about_row` 2992-3116）

- 左侧 34px accent 渐变圆角块内 `icons/kite.svg`；标题“Kite”13.5 semibold；版本行 `v{env!("CARGO_PKG_VERSION")} · SDK v{kite_sdk::SDK_VERSION}`（基线：`v0.3.8 · SDK v0.1.0`，3103）；状态行；说明行 **`"Rust · GPUI · 原生渲染，无 WebView · 设置保存于 %APPDATA%\\Kite\\settings.json"`**（3111，迁移后需改成 CPUI 表述）；右侧按钮。
- 状态优先级（3003-3029）：
  1. `installing` → “安装程序已启动，Kite 即将重启…”（ACCENT_CYAN）；
  2. 有 `available`：`downloading` → `正在下载 {asset_name}（{:.1} MB）…`（muted，size/1_048_576）；否则 `发现新版本 {tag}（当前 v{version}）`（ACCENT）；
  3. `checking` → “正在检查更新…”（muted）；
  4. `error` → `检查失败：{error}`（WARN）；
  5. `checked` → “已是最新版本”（SUCCESS）；
  6. 否则 → “启动时自动检查更新”（muted）。
- 按钮（3031-3056）：有 `available` 且非 downloading/installing → 主按钮 `下载并安装 v{version}`；有 `available` 但 busy → 禁用主按钮 `下载中…`/`安装中…`；无 `available` → 次按钮 `检查中…`/`检查更新`（checking 时禁用）。

#### 4.2.13 设置 → 扩展管理（`render_settings_installed` 3641-3754）

- 顶部 `settings_search_box(Installed, "搜索已安装的扩展（名称、关键字、作者）")`（见 4.2.15）。
- 标题行：左“扩展管理” + 提示“将扩展的 .zip 安装包或 .dll 文件拖入窗口即可安装”；右计数：无过滤 `已安装 {n} 个扩展`，有过滤 `匹配 {matched} / {n} 个扩展`（3700-3704）。
- 过滤（`extension_matches_query` 3542-3568）：`needle = query.trim().to_lowercase()`；命中 id/name/author/description + 每个 command 的 keyword/title/keywords（全部小写后 contains）；`needle` 空时全部显示。
- 行（`render_extension_row` 3309-3538，仅渲染命中项）：
  - 左侧 34px 图标砖（首个 command 的非空 icon，否则 descriptor.icon；accent 同理，0 回退 descriptor.accent）；
  - 标题行：名称 13.5 semibold + meta 10.5 dim：`v{version} · {author} · 用户安装`（user_installed）或 `v{version} · {author}`；
  - 描述 11.5 muted；keyword chips（每个 command 的 `command.keyword`，kbd 样式）；
  - 右侧：开关（38×22/knob16，启用=accent，否则 `white(0x16)`；点击 `toggle_extension(id)`）；版本控件；`user_installed` 才显示“卸载”按钮（trash.svg + 文本，hover 变 DANGER）。
  - 版本控件（3363-3423）：若 `file_pending_replace(file_name)` → `重启生效` 按钮（rotate.svg，点击 `restart_launcher`）；否则若 `update_available`（`source_repo_for_file` 找到 repo 且 `latest_version` 是 `Ready` 且 `update::is_newer(latest, installed_version)`）→ `busy_update` 时显示“更新中…”否则 `更新到 v{latest}` 按钮（点击 `install_repo(repo)`）。
  - 禁用行整体 `opacity(0.6)`（3437）。
- 加载错误：每个 `extension_errors` 一条 WARN 色红条（3657-3673，不参与过滤）。
- 空态：`extension_count == 0 && rows.is_empty()` → “未发现扩展。到「扩展商店」安装，或将扩展的 .zip / .dll 文件拖入窗口安装。”；否则 `matched == 0 && !needle.is_empty()` → `没有找到与“{query.trim()}”匹配的已安装扩展`（3674-3698）。
- 禁用对**全部**已加载扩展可用；**卸载按钮只在 `user_installed`（位于 `%APPDATA%\Kite\extensions`）时显示**，随 exe 分发的内置扩展没有卸载入口。

#### 4.2.14 设置 → 扩展商店（`render_settings_market` 3758-4324）

- 顶部（3759-3773）：先做无限滚动触发——`loaded && has_more && !loading && !loading_more && error.is_none() && max_y > 0 && max_y + offset_y <= 180` → `load_more_market()`。
- 标题行（3879-3915）：左“扩展商店 · GitHub topic: kite-ext”+（可选）计数：`已加载 {repos.len()} / 共 {total} 个仓库`（has_more）或 `共 {total} 个仓库`；右：`复制开发提示词` 按钮（clipboard.svg，点击 `copy_guide_prompt`）、排序 chips `Star 最多` / `最近更新`、`刷新`（loading 时“搜索中…”，点击忽略 loading 再 `refresh_market`）。
- 搜索框（placeholder `搜索扩展（名称、描述、作者）`）在标题下方。
- 列表态（3917-4008）：
  - `repos` 为空 + loading → “正在从 GitHub 搜索 kite-ext 主题的扩展仓库…”（灰条）；
  - 空 + error → WARN 红条显示 error；
  - 空 + loaded → 灰条空态：查询空时“暂未找到包含 kite-ext 主题的仓库”，否则 `没有找到与“{query.trim()}”匹配的扩展仓库`；并附 `#market-skill-empty` 按钮“没有找到想要的扩展？复制开发指引提示词，粘贴给任意 AI Agent 帮你开发扩展”。
- 仓库行（4009-4202）：
  - 左 34px accent tint 圆角块 + `icons/globe.svg`；
  - 标题：`repo.full_name` 13 semibold +（有 latest 时）`v{latest}` 小徽标 + `★ {stargazers_count}`（WARN 10.5px）；描述 11.5 muted 截断，空则“（该仓库没有填写简介）”；
  - 安装状态：`installed = installed_version_for_file(expected_dll_name(repo)).is_some()`；`update_available = is_newer(latest, installed)`（仅两者都有值）；`pending_restart = installed && file_pending_replace(expected_dll)`；`busy = market.busy_repo == repo.full_name`；`any_busy = busy_repo.is_some()`；
  - 按钮：busy → 非交互 `安装中…`/`更新中…`（按 installed）；pending_restart → `重启生效`（accent 按钮，点击 restart）；否则 `更新`（可更新）/`重新安装`（已安装）/`安装`；`any_busy` 时其余安装按钮 `opacity(0.5)`；
  - 已安装文字：`待重启生效`（ACCENT）/ `可更新 v{latest}`（WARN）/ `已安装`（SUCCESS），未安装不显示（4117-4128、4190-4198）。
- 分页 footer（4205-4311，仅 repos 非空）：`loading_more` → “正在加载更多…”；`error` → WARN 条 + “重试”按钮（`load_more_market`）；`has_more` → 居中“加载更多”按钮；`loaded` → “已加载全部结果”。
- 请求语义（`start_market_search` 1199-1254、`load_more_market` 1411-1466）：`market_generation` 递增；新搜索时清空 repos/page/total/has_more、`loading=true`；查询输入 debounce **420ms**（`set_settings_query` 1388），排序切换/刷新立即（0ms）；旧代际响应直接丢弃；加载更多要求 `!loading && !loading_more && has_more && page>0`，追加时按 `full_name` 大小写不敏感去重；`page = next_page`，更新 total/has_more；成功后 `adopt_market_sources` + `ensure_market_versions`。
- 网络/加载更多错误在列表空时显示为整条红条，非空时显示在 footer。

#### 4.2.15 设置搜索框（`settings_search_box` 3571-3637 + `SettingsSearchElement` 612-746）

- 外框 34 高、圆角 8、`white(0x08)`、px 10、gap 8；聚焦时边 `tint(ACCENT,0x55)` 否则 `white(0x10)`；左 search.svg 14px；文本区 flex-1；清除按钮（非空时出现，20×20，hover `white(0x18)`，clear.svg 10px，点击 `set_settings_query(field, "")`）；整框可点击 → `focus_settings_search(field)`（切到该框接收键入）。
- `SettingsSearchElement`：高 18；`prepaint` 取 `settings_query(field)`、`settings_search_focused(field)`；placeholder 用 `theme::text_dim()`，已输入用 `theme::text()`；用 `window.text_system().shape_line(..., px(12.5), ...)`；聚焦时在**末尾**画 1.5×14 accent 光标；`paint` 注册点击聚焦、`handle_input`、把 bounds 存回 `installed_last_bounds`/`market_last_bounds`（IME 候选用），绘制文本。
- 编辑语义：只有末尾插入/删除/IME，无选区/鼠标定位/快捷复制；`replace_settings_query`（1342-1378）把 `\n\r\t` 变空格，替换 IME 组合区间或追加，**最长 60 字符**（`chars().take(60)`）；`set_settings_query` 改变时滚到顶部；商店查询触发 420ms 防抖搜索。
- 焦点事实：`active_settings_field`（1269-1278）只在 `settings_open` 且当前标签对应焦点标志为 true 时返回 Some；切标签时（`set_settings_tab` 1478-1479）进入扩展管理自动聚焦已安装搜索框、进入商店自动聚焦商店搜索框；打开设置时两者都 false（2083-2084）。
- Backspace（2673-2691）：若有 IME marked 区间则删除该区间；否则 `pop()` 最后一个字符。Paste（2842-2848）：读剪贴板文本走 `replace_settings_query(..., false)`（追加/替换 marked，清洗并截 60）。`text_for_range` 等在设置态只暴露当前聚焦框全文长度；`selected_text_range` 返回末尾空选区；`marked_text_range` 在聚焦框按 UTF-16 换回；`character_index_for_point` 设置态返回 None。

#### 4.2.16 右键菜单（`render_context_menu` 5229-5364）

- 前置：`self.context_menu?` 且 `results.get(index)` 存在且 `supports_context_menu(item)` 为真，否则 None。
- 尺寸与定位：`menu_w = 188`；`menu_h = 10 + rows*32 + (rows-1)*2`；`x = min(pos.x, viewport.w - 188 - 8).max(8)`，`y = min(pos.y, viewport.h - menu_h - 8).max(8)`。
- 外观：`#context-menu` 绝对定位、`occlude`、宽 188、px 5 / py 5、圆角 8、`panel_background()`、边框 `white(0x1E)`、纵向 gap 2。
- 菜单项（按顺序）：
  1. `can_favorite_item`（`item.category != Category::Calculator`）→ `#ctx-favorite` / `#ctx-unfavorite`，标签 **“收藏”** / **“取消收藏”**，图标 `icons/star.svg`（已收藏用 accent 色，否则 muted），左键 `on_mouse_down` + `stop_propagation` → `run_context_action(ToggleFavorite)`；
  2. `can_reveal = matches!(action, LaunchShortcut(_) | Spawn{..})` → `#ctx-reveal` **“打开文件位置”**，`icons/folder.svg` → `Reveal`；
  3. `can_admin = can_reveal` → `#ctx-admin` **“以管理员身份启动”**，`icons/shield.svg` → `RunAsAdmin`。
- 每项高 32、px 8、gap 9、圆角 5、12.5px、hover `white(0x10)`。
- 关闭：全窗 `#ctx-backdrop` 左/右键 → 清空；`on_up`/`on_down`/`on_activate`/`on_backspace` 若菜单开着则**只关菜单并返回**；`on_dismiss` 同理；`run_context_action` 先 `take()` 菜单。`on_delete`/`on_left`/`on_right` 等不专门处理菜单。
- 右击**不支持**的项（例如计算器行：`Calculator` 不可收藏且 action 非 Launch/Spawn）会清空已有菜单。判定规则：`supports_context_menu = action 是 LaunchShortcut|Spawn || can_favorite_item`（122-128）。因此 `OpenSettings` / `Hide` / `OpenExtension` 虽然不能 reveal/admin，但可收藏 → 菜单只显示“收藏/取消收藏”；`OpenUri`（设置页、`.msc` 工具）与 `LaunchAppId`（UWP）不可 reveal/admin。

#### 4.2.17 启动中提示（脉动，`render_launching_toast` 5369-5412）

- 仅 `render_toast`（且非设置页、无右键菜单）时，若 `launching` 有值 → 显示 `#kite-launching`：绝对定位 `bottom 10 / right 12`、高 28、px 10、圆角 6、底 `rgb(0x151B2B)`、边 `white(0x1C)`、gap 8。
- 左侧 3 个 5px 圆点，`with_animation("kite-launching-dots", Animation::new(900ms).repeat(), ...)`：每点相位 `(delta + index/6.0) % 1.0`，亮度 `0.25 + 0.75 * (0.5 - 0.5*cos(phase*TAU))`；右侧 11.5px 文本 = `launching`（如 `正在启动 终端`）。
- CPUI 下用帧相位/时间 + `App::update` + `waker` 定时重绘复刻，不能静态化。

#### 4.2.18 notice toast（`render_toast` 5414-5455）

- 若 `settings_open` → None。否则按优先级：
  1. `launching` 有值 → 上节的启动中 toast；
  2. `notice` 有值 → 文本=notice；`is_error = 含 "失败" | "无法" | "错误" | "取消" | "不支持"`；
  3. `extension_errors` 非空 → `"{n} 个扩展加载失败，可在设置中查看"`，error=true；
  4. `hotkey_error` 有值 → 该错误文本，error=true；
  5. 否则 None。
- 外观：`#kite-toast` 同 bottom 10/right 12、高 28、px 10、圆角 6、底 `0x151B2B`、边 `white(0x1C)`、gap 6：5px 状态点 + 11.5px 文本（error=WARN 否则 SUCCESS）。
- `notice` 生命周期：多数操作后设置；`refresh_after_edit`/`clear_query`/`open_settings`/`close_settings`/`show`/`hide`/`reset_session` 等会清空；不会自动定时消失。
- 设置页里 notice 改在 footer 展示（4.2.10），因此 toast 不在设置页重复。

#### 4.2.19 拖入安装提示（`render` 5915-5984）

- `#ext-drop-overlay` 始终是最后一层、全窗、圆角 12、默认透明不拦截点击；`when(cx.active_drag_is::<ExternalPaths>())` 时：边框 `tint(ACCENT,0xA0)`、底 `tint(ACCENT,0x22)`、居中一张卡片（圆角 14、底 `0x151B2B`、边 `white(0x22)`、px 28 / py 20）：44px accent tint 圆角块内 `icons/archive.svg`（22px）+ “松开以安装扩展”（14 semibold）+ “支持 .zip 安装包或 .dll 扩展文件”（11.5 muted）。
- `on_drop::<ExternalPaths>` → `install_local_paths(paths.paths().to_vec())`（1105-1163）。安装流程/文案见附录 A.6/A.7，测试注入见 A.10。**主窗口与设置页共用同一 overlay**，所以设置页也支持拖入。
- 测试模式用 `PlatformInput::FileDrop` 注入 Entered/Pending/Submit（597-678）；CPUI 下改 Win32 `DragAcceptFiles` + 子类化 `WM_DROPFILES`，或按 prompt 退路为设置页“安装本地扩展”入口，并记录决策。

#### 4.2.20 收藏拖拽预览（`FavoriteDragPreview::render` 5814-5845）

- 112 宽 cell 同款：图标 44 / 圆角 9（真实图或 icon_tile）、标题 12 medium 居中截断；`panel_background()`、边框 `tint(ACCENT,0x70)`、`opacity(0.9)`。由 `on_drag` 创建，GPUI 负责跟随光标；`drag_over` 时给目标 cell 高亮（`tint(ACCENT,0x22)` 底 + `tint(ACCENT,0x90)` 边），drop 时 `move_favorite`。

#### 4.2.21 视觉/尺寸小抄（供 CPUI 复刻）

- 字体：根 `"Microsoft YaHei UI"` 14px；kbd 胶囊用 `"Segoe UI"` 10px medium、高 20 / px 6 / 圆角 4 / `white(0x0A)` 底、`white(0x12)` 边、muted 字。
- 卡片/面板/圆角/间距见各区块；选中行渐变 95°（`0x2C3450FF`→`0x1D2335FF`），accent 渐变 125°（`0x8B7CFF`→`0x22D3EE`），卡片渐变 155°（`0x1B2135`→`0x0B0E17`），面板 160°（`0x121725`→`0x0A0D15`）。
- 图标砖 `icon_tile`（6058-6085）：`size × size`、圆角 radius、底 `tint(accent,0x26)`、边 `tint(accent,0x40)`；`icon` 以 `"icons/"` 开头则用嵌入 SVG（尺寸 = size×0.56，颜色 accent），否则显示单字符 glyph（`font_size`，semibold，accent）。

### 4.3 键盘/编辑行为总览（旧版，供 §6 重写对照）

| 按键 | 主面板（非扩展/非设置） | 扩展激活 | 设置页 | 右键菜单打开时 |
| --- | --- | --- | --- | --- |
| `↑` / `↓` | 首页：`cursor ± grid_cols`（夹到 0/len-1，不循环）；结果：循环（0↔len-1）；都滚动到项 | 转发 `INPUT_UP` / `INPUT_DOWN` | 忽略 | 关菜单 |
| `←` / `→` | 首页：`cursor ±1`（不循环）；结果：移动文本 caret | 转发 `INPUT_LEFT` / `INPUT_RIGHT` | 忽略 | 不处理（菜单保留） |
| `Shift+←/→` | 文本选区扩展 | 转发 `INPUT_SELECT_LEFT/RIGHT` | 忽略 | 不处理 |
| `Home` / `End` | 文本 caret 到首/尾 | 转发 `INPUT_HOME/END` | 忽略 | 不处理 |
| `Ctrl+A` | 全选搜索文本 | 转发 `INPUT_SELECT_ALL` | 忽略 | 不处理 |
| `Ctrl+C` / `Ctrl+X` | 复制选区 / 复制并删除选区 | 转发 `INPUT_COPY/CUT` | 忽略 | 不处理 |
| `Ctrl+V` | 读剪贴板，`\n\r`→空格，替换选区 | 转发 `INPUT_PASTE` | 当前搜索框：追加/替换 IME 区间，清洗，截 60 | 不处理 |
| `Backspace` | 空选区时先选前一个字符再删；到首响铃 | 转发 `INPUT_BACKSPACE` | 当前搜索框：删 IME 区间或末字符 | 关菜单 |
| `Delete` | 空选区时先选后一个字符再删；到尾响铃 | 转发 `INPUT_DELETE` | 忽略 | 不处理 |
| `Enter` | `activate_index(cursor)` | 转发 `INPUT_ENTER` | 忽略 | 关菜单 |
| `Esc` | 关菜单（若有）→ 关设置 → 关扩展（保留查询）→ `hide` | 关扩展、保留触发词、回搜索 | 关设置回搜索（`close_settings`） | 关菜单（最优先） |
| `Ctrl+D` | `on_detach`（仅扩展激活且未开设置时分离；否则静默） | 同左 | 忽略（`on_detach` 早退） | 不处理 |
| `Tab` / `Shift+Tab` | **无绑定、无处理** | 无 | 无 | 无 |

- 输入编辑（普通搜索框）：`refresh_after_edit`（1932-1958）在每次文本/IME提交后：关菜单；若扩展激活且 trim 后不再等于 trigger 或 `trigger + 空格...` → 关扩展；清 notice；清 suppressed（文本变化时）；`cursor=0`；`recompute`。
- `on_delete`/`on_backspace` 的“空选区先扩选一个字符再删”是 GPUI 示例式行为（2700-2727）；CPUI 的 `TextInput` 未必同样，应确认或补齐。

---

## 5. 旧版文件依赖点（GPUI / `kite_sdk` / Win32）

> 数据来源：`git show main:crates/kite-launcher/src/*.rs`（`grep -n "use gpui\|gpui::\|use windows_sys"`）。行号为 main。`kite_sdk::gpui::*` 是旧 SDK 对补丁 GPUI 的 re-export（`kite-sdk/src/lib.rs:659`），API 即 GPUI 0.3.0；下表“GPUI API”按用途归类。

### 5.1 汇总表

| 文件 | 行数 | `use` / `gpui`/`kite_sdk` 行 | 该文件用到的 GPUI API（归类） | Win32 依赖点（`windows_sys`） |
| --- | --- | --- | --- | --- |
| `actions.rs` | 26 | `kite_sdk::gpui::actions` @3 | `actions!` 宏生成 17 个 action 类型 | 无 |
| `assets.rs` | 101 | `kite_sdk::gpui::{AssetSource, Result, SharedString}` @6 | `AssetSource` trait（`load`/`list`）、`Cow`/`include_bytes!` | 无 |
| `detached.rs` | 305 | `kite_sdk::gpui::{...}` @13-16；`kite_sdk::HostView` @17 | `App`/`Context`/`Entity`/`FocusHandle`/`Focusable`/`Render`/`IntoElement`/`AnyElement`/`Window`/`WindowControlArea::Drag`/`ClickEvent`/`div`/`svg`/`px`/`rgb`/`SharedString`/`FontWeight`/`prelude::*`；`window.defer/focus/minimize_window/remove_window`；`cx.listener`；`view.update`/`HostView::set_on_close` | 无直接 import；经 `hitkit`（`prepare_window(true)`、`set_topmost`） |
| `hitkit.rs` | 530 | `kite_sdk::gpui::Window` @5；`raw_window_handle::{HasWindowHandle, RawWindowHandle}` @6 | 仅 `Window`（`HasWindowHandle::window_handle` 取 HWND） | **有**（Foundation / Gdi / HiDpi / WindowsAndMessaging / Input::KeyboardAndMouse::ReleaseCapture；见 5.2） |
| `hotkey.rs` | 509 | 仅 `kite_sdk::gpui::Keystroke` @110（`from_keystroke`） | `Keystroke{key, modifiers{control,alt,shift,platform}}`（`from_keystroke` 用）；其余纯 Win32/逻辑 | **有**（Foundation / Threading / Input::KeyboardAndMouse / WindowsAndMessaging；测试另用 MSG/PM_REMOVE） |
| `icons.rs` | 538 | `kite_sdk::gpui::{Image, ImageFormat}` @8 | `Image{format:ImageFormat::Png, bytes, id}`（缓存为 `Arc<Image>`） | **有**（Gdi / core::GUID / Com / Shell / Shell::Common / WindowsAndMessaging） |
| `input_element.rs` | 747 | `kite_sdk::gpui::{...}` @11-17；`kite_sdk::{MODIFIER_*, MOUSE_*...}` @18-23；inline `kite_sdk::gpui::TextAlign` @574、741 | 自绘 `Element`（`request_layout/prepaint/paint`）、`ElementInputHandler`、`Hitbox`/`HitboxBehavior`、`PaintQuad`/`fill`、`ShapedLine`/`TextRun`/`UnderlineStyle`、`CursorStyle`、`DispatchPhase`、`Mouse*/ScrollEvent`/`ScrollDelta`、`Window::{handle_input,on_mouse_event,set_cursor_style,focus,insert_hitbox,paint_quad,defer}`、`Entity` | 无 |
| `launcher.rs` | 6178 | `kite_sdk::gpui::{...}` @21-25；`kite_sdk::HostView` @26；inline `kite_sdk::gpui::{Pixels,TextRun,Rgba,Div,AnyElement}` 等多处（92,256,263,290,294,300,1310,1872,2364,2977,2994,…） | 见 5.2 的详细清单（Entity/Context/Render/EntityInputHandler、Window、WindowOptions/TitlebarOptions、actions、div/img/svg、on_click/on_hover/on_mouse_down/on_drag/drag_over/on_drop/with_animation、ScrollHandle、Animation、ClipboardItem、Bounds/Point/Pixels、Keystroke、AnimationExt、Subscription/Task、PlatformInput/FileDropEvent/ExternalPaths、cx.spawn/spawn_in、intercept_keystrokes、observe_window_activation、open_window、primary_display、active_drag_is、write_to_clipboard/read_from_clipboard、listener、notify、quit） | 无直接 import；经 `hitkit`（prepare_window/hide/show/center/standalone/topmost/set_topmost） |
| `main.rs` | 240 | `kite_sdk::gpui::{...}` @27-30；inline `kite_sdk::gpui::AnyWindowHandle` @167；`gpui_platform::application()` @162 | `App`/`AppContext`、`KeyBinding`、`WindowOptions`/`TitlebarOptions`/`WindowBounds`/`WindowKind::PopUp`/`WindowBackgroundAppearance::Transparent`、`Bounds`/`point`/`px`/`size`、`cx.bind_keys`、`cx.open_window`、`cx.spawn`、`cx.activate`、`cx.primary_display`、`cx.quit` | **有**（Foundation/Threading：CreateMutexW、GetLastError、OpenProcess、WaitForSingleObject、CloseHandle） |
| `market.rs` | 690 | 无 | 无（纯 std + WinHTTP + serde） | **有**（仅 `http_get`，`#[cfg(windows)]`：Foundation::GetLastError、Networking::WinHttp::* @449-450） |
| `plugins.rs` | 409 | `kite_sdk::gpui::{App, Entity, Window}` @8；`kite_sdk::{ABI_VERSION, ExtensionDescriptor, HostView, abi_is_compatible}` @9 | `Entity<HostView>`、`HostView::open`、`App`/`Window`（仅函数签名/回调类型）、`ExtensionMouseFn` 等 | 无 |
| `settings.rs` | 212 | 无 | 无（serde + 注册表） | **有**（Registry 读写 + ERROR_FILE_NOT_FOUND；@110-112、148-152） |
| `theme.rs` | 95 | `kite_sdk::gpui::{Background, Hsla, Rgba, hsla, linear_color_stop, linear_gradient, rgb, rgba}` @5；`BoxShadow, px` @86 | `Rgba`/`Hsla`/`Background`、`linear_gradient`/`linear_color_stop`、`rgb`/`rgba`/`hsla`、`BoxShadow::new(...).blur_radius(px)`、`px` | 无 |
| `tray.rs` | 256 | 无 | 无（Win32 消息循环 + `hitkit::app_icon`） | **有**（Foundation / LibraryLoader / Shell / WindowsAndMessaging；见 5.2） |
| `update.rs` | 182 | 无 | 无（market + std::process + 单测） | 无 |
| `crates/kite-sdk/src/lib.rs`（参照） | 818 | `use gpui::prelude::*` @21；`use gpui::{...}` @22；`pub use gpui` @659；`gpui::...` @517/520/... | 旧 SDK 全部：`Entity`/`Context`/`Render`/`AnyElement`/`IntoElement`/`Window`/`App`/`ClipboardItem`/`WeakEntity`、`App::element_arena_handle`、`canvas`/`div`/`rgb`/`px`、事件常量与分发等 | 无 |

### 5.2 逐文件细节（含 Win32 符号）

**`hitkit.rs`（Win32 外框，530 行）**

- `use`：`kite_sdk::gpui::Window`（5）；`raw_window_handle::{HasWindowHandle, RawWindowHandle}`（6）；`windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM}`（10）；`Graphics::Gdi::{BI_RGB, BITMAPINFO, BITMAPINFOHEADER, ClientToScreen, CreateBitmap, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetMonitorInfoW, HGDIOBJ, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint, MonitorFromWindow, ScreenToClient}`（11-16）；`UI::HiDpi::GetDpiForWindow`（17）；`UI::WindowsAndMessaging::{CreateIconIndirect, DefWindowProcW, DestroyIcon, GetClientRect, GetCursorPos, GetWindowLongPtrW, GetWindowRect, GWL_EXSTYLE, GWL_STYLE, GWLP_WNDPROC, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, HWND_NOTOPMOST, HWND_TOPMOST, ICON_BIG, ICON_SMALL, ICONINFO, MINMAXINFO, SPI_SETWORKAREA, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOWNA, SendMessageW, SetWindowLongPtrW, SetWindowPos, ShowWindowAsync, WM_GETMINMAXINFO, WM_NCCALCSIZE, WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_SETICON, WM_SETTINGCHANGE, WNDPROC, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_MAXIMIZE, WS_THICKFRAME}`（18-28）；inline `UI::Input::KeyboardAndMouse::ReleaseCapture`（363）。
- 功能：`hwnd_of`（64-70，经 `HasWindowHandle` 取 raw HWND）；`prepare_window`（76-179）：子类化 `GWLP_WNDPROC`，`WS_THICKFRAME` + 零边距 `WM_NCCALCSIZE`、修正外框尺寸、`WM_SETTINGCHANGE` 让 GPUI 重测边框、设置 `WM_SETICON`、detached 时 `WS_EX_APPWINDOW`/非 topmost；`hide_window`（SW_HIDE）/`show_window`（SW_SHOWNA）；`center_on_cursor_monitor`（工作区居中，按 DPI 缩放期望高度）；`set_standalone_window`（toolwindow↔appwindow + topmost/non-topmost）；`set_topmost`；窗口过程：`WM_NCCALCSIZE`/`WM_NCHITTEST`（6px DPI 边缘 + 顶部 12/8px caption strip）/`WM_GETMINMAXINFO`（480×360 DPI 缩放）/`WM_NCLBUTTONDBLCLK`（标题栏双击当拖动）；`app_icon`（`include_bytes!` `assets/icon.png` → `image::load_from_memory_with_format(Png)` → `CreateDIBSection`/`CreateIconIndirect` HICON，缓存 `OnceLock`）；`destroy_app_icon` 未用。
- 迁移注意：`raw-window-handle` 要移除；CPUI 若暴露 HWND 则直接用，否则 `FindWindowW`；`WM_NCHITTEST`/`WM_GETMINMAXINFO`/`WM_NCCALCSIZE` 可作为必要的最小子类保留（prompt §4 Phase 2）。

**`hotkey.rs`（Win32 热键，509 行）**

- `use`：`windows_sys::Win32::Foundation::GetLastError`（14）；`System::Threading::GetCurrentThreadId`（15）；`UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey, UnregisterHotKey}`（16-18）；`UI::WindowsAndMessaging::{GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_HOTKEY, WM_QUIT}`（19-21）；测试 471：`{MSG, PM_REMOVE}`。
- GPUI 唯一依赖：`Hotkey::from_keystroke(&kite_sdk::gpui::Keystroke)`（110-131），使用 `keystroke.key` 与 `modifiers.{control,alt,shift,platform}`，并把 `!@#...` 等 Shift 符号映射回基础键（33-55）。`from_keystroke` 被 `on_hotkey_record_keystroke` 调用（`launcher.rs:2230`）。
- Win32 逻辑：`RegisterHotKey(NULL, HOTKEY_ID=0x4B49, mods|MOD_NOREPEAT, vk)` 在专用线程（先 `PeekMessageW(PM_NOREMOVE)` 建队列），`GetMessageW` 循环收到 `WM_HOTKEY` → `tx.send_blocking(())`，退出循环后 `UnregisterHotKey`；`stop_active` 用 `PostThreadMessageW(thread_id, WM_QUIT)` 并 join；`ENABLED` 为 false 时 `register` 只“停止旧线程”然后返回 Ok（测试模式）；错误码 1409 → “{display} 已被其他程序占用”，其它 → 无法注册/超时；`register` 线程就绪握手 2s。
- 解析/显示：`DEFAULT_HOTKEY="alt+space"`（27）；`parse`（76-106）支持 ctrl/control、alt、shift、win/windows/super/meta/cmd 别名，`normalize_key`（181-198）把 return/esc/del/ins/pgup/pgdown/prtsc/空格 归一；`vk_for_key`（229-280）覆盖 a-z、0-9、`-`/`=`/`[`/`]`/`\`/`;`/`'`/`,`/`.`/`/`、space/tab/enter/escape/backspace/delete/insert/home/end/pageup/pagedown/方向键/pause/printscreen/scrolllock/numlock/capslock/menu/f1-f24；`to_config` 固定顺序 ctrl→alt→shift→win→key；`display_parts` 用 `Ctrl/Alt/Shift/Win` 和 `display_key`（Space/Tab/Esc/Del/PgUp/↑↓←→/PrtSc/…）；`display` 用 `" + "` 连接。
- 测试：`parses_default_hotkey`、`canonicalizes_modifier_order`、`rejects_modifier_only_or_unknown_keys`、`maps_keys_to_virtual_codes`、`alias_keys_are_normalized`、ignored 的 `registers_replaces_and_unregisters`。

**`icons.rs`（真实应用图标，538 行）**

- `use`：`kite_sdk::gpui::{Image, ImageFormat}`（8）；`Graphics::Gdi::{BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDIBits, GetObjectW, HGDIOBJ}`（12-15）；`windows_sys::core::GUID`（16）；`System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree}`（17-19）；`UI::Shell::Common::ITEMIDLIST`（20）；`UI::Shell::{ExtractIconExW, SHGetFileInfoW, SHGetImageList, SHParseDisplayName, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_PIDL, SHGFI_SYSICONINDEX, SHIL_EXTRALARGE, SHIL_JUMBO}`（21-24）；`UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO, PrivateExtractIconsW}`（25-27）。
- 逻辑：`AppIcons::get` 只对 `Action::LaunchShortcut`（key `lnk:<path小写>`）与 `Action::LaunchAppId`（key `uwp:<appid小写>`）提取；其余返回 None（用 icon_tile）；命中缓存返回；未命中：`.lnk` → `resolve_shortcut`（手写 COM vtable：CLSID_ShellLink / IShellLinkW::GetPath/GetIconLocation / IPersistFile::Load）→ 目标/图标位置/索引 → `icon_png_from_file` / `shell_icon_png`（`SHGetFileInfoW` + `GetIconInfo` + `GetDIBits`，或 `SHGetImageList(SHIL_JUMBO/SHIL_EXTRALARGE)` 的 `IImageList::GetIcon`，或 `ExtractIconExW`/`PrivateExtractIconsW`）→ `hicon_to_png`（`GetDIBits` → RGBA → `image::imageops::resize` 到 64×64 Lanczos3 → PNG）；AppId → `SHParseDisplayName` 得 PIDL → `shell_system_index` → `hicon_from_image_list` → PNG；`expand_env` 处理 `%VAR%`。结果缓存为 `Arc<Image>`（PNG，id `0x4B49_5445_0000_0000 | next_id`）。
- 迁移：改输出 RGBA/Bitmap（CPUI），去掉 PNG 编码（或至少不再走 `ImageFormat`/`Image`）；`assets/icon.png` 的 HICON 解码仍用 `image`（或换 ico 资源）。

**`input_element.rs`（输入/IME，747 行）**

- 结构：`InputElement{launcher: Entity<Launcher>}`（26-28）；`ExtensionInputElement`（58-60）；`ExtensionMouseElement{mouse}`（235-237）；`SettingsSearchElement{launcher, field, placeholder}`（612-616）；`FORWARDING_MOUSE` 防重入（64）。
- `INPUT_*` 常量（36-51）：`TEXT=0, BACKSPACE=1, DELETE=2, LEFT=3, RIGHT=4, SELECT_LEFT=5, SELECT_RIGHT=6, UP=7, DOWN=8, HOME=9, END=10, SELECT_ALL=11, PASTE=12, COPY=13, CUT=14, ENTER=15`。
- 鼠标转发（74-227）：把 GPUI 的 `MouseMoveEvent/MouseDownEvent/MouseUpEvent/ScrollEvent` 映射为 `MouseEventPayload{kind, button, modifiers, click_count, flags, x, y, delta_x, delta_y}`；`window.defer` 在宿主 dispatch 之后调用 DLL 的 `mouse`（否则帧内监听器已被取走）；`ExtensionMouseElement` 给分离窗口用（零高、只挂 window mouse 监听）；`ExtensionInputElement` 1px 高，挂 mouse 转发 + 聚焦 + `handle_input`。
- `InputElement`（405-588）：如上 4.2.2；`paint` 里 `window.set_cursor_style(CursorStyle::IBeam, &hitbox)`、点击定位、`handle_input`、绘制选区/`line.paint(...)`/光标、回写缓存。
- `SettingsSearchElement`（612-746）：如上 4.2.15。
- 迁移：整个文件按 prompt 可删；IME/选区/快捷键能力由 CPUI `TextInput` 覆盖评估，缺口用 `ui.take_key`/窗口消息补。

**`launcher.rs`（6178 行）— GPUI API 详细清单**

- 导入（21-25）：`Animation, AnimationExt, AnyWindowHandle, App, Bounds, ClickEvent, Context, Entity, EntityInputHandler, ExternalPaths, FileDropEvent, FocusHandle, Focusable, FontWeight, Image, IntoElement, Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, Point, Render, ScrollHandle, SharedString, ShapedLine, StyleRefinement, Subscription, Task, TitlebarOptions, UTF16Selection, Window, WindowBackgroundAppearance, WindowBounds, WindowControlArea, WindowKind, WindowOptions, ClipboardItem, div, img, point, prelude::*, px, rgb, size, svg`；26 `use kite_sdk::HostView`。
- 组件/元素：`div()` builder（id/absolute/flex/flex_col/flex_1/flex_none/flex_wrap/items_*/justify_*/content_start/gap/px/py/pt/pb/pl/pr/p/size/w/h/w_full/min_w/min_h/rounded/rounded_full/border_1/border_color/bg/child/children/when/when_some/occlude/cursor_pointer/cursor_text/overflow_hidden/overflow_y_scroll/truncate/text_size/font_weight/font_family/text_color/line_height/text_center/text_dim/opacity/hover/active/relative/`）；`img(Arc<Image>)`；`svg().path(...).size(...).text_color(...)`；`rgb/rgba/px/point/size`；`kbd`/`hint`/`icon_tile`/`section_title`/`settings_button`/`setting_toggle_row`。
- 槽/滚动：`ScrollHandle::new/scroll_to_item/offset/max_offset`；`.track_scroll(&handle)`；`overflow_y_scroll`。
- 事件：`.on_click(cx.listener(...))`、`.on_hover(cx.listener(...))`、`.on_mouse_down(MouseButton::Right/Left, cx.listener(...))`、`.on_drag(FavoriteDrag, ...)`、`.drag_over::<FavoriteDrag>(...)`、`.on_drop::<FavoriteDrag>(...)`、`.on_drop::<ExternalPaths>(...)`、`.on_action(cx.listener(...))`（17 个）、`.on_hover`；`ClickEvent`/`MouseDownEvent`/`MouseMoveEvent`/`MouseUpEvent`；`cx.stop_propagation()`。
- 动画：`Animation::new(Duration::from_millis(900)).repeat()` + `.with_animation("kite-launching-dots", anim, |el, delta| ...)`（5371-5389）。
- 窗口/平台：`cx.primary_display()` + `display.visible_bounds()`（2367-2372、main.rs 170-182）；`cx.open_window(WindowOptions, ...)`（2415-2422，detached）；`window.window_handle()`；`window.viewport_size()`；`window.resize(size(...))`；`window.focus(&focus, cx)`；`window.defer(cx, ...)`；`window.activate_window()`；`window.minimize_window()`（4515）；`window.is_window_active()`（5872）；`window.text_style()`/`window.text_system().shape_line(...)`/`window.rem_size()`（262-274、5773）；`window.notify_text_input_changed`/`notify_text_selection_changed`；`window.play_system_bell()`；`window.request_virtual_keyboard()`；`window.dispatch_event(PlatformInput::FileDrop(FileDropEvent::Entered/Pending/Submit{...}), cx)`（623-663，测试注入）；`.window_control_area(WindowControlArea::Drag)`（5509）；`WindowOptions/TitlebarOptions/WindowKind::PopUp/WindowBounds::Windowed/WindowBackgroundAppearance::Transparent/AnyWindowHandle`（2395-2411、main.rs 184-200）。
- 异步/生命周期：`cx.spawn(async move |this, cx| ...)`、`cx.spawn_in(window, ...)`（2533）、`.detach()`、`cx.background_executor().timer(Duration)`、`async_channel::{unbounded, Sender, Receiver}`、`cx.update_root`（2537）、`handle.update(cx, |launcher, window, cx| ...)`、`handle.downcast::<Launcher>()`；`cx.intercept_keystrokes`（2161）；`cx.observe_window_activation`（5866）；`Subscription`、`Task<()>`。
- 剪贴板：`ClipboardItem::new_string`、`cx.write_to_clipboard`、`cx.read_from_clipboard`（2448、2573、2844、2854、2869、2884）。
- 输入/IME：`impl EntityInputHandler`（5530-5812）；`Keystroke`（2218-2262 录制）。`Focusable for Launcher`（5847-5851）；`Render for Launcher`（5853-6016）；`Render for FavoriteDragPreview`（5814-5845）。
- 拖放检测：`cx.active_drag_is::<ExternalPaths>()`（5920）；`ExternalPaths` 的 `paths()`（5932）。
- 其它：图标缓存 `AppIcons`（`Arc<Image>`）、`HostView`（`Entity<HostView>`）、`kite_sdk::SDK_VERSION`（3103）。
- 迁移：以上全部换成 CPUI 对应能力（见 §6.2/6.3）；尤其注意 `EntityInputHandler` 的 UTF-16 逻辑、`scroll_to_item`、`with_animation`、拖拽、`open_window` 五项最重。

**`main.rs`（240 行）**

- GPUI：`use kite_sdk::gpui::{App, AppContext, Bounds, KeyBinding, TitlebarOptions, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, point, px, size}`（27-30）；`gpui_platform::application().with_assets(Assets).run(...)`（162-164）；`kite_sdk::gpui::AnyWindowHandle`（167）；`cx.bind_keys([...])`（85-104）；`cx.primary_display()`（170）；`cx.open_window(options, ...)`（207）；`cx.spawn`（228）；`cx.activate(true)`（237）；`cx.quit`（231）；`window.window_handle()`（208）。
- Win32：43-44 `CreateMutexW` / `ERROR_ALREADY_EXISTS` / `GetLastError`；59-60 `OpenProcess` / `WaitForSingleObject` / `CloseHandle`。
- 迁移：改为 `cpui::run_in_background(...)`；键盘绑定表删除；单实例保留互斥 + 新事件唤醒；`--hidden/--tray/--wait-pid` 保留，新增 `--no-hotkey/--version` 等（prompt Phase 2）；`relaunch` 保留。

**`plugins.rs`（409 行）**

- GPUI：`App`（`open_extension_view` 参数、`HostView::open` 回调）、`Entity<HostView>`、`Window`（`ExtensionMouseFn` 类型）；`kite_sdk` 的 `ABI_VERSION/ExtensionDescriptor/HostView/abi_is_compatible`（9）。
- Win32：无（`libloading` 加载）。
- 迁移：整体重写为 `PluginHost`（见 §6、附录 A.6）。

**`detached.rs`（305 行）**

- 见 5.1；另外 `window.remove_window()` 在 `on_dismiss` 与 close 按钮；`window.minimize_window()`；`view.update(cx, |host,_| host.set_on_close(...))`（54-66）；`cx.listener`；`.when(...)`。
- Win32 间接：`hitkit::prepare_window(window,true)`（239）、`hitkit::set_topmost`（86）。

**`tray.rs`（256 行）**

- 无 GPUI；Win32：`Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM}`（9）；`System::LibraryLoader::GetModuleHandleW`（10）；`UI::Shell::{NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW}`（11-13）；`UI::WindowsAndMessaging::{AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetCursorPos, GetMessageW, GetWindowLongPtrW, IDI_APPLICATION, LoadIconW, MF_SEPARATOR, MF_STRING, MSG, PostMessageW, PostQuitMessage, RegisterClassExW, SetForegroundWindow, SetWindowLongPtrW, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSEXW}`（14-21）。
- 另用 `crate::hitkit::app_icon()`（137）；`TrayCommand` 走 `async_channel`（`try_send`，174）。
- 迁移：保留实现/对齐 Lumen `sys.rs::spawn_tray`；菜单三命令不变。

**`settings.rs`（212 行）**

- 无 GPUI。Win32：`autostart_registered`（109-144）`Registry::{HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, RegCloseKey, RegOpenKeyExW, RegQueryValueExW}`；`set_autostart`（147-212）`ERROR_FILE_NOT_FOUND` + `Registry::{HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW}`。
- 迁移：保留数据模型与注册表逻辑；`favorites`、`disabled_extensions`、`pending_delete`、`pending_replace`、`extension_sources` 字段格式必须向后兼容（serde 默认值）。

**`market.rs`（690 行）**

- 无 GPUI。Win32 仅在 `#[cfg(windows)] http_get`（446-561）：`WinHttpOpen/WinHttpSetTimeouts/WinHttpConnect/WinHttpOpenRequest/WinHttpSendRequest/WinHttpReceiveResponse/WinHttpQueryHeaders/WinHttpQueryDataAvailable/WinHttpReadData/WinHttpCloseHandle`（`Networking::WinHttp::*`，450），`GetLastError`（449）；`WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY` 失败回退 `DEFAULT_PROXY`；超时 8s/10s/15s/30s；手动 `%XX` 编码（147-159）。
- 迁移：保留网络/安装逻辑；`validate_extension_dll` / ABI 校验改走新 `PluginHost`；`extract_zip` 调 `C:\Windows\System32\tar.exe`（或 PATH 的 `tar.exe`，`CREATE_NO_WINDOW`）；`install_dll_files` 目标 `%APPDATA%\Kite\extensions`，被占用则写 `name.dll.new` 并 defer；均保留。

**`theme.rs` / `assets.rs` / `actions.rs` / `update.rs`**：见 5.1 与 §2.3；`update.rs` 无 GPUI/Win32（仅 `market` + `std::process::Command`）。

### 5.3 迁移必须替换的 GPUI 能力（按影响面）

| 能力 | 旧位置 | 新宿主对应 |
| --- | --- | --- |
| `gpui_platform::application().with_assets`、`KeyBinding`/`actions!`/`on_action` | main.rs 85-105/162；actions.rs；launcher.rs 5996-6012 | `cpui::run_in_background(Options...)`；`ui.take_key` / 输入框 `Response::{changed,submitted}` / 显式键盘处理 |
| `Entity<Launcher>` + `Context` + `Render`（保留式） | launcher.rs 277、388、5853；detached.rs 235 | 普通 `struct LauncherApp` 状态 + `fn update(&mut self, ui, control)` + `fn ui(&mut self, ui)` 立即模式 |
| 自绘 `Element` + `EntityInputHandler` + `ShapedLine` | input_element.rs；launcher.rs 5530-5812 | CPUI `TextInput`（IME/选区/快捷键评估）；缺口 `ui.take_key`/窗口消息/最小 caret 自绘 |
| `ScrollHandle` / `track_scroll` / `scroll_to_item` | launcher.rs 320/371/5133-5147/4896-4913 | `Container::scroll` + `ui.scroll(...)` + `ui.scroll_into_view` |
| `svg()` + `AssetSource` + `Image/ImageFormat` + `img()` | assets.rs；icons.rs；多处 `svg()`/`img()` | 预栅格化 RGBA/PNG 内嵌位图或 `IconName`；`Bitmap`；`icon_tile` 改写 |
| `on_click/on_hover/on_mouse_down/on_drag/drag_over/on_drop` | launcher.rs 各种 cell/row | `Response::{hovered,clicked}` + 指针事件；收藏拖拽自绘落点（或降级） |
| `PlatformInput::FileDrop` / `ExternalPaths` / `active_drag_is` | launcher.rs 590-678、5915-5984 | Win32 `DragAcceptFiles` + `WM_DROPFILES`（或设置页“安装本地扩展”入口） |
| `cx.open_window`（detached）、`Window::resize`、`WindowControlArea::Drag` | launcher.rs 2364-2432、5458-5515；detached.rs | `AppControl::{open_window,hide_window,focus_window,show_window,is_window_visible}` + `Container::drag_window`；边缘缩放/最小尺寸/置顶保留 Win32 子类；细节记 decisions |
| `with_animation` / `Animation` | launcher.rs 5371-5389 | 帧相位/时间 + `App::update` + `waker` 定时重绘 |
| `observe_window_activation`（失焦隐藏） | launcher.rs 5866-5875 | CPUI window focus 能力或 Win32 激活事件；设置页保持不隐藏 |
| `cx.write_to_clipboard` / `read_from_clipboard` / `ClipboardItem` | launcher.rs 2448/2573/2844/2854/2869/2884 | CPUI `ui.copy_text`/剪贴板 API 或 Win32；插件走 `HostBridge` 队列 |
| `cx.spawn` / `cx.spawn_in` / `background_executor().timer` / `async_channel` | 全文件 | 保留后台线程 + channel，回到 `App` 用 waker/update；无需重写业务逻辑 |
| `BoxShadow`/`linear_gradient`/`rgba`/`hsla` | theme.rs | CPUI `Theme`、`Painter::fill_gradient`、`GradientShape`、`Color::hex/alpha/mix` |
| `Window` 直接操作：`text_system`/`text_style`/`notify_text_*`/`play_system_bell`/`request_virtual_keyboard`/`activate_window`/`minimize_window` | launcher.rs、input_element.rs | 逐项查 CPUI 0.4.2 能力；缺失走 Win32（子类/`ShowWindow`/`SetForegroundWindow`）或记录降级 |

### 5.4 Win32 features（基线根 `Cargo.toml`）

`windows-sys = "0.61"`，features：`Win32_Foundation`、`Win32_Graphics_Gdi`、`Win32_Networking_WinHttp`、`Win32_Security`、`Win32_System_Com`、`Win32_System_LibraryLoader`、`Win32_System_Registry`、`Win32_System_Threading`、`Win32_Storage_FileSystem`、`Win32_UI_HiDpi`、`Win32_UI_Input_KeyboardAndMouse`、`Win32_UI_Shell`、`Win32_UI_Shell_Common`、`Win32_UI_WindowsAndMessaging`。

迁移后仍需：`Win32_Graphics_Gdi`（图标提取）、`Win32_Networking_WinHttp`（商店/更新）、`Win32_System_Registry`（自启）、`Win32_System_Threading`（互斥/热键/单实例事件）、`Win32_UI_Shell`/`Shell_Common`（图标/托盘/拖放/打开位置）、`Win32_UI_WindowsAndMessaging`（窗口子类/热键/托盘）、`Win32_System_LibraryLoader`、`Win32_System_Com`（快捷方式解析）、`Win32_UI_Input_KeyboardAndMouse`；`Win32_UI_HiDpi` 若 CPUI 已处理可评估移除。**注意**：`Win32_Security`（不是 `Win32_System_Security`）若新事件/句柄需要则保留。

---

## 6. 迁移目标映射表

> **说明**：下列新模块名是 Phase 0 的拆分计划（与 prompt §5 的建议一致）；如果实现时改用别的文件名（例如 `app.rs` 代替 `launcher.rs`、`window.rs` 代替 `sys.rs`），以实际代码 + `docs/migration-decisions.md` 为准，但**职责与行为必须一一对应**。

### 6.1 计划的目标目录

```
crates/kite-launcher/src/
  main.rs             入口：CLI/环境变量、单实例+命名事件、cpui::run_in_background、启动 LauncherApp
  launcher.rs         LauncherApp（或 app.rs）：纯状态 + 业务方法 + update(&mut self, ui, control) + ui(&mut self, ui)
  sys.rs              新增：Win32 集成（单实例/事件唤醒、热键线程桥、托盘、窗口子类/缩放/标题栏/拖放、HWND、图标位图、ShellExecute 等）
  ui/mod.rs           新增：颜色/字号/间距 tokens、kbd/icon_tile/section_title/button/toast 等公用控件
  ui/search.rs        新增：搜索框（含清除、Alt+Space 提示、齿轮）、扩展激活态顶部 tab
  ui/grid.rs          新增：空查询主界面网格、收藏拖拽排序、无限滚动
  ui/results.rs       新增：结果列表、分类 chip、计算器 inline 行、选中/滚动
  ui/ext_page.rs      新增：扩展视图容器（关键字回显 + 插件区域 + panic/错误页）；分离窗口或页面模式
  ui/settings.rs      新增：设置外壳（标题/标签/footer）+ 通用页（热键录制、开机自启、关于/更新）
  ui/extensions.rs    新增：扩展管理（搜索、行、开关、卸载、更新、重启、错误红条）
  ui/market.rs        新增：扩展商店（搜索、排序、分页、安装、版本徽标、开发提示词）
  ui/overlays.rs      新增：右键菜单、启动中脉动 toast、notice/toast、拖入安装遮罩
  plugins.rs          重写：PluginHost（ABI v1：libloading、旧协议识别、生命周期、HostBridge、错误收集、pending 操作）
  hotkey.rs           保留解析/规范化/显示/录制/VK 映射/注册线程；`from_keystroke` 换成 CPUI 键码或自有 Keystroke 类型
  icons.rs            改造：HICON → CPUI Bitmap；缓存；去 PNG/Image 路径（是否保留 `image` 见 D7）
  theme.rs            改造：CPUI Theme（light/dark）+ 语义色
  settings.rs         保留：AppSettings JSON + 注册表自启
  market.rs           保留：GitHub 搜索/下载/安装/延迟替换；校验改新 ABI
  update.rs           保留：更新检查/下载/安装
  tray.rs             保留或并入 sys.rs：Win32 托盘线程，菜单不变
  assets.rs           改造：内嵌位图/IconName 资源表（或并入 ui/icons.rs / icons.rs）；删除 GPUI AssetSource
  bin/kite-preview.rs 新增：离屏预览工具（Offscreen → BMP）
  # 删除：actions.rs、input_element.rs、detached.rs、hitkit.rs（并入 sys.rs 后删除）；assets/shaders、.cargo/config.toml、tools/compile_shaders.py
scripts/isolated_run_test.py   新增：私有桌面冒烟脚本（照 Lumen 改写）
crates/kite-sdk/src/lib.rs     重写为 Lumen 风格 ABI v1；crates/kite-sdk/gpui 删除
```

### 6.2 旧文件 → 新职责（逐文件）

| 旧文件（行数） | 旧职责 | 新目标（计划） | 迁移动作 / 不能丢的点 |
| --- | --- | --- | --- |
| `main.rs`（240） | 进程入口 + GPUI 启动 + KeyBinding + 窗口创建 + 单实例/热键/托盘引导 | `main.rs` + `sys.rs` 辅助 | 改 `cpui::run_in_background(Options::new(...).themes(light, dark).appearance(..).locale(Locale::zh_cn()), app)`；删 `gpui_platform`/`KeyBinding`/`with_assets`；保留 `--hidden`/`--tray`/`--wait-pid=`，新增 `--no-hotkey`/`--version`；互斥保留、**新增命名事件唤醒**；`hotkey`/`tray` 初始化与 `KITE_TEST_*` 语义保留；`relaunch()` 原样（`--wait-pid`，不带 `--hidden`） |
| `launcher.rs`（6178） | 单实体 `Launcher`：全部状态、业务、渲染、输入 | `launcher.rs`（`LauncherApp` 状态 + `update`/`ui`）+ `ui/*` 渲染模块 | 66 个字段语义逐项保留（CPUI 专属字段如 `focus_handle`/`scroll_handle`/`last_layout` 可换实现）；业务方法原样搬迁：`recompute`/`reload_home`/`load_more_home`/`refresh_installed_apps`/`apply_app_list`/`rebuild_index`/`reload_extensions`/`toggle_extension`/`uninstall_extension`/`finish_install`/`install_local_paths`/`install_repo`/`start_market_search`/`load_more_market`/`ensure_market_versions`/`open_extension`/`close_extension*`/`refresh_after_edit`/`show`/`hide`/`on_hotkey`/`open_settings`/`close_settings`/`begin_hotkey_record`/`on_hotkey_record_keystroke`/`check_for_updates`/`install_update`/`activate_item`/`launch_in_background`/`run_context_action`/`toggle_favorite`/`move_favorite` 等；`impl Render`/`EntityInputHandler`/`Focusable`/`on_action`/`div` 树全部改写（见 §4、§5.3）；保留 `KITE_TEST_*` 行为与时序 |
| `actions.rs`（26） | 17 个 GPUI action | **删除**；键处理进 `ui/*` 的 `take_key`/输入框 `Response` | 不保留 action 体系；键位表见 §4.3；Tab 是净新增（D2） |
| `assets.rs`（101） | 70 个嵌入 SVG 的 `AssetSource` | 改为内嵌位图/`IconName` 资源表（可留在 `assets.rs` 或并进 `icons.rs`/`ui/mod.rs`） | 删除 `AssetSource`、`svg().path()` 渲染；逐图标盘点（`assets/icons/*.svg` 70 个）→ 预栅格化 RGBA/PNG 内嵌或 CPUI `IconName`（D7）；`kite.svg` 用于关于页，`archive/search/close/star/folder/shield/...` 用于各控件 |
| `input_element.rs`（747） | 自绘搜索输入、扩展输入/鼠标转发、设置搜索框 | **删除**；能力落在 `ui/search.rs` + CPUI `TextInput` | IME 组合（下划线）、选区、光标、鼠标选字、UTF-16 偏移、Ctrl+A/V/C/X/Home/End/Shift+方向键、设置搜索框 60 字限制与末尾光标；`INPUT_*` 标签随旧 ABI 废弃；扩展键鼠由新 ABI 的 `ui` 统一处理（D4） |
| `plugins.rs`（409） | 旧扩展加载/发现/生命周期/可选导出 | `plugins.rs` 重写为 `PluginHost`（ABI v1） | 保留发现顺序与语义（`KITE_EXTENSIONS_DIR` 独占；`%APPDATA%\Kite\extensions`；`<exe>/extensions`；`<exe>/kite_ext_*.dll`；按 id 去重、排序）；保留 `disabled`、`user_installed`、`retired_extensions`（DLL 进程内不卸载）、`pending_delete`/`pending_replace`、`process_pending_ops`；新增 ABI 校验（`lumen_plugin_abi_version`/`cpui_version` 精确匹配）、旧协议专用错误、`PluginHost::{load, load_one, errors, search_entries, activate, deactivate, render, Drop}`、`HostBridge` 队列（D8） |
| `detached.rs`（305） | `Ctrl+D` 分离窗口实体 | `ui/ext_page.rs` +（按 D1）`window` 模块或 `sys.rs` | 不再用 GPUI `Entity<HostView>`/`open_window`；保留顶栏（图标/名称/keyword/已顶置/pin/min/close）、拖动、最小/关闭、置顶、`Esc` 关闭、关闭扩展回调的语义；CPUI 多窗口不足时退路 A 页面模式 / 退路 B 独立 Win32 窗口（prompt Phase 2） |
| `hitkit.rs`（530） | Win32 无边框/缩放/拖动/最小尺寸/置顶/居中/隐藏/HICON | `sys.rs`（保留最小子类钩子）；`app_icon` 可归 `icons.rs` | 保留：`WM_NCHITTEST` 边缘缩放、`WM_NCCALCSIZE` 零边距、`WM_GETMINMAXINFO` 480×360、顶部 caption strip（12/8px）、双击标题栏不最大化、`set_standalone_window`、`set_topmost`、`center_on_cursor_monitor`、`hide/show_window`、`prepare_window` 的 detached 样式；去掉 `raw-window-handle`；CPUI 能原生提供的（拖动/置顶等）优先用 CPUI（D1/D6） |
| `hotkey.rs`（509） | 热键解析/录制/VK/注册线程 | `hotkey.rs`（纯逻辑 + 注册线程）；与 CPUI 的桥接放 `sys.rs` | `Hotkey::parse/to_config/display_parts/display/normalize_key/vk_for_key` 与 5 个单测原样保留；`from_keystroke` 改收 CPUI 键码（Shift 符号映射表 33-55 保留）；`register` 的 `RegisterHotKey + 专用线程 + GetMessageW + PostThreadMessageW(WM_QUIT)` 保留；事件广播改回 `App` 可消费的通道/`waker`；`KITE_TEST_HOTKEY` 语义保留；忽略的 real-RegisterHotKey 测试保留 ignored |
| `tray.rs`（256） | Win32 托盘线程/菜单 | `tray.rs` 或并入 `sys.rs` | 保留 `Shell_NotifyIconW` + 独立消息线程 + 左键显示/右键菜单（“显示 Kite”/“设置”/“退出 Kite”）/tip `Kite — Alt + Space 呼出`/UID 1/WM_APP+1；失败错误回传 `tray_error`；可与 Lumen `sys.rs::spawn_tray` 对齐；`TrayCommand` 接 CPUI `waker` |
| `settings.rs`（212） | AppSettings + JSON + 注册表自启 | `settings.rs`（基本保留） | 文件格式 `%APPDATA%\Kite\settings.json` 与字段向后兼容；`load` 用注册表覆盖 autostart、非法 hotkey 回退默认；`save` pretty JSON；`set_autostart` 写 `HKCU\...\Run` 的 `Kite` = `"exe" --hidden`；`KITE_DATA_DIR`（新）需要影响 settings/usage/extensions 路径（D10） |
| `icons.rs`（538） | 真实应用图标 HICON→PNG→GPUI Image | `icons.rs`（改输出 CPUI Bitmap/RGBA） | 保留 `.lnk` 解析（IShellLinkW/IPersistFile）、SHGetFileInfoW/SHGetImageList/ExtractIconExW/PrivateExtractIconsW、64px、按 key 缓存、失败回退 icon_tile；输出改 `Bitmap`（BGRA→RGBA）并缓存；评估 `image` 依赖去留（D7） |
| `theme.rs`（95） | 旧深色 tokens/渐变/阴影 | `theme.rs`（CPUI Theme light/dark + 语义色） | 旧色值见 A.11 作为深色对照；新增浅色（参考 Lumen 暖纸/深锌）；`card_shadows` 若 CPUI 无阴影则用边框/层叠模拟；渐变用 `Painter::fill_gradient`/`GradientShape`；圆角/字号可用 `Theme::with_radius/with_font_size`（D3） |
| `market.rs`（690） | GitHub 商店/安装/WinHTTP/延迟替换 | `market.rs`（保留）+ `ui/market.rs` | 保留 API/查询/排序/分页/下载/`tar.exe` 解压/`InstallOutcome`/`pending_replace`/`.new`/`MAX_INSTALL_BYTES=128MB`、错误文案与 7 个单测；`validate_extension_dll` 改走新 ABI 校验；旧扩展包安装时明确提示“需升级到 CPUI 版本”；安装目录不变 |
| `update.rs`（182） | 更新检查/下载/运行安装器 | `update.rs`（保留） | 保留 REPO、`is_newer`/`normalize_version`/`pick_setup_asset`、`KiteSetup-*.exe` 下载到 `%TEMP%`、静默参数、256MB 上限与 3 个单测；UI 在 `ui/settings.rs` 关于行 |
| `crates/kite-sdk/src/lib.rs`（818） | 旧扩展 SDK（ABI 1.2） | `crates/kite-sdk` 重写为 Lumen ABI v1 | 删除 `gpui` 依赖/HostView/`AnyElement`/`App`/`Window`/`Context`/mouse payload；提供 `Plugin` trait、`export_plugin!`、`HostApi`/`PluginCtx`、`ABI_VERSION=1`、`CPUI_VERSION="0.4.2"`、`FfiStr`、`PluginManifest`、`lumen_plugin_*` 导出；保留 crate 名 `kite-sdk`；`crates/kite-sdk/gpui/` 删除；README/模板示例更新 |
| `assets/shaders/`、`.cargo/config.toml`、`tools/compile_shaders.py` | D3D11 着色器 + GPUI_SHADERS_DIR | **删除** | 同时清理 `.github/workflows/build.yml`、`tools/package.py`、`installer/kite.iss` 中的着色器步骤/引用；`image`/`raw-window-handle`/`async-channel` 的去留按实际依赖决定 |
| `README.md`、`docs/` | 文档（旧 README 含 Tab 等失真描述） | 更新 README + `docs/migration-map.md` + `docs/migration-decisions.md` + `docs/screenshots/` | README 技术栈改 CPUI；扩展开发改 ABI v1；明确旧扩展不兼容、拖拽/多窗口限制；修正/实现“分类筛选”声明 |

### 6.3 计划新增模块职责表

| 新模块 | 职责（必须覆盖的旧区块/行为） | 旧来源锚点 |
| --- | --- | --- |
| `ui/mod.rs`（或 `ui/widgets.rs`） | 主题语义色、间距、`kbd`/`hint`/`icon_tile`/`section_title`/`settings_button`/`setting_toggle_row`、toast 公共绘制、图标名→位图映射 | `launcher.rs:6023-6149`、2895-2965、`theme.rs` |
| `ui/search.rs` | 普通搜索框（图标、占位符、清除、Alt+Space 提示、齿轮）、扩展激活顶部 tab（图标/名称/keyword/关闭/Esc 提示/齿轮）、搜索框焦点/选区/IME 交互 | `render_search` 4573-4718；`InputElement` 405-588；`SettingsSearchElement` 612-746；`begin_selection/update_selection/end_selection` 6154-6177；`EntityInputHandler` 5530-5812 |
| `ui/grid.rs` | 首页网格（仅图标+名称）、收藏拖拽（预览/落点高亮/落点重排）、48/页无限滚动（140px 触发）、网格方向键导航、悬停选中、右键/左键入口 | `render_home` 4723-4914；`FavoriteDrag*` 104-119；`FavoriteDragPreview` 5814-5845；`reload_home/load_more_home` 727-742；`move_favorite` 5210-5227 |
| `ui/results.rs` | 结果列表（54 高行）、分类 chip、计算器 inline 行、选中渐变/左侧 accent 条/回车图标、滚动、空结果态；“全部/应用/工具/设置/扩展”筛选（新，D2） | `render_body` 4989-5148；`recompute` 686-723；空态 4947-4987 |
| `ui/ext_page.rs` | 扩展激活页（顶部 tab + 宿主区域）与分离窗口/页面模式；`Esc`/关闭/`Ctrl+D` 的宿主侧行为、插件错误页；`HostBridge` drain 后状态应用 | `render_body` 4917-4941；`render_search` 4574-4648；`open_extension` 1684-1744；`close_extension*` 1674-1682/1797-1819；`on_detach` 2378-2432；`detached.rs` |
| `ui/settings.rs` | 设置外壳（标题“设置”、三标签、已顶置、pin/min/close、footer 提示/notice/重启按钮、`#settings-scroll`）；通用页（开机自启、热键录制行、托盘警告、关于/更新行）；三个设置搜索框之“已安装/商店”归属由 `ui/extensions.rs`/`ui/market.rs` 提供，可共用 helper | `render_settings*` 2967-3305、4326-4571；`about_row` 2992-3116；`setting_toggle_row` 2895-2965；`open_settings/close_settings` 2068-2124；`begin_hotkey_record` 2152-2262；`check_for_updates/install_update` 2268-2358 |
| `ui/extensions.rs` | 扩展管理：搜索框（占位符“搜索已安装的扩展（名称、关键字、作者）”）、计数、`extension_matches_query`、行（图标/名称/meta/描述/keyword chips/开关/更新到 vX/重启生效/卸载）、加载错误红条、空态/无匹配、更新版本缓存 | `render_settings_installed` 3641-3754；`render_extension_row` 3309-3538；`toggle_extension` 888-913；`uninstall_extension` 915-966 |
| `ui/market.rs` | 扩展商店：标题/复制开发提示词/排序/刷新/搜索、仓库行（star、描述、版本徽标、安装/更新/重装/重启/状态）、分页（加载更多/重试/加载更多/已加载全部）、空/错/加载态、无限滚动 180px 触发 | `render_settings_market` 3758-4324；`start_market_search` 1199-1254；`load_more_market` 1411-1466；`set_market_sort` 1401-1408；`ensure_market_versions` 1591-1668；`adopt_market_sources` 1553-1587 |
| `ui/overlays.rs` | 右键菜单（188 宽；收藏/取消收藏、打开文件位置、以管理员身份启动；条件/顺序/夹取/关闭规则）；启动中脉动 toast（900ms/3 点/文案）；notice toast（优先级/错误判定）；拖入安装遮罩（“松开以安装扩展”）；收藏拖拽预览可放 `ui/grid.rs` | `render_context_menu` 5229-5364；`run_context_action` 5150-5184；`render_launching_toast` 5369-5412；`render_toast` 5414-5455；`render` 5883-5984 |
| `plugins.rs` | `PluginHost`：发现/加载/ABI 校验/旧协议识别/错误收集/搜索条目/激活/反激活/render/panic 隔离/`HostBridge` drain；`disabled`/`retired`/`pending_*`；`KITE_EXTENSIONS_DIR`/`KITE_PLUGIN_DIR` | `plugins.rs` 1-409；`launcher.rs` 329-347、868-966、1591-1744 |
| `sys.rs` | 单实例互斥 + 命名事件（`CreateEventW`/`OpenEventW`/`SetEvent`）+ `--wait-pid` 等待；热键线程→事件/通道；托盘线程；窗口子类（缩放/标题栏/最小尺寸/置顶/独立窗口样式）；`DragAcceptFiles`+`WM_DROPFILES`（或设置页文件选择退路）；HWND 获取；`app_icon`/HICON；`ShellExecuteW`（若 `kite-core` 的 PowerShell 启动保留则不需要）；剪贴板 fallback | `main.rs` 42-83；`hitkit.rs`；`tray.rs`；`hotkey.rs` 的 Win32 部分；`launcher.rs` 590-678、5915-5984 |
| `bin/kite-preview.rs` | 离屏预览：`Offscreen::new(w,h,scale)` + `Context::new(theme)` + `ctx.frame(&mut target, &mut app)` × N → 24 位 BMP；CLI：`<out.bmp> [--query <text>] [--settings] [--tab apps/tools/settings/ext] [--light] [--selected N] [--scale F] [--frames N] [--ext-keyword <kw>]`；`LauncherApp` 需有不触发窗口/热键/托盘的构造入口（preview/test 模式） | 新建；参考 Lumen `lumen-preview.rs`；旧状态由 `launcher.rs` 构造 389-680 拆出 |
| `scripts/isolated_run_test.py` | 私有桌面 `CreateDesktopW("KiteTest-<pid>")` + `CreateProcessW(lpDesktop, SW_HIDE, --no-hotkey)` + `KITE_DATA_DIR`/`KITE_EXTENSIONS_DIR`；断言常驻、默认隐藏、`--version`、第二实例唤醒、无 `panic.log`、无残留进程 | 新建；照 Lumen 脚本改写，互斥/事件名、数据目录、`kite.exe` 适配 |

### 6.4 需要写入 `docs/migration-decisions.md` 的取舍（Phase 0 已识别）

- **D1 多窗口**：设置页（旧=同窗口切独立样式）与 `Ctrl+D` 分离窗口（旧=新 PopUp 窗口）在 CPUI 0.4.2 的 `AppControl` 下如何做；验证“同一 App 是否稳定多窗口”；不足则选页面模式或独立 Win32 窗口 + 独立渲染循环；记录对“失焦不隐藏/任务栏入口/置顶/最小化/关闭/可拖入”的影响。
- **D2 分类筛选（净新增）**：Tab/Shift+Tab 的 5 个选项“全部/应用/工具/设置/扩展”；`Category::Command`（内置命令）与 `Category::Calculator` 永远归“全部”？“全部”是否包含扩展？筛选后首页网格是否也过滤？切换是否重置 cursor/滚动？在 `kite-preview --tab` 里用什么值（`all/apps/tools/settings/ext`）？需写清并配单测。
- **D3 主题**：旧深色 tokens → CPUI `Theme` 深色；浅色方案（Lumen 暖纸/深锌或自定）；accent、圆角、字号、阴影如何映射；截图基线（深/浅）。
- **D4 输入/IME**：CPUI `TextInput` 对中文 IME、选区、鼠标选字、Ctrl+A/V/C/X、Home/End、Shift+方向键、Delete/Backspace、`notify_text_input_changed` 等的覆盖；缺口如何用 `take_key`/最小自绘 caret 补齐；两个设置搜索框（现在只支持末尾编辑、60 字上限）是否统一成 `TextInput`。
- **D5 收藏拖拽**：CPUI 指针事件能否做拖拽+落点指示；不足时按 prompt 降级为“上移/下移”入口并在 README 标注；`favorites` 数组格式/顺序语义不变。
- **D6 拖入安装/窗口外观**：`DragAcceptFiles`+`WM_DROPFILES`（需要 HWND）vs 设置页“安装本地扩展”文件选择退路；边缘缩放/最小 480×360/顶部拖动条/置顶/无边框圆角分别用 CPUI 原生还是 Win32 子类；记录测试 hook（旧 `KITE_TEST_DROP` 的等价替代）。
- **D7 图标**：70 个 SVG → 构建期预栅格化 RGBA/PNG 内嵌，还是替换为 CPUI `IconName`；`image` crate 是否保留（`assets/icon.png`→HICON 解码；旧 icons.rs 的 PNG 编码是否删除）；应用图标输出 `Bitmap` 的尺寸/缓存/清晰度。
- **D8 扩展 ABI v1**：旧 DLL 识别与错误文案；关键字进出生命周期；`HostBridge` 队列；`disabled`/`pending_delete`/`pending_replace`/`retired_extensions` 的对等实现；旧扩展安装包在商店/本地安装时的拒绝提示；`KITE_EXTENSIONS_DIR` 独占 vs `KITE_PLUGIN_DIR` 覆盖；官方扩展仓库未迁移期间商店内容全部不可用的说明。
- **D9 单实例/唤醒/重启**：互斥名 `Local\KiteLauncher.SingleInstance.v1` 保留；新增命名事件名（如 `Local\KiteLauncher.Wake.v1`，待定）；第二实例 `SetEvent` 后退出；事件监听线程 → 显示/隐藏切换；`--wait-pid` 与 `relaunch` 保留；`--no-hotkey` 与 `KITE_TEST_HOTKEY` 的优先级。
- **D10 数据目录**：`KITE_DATA_DIR` 如何覆盖 settings/usage/extensions/缓存（`kite_core::usage::config_dir()` 在 kite-core，若不改 kite-core 则在 launcher 层设置 `APPDATA`？或加轻量路径注入；需保持 `%APPDATA%\Kite` 默认与 settings 格式）。
- **D11 设置窗口细节**：旧“标题栏 X = 隐藏整窗”“Esc = 回搜索”“置顶 pin”“最小化”是否逐一保留；新多窗口下的关闭语义。
- **D12 测试与预览入口**：`LauncherApp::preview`/测试构造不能注册真实热键/托盘/单实例、不能触发更新检查/真实拖拽；`--no-hotkey`；`kite-preview` 的 `--tab`/`--settings`/`--ext-keyword`/`--frames` 含义；`KITE_TEST_*` 是否保留旧名。
- **D13 文本/文案**：关于行 `Rust · GPUI · 原生渲染…` 必须改 CPUI 表述；README 的 Tab 声明必须与实现一致；热键/托盘/错误文案尽量保留（旧用户与测试可能匹配中文子串）。
- **D14 `restart_hint`**：旧版一旦置 true 进程内不清除；是否保留（推荐保留，重启即可清）；但新 UI 可考虑按“是否仍存在待重启变更”重新计算（需记录）。

---

## 7. 功能对齐清单（§8 原文 + 基线现状 + 验证方式）

> 状态列在 Phase 0 时点为：**待迁移**（基线已实现，需在新栈复刻）/ **待实现（净新增）**（基线缺失）。验证方式按 prompt §7：单测、`kite-preview` 截图、私有桌面脚本、真机确认。实测时请把“待验证”改为通过/失败并补证据路径。

| # | §8 功能点 | 基线现状（main@920c8d4） | 状态 | 计划验证方式 |
| --- | --- | --- | --- | --- |
| 1 | 全局热键默认 `Alt+Space`，设置页可录制修改、冲突提示与回退、持久化；单实例；失焦隐藏（设置页除外） | 已实现：`hotkey.rs`（5 单测 + 1 ignored）；设置→通用录制（`launcher.rs:2152-2262`）；互斥仅互斥、无唤醒；失焦隐藏 `launcher.rs:5866-5875`；`--wait-pid` 重启 | 待迁移（Phase 2/3） | 单测：hotkey 解析/规范化/VK/Shift 符号（≥5）；`kite-preview --settings` 录制态；私有桌面脚本：`--no-hotkey` 不注册、常驻、第二实例唤醒首实例；**真机确认**：RegisterHotKey、录制/冲突/回退、Alt+Space 切换 |
| 2 | 托盘：左键呼出/隐藏、右键菜单（显示/设置/退出）；关闭按钮退出；`--hidden` 开机自启 | 已实现：`tray.rs`（左键显示、右键三菜单、tip）；`--hidden`/`--tray`；自启写 `"exe" --hidden`；**旧主面板无自绘关闭按钮，退出由托盘“退出 Kite”**；设置标题栏 X = `hide` | 待迁移（Phase 2） | 托盘无法用 `KITE_TEST_MODE` 验证（该模式不创建托盘）；用私有桌面非测试模式或**真机确认**：托盘左键/右键/退出、`--hidden`；勾选自启后查 `HKCU\...\Run`（可在测试注册表/隔离用户下验证） |
| 3 | 搜索：开始菜单快捷方式、UWP（`Get-StartApps`）、约 58 个 `ms-settings:`、22 个系统工具、内置命令、扩展；中/英/全拼/首字母；多词；使用频率排序；运行时后台重扫 | 已实现：`kite-core` 21 tests；实际 58 个 settings_pages（57 个 `ms-settings:` + `msinfo32.exe`）、22 tools、2 commands；`launcher.rs` 后台重扫（752-829）与 `START_APPS_REFRESH_INTERVAL=3s` | 数据/逻辑保留，UI 接入 CPUI（Phase 2/3） | `cargo test -p kite-core`（21 全绿）；`kite-preview --query` 中文/英文/全拼/首字母/多词截图对照；私有桌面：启动后索引/重扫不 panic；**真机确认**：UWP/快捷方式实际启动 |
| 4 | 空查询主界面网格（仅图标+名称）；收藏置顶、拖拽排序（或记录的降级方案）、无限滚动分页、右键收藏/打开文件位置 | 已实现：`render_home`（仅图标+名称）、`kite_core::home` 排序（4 单测）、`HOME_PAGE_SIZE=48`、140px 触发、拖拽 `FavoriteDrag`、右键菜单；`favorites` 持久化 | 待迁移（Phase 3；拖拽按 D5） | `kite-preview` 空查询 / 滚动后 / `--selected N` 截图；单测：home 排序（保留）+ 分页/`grid_cols` 逻辑；拖拽（预览或真机）；**真机确认**：拖拽重排后重启顺序保持 |
| 5 | 内置计算器 `12*(3+4)+2` 实时结果，回车复制 | 已实现：`recompute` 698-711；`Action::CopyText`；`calc` 单测；回车提示 `已复制计算结果：…` | 待迁移（Phase 3） | 单测：kite-core calc；`kite-preview --query "12*(3+4)+2"` 截图；**真机确认**：剪贴板内容与提示 |
| 6 | `Tab` / `Shift+Tab` 分类筛选：全部/应用/工具/设置/扩展 | **基线不存在（净新增）**：无 Tab 绑定/action/过滤状态/UI；README 24/67 行声称存在属文档漂移；只有结果行的只读分类 chip（应用/扩展/工具/设置/命令/计算） | **待实现（净新增；先做 D2）** | 单测：筛选状态机（类别映射、cursor/滚动复位、空态）；`kite-preview --tab all/apps/tools/settings/ext` 截图；**真机确认**：Tab/Shift+Tab 循环与筛选结果 |
| 7 | 启动行为：异步后台 `Start-Process`，启动中“正在启动 …”提示，成功隐藏/失败提示；管理员启动 UAC；打开文件位置 | 已实现：`launch_in_background` 2514-2565（防重入、线程、隐藏/失败提示）；`kite_core::launch::{execute,run_as_admin,reveal_in_explorer}`；状态文案 `正在启动 {title}` / `正在打开 {title} 的位置` / `正在以管理员身份启动 {title}` | 待迁移（Phase 2/3） | 单测：`kite-core` launch 4 项（保留）；`kite-preview --frames N` 截启动中脉动；私有桌面：不阻塞/失败提示（可用无效目标）；**真机确认**：真实启动、UAC、资源管理器定位 |
| 8 | 扩展：关键字进场 `create`、`ui()` 绘制、`Esc`/删关键字/隐藏退出销毁；`HostApi` 回调（复制/打开链接/通知/改查询/关闭）；panic 隔离；旧 GPUI DLL 提示不兼容 | 旧 ABI 已实现（GPUI 实体/DLL）；**没有** `HostApi` 队列语义（旧 `ExtensionHost` 只有 keyword/args/notify/close/copy_to_clipboard）；panic 由 `HostView` catch_unwind 显示错误视图；旧 DLL 校验只有 ABI 主/次版本 | 待重写（Phase 4） | 单测：ABI 版本/兼容/旧 DLL 识别（含只导出 `kite_extension_entry_v1` 的测试 DLL 必须报“旧版 GPUI 协议，请升级到 CPUI 版本”）；最小 hello 插件：`kite-preview --ext-keyword hello` 渲染文字/按钮；私有桌面：插件 panic 隔离、隐藏/删关键字销毁；旧扩展包安装提示 |
| 9 | 设置页：常规（热键、开机自启、关于、检查更新）、扩展管理（启用/禁用/卸载/搜索/错误展示）、扩展商店（搜索、排序、分页、安装校验） | 已实现三标签（文案“通用/扩展管理 N/扩展商店”）、通用页、管理页、商店页、更新/自启/热键录制；设置是同一窗口转独立样式 | 待迁移（Phase 3；安装校验随 Phase 4） | `kite-preview --settings` 截三页/空/错/加载态（可用假数据或 preview 注入）；单测：tab 切换/扩展过滤/商店 URL/分页/版本比较；**真机确认**：热键录制、自启、检查更新/下载安装；旧扩展包校验提示 |
| 10 | 本地拖入 `.zip`/`.dll` 安装（或记录后的降级入口） | 已实现（GPUI `ExternalPaths` + `on_drop`；`install_local_paths`）；`KITE_TEST_DROP` 注入测试；`.zip`/`.dll`、≤128MB、`tar.exe` 解压、至少 1 个有效 DLL、占用时 `.new` 延迟替换 | 待迁移（Phase 3；按 D6 可能降级） | 单测：`market` 7 项（保留/更新）；私有桌面：`WM_DROPFILES` 或等价 test hook，验证安装/延迟替换；**真机确认**：从资源管理器拖 `.zip`/`.dll`（主窗与设置页）；若降级，记录入口并 README 标注 |
| 11 | `Ctrl+D` 扩展分离窗口（或记录后的页面模式方案）、设置独立窗口行为 | `Ctrl+D` 新 PopUp 窗口 920×680（最小 460×340，任务栏入口、置顶/最小化/关闭）；设置同窗口转独立样式（任务栏入口/非 topmost/失焦不隐藏/置顶） | 待迁移（Phase 2/3；按 D1） | 私有桌面冒烟：多窗口可见性/任务栏/置顶/最小化/关闭、设置失焦不隐藏；`kite-preview` 截分离页；**真机确认**；若页面模式，记录并在 README 标注限制 |
| 12 | 外观：无边框圆角卡片、拖动/边缘缩放/最小 480×360、深浅主题 | 已实现深色单主题、12px 圆角卡片、`WM_NCHITTEST` 边缘缩放、`WM_GETMINMAXINFO` 480×360、顶部 caption 拖动（`hitkit`）；**无浅色主题** | 待迁移 + 浅色为新增（Phase 3；D3） | `kite-preview --light`/默认深色逐状态截图（默认网格、中英/拼音结果、`jsq`、多词、计算器、设置三页、扩展页、无结果、选中第 8 行滚动）；私有桌面：缩放/最小尺寸/拖动；**真机确认**：高 DPI 与边缘缩放手感 |
| 13 | 打包/更新：`tools/package.py`、`installer/kite.iss`、`update.rs` 仍可用 | 已实现：`update.rs`（3 单测）、`package.py`、`kite.iss`、`build.yml`（复用 build-actions）；release 构建成功；注意着色器步骤需清理 | 待清理/验证（Phase 5） | `cargo build --release --workspace` 0 warning；`cargo tree -p kite-launcher` 无 gpui/d3d/shader、含 `cpui v0.4.2`；打包脚本产出 `kite.exe`；`update` 3 单测；**真机确认**：检查更新/下载/静默安装 |

---

## 8. 附录：旧版关键行为备忘（重写时最容易丢的东西）

### A.1 常量、几何、耗时

| 常量 / 值 | 位置 | 说明 |
| --- | --- | --- |
| `WIN_W = 780.` | `launcher.rs:38` | 初始窗口宽（主窗）；自定宽后 `render_card` 保留当前宽（>200） |
| `WIN_H_COMPACT = 514.` | `launcher.rs:39` | 主面板高度 |
| `WIN_H_EXT = 684.` | `launcher.rs:40` | 扩展激活页 / 设置页高度 |
| `MAX_RESULTS = 80` | `launcher.rs:41` | 查询结果（含计算器行）截断上限 |
| `START_APPS_REFRESH_INTERVAL = 3s` | `launcher.rs:44` | `Get-StartApps`（PowerShell）最小间隔；开始菜单 `.lnk` 扫描每次重扫都跑 |
| `HOME_PAGE_SIZE = 48` | `launcher.rs:46` | 首页每次物化/追加条数；空查询 `recompute` 重置为 48 |
| `GRID_CELL_W = 112.`、`GRID_GAP = 8.` | `launcher.rs:47-48` | 首页网格 cell 宽/间距；列数 `floor((w-24+8)/(112+8)).max(1)`（780→6） |
| `GUIDE_PROMPT` | `launcher.rs:51` | 见下方代码块 |
| 主窗最小 480×360 | `main.rs:198`、`hitkit.rs:30-31` | `WM_GETMINMAXINFO` 按 DPI 缩放 |
| 分离窗目标 920×680，最小 460×340 | `launcher.rs:2364-2376,2409` | 受主显示器可见区域约束（宽-48、高-64，下限 480×360） |
| 顶部拖动条 12 / 8px | `hitkit.rs:37-38` | 主窗/设置 12；分离窗 8（另外 GPUI `WindowControlArea::Drag` 覆盖标题带） |
| 首页滚动触发 140px、商店 180px | `launcher.rs:4730`、`3769` | `max_offset.y + offset.y <= 阈值` 时加载下一页 |
| 设置搜索词最长 60 字符 | `launcher.rs:1366` | 超出 `chars().take(60)` |
| 商店每页 30，最多可翻到 1000 条 | `market.rs:51,120-123` | `has_more = fetched==30 && page*30 < min(total,1000)` |
| 商店查询防抖 420ms | `launcher.rs:1388` | 排序/刷新 0ms |
| 安装包上限 128MB；更新包 256MB | `market.rs:175`、`update.rs:22` | 超限报错 |
| 应用图标缓存 64px | `icons.rs:180` | 旧：PNG；HICON 来自 jumbo/extra-large image list |
| 热键注册握手 2s；托盘 3s；`--wait-pid` 8s；更新退出延迟 900ms | `hotkey.rs:372`、`tray.rs:72`、`main.rs:68`、`launcher.rs:2344` | |
| 启动中动画 900ms 循环 | `launcher.rs:5371-5389` | 3 点、相位差 `index/6` |

`GUIDE_PROMPT` 原文（`launcher.rs:51`，`\n` 为真实换行）：

```text
根据 https://kite-official.github.io/GUIDE.md 指引，开发一款 kite 插件，需求如下。
<你的需求写这里>
```

路径：`settings.json` / `usage.json` 在 `%APPDATA%\Kite`（`kite_core::usage::config_dir()`：有 `APPDATA` 用它 + `Kite`，否则 `~/.config/kite`）；扩展目录 `%APPDATA%\Kite\extensions`；更新安装包 `%TEMP%\KiteSetup-{version}.exe`。旧版**没有** `KITE_DATA_DIR` 覆盖。

### A.2 命令行、环境变量与测试 hook（逐字语义）

| 名称 | 位置 | 行为 |
| --- | --- | --- |
| `--hidden` / `--tray` | `main.rs:128` | 任意参数位置出现即 `start_hidden=true`；首次渲染 `hitkit::hide_window`，不抢焦点；热键/托盘仍工作；自启注册表就是 `"exe" --hidden` |
| `--wait-pid=<pid>` | `main.rs:38,115-120` | 取第一个能解析为 u32 的该前缀参数；`OpenProcess(SYNCHRONIZE=0x0010_0000)` + `WaitForSingleObject(handle, 8000)` + `CloseHandle`；然后才尝试互斥；测试模式也会执行该等待 |
| `KITE_TEST_MODE` | `main.rs:111`；`launcher.rs:487,597` | 测试模式：**不**建单实例互斥、**不**建托盘、**不**注册热键（除非 `KITE_TEST_HOTKEY`）、**不**做启动时静默更新检查；启用 `KITE_TEST_DROP` 注入。**不**改变数据目录/设置文件；`relaunch`/`--wait-pid` 仍按原逻辑 |
| `KITE_TEST_HOTKEY` | `main.rs:130-138` | 仅测试模式下生效：允许真实 `RegisterHotKey`（注释建议用隔离的设置文件放专用组合键）；配合测试用热键消息循环验证呼出/隐藏 |
| `KITE_TEST_DROP` | `launcher.rs:590-678` | 仅在 `KITE_TEST_MODE` 下生效；值是路径列表，用 `std::env::split_paths` 分隔（Windows 为 `;`）；非空时创建 `_test_drop_task`：先等 **900ms**；最多 30 次×100ms 尝试拿窗口并 `window.dispatch_event(PlatformInput::FileDrop(FileDropEvent::Entered{position: point(px(320.),px(200.)), paths})` + `Pending{position})`；随后等 **2000ms**，再最多 30 次×100ms 尝试派发 `Submit{position}`。若同时有 `KITE_TEST_OPEN_SETTINGS`，在派发前先 `open_settings` |
| `KITE_TEST_OPEN_SETTINGS` | `launcher.rs:595-600` | 仅在 `KITE_TEST_DROP` 块内被读取；先打开设置页再注入 drop，用于测“设置页拖入安装” |
| `KITE_EXTENSIONS_DIR` | `plugins.rs:208-226` | **设了就独占**：只扫该目录的 `.dll`（排序）；不再扫 `%APPDATA%`、`<exe>/extensions`、`<exe>/kite_ext_*.dll`。`user_installed` 仍按 `path.starts_with(%APPDATA%\Kite\extensions)` 判定，所以该目录下的扩展不会显示“卸载” |
| （新增，基线无）`KITE_PLUGIN_DIR`、`KITE_DATA_DIR`、`--no-hotkey`、`--version` | prompt Phase 2/4 | 新能力，需实现并记录；`--version` 在私有桌面脚本里断言输出；`--no-hotkey` 替代/补充 `KITE_TEST_MODE` 的隔离 |

### A.3 搜索、排序、计算器、主界面

- **查询判定**：`recompute` 先 `content.trim()`；trim 后为空 → 首页模式（`home_limit=48`、`reload_home`、滚到 0），否则清 `home_total` 并走查询。
- **查询构造**：先生成计算器候选（若有），再 `kite_core::rank(&all_items, &query, &usage)`，合并后 `truncate(80)`；`cursor` 夹到 `len-1`（若为空则 `saturating_sub(1)` 得 0）；滚到 0。`rank` 负责中/英/全拼/首字母/多词/使用频率（在 `kite-core`，不搬）。
- **索引装配**：`all_items` = `compose_apps(shortcuts, uwp)` → 每个 `enabled` 扩展的 `search_items(ext_index)` → `system_tools` → `settings_pages` → `builtin_commands`；`app_count`=apps 数。`rebuild_index` 只保留 `all_items[..app_count]` 再重加后三段（不重扫 apps）。`apply_app_list` 比较新旧 apps 相同则直接返回，否则保留当前选中 id、替换 app 段、`recompute`、若 id 还在结果里恢复 cursor。
- **搜索条目**：`SearchItem` 的公开字段为 `id/title/subtitle/category/icon/accent/action`（另有私有 `names/keywords/full_keys/initial_keys`；`SearchItem::new` 末两项参数是 `alt_names` 与 `keywords`，会拆分逗号、转小写并建拼音全拼/首字母索引）。扩展条目的 `id = ext:{extension_id}:{command.keyword}`（`plugins.rs:139`）；`title=command.title`；`subtitle=command.subtitle` 为空则 descriptor.description；`category=Extension`；`icon/accent` 命令优先、缺省回退 descriptor；`alt_names` = 扩展名 + 关键字 + 别名，`keywords` = 别名 + 关键字小写 + 扩展名小写（`plugins.rs:117-154`）。`Action::OpenExtension{ext_index, command_index}` 的 `ext_index` 是 `extensions` 向量下标（不是 `all_items` 下标）。
- **后台重扫**：`refresh_installed_apps`（752-802）在启动、每次 `show`、关闭设置时调用；`in_flight` 时置 `pending`，结束后再跑一次；`last_start_apps_fetch` 控制 PowerShell 3s 节流；线程先发 `Shortcuts`（`.lnk`），如需再 `fetch_start_apps()` 并 `save_start_apps_cache`（非空才存）后发 `StartApps`；UI 侧更新字段并 `apply_app_list`。
- **首页排序**（`kite-core/src/home.rs`）：收藏按 `settings.favorites` 顺序（去重、跳过不存在 id）→ 其它按 usage `uses` 降序 → `last_used` 降序 → `all_items` 原索引升序；未用过的按索引顺序排最后。首页条目来自整个 `all_items`（含扩展命令、工具、设置页、命令），不仅是应用。
- **首页分页**：初始 `home_limit=48`；`home_total = ordered.len()`；`results = take(home_limit)`；滚到 140px 内且 `results.len()<home_total` 时 `load_more_home`（`home_limit += 48`，`reload_home` 保留 `cursor` 合法、**不**重置滚动）；`reload_home` 不改变 `home_limit`；`recompute` 空查询时重置 48 并滚到 0。收藏切换/重排也调用 `reload_home`（保留滚动）。
- **首页网格交互**：见 4.2.6；`grid_cols` 默认 6，每帧按窗口宽重算；`Up/Down` 步长 = `grid_cols`，`Left/Right` ±1，全都不循环，且只改 cursor + `scroll_to_item`；hover 改 cursor；点击只在“非扩展、非设置、查询为空”时激活；右键规则同结果列表。
- **空态文案**：首页空：“主界面还是空的” / “在搜索结果中右键收藏，或使用过的应用和工具，都会出现在这里”；无结果：“没有找到「{query}」” / “试试应用名、拼音首字母，或输入 mon / timer 后按回车打开扩展”（见 4.2.7）。
- **计算器**：`kite_core::calc::evaluate(&query)` 对 trim 后整串求值；`title="= {value}"`、`subtitle="{query}  ·  回车复制结果"`、`icon="="`、`accent=0x22D3EE`、`Action::CopyText(value)`；回车写剪贴板 + `usage.record("calc:inline")` + notice `已复制计算结果：{text}`，**不隐藏**；不持久化、不可收藏、无右键菜单。

### A.4 收藏与右键菜单（规则 + 文案 + 条件）

- 判定函数（`launcher.rs:122-128`）：
  - `can_favorite_item(item) = item.category != Category::Calculator`；
  - `supports_context_menu(item) = matches!(action, Action::LaunchShortcut(_) | Action::Spawn{..}) || can_favorite_item(item)`。
  - 结果：计算器（`CopyText`, Calculator）不弹菜单；`OpenSettings`/`Hide`/`OpenExtension`/`OpenUri`/`LaunchAppId` 等非 LaunchShortcut/Spawn 的条目**可收藏**，菜单只有“收藏/取消收藏”；`OpenUri`（设置页、工具 .msc）**不能**“打开文件位置/管理员启动”；`LaunchAppId`（UWP）也不可 reveal/admin（旧版如此）。`OpenExtension`（Category::Extension）可收藏，只显示收藏项。
- 右键入口：结果行/首页 cell 的 `on_mouse_down(Right)`：若 `active_extension.is_some() || settings_open` 直接忽略；否则 `supports_context_menu` 为假 → `context_menu=None`；为真 → `cursor=index`、`context_menu=Some({index, position: event.position})`。
- 菜单渲染（`render_context_menu` 5229-5364）：宽 188；rows = 收藏(0/1)+reveal(0/1)+admin(0/1)，rows==0 返回 None；`menu_h = 10 + rows*32 + (rows-1)*2`；x 夹到 `[8, viewport.w-188-8]`，y 夹到 `[8, viewport.h-menu_h-8]`；每项高 32、px 8、gap 9、圆角 5、12.5px、hover `white(0x10)`；用 `on_mouse_down(Left)` + `stop_propagation` 执行。
- 项与顺序：
  1. `#ctx-favorite` / `#ctx-unfavorite`：文案 **“收藏”** / **“取消收藏”**；`icons/star.svg`（已收藏用 accent 色，否则 muted）。点击 `run_context_action(ToggleFavorite)`。
  2. `#ctx-reveal`：**“打开文件位置”**，`icons/folder.svg`，条件 `can_reveal = LaunchShortcut | Spawn`。
  3. `#ctx-admin`：**“以管理员身份启动”**，`icons/shield.svg`，条件同 `can_reveal`。
- 菜单打开时的关闭规则：全窗 `#ctx-backdrop`（`black(0x01)`）左键或右键清空；`Up`/`Down`/`Enter`/`Backspace`/`Esc` 都是“只关菜单并返回”（不触发底层动作）；`Delete`/`Left`/`Right`/`Home`/`End`/Ctrl+* 不专门处理；点菜单项先 `take()` 再执行。
- `run_context_action`（5150-5184）：`ToggleFavorite` → `toggle_favorite`（不隐藏、不记录 usage）；`Reveal` → 后台任务 `kite_core::launch::reveal_in_explorer`，状态 **`正在打开 {title} 的位置`**，不记录 usage；`RunAsAdmin` → 后台任务 `kite_core::launch::run_as_admin`，状态 **`正在以管理员身份启动 {title}`**，成功记录 usage。二者都走 `launch_in_background`（若已有 `launching` 则直接忽略）。
- 收藏切换 `toggle_favorite`（5189-5206）：不可收藏直接返回；已在 favorites → 移除 + save + notice **`已移除收藏：{title}`**；否则 push + save + notice **`已收藏：{title}`**；仅当查询为空时 `reload_home()`（搜索结果列表不动、不跳滚动/光标）；`cx.notify()`。
- 收藏重排 `move_favorite(from,to)`（5210-5227）：两者都须在 favorites 范围内且 `from != to`；`remove(from)` + `insert(to, id)` + save；仅查询为空时 `reload_home`、把 cursor 移到被移动项在新结果中的位置、notice **`已调整收藏顺序`**。`from` 是 `favorites` 下标（首页 cell 的 `favorite_position`），不是 `results` 下标。
- 收藏拖拽（4828-4858）：只有命中的收藏 cell 可拖；payload `FavoriteDrag{from,title,icon,accent,image}`；拖动预览 `FavoriteDragPreview`（112 宽、图标 44、标题 12、`panel_background`、`tint(ACCENT,0x70)` 边、0.9 透明）；`drag_over` 目标非自身时 `tint(ACCENT,0x22)` 底 + `tint(ACCENT,0x90)` 边；drop 调 `move_favorite(drag.from, fav_pos)`。非收藏项既不能拖也不能作为落点。
- 收藏数据结构：`settings.json` 的 `favorites: Vec<String>`（item id，含 `ext:`/`setting:`/`tool:`/`cmd:` 等）；顺序即首页顺序；无其它字段。

### A.5 启动流程、提示与 toast（`activate_item` 2445-2507、`launch_in_background` 2514-2565）

- `activate_item` 分派：
  - `Action::CopyText(text)`：写剪贴板、`usage.record(item.id)`、notice **`已复制计算结果：{text}`**、`cx.notify()`；**不隐藏窗口**。
  - `Action::OpenExtension{ext_index,command_index}`：取扩展/命令；`keyword = command.keyword.to_lowercase()`；`terms = command.keywords + keyword`；`raw = content.trim()`、`entered = raw.to_lowercase()`；找 `typed_trigger`：`entered == term` 或 `entered.strip_prefix(term)` 后以**空白**开头。找到 → `trigger = term`，`args = raw[term.len()..]`（保留原大小写，去掉前导空白后 trim）；找不到（从只输入前缀的结果打开）→ `set_content_silently(keyword)`，`trigger=keyword`、`args=""`；随后 `open_extension(ext_index, command_index, trigger, args, cx)`。
  - `Action::OpenSettings` → `open_settings`；`Action::Hide` → `hide`。
  - 其它 action（`LaunchShortcut`/`LaunchAppId`/`OpenUri`/`Spawn`）→ `launch_in_background(window, cx, Some(item.id), format!("正在启动 {}", item.title), || kite_core::launch::execute(&action).map_err(|e| format!("启动失败：{e}")))`。
- `launch_in_background`：
  - **重入保护**：`if self.launching.is_some() { return; }`（重复回车/右键在启动中会被静默忽略）。
  - `self.launching = Some(status); self.notice = None; cx.notify();`
  - 新线程跑 `job()`，`async_channel` 回传；`cx.spawn_in(window, ...)` 等结果 → `cx.update_root` 找到 `Launcher` → 清 `launching`。
  - 成功：若有 `usage_id` 则 `usage.record`；`!hidden` 则 `hide(window, cx)`，已隐藏则 `cx.notify()`（不会把隐藏窗拉出来）。
  - 失败：若 `hidden` 则 `show(window, cx)`；`notice = Some(error)`（错误来自 job，如 `启动失败：…` / `无法打开文件位置：…`）；`cx.notify()`。
  - 状态文案：普通启动 **`正在启动 {title}`**；打开位置 **`正在打开 {title} 的位置`**；管理员启动 **`正在以管理员身份启动 {title}`**。
  - 成功记录 usage 的 action：普通启动（`Some(item.id)`）、管理员启动（`Some(item.id)`）；Reveal 不记录（`None`）；CopyText 在 `activate_item` 里自己记；扩展打开时 `open_extension` 用 `ext:{id}:{keyword}` 记录。
- 启动中 toast：`render_launching_toast`（见 4.2.17）——右下角、3 点脉动、`正在启动 …`；**只要 `launching` 非空就显示**（优先于 notice）。
- `notice` 错误色判定（toast）：含 **“失败”“无法”“错误”“取消”“不支持”** 任一 → WARN；否则 SUCCESS。设置 footer：只含 **“失败”“无法”“错误”** → WARN；否则 SUCCESS。
- `render_toast` 优先级：`settings_open` → 不画；`launching` → 启动中 toast；`notice` → 状态胶囊；`extension_errors` 非空 → `"{n} 个扩展加载失败，可在设置中查看"`（error）；`hotkey_error` → 该文本（error）；否则不画。右键菜单开着时不画 toast（`render` 5909-5913）。
- `restart_hint`：仅在 toggle 扩展（906）、卸载无法立即删（962）、安装有延迟文件（1048）、重启失败（1497）时置 `true`；**没有复位逻辑**（进程内一旦置位就保持）。设置 footer 的“重启 Kite”按钮高亮并可直接点；重启成功 `relaunch()` + `cx.quit()`，失败 `notice = "重启失败：{error}"` + `restart_hint=true`。
- 其它 notice 文案：`toggle_extension` → **`已启用 {name}，重启 Kite 后生效`** / **`已禁用 {name}，重启 Kite 后生效`**（并 `restart_hint=true`，尽管启用/禁用已立即 `rebuild_index`，仍提示重启）；`uninstall_extension` → **`已卸载 {name}`**（文件立即删成功）或 **`已卸载 {name}，重启 Kite 后清理残留文件`**（`restart_hint=true`）；`install_local_paths` → 开始 **`正在安装扩展…`**；`finish_install` → **`已安装 {label}`** / **`已安装 {label}，部分文件需重启 Kite 后生效`** / **`已安装 {label}，重启 Kite 后替换旧版本`**（`installed_files` 空且 `deferred>0`；`label` 规则见 A.6）；`install_repo` 开始 **`正在下载 {repo_full_name}…`**；失败 **`安装失败：{error}`** / 本地多文件 **`安装失败：{a}；{b}`**（多文件成功+失败时在已有 notice 后加 **`（{joined}）`**）；`open_extension` 失败 **`无法打开扩展：{extension_name}`**；`restart_launcher` 失败 **`重启失败：{error}`**；`copy_guide_prompt` → **`已复制插件开发提示词，可粘贴给任意 AI Agent 并替换需求占位`**；`toggle_setting(Autostart)` → **`已开启开机自动启动`** / **`已关闭开机自动启动`** / 注册表错误原文；`begin_hotkey_record` → **`请按下新的快捷键，按 Esc 取消`**；`abort_hotkey_record` → **`已取消修改快捷键`**；热键相关见 A.8。
- `clear_query` / `refresh_after_edit` / `open_settings` / `close_settings` / `show` / `hide` / `reset_session` 都会清 `notice`；`on_plugin_close` / `close_extension_state` **不**清 notice；`open_extension` 成功时清 notice；`hide`/`reset_session` 还会清 `launching`（若启动中调用 hide 由 `launch_in_background` 成功路径触发，随后置 None）。
- 剪贴板：`ClipboardItem::new_string`、`cx.write_to_clipboard`；读 `cx.read_from_clipboard().and_then(|i| i.text())`；粘贴时 `\n`/`\r` 替换为空格。

### A.6 扩展生命周期、触发与旧 ABI 细节

- **触发**：输入关键字只过滤结果，**不会自动打开**扩展视图；必须在结果中回车或点击（`refresh_after_edit` 1950-1954 注释明确）。`match_trigger` 是 dead code。
- **进入**：`activate_item` → `open_extension`（1684-1744）校验 `extensions.get(ext_index)` 且 `enabled`、`commands.get(command_index)`；`plugins::open_extension_view` 调 `HostView::open(cx, descriptor, command_index, args, on_close)`；若 `open_extension_view` 返回 None（索引失效）→ notice `无法打开扩展：{extension_name}`；扩展初始化/渲染失败则由 `HostView` 内部 `catch_unwind` 显示错误视图，不返回 None；成功：记录 usage `ext:{id}:{keyword}`、`active_extension=Some(...)`、`suppressed_trigger=None`、`notice=None`、`size_dirty=true`、`refocus_requested=true`。
- **关闭**：
  - `close_extension_state(suppress)`（1674-1682）：`take()` active；若 suppress → `suppressed_trigger = Some(content.trim().to_lowercase())`；`size_dirty=true`；drop（HostView drop 调 DLL destroy）。
  - 扩展自己调 `ExtensionHost::close` → `on_plugin_close`（1797-1806）：`close_extension_state(true)`、`refocus_requested=true`、`cursor=0`、`recompute`、notify。**不修改查询**（触发词保留在搜索框）。
  - 用户 `Esc` → `close_extension_by_user`（1809-1819）：同 `close_extension_state(true)` + refocus + cursor 0 + recompute；返回 true。**保留当前查询**（触发词仍在输入框），可再次回车进入。
  - 编辑查询（`refresh_after_edit` 1936-1946）：trim 后小写；若 `trimmed != trigger` 且不是 `trimmed.strip_prefix(trigger)` 后以 `' '` 开头 → `close_extension_state(false)`。**注意**：该检测只在普通输入路径生效；扩展激活时 `replace_text_in_range`/`on_backspace` 等只转发 `INPUT_*` 给 DLL，不会修改宿主 `content`（旧 `ExtensionHost` 也没有 `set_query`）。所以“扩展内 Backspace 删除关键字并退出”在旧版并非宿主自动行为，而是依赖扩展自己对输入的处理/调用 `close`；README 该描述与宿主实现不完全一致。新 ABI 下关键字由宿主生命周期管理、插件在 `ui` 中直接消费输入，需按 prompt §4 统一设计。
  - `hide`/`reset_session`：`close_extension_state(false)`（清空查询等）。
  - 扩展输入转发 tag（`input_element.rs:36-51`）：`TEXT=0, BACKSPACE=1, DELETE=2, LEFT=3, RIGHT=4, SELECT_LEFT=5, SELECT_RIGHT=6, UP=7, DOWN=8, HOME=9, END=10, SELECT_ALL=11, PASTE=12, COPY=13, CUT=14, ENTER=15`；`TEXT` 携带 UTF-8 文本；`replace_and_mark_text_in_range`（IME 预编辑）**不**转发，只有提交后的 `replace_text_in_range` 才转发 `TEXT`。
  - 扩展打开时用户输入：`replace_text_in_range` 在 `active_extension.is_some()` 时转发 `INPUT_TEXT`；`replace_and_mark_text_in_range` 在扩展态**直接 return**（不把 IME 中间态塞进扩展，只提交最终文本）；所有编辑/移动键转发对应 `INPUT_*` tag（见 4.3）。
  - `open_extension` 时 `content` 可能被 `set_content_silently(keyword)` 归一化（从非关键字前缀结果打开的情况）。
- **旧 ABI 导出与校验**：
  - 必需：`kite_extension_entry_v1() -> *const ExtensionDescriptor`；缺 → **`{path} 不是有效的 Kite 扩展（缺少入口符号）: {err}`**；描述符空 → **`{path} 的扩展描述符为空`**；ABI 不兼容 → **`{path} 使用不兼容的扩展 ABI（扩展 {major}.{minor}，启动器 {major}.{minor}），请重新编译扩展`**；无 id → **`{path} 未声明扩展 id`**；无有效命令 → **`{path} 没有声明任何命令关键字`**；`Library::new` 失败 → **`无法加载 {path}: {err}`**。
  - 可选：`kite_extension_input_v1`、`kite_extension_caret_v1`、`kite_extension_mouse_v1`；缺省则扩展收不到对应事件（不报错）。
  - `HostView::open` 初始化错误文案（SDK）：`命令索引 {n} 超出范围（desc: {id}）`、`扩展初始化返回了空指针`、`扩展初始化失败：{panic}`；渲染 panic：`扩展渲染时发生错误` + panic 信息。SDK 用 `catch_unwind` 包住 create/render/destroy；`Drop` 调 destroy（也 catch）。
  - 旧 SDK 版本：`SDK_VERSION=0.1.0`；ABI 1.2。**迁移后**：ABI v1（`lumen_plugin_*`，`ABI_VERSION=1`，`CPUI_VERSION="0.4.2"`）；加载器发现只有 `kite_extension_entry_v1` 而没有 `lumen_plugin_abi_version` 时必须专门报 **“此扩展基于旧版 GPUI 协议，请升级到 CPUI 版本”**（prompt §2 明确结论），不要报“缺少 lumen_plugin_abi_version”。
- **发现顺序/去重**（`plugins.rs:206-275`）：若 `KITE_EXTENSIONS_DIR` 有值 → 只扫该目录；否则 `%APPDATA%\Kite\extensions` → `<exe>/extensions` → `<exe>/kite_ext_*.dll`；每组内按文件名排序、canonicalize 去重；`load_extensions` 再按扩展 `id` 去重（先到先得）；`enabled = !disabled.contains(id)`；`user_installed = path.starts_with(user_dir)`；`skip_paths` 跳过待删文件；加载失败进 `errors`（UI 红条与 toast 兜底）。
- **启用/禁用**（`toggle_extension` 888-913）：切 `extension.enabled`；更新 `settings.disabled_extensions`（启用移除、禁用 push 去重）；save；`rebuild_index`（立即从搜索索引增删）；`restart_hint=true`；notice 见 A.5。
- **卸载**（`uninstall_extension` 915-966）：从 `extensions` 移除并 push 到 `retired_extensions`（保持 DLL 映射）；从 `disabled_extensions` 移除 id；从 `extension_sources` 移除对应文件（忽略大小写）；尝试 `fs::remove_file`：成功或 NotFound → 立即成功；失败 → 把路径加 `pending_delete`；清理指向该路径的 `pending_replace`（并删掉 `.new` 暂存）；save；`reload_extensions`（会关闭当前扩展、把旧列表全部移入 retired、按 skip=settings.pending_delete 重新加载、重扫错误、rebuild）；notice/restart 见 A.5。**注意**：卸载会 `reload_extensions`，其内部 `retired_extensions.extend(old)` 会把剩余扩展也“退休”并重新 `Library::new` 加载一份新副本；旧列表的 DLL 保持映射。
- **重载**（`reload_extensions` 868-886）：`close_extension_state(false)`；旧 `extensions` 全部进 `retired_extensions`；`load_extensions(disabled, pending_delete)`；更新 `extensions`/`extension_errors`；`rebuild_index`。
- **安装完成**（`finish_install` 968-1102）：
  - 把 `outcome.deferred` 的 `(from,to)` 去重写入 `settings.pending_replace`；
  - 收集 `touched_files` = `installed_files` + deferred 的目标文件名（忽略大小写去重）；
  - 更新/插入 `settings.extension_sources`：按文件（忽略大小写）找 `source`，repo/tag 变化则更新；否则 push `{file, repo, tag}`；有变化才 save；
  - `version = update::normalize_version(tag)` 非空则 `market.versions.insert(repo, Ready(version))`；
  - `reload_extensions`；对 `outcome.installed_files` 命中的扩展，若之前 disabled → 启用并从 `disabled_extensions` 移除、save、rebuild；
  - `deferred_count>0` → `restart_hint=true`；
  - `label`：本地安装（repo 空）→ 用已加载扩展的 `name [version]`，找不到回退首个文件名或 “扩展”；远程 → repo 名（`full_name` 最后一段）+ `tag`；
  - notice 三种文案见 A.5。
- **本地安装**（`install_local_paths` 1105-1163）：空路径返回；`notice="正在安装扩展…"`；每路径线程里 `market::install_local_file`；全部完成后统计：成功逐个 `finish_install`（后一个 notice 覆盖前一个，最终为最后一个扩展的安装结果）；错误合并：多文件时每条 `"{文件名}：{error}"`，单文件 `error`；`errors` 非空：若 `installed==0` → notice `安装失败：{joined}`；否则在当前 notice 后追加 `（{joined}）`；notify。
- **商店安装**（`install_repo` 1165-1194）：`market.busy_repo` 有值则忽略；设 busy、notice `正在下载 {repo}…`、notify；线程 `market::install_from_release(&repo)`；回来后清 busy；成功 `finish_install`，失败 `notice="安装失败：{error}"`。
- **扩展加载失败**：`load` 错误既 `eprintln!("[kite] 扩展加载失败: {error}")`（初始 408、重载 880）也存 `extension_errors`；toast 兜底；管理页红条；状态提示 `"{n} 个扩展加载失败，可在设置中查看"`。

### A.7 扩展管理 / 扩展商店 / 安装的文案与规则

**扩展管理（已安装）**

- 搜索占位符：**`搜索已安装的扩展（名称、关键字、作者）`**；清除按钮；查询上限 60 字；匹配 id/name/author/description/命令 keyword/title/keywords（忽略大小写 contains）。
- 计数：`已安装 {n} 个扩展` / `匹配 {matched} / {n} 个扩展`。
- 标题行：“扩展管理” + “将扩展的 .zip 安装包或 .dll 文件拖入窗口即可安装”。
- 行：名称、`v{version} · {author} · 用户安装`（或去掉“· 用户安装”）、描述、keyword chips；开关；`更新中…` / `更新到 v{latest}` / `重启生效`；`卸载`（仅 user_installed）；禁用行 opacity 0.6。
- 更新判定：`latest_version_for_repo(repo)` 仅 `Ready(v)`；`installed_version_for_file(file)` = 第一个文件名（忽略大小写）匹配的扩展的 descriptor.version；`update_available = is_newer(latest, installed)`；`source_repo_for_file`：先 `extension_sources`（file 匹配；repo 空→None），否则 `market.repos` 里 `expected_dll_name(repo)` 匹配 `full_name`；`file_pending_replace(file)`：`pending_replace[].to` 的文件名匹配。
- 空态：“未发现扩展。到「扩展商店」安装，或将扩展的 .zip / .dll 文件拖入窗口安装。” / `没有找到与“{query.trim()}”匹配的已安装扩展`；错误行永远显示（不受过滤）。

**扩展商店**

- 搜索占位符：**`搜索扩展（名称、描述、作者）`**；查询追加到 `topic:kite-ext ` 后（空格连接，trim）；输入防抖 420ms；切标签/刷新/排序触发搜索；`market_generation` 丢弃过期响应。
- 排序：`MarketSort::Stars` = **“Star 最多”**（`sort=stars&order=desc`）；`MarketSort::Updated` = **“最近更新”**（`sort=updated&order=desc`）；chips 激活态 accent；切换同排序且已加载且非 loading 时忽略；否则滚到顶部并立即搜索。
- 刷新：文案 `刷新` / `搜索中…`；点击时 loading 中忽略；`refresh_market` 清掉非 `Ready` 的版本缓存后立即重新搜索（0ms）。
- 标题/计数：“扩展商店 · GitHub topic: kite-ext”；`已加载 {repos.len()} / 共 {total_count} 个仓库`（has_more）或 `共 {total_count} 个仓库`（loaded 且非空）；空/未加载时不显示计数。
- 状态：加载中 → “正在从 GitHub 搜索 kite-ext 主题的扩展仓库…”；错误 → WARN 条 error；空且 loaded → “暂未找到包含 kite-ext 主题的仓库”（无查询）/ `没有找到与“{query.trim()}”匹配的扩展仓库`（有查询）+ 复制提示词按钮“没有找到想要的扩展？复制开发指引提示词，粘贴给任意 AI Agent 帮你开发扩展”。
- 仓库行：`full_name`、`v{latest}`（若有 Ready 版本）、`★ {stargazers_count}`、描述（空 → “（该仓库没有填写简介）”）；状态文字（已安装时）：`待重启生效`（ACCENT）/ `可更新 v{latest}`（WARN）/ `已安装`（SUCCESS）；按钮：busy → `安装中…`（未安装）/`更新中…`（已安装，非交互）；pending_restart → `重启生效`（点击 restart）；否则 `更新`（可更新）/`重新安装`（已安装）/`安装`；`any_busy` 时其余安装按钮 50% 透明（仍可点）。
- 分页：`PAGE_SIZE=30`；`has_more` 由 `fetched==30 && page*30 < min(total,1000)`；滚到距底 ≤180px 自动 `load_more_market`；footer 状态依次：`正在加载更多…` / error+`重试` / `has_more ? 加载更多` / `已加载全部结果`。`load_more_market` 条件 `!loading && !loading_more && has_more && page>0`；追加 `full_name` 去重；`page=next_page`，更新 `total_count/has_more`；错误置 `market.error`（保留已有 repos，footer 显示 error+重试）。
- 版本缓存：`ensure_market_versions` 对 `market.repos` + `settings.extension_sources[].repo` + `user_installed` 扩展的 `source_repo_for_file` 收集待查 repo（去重、忽略大小写）；先全部置 `Loading`；线程逐个 `market::latest_tag`；遇错误含“频繁”/“受限”则标记后续为 `Err("rate limited")` 并停止请求；成功→`normalize_version` 非空 `Ready` 否则 `Unavailable`；任何 Err → `Unavailable`；`VersionState::Unavailable` 不显示版本徽标/更新按钮；`refresh_market` 保留 `Ready` 清其余重试。
- 来源回填 `adopt_market_sources`：对每个 `market.repos`，若 `expected_dll_name(repo)` 与某个 `user_installed` 扩展文件匹配且 `extension_sources` 无该文件 → push `{file: expected, repo: full_name, tag: ""}` 并 save。`expected_dll_name(repo) = "{repo.name 或 full_name 末段，'-'→'_'，小写}.dll"`（97-104）。
- `copy_guide_prompt`：写 `GUIDE_PROMPT` 到剪贴板；notice 见 A.5。入口：商店标题栏常驻按钮“复制开发提示词”（clipboard.svg）与空态按钮。
- GitHub API 错误文案（`format_http_error` 395-409）：403/429 且 message 含 “rate limit” → `GitHub API 请求过于频繁（未登录时每分钟最多 10 次搜索），请稍后重试`；403/429 其它 → `GitHub API 请求受限，请稍后重试`；422 → `搜索条件无效：{msg}`；404 → `未找到对应的 GitHub 仓库`；其它有 msg → `GitHub API 返回错误（HTTP {status}）：{msg}`；无 msg → `GitHub API 返回错误（HTTP {status}）`。网络层错误：`无法初始化网络组件（错误 n）`/`无法连接 {host}（错误 n）`/`无法创建网络请求（错误 n）`/`发送网络请求失败（错误 n）`/`等待 {host} 响应失败（错误 n）`/`读取响应失败（错误 n）`/`读取响应数据失败（错误 n）`；`latest_release` 404 → “该仓库还没有发布 Release”；tag 空 → “最新 Release 没有版本标签”；解析失败 → `解析 Release 失败：…`/`解析 GitHub 搜索结果失败：…`。
- 仓库安装 `install_from_release`：repo 非法 → “无效的仓库名称”；无 zip → “最新 Release 中没有可安装的 zip 资源”；>128MB → “Release 资源超过 128 MB，已取消下载”；`pick_asset` 优先名字含 “windows” 的 zip，否则第一个 zip；下载失败 → “下载失败（HTTP n）”/“下载到的文件为空”；zip 保存在 `%APPDATA%\Kite\extensions\.install-{pid}-{nanos}.zip`，解压到 `.staging-{stamp}`，递归收集 `.dll`（排序），要求至少 1 个通过 `validate_extension_dll`（否则“压缩包中没有找到有效的 Kite 扩展 DLL”）；空 → “压缩包中没有找到扩展 DLL”；解压用 `C:\Windows\System32\tar.exe -xf zip -C dest`（或 PATH 的 `tar.exe`，`CREATE_NO_WINDOW`）；失败 → “无法调用系统解压工具：…”/“解压安装包失败[：stderr]”；安装完删除 staging。
- 本地安装 `install_local_file`：只接受 `.zip`/`.dll`（否则“只能安装 .zip 或 .dll 文件”/“仅支持 .zip 或 .dll 文件”）；>128MB → “安装文件超过 128 MB，已取消安装”；`.dll` 先 `validate_extension_dll`，失败 → `{name} 不是有效的 Kite 扩展：{err}`；`.zip` 走同一 zip 安装。
- 落盘 `install_dll_files`：目标 `%APPDATA%\Kite\extensions\{file_name}`；源与目标 canonicalize 相同 → 视为已安装（不复制）；`fs::copy` 成功 → `installed_files.push`；失败 → 写 `{file_name}.new`（失败则 “无法写入扩展文件 {file_name}: {err}”）并 `deferred.push((new_path, destination))`。`InstallOutcome{repo, tag, installed_files, deferred}`。

### A.8 设置页、热键录制、关于、更新

- 设置打开（`open_settings` 2068-2097）：关菜单；若已开直接返回；关扩展；清 content/选区/IME/is_selecting/notice；`settings_open=true`、`settings_pinned=false`、`settings_tab=General`、两个搜索焦点 false；`hitkit::set_standalone_window(window, true)`；`center_on_cursor_monitor(window, WIN_H_EXT)`；`size_dirty=true`；若市场未加载且不在 loading → `refresh_market`；`ensure_market_versions`；`window.activate_window`。
- 设置关闭（`close_settings` 2099-2118）：`cancel_hotkey_record`；`set_standalone_window(false)`；居中 `WIN_H_COMPACT`；`settings_open=false`、`settings_pinned=false`、焦点 flags false、`notice=None`、`size_dirty=true`、`refocus_requested=true`、`cursor=0`、`recompute`、`refresh_installed_apps`。**不清空 content**（打开设置时已清空）。
- 关闭按钮/X（设置标题栏）调用 `hide`（整窗隐藏，不是回搜索）；`Esc` 调 `close_settings`（回搜索）。`hide` 时若 settings_open 先 `set_standalone_window(false)`。
- 置顶（`toggle_settings_pin`）：`settings_pinned = !`；`hitkit::set_topmost(window, pinned)`；仅用于设置页（分离窗有自己的 pin，初始 false）。
- 设置标签：`set_settings_tab`（1468-1487）：同标签忽略；若正在录制 → `cancel_hotkey_record` + `notice=None`；切 tab；滚到顶；`installed_search_focused = tab==Extensions`、`market_search_focused = tab==Market`；切到 Market 且市场未加载未 loading → `refresh_market`；Extensions/Market → `ensure_market_versions`。
- 热键录制（详见 4.2.11 与下）：
  - 进入 `begin_hotkey_record`（2152-2172）：已在录制则忽略；`hotkey_recording=true`；`hotkey_before_record=Some(settings.hotkey.clone())`；`hotkey::unregister()`（释放当前全局热键，避免按下旧组合把窗口切走）；`cx.intercept_keystrokes` 全局拦截并 `cx.stop_propagation()`，把 `Keystroke` 交给 `on_hotkey_record_keystroke`；`notice="请按下新的快捷键，按 Esc 取消"`。
  - 录制中按 `Esc`（无任何修饰键）→ `abort_hotkey_record`：cancel（恢复旧热键注册）+ `notice="已取消修改快捷键"`。**Esc 带修饰键不取消**，会作为候选组合尝试注册。
  - `Hotkey::from_keystroke`（hotkey.rs:110-131）：读 `key` 与 modifiers；`SHIFTED_SYMBOLS`（!→1、@→2、…、?→/）映射回基础键并把 shift 置 true；`normalize_key` 校验 VK 可表示；不可表示 → `None` → notice **“不支持的按键，请使用字母、数字、功能键或方向键等”**（不退出录制）。
  - 合法但 `!has_modifier()` → notice **“快捷键需包含 Ctrl、Alt、Shift 或 Win 中的至少一个修饰键”**（不退出录制）。
  - 合法且有修饰键：退出录制（`hotkey_recording=false`、`hotkey_record_sub=None`、`hotkey_before_record=None`）；`hotkey::register(&spec)`：
    - 成功：`settings.hotkey = spec.to_config()`、save、`hotkey_error=None`、notice **`已更新全局快捷键为 {spec.display()}`**（如 `Alt + Space`）。
    - 失败：`notice = "无法设置快捷键：{error}"`；`restore_hotkey_after_record()` 重新注册旧热键；若恢复也失败 → `hotkey_error=Some(restore_error)`。
  - 取消/退出录制（非 Esc）：`cancel_hotkey_record`（切 tab、关设置、hide/reset_session 时）→ 不设 notice（但切 tab 后 `notice=None`；hide/reset 清 notice）；`abort_hotkey_record`（Esc 或“取消”按钮）→ `notice="已取消修改快捷键"`。
  - 恢复 `restore_hotkey_after_record`：取 `hotkey_before_record`（没有则 settings.hotkey）；`Hotkey::parse` 失败 → `hotkey_error=Some("无法解析快捷键配置：{previous}")`、返回 None；注册成功 → `hotkey_error=None`；注册失败 → `hotkey_error=Some(error)` 并返回 error。
  - 注册错误文案（`hotkey::register`）：无修饰键 → `快捷键至少需要包含 Ctrl、Alt、Shift 或 Win 中的一个修饰键`；未知 key → `不支持的按键：{key}`；通道未初始化 → `热键通道尚未初始化`；线程失败 → `无法创建热键线程：{err}`；`RegisterHotKey` 错误码 1409 → `{display} 已被其他程序占用`；其它 → `无法注册 {display}（错误 {code}）`；2s 超时 → `注册 {display} 超时`。
  - 启动时：`hotkey_error` 来自 `register_config(settings.hotkey)`（main.rs:139-147）；设置页热键行显示 `注册失败：{error}`；主面板以 toast 显示该错误（`render_toast` 兜底）。
- 开机自启：`AppSettings::load` 用 `autostart_registered()` 覆盖文件中 `autostart`（注册表为准）；`set_autostart(true)` 写入 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 的 `Kite` = `"{current_exe}" --hidden`；`set_autostart(false)` 删除值（不存在视为成功）。错误：`无法获取程序路径：…`、`无法打开开机启动注册表项（错误 {rc}）`、`无法写入开机启动项（错误 {rc}）`、`无法删除开机启动项（错误 {rc}）`。`toggle_setting` 成功才更新 `settings.autostart` 并 save。
- 关于行文案见 4.2.12；更新：
  - 仓库 `kite-official/kite`（update.rs:19）；`check` 取 `market::latest_release(REPO)` → `normalize_version`（去前导 v/V + trim）→ 为空报 `最新 Release 没有版本号`；`!is_newer(version, current_version)` → `UpToDate`；否则选安装资产（`KiteSetup-*.exe` 优先，否则第一个 .exe；没有 → `最新 Release（v{version}）中没有找到安装程序 KiteSetup-*.exe`）；size > 256MB → `安装程序超过 256 MB，已取消下载`；返回 `UpdateInfo{tag, version, asset_name, asset_url, asset_size}`。
  - 手动 `check_for_updates`：`checking/downloading/installing` 时忽略；`checking=true`、`error=None`；线程 `update::check`；`apply_update_check` 设 `checking=false`、`checked=true`，成功清 error 并设 available 或 None，失败只记 `error`（不清 `available`）；`UpToDate` 时清 `available` 与 `error`，`Available` 时设 `available` 并清 `error`。
  - `install_update`：无 available 或 downloading/installing 时忽略；`downloading=true`、error=None；线程 `download_setup`（`market::download` → `%TEMP%\KiteSetup-{version}.exe`）→ `run_installer`（`/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS`）；成功：`downloading=false`、`installing=true`、notice **“安装程序已启动，Kite 即将重启…”**、等 900ms → `cx.quit()`；失败：`downloading=false`、`error=Some(error)`。
  - 静默启动检查：`Launcher::new` 487-518，`KITE_TEST_MODE` 时跳过；成功后 `apply_update_check`；失败（线程/channel）静默。
  - `is_newer`：按 `.`/`-`/`+` 切前 3 段、每段 `parse::<u64>().unwrap_or(0)`，逐段比较（`0.3` 视为 `0.3.0`，不比 `0.3.0` 新）。

### A.9 托盘、单实例、显示/隐藏、重启

- 托盘（`tray.rs`）：窗口类 `KiteTrayIconWindow`、窗口名 `KiteTray`、`TRAY_UID=1`、回调 `WM_APP+1`；tip **`Kite — Alt + Space 呼出`**（硬编码 Alt+Space，不随自定义热键变化）；左键 `WM_LBUTTONUP`/`WM_LBUTTONDBLCLK` → `Show`；右键 `WM_RBUTTONUP`/`WM_CONTEXTMENU` → 弹出菜单：`显示 Kite`（CMD 1）、`设置`（CMD 2）、分隔线、`退出 Kite`（CMD 3）；`TPM_RETURNCMD|TPM_RIGHTBUTTON`，`SetForegroundWindow`/`PostMessageW(WM_NULL)` 的经典处理；`WM_CLOSE` 移除图标并销毁窗口；`WM_DESTROY` → `PostQuitMessage`。`spawn` 最多等 3s 就绪；失败文案 `无法启动托盘线程：…`、`托盘图标初始化超时`、`无法创建托盘消息窗口`、`添加托盘图标失败`。错误进入 `tray_error`（通用页警告条 + eprintln）；测试模式不创建托盘。
- 托盘命令（`on_tray_command` 2053-2062）：`Show` → `show`；`Settings` → `show` 后 `open_settings`；`Quit` → `cx.quit()`（tray task 对 Quit 也直接 quit 并 break）。
- 单实例：互斥名 **`Local\KiteLauncher.SingleInstance.v1`**（`main.rs:46`）；`CreateMutexW(null, 0, name)`，`GetLastError() != ERROR_ALREADY_EXISTS` 为成功；失败 `eprintln!("[kite] 已有实例在运行，退出。")` 后返回；**旧版没有 SetEvent 唤醒**。测试模式跳过互斥。重启时新实例先用 `--wait-pid` 等旧进程退出再抢互斥。
- `show`（2023-2038）：`hidden=false`；`reset_session`；`size_dirty=true`；`recompute`；`refresh_installed_apps`；`refocus_requested=true`；`center_on_cursor_monitor(window, WIN_H_COMPACT)`；`hitkit::show_window`（`SW_SHOWNA` 不抢激活）+ `window.activate_window()`；notify。
- `hide`（2005-2021）：已 hidden 直接返回；若 settings_open → `set_standalone_window(false)`；菜单清空；`hidden=true`；`reset_session`；`size_dirty=true`；`recompute`；notify；`hitkit::hide_window`（`SW_HIDE`）。
- `reset_session`（1982-2003）：取消热键录制；关扩展；清 content/选区/IME/is_selecting/last_layout/last_bounds/suppressed_trigger/notice/launching/context_menu；`settings_open=false`、`settings_pinned=false`、`settings_tab=General`、两个焦点 flag false；`cursor=0`；通知输入变更。**不动** `settings.hotkey`/`hotkey_error`/`extension_errors`/`restart_hint`/`market`/`update`/`extensions`。
- `on_hotkey`（2040-2051）：`hidden` → `show`；否则若 `settings_open` → `close_settings` + `window.activate_window()`（热键把设置切回搜索面板，而不是隐藏）；否则 `hide`。
- 失焦隐藏（5866-5875）：`observe_window_activation` 回调，条件 `!window.is_window_active() && !this.hidden && !this.settings_open` → `hide`；设置页打开时**不隐藏**；分离窗口不在此订阅（其失焦不隐藏）。
- 窗口定位/样式：启动时 `main.rs:170-182` 以主显示器工作区居中（780×514）；每次 `show` 以鼠标所在显示器工作区居中（按 514 期望高）；`open_settings` 居中按 684；`prepare_window` 首次渲染（主窗）/分离窗单独调用；设置页打开时 `set_standalone_window(true)` → `WS_EX_APPWINDOW` + 非 topmost + 任务栏入口，关闭/隐藏设置页时 `set_standalone_window(false)` → `WS_EX_TOOLWINDOW` + `HWND_TOPMOST`；分离窗：`WS_EX_APPWINDOW` + 非 topmost + 普通 z-order，可各自 pin（`toggle_pin` → `set_topmost`）。
- 重启：`restart_launcher`（1493-1502）→ `crate::relaunch()`：`current_exe --wait-pid=<pid>` 启动；成功 `cx.quit()`；失败 `restart_hint=true`、notice `重启失败：{error}`。`relaunch` 错误文案：`无法获取程序路径：…`、`无法启动新实例：…`。

### A.10 拖入安装与测试注入（补充）

- 真实拖入：GPUI `ExternalPaths`，`#ext-drop-overlay` 覆盖整窗（主窗与设置页共用），on_drop → `install_local_paths(paths)`；`install_local_paths` 流程/文案见 A.6/A.7。
- 测试注入（`KITE_TEST_DROP`）：见 A.2；注入用 `PlatformInput::FileDrop(FileDropEvent::{Entered,Pending,Submit})`，位置 `point(px(320.),px(200.))`，先 Entered+Pending、2s 后 Submit；`KITE_TEST_OPEN_SETTINGS` 先开设置。
- 新栈：GPUI 的 FileDrop/ExternalPaths 不再存在；用 `DragAcceptFiles` + 子类化 `WM_DROPFILES`（需 HWND；`DragQueryFileW` 取路径，`DragFinish`）；测试可在私有桌面用 `WM_DROPFILES`/`PostMessage` 注入，或保留等价 `KITE_TEST_DROP` 入口（读路径后直接调用安装函数，不依赖 OLE）；若做不到，降级为设置页“安装本地扩展”文件选择入口并写入 decisions/README（prompt §4 Phase 3）。

### A.11 视觉 token（旧深色，供 CPUI 对照）

| 名称 | 值 / 位置 |
| --- | --- |
| `ACCENT` | `0x7C9CFF`（`theme.rs:7`） |
| `ACCENT_VIOLET` | `0xA78BFA`（8） |
| `ACCENT_CYAN` | `0x22D3EE`（9） |
| `SUCCESS` | `0x34D399`（10） |
| `WARN` | `0xFBBF24`（11） |
| `DANGER` | `0xFB7185`（12） |
| `VIOLET` | `0xA78BFA`（13） |
| `text()` | `rgb(0xF3F5FB)`（15-17） |
| `text_muted()` | `rgb(0x929BB2)`（18-20） |
| `text_dim()` | `rgb(0x626B82)`（21-23） |
| `accent()` / `accent_cyan()` | `rgb(ACCENT)` / `rgb(ACCENT_CYAN)`（24-29） |
| `white(a)` / `black(a)` / `tint(hex,a)` | `rgba((0xFFFFFF<<8) 或 a)` / `rgba(a)` / `rgba((hex<<8) 或 a)`（30-38；原文为按位或） |
| `card_background()` | 线性渐变 155°：`0x1B2135` → `0x0B0E17`（41-47） |
| `accent_gradient()` | 线性渐变 125°：`0x8B7CFF` → `0x22D3EE`（50-56） |
| `hairline_gradient()` | 90°：`rgba(0x8B7CFF66)` → `rgba(0x22D3EE00)`（59-65） |
| `selected_row_gradient()` | 95°：`rgba(0x2C3450FF)` → `rgba(0x1D2335FF)`（68-74） |
| `panel_background()` | 160°：`0x121725` → `0x0A0D15`（76-82） |
| `card_shadows()` | `BoxShadow(0,16) blur 38 alpha .55`；`BoxShadow(0,3) blur 10 alpha .38`（85-91） |
| `transparent_border()` | `hsla(0,0,0,0)`（93-95） |

- 旧版是**唯一深色主题**，`Theme` 由这些硬编码函数提供；CPUI 目标为 `Theme` 双主题（prompt §4 Phase 3：参考 Lumen 的暖纸浅色/深锌深色），上述值可作为深色主题的起点或对照（D3）。
- 设计尺寸：根字号 14；搜索文本 19/28 行高；结果标题 14.5、副标题 11.5、分类 chip 10.5；首页名称 12；设置标题 16、标签 12.5、行标题 13.5、副标题 11.5、meta 10.5；toast 11.5；kbd 10；card 圆角 12、面板/行 8、cell 10、chip 4-6。详见 §4。

### A.12 重写时的“易丢清单”（建议逐项打勾）

1. `Ctrl+D` 仅在扩展激活且未开设置时有效；分离后主窗隐藏；分离窗的 `close()` 从“回搜索”改为“关窗口”（`set_on_close`）；分离窗有独立置顶态。
2. 设置页 `Esc`（回搜索）≠ 标题栏关闭按钮（隐藏整窗）；设置页失焦不隐藏；**打开**设置时 tab 重置为 General；关闭设置时取消录制并恢复旧热键注册（`settings_tab` 不重置）。
3. 首页 `recompute` 重置分页为 48，而收藏切换/重排只 `reload_home` 保留分页与滚动；首页空查询 `home_limit` 重置在 `recompute`（690），`reload_home` 不动。
4. 首页网格**只显示图标+名称**；结果列表才有副标题/分类 chip。
5. 收藏拖拽的 `from`/`to` 是 `favorites` 数组下标；移动后 cursor 跟随被移动项；只提示“已调整收藏顺序”。
6. 右键菜单可用性/顺序/条件（A.4）；计算器无菜单；`OpenUri`（设置/工具）不可“打开文件位置/管理员”。
7. `launch_in_background` 的 `launching` 是**防重入锁**（启动中重复回车/右键静默忽略）；启动成功记录 usage（除 Reveal）；启动失败若隐藏会先 `show`；成功隐藏；状态文案三种。
8. `CopyText`（计算器）**不隐藏窗口**；`Reveal` 不记录 usage。
9. 设置页 footer 的错误色判定不含“取消/不支持”，toast 的判定含；launching toast 优先于 notice；设置页不显示 toast。
10. `restart_hint` 一旦置位不清除；失败/延迟安装/启停扩展/卸载残留时置位。
11. 扩展打开时输入框文本 = 触发词 + 可选 ` 参数`；参数保留原始大小写；从非精确触发词的结果打开会把查询归一化为 keyword；无参数时 `entered == term`。
12. 扩展触发词大小写不敏感；`trigger` 存小写；`args` 从 `raw[term.len()..]` 取并 trim（保留大小写）；别名支持（`command.keywords` 逗号分隔、trim、小写）。
13. 关闭扩展（Esc/plugin close）后查询保留；再次回车可重开；扩展打开时 `active_extension` 在字段首位（先 drop 实例再 drop 库）。
14. 卸载/重载时旧 DLL **不卸载**（`retired_extensions`）；安装到被占用的 DLL → `.new` + `pending_replace` + “重启生效”；启动时先 `process_pending_ops` 再加载扩展。
15. 安装后若旧扩展处于 disabled 且新文件命中 → 自动启用并保存；`extension_sources` 更新；版本缓存 `Ready`。
16. 启动时静默更新检查在 `KITE_TEST_MODE` 下跳过；设置页手动“检查更新”仍可用。
17. 托盘 tip 写死 `Alt + Space`；热键默认 `alt+space`；`to_config` 顺序 `ctrl+alt+shift+win+key`；显示 `Ctrl + Alt + Space`。
18. 自启注册表是真相源（`AppSettings::load` 覆盖 `autostart`）；`set_autostart(true)` 写 `"exe" --hidden`。
19. `--hidden` 与 `--tray` 等价；`relaunch` 不带 `--hidden`；`--wait-pid` 在互斥前等待 8s。
20. 空查询 `Esc` → 隐藏；`launching` 在 hide/show 的 `reset_session` 中清空。
21. `frame`/`window` 高度：主 514、扩展/设置 684；高度只在 `size_dirty` 时调整，宽度保留用户调整；`WIN_W=780` 是初始宽。
22. `GUIDE_PROMPT` 原文与剪贴板提示文案；`关于` 行的 `v{version} · SDK v{SDK_VERSION}` 与“Rust · GPUI …” 需更新为 CPUI。
23. 旧 README 的 Tab 宣称与实现不一致——重写后 README、kite-preview 参数、§8 验收三者要对齐。

### A.13 证据与复核命令（基线）

```powershell
cd D:\Desktop\kite-official\kite
# 结构与函数索引
git show main:crates/kite-launcher/src/launcher.rs | Select-String '^\s*(pub(\(crate\))?\s+)?fn '
# GPUI / Win32 依赖点
git grep -n "use gpui\|gpui::\|use windows_sys" main -- crates/kite-launcher/src
# 测试数与基线日志
Get-Content D:\Desktop\kite-official\baseline-test.log -Encoding UTF8 | Select-Object -Last 80
Get-Content D:\Desktop\kite-official\baseline-release.log -Encoding UTF8 | Select-Object -Last 10
# 关键常量
git show main:crates/kite-launcher/src/launcher.rs | Select-String 'const (WIN_|MAX_RESULTS|HOME_PAGE_SIZE|GRID_|GUIDE_PROMPT)'
# 分类 Tab 不存在的核对：绑定表 + actions
git show main:crates/kite-launcher/src/main.rs | Select-String 'KeyBinding::new'
git show main:crates/kite-launcher/src/actions.rs
# 设置标签 / 文案
git show main:crates/kite-launcher/src/launcher.rs | Select-String 'settings-tab|通用|扩展管理|扩展商店|重启'
```

> 本文件为 Phase 0 基线地图；实现过程中若行为/命名发生变化，请同步更新本表并在 `docs/migration-decisions.md` 记录原因与影响。

