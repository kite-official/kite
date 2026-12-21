# Kite → CPUI（Lumen 方案）迁移决策记录

> 对应 `MIGRATE_TO_CPUI_PROMPT.md` §1「遇到本文件未覆盖且影响正确性的选择：先记录决策并说明理由，采用最保守、可回退的方案」。
> 记录时间：分支 `migrate/cpui`。所有决策在实施前/实施中写下，回退方式一并说明。

## 0. 总览

| 编号 | 主题 | 采用方案 | 回退/代价 |
| --- | --- | --- | --- |
| D1 | 多窗口（设置页、Ctrl+D 分离窗口） | CPUI 0.4.2 同一个 `App` 的多个 `Window` | 单活跃插件实例；热键唤回主面板会关闭分离窗口 |
| D2 | 分类 Tab / 筛选 | 净新增（旧版并无 Tab） | 纯状态字段，可单独回退为「全部」 |
| D3 | 无边框拖动 / 边缘缩放 / 最小尺寸 / 置顶 | CPUI 原生能力（drag_window、Windows sizing frame、min_size、always_on_top） | 删除 `hitkit.rs`；不再自维护 Win32 子类化 |
| D4 | SVG 图标与真实应用图标 | 映射到 `cpui::IconName`；应用图标 `HICON → RGBA → Bitmap` | 保留 `assets/icons/*.svg` 仅作参考，不再嵌入 |
| D5 | 文本输入 / IME / 选区 / 剪贴板 / 热键录制 | CPUI `TextInput` + `ui.input().shortcuts` + `GetAsyncKeyState` 采样 Win 键 | 删除 `input_element.rs`（747 行） |
| D6 | 拖入 `.zip` / `.dll` 安装 | CPUI 原生文件拖放（`Ui::dropped_files()` / `files_hovering()`） | 移除仅 GPUI 测试用的 `KITE_TEST_DROP` 注入钩子 |
| D7 | 收藏拖拽排序 / 无限滚动 | 自绘指针状态机 + 右键「上移/下移」降级；末尾「加载更多」按钮 | 拖拽真机手感待确认；分页不再用 `ScrollHandle::on_scroll` |
| D8 | 计算器复制、剪贴板 | `ui.copy_text`（CPUI 平台剪贴板）+ `Action::CopyText` 逻辑保留 | 真实剪贴板写入待真机确认 |
| D9 | 扩展系统 | Lumen ABI v1：`lumen_plugin_*` + `HostApi` + `HostBridge` 队列 + `catch_unwind` | 旧 GPUI 扩展不兼容（显式报错）；不再支持旧的 `kite_extension_input_v1/_caret/_mouse_v1` |
| D10 | `KITE_DATA_DIR` 隔离 | 在 `kite-core::usage::{config_dir,cache_dir}` 增加 opt-in 环境变量覆盖 | 默认路径/行为与旧版完全一致；单测不改 |
| D11 | `settings.json` 外观字段 | 新增 `appearance: "system"｜"light"｜"dark"`（`#[serde(default)]`） | 旧文件缺字段自动按 `system` 读取，向后兼容 |
| D12 | 构建系统/渲染依赖 | 删除 GPUI/D3D11 补丁、shader、`image`、`raw-window-handle`；`cpui = "=0.4.2"` | `cargo tree` 不再含 gpui/d3d/shader |
| D13 | 异步/后台任务 | `std::thread` + `std::sync::mpsc<AppMsg>` + `cpui::Waker` | `async-channel` 仅保留给原有 hotkey/tray 线程并转发 |
| D14 | 单实例唤醒 & 测试隔离 | 保留互斥名，新增命名事件 `Local\KiteLauncher.Show.v1`；新增 `KITE_INSTANCE_SUFFIX` | 不设后缀时名字与旧版一致；测试使用独立后缀，不打扰真实运行中的 Kite |
| D15 | CLI / 环境变量 | `--no-hotkey` `--hidden`（`--tray`）`--version` `--help` `--wait-pid=`；`KITE_DATA_DIR` 等 | 旧 `KITE_TEST_MODE` 语义保留（见 D15） |
| D16 | 版本号 | workspace `0.4.0`；`kite-sdk 0.2.0`；ABI v1 / CPUI 0.4.2 | — |
| D17 | Phase 6（ABI v2 纯 C 协议） | 不在本轮执行（可选、独立分支） | 文档注明为后续工作 |

---

## D1. 多窗口：设置页与分离窗口都是 CPUI 真窗口

**事实核查**（`cpui 0.4.2` 源码 `src/window.rs`、`src/app.rs`、`src/ui.rs`、`examples/windows.rs`）：
`cpui::App` 天生支持多窗口。`App::ui` 每个窗口各调用一次，`ui.window()` 返回当前 `Window`；
`Window::MAIN` 由 `run_in_background` + `AppControl::open_window(Window::MAIN, opts)` 打开；
`Window::named("settings")` / `Window::named(("kite-detached", idx))` 可再开独立窗口；
`AppControl::{open_window, close_window, hide_window, show_window, focus_window, is_window_visible}` 与
`Ui::{open_window, close_window, hide_window, minimize_window, set_always_on_top, set_window_position, window_size, monitors, drag_window}` 均可用；`App::close_requested(window)` 区分窗口。

**决策**：
- 主面板：`Window::MAIN`，780×514（逻辑像素），`resizable(true)`、`decorations(false)`、`transparent(true)`、`always_on_top(true)`、`skip_taskbar(true)`、`min_size(480, 360)`、`centered()`。
- 设置：`Window::named("settings")`，780×640，独立窗口（任务栏独立入口 `skip_taskbar(false)`，默认不置顶但可 pin → `ui.set_always_on_top`，可最小化/关闭）。打开设置时隐藏主面板；关闭设置不自动恢复主面板（按热键/托盘唤回）。
- 分离扩展：`Window::named(("kite-detached", ext_index))`，920×680，最小 460×340，任务栏入口、默认置顶（可切换 pin）、自绘标题栏（拖动 / 置顶 / 最小化 / 关闭）。
- 主面板失焦自动隐藏逻辑只作用于 MAIN；设置/分离窗口不受失焦隐藏影响（沿用旧版「设置像分离窗口一样保持打开」的行为）。

**取舍/已知限制**：
- `PluginHost` 同一时刻只持有一个活跃实例（与 Lumen 参考实现一致）。`Ctrl+D` 时把同一实例交给分离窗口渲染并隐藏主面板；再次用热键唤回主面板会关闭分离窗口并销毁实例（旧 GPUI 版可同时存在两个独立视图）。这是保守方案，避免跨窗口共享 `&mut Ui` 与多实例生命周期的复杂度；`docs/migration-map.md` 的 §8 相应项标「已实现（单实例约束）」。
- 关闭主窗口（Alt+F4 / `close_requested(MAIN)`）→ `quit_requested` → 下一次 `update` 调用 `app.quit()`（等价旧版关闭窗口退出应用/托盘「退出」）。设置窗口 Esc / 关闭按钮只关设置；分离窗口 Esc / 关闭按钮只关分离窗口并销毁插件。

**回退**：若目标机多窗口出现异常，可把 settings/detached 的 `open_window` 分支改为带 `page` 状态的主窗口页面模式；字段 `settings_tab`、`detached` 已把状态集中在 `LauncherApp`。

## D2. 分类 Tab / 筛选（净新增）

旧版 `launcher.rs` / `main.rs` **没有** Tab 或分类筛选（只有结果行的只读分类 chip）；README 中的描述属文档漂移，prompt §8 把它列为验收项，因此本轮净新增：

- 新增 `CategoryTab { All, App, Tool, Setting, Extension }`、`LauncherApp.tab`、`results` 过滤、主面板可点击 Tab 行、`Tab` / `Shift+Tab` 循环。
- 映射：`应用 = App`；`工具 = Tool | Command`（系统工具 + 内置命令）；`设置 = Setting`；`扩展 = Extension`；`计算器` 仅在「全部」出现。
- 空查询主界面的网格同样按 Tab 过滤；`home_total` 按过滤后的数量计算（分页仍为 48/页）。
- 切换 Tab 重置 `cursor=0` 并 `recompute()`；搜索与 Tab 过滤叠加。

**回退**：`tab` 默认 `All`，不点 Tab 时行为与旧版一致。

## D3. 无边框窗口的拖动 / 缩放 / 最小尺寸 / 置顶

- 边缘缩放：`cpui 0.4.2` Windows 后端在 `src/platform/windows/frame.rs` 为 `decorations(false)` 窗口保留了系统 sizing frame（无需自写 `WM_NCHITTEST` 子类化）。`Options::resizable(true)` + `min_size(480, 360)` 即可。**注意**：只有 `decorations(false)` + `resizable(true)` 同时成立才安装此 sizing frame。
- 拖动：使用 `Container::drag_window()`（旧 hitkit 的 `HTCAPTION` 区域）——主面板暂无标题栏，仅将侧边留白/空白处留给系统；设置/分离窗口的标题栏行使用 `.drag_window()`。
- 置顶：主面板 `Options::always_on_top(true)`；设置 `set_always_on_top(settings_pinned)`；分离窗口 `detached_pinned`；运行时 `ui.set_always_on_top`。
- 居中/跟随光标：打开时 `Options::centered()`；每次唤起主面板在 `main_ui` 中根据 `ui.monitors()` + `GetCursorPos`（按主屏 scale 转换为逻辑坐标）调用 `ui.set_window_position` 重新居中（仅真实窗口，offscreen 预览跳过）。
- 因此 `hitkit.rs`（530 行 Win32 子类化）整体删除；`tray.rs` 需要的 `app_icon()` 改用 `assets/kite.ico` 经 `LoadImageW` 加载（`icons::app_icon`），不再依赖 `image` crate 解码 PNG。

## D4. 图标：SVG → CPUI 矢量图标，真实应用图标 → RGBA Bitmap

- `assets/icons/*.svg`（70 个）不再通过 `AssetSource` 嵌入：CPUI 的 `Painter` 不能直接渲染 SVG。`assets.rs`（重写后）提供 `icon(name) -> cpui::IconName`，把 `kite-core/settings_data` 中的 `icons/<name>.svg` 映射到最接近的内置矢量图标（例如 `display → Monitor`、`terminal → Terminal`、`settings → Settings`、`gamepad → PlaySquare`、`update → Refresh`、`kite → Zap`）；未知名称回退 `Sparkle`。
- 品牌标识 `theme::brand_mark` 用 `Painter::fill_gradient` + `Painter::icon(Zap)` 在 CPU 上自绘（旧 `kite.svg` 不再加载）。
- 真实应用图标：`icons.rs` 保留 `IShellLinkW/IPersistFile` 解析、`PrivateExtractIconsW`、`SHGetImageList(SHIL_JUMBO)` 回退、`SHGetFileInfoW`、UWP `SHParseDisplayName` 等 Win32 逻辑；结尾从「PNG 编码 + GPUI Image」改为 `DIB(32bpp BGRA) → RGBA → 简单 box-filter 降到 ≤64px → cpui::Bitmap::from_rgba`。`image` 与 `raw-window-handle` 依赖被移除。
- 旧 `assets/icons/*.svg`、`assets/kite.ico`、`assets/icon.png`、`tools/make_icon.py` 保留（安装器/托盘/构建脚本仍引用）；`assets.rs` 不再包含任何 SVG 字节。

## D5. 文本输入 / IME / 选区 / 剪贴板 / 热键录制

- CPUI 0.4.2 `TextInput` 已内置：IME 组合（`preedit`）、光标绘制、选区、双击选词、Home/End/左右/Shift 选区、Ctrl+A/V/C/X、Undo 等。主搜索框、设置「扩展管理」搜索、商店搜索、分离窗口参数框全部改用 `ui.text_input(&mut String)`；`input_element.rs`（主输入 + 设置搜索 + 扩展输入三个自绘 Element，约 700 行）删除，`EntityInputHandler` 整块删除。
- 主面板导航键在渲染 `TextInput` 之前用 `ui.take_key(Key::{Escape,Up,Down,Enter,Tab,Left,Right})` 显式消费（避免方向键/回车被输入框先吃掉）；`Tab` 的分类切换读取 `ui.input().shift` 决定正/反向。
- `Ctrl+D` 分离：在插件模式下 `ui.shortcut_pressed(Shortcut::new('d').ctrl())`。
- 热键录制：旧版用 `cx.intercept_keystrokes` + `kite_sdk::gpui::Keystroke`。新版在设置窗口录制态读取 `ui.input().shortcuts.first()`（CPUI 对每次按键都会 push 一个 `Shortcut { mods, key }`，`KeyCode::Char(c)` 为未按 Shift 的小写字符），并：
  - 无修饰的 `Escape` → 取消录制并恢复旧热键（`abort_hotkey_record`）。
  - `Hotkey::from_shortcut(&Shortcut, win)`：`ctrl/alt/shift` 取 `Shortcut.mods`；**Win/Super** 由 `GetAsyncKeyState(VK_LWIN/VK_RWIN)` 采样（CPUI 0.4.2 的 `Mods` 在 Windows 不暴露 Super 键）。不支持按键/无修饰键/注册冲突的错误文案、回退与 `settings.json` 持久化逻辑沿用旧版。
  - 录制期间设置窗口只渲染录制浮层（不渲染任何输入框），防止按键落入普通输入。

**待真机确认**：中文输入法候选框位置由 CPUI/winit 的 IME 处理（旧版为扩展单独上报 caret 位置，新 ABI 由插件在宿主给的 `&mut Ui` 上直接绘制，caret 由 CPUI 统一管理）。

## D6. 本地拖入 `.zip` / `.dll` 安装

- CPUI 0.4.2 原生支持文件拖放：winit `DroppedFile` → `Ui::dropped_files()`，`HoveredFile` → `Ui::files_hovering()`。主面板与设置窗口的 `main_ui` / `settings_ui` 每帧检查 `dropped_files()`，非空即调用既有的 `install_local_paths()`（后台线程 → `market::install_local_file` → `finish_install`，逻辑保留）。`files_hovering()` 时用自绘覆盖层显示「松开以安装扩展 / 支持 .zip 安装包或 .dll 扩展文件」。
- 不再需要 Win32 `DragAcceptFiles` + `WM_DROPFILES` 子类化（CPUI/winit 已处理）。
- 旧版 `KITE_TEST_DROP` / `KITE_TEST_OPEN_SETTINGS` 测试钩子依赖 GPUI `PlatformInput::FileDrop` 注入，CPUI 没有等价的测试注入 API，因此**移除**；拖入路径改由 `kite-preview` 的覆盖层/设置页状态与真实桌面手工确认。`docs/migration-map.md` 的 §8 相关行注明。
- 降级入口：设置 → 扩展管理 → 「安装本地扩展…」按钮（CPUI `FileDialog`，见代码 `install_local_file_dialog`）；即便拖放不可用也能安装。

## D7. 收藏拖拽排序与无限滚动分页

- 旧版用 GPUI 的 `on_drag`/`on_drop` + `FavoriteDragPreview` 窗口级浮层。CPUI 没有内置拖放持有 API，改为**自绘状态机**（`LauncherApp.favorite_drag: Option<FavoriteDrag>`）：
  1. 收藏格 `children_with_response` 的 `resp.pressed()`（左键按下）→ 记录 `from`（favorites 下标）、起点、标题/图标/强调色。
  2. `ui.pointer()` 位移 > 6px 且 `ui.input().down` 仍为真 → `active=true`；渲染跟随指针的浮动预览与强调边框。
  3. 松手（`!down`）→ 用上一帧记录的 `fav_rects`（`Vec<(favorite_index, Rect)>`）命中指针所在格 → `move_favorite(from, to)` → 保存 `settings.favorites`（数据格式不变）→ `reload_home()` 保持光标在移动项。
- **降级**：在首页对已收藏项右键 → 「收藏上移 / 收藏下移 / 取消收藏」，不依赖指针拖动也能排序。
- 无限滚动：旧版 `ScrollHandle::on_scroll` 触底加载。新版在首页网格末尾显示「加载更多 · 还有 N 项」按钮；键盘/方向键把光标移到当前页末尾附近时也会自动 `load_more_home()`（每次 +48）。`ScrollHandle::scroll_to_item` 改为 `ui.scroll_into_view(&selected_response)`（结果列表）；首页分页保留当前滚动位置。
- 真机拖动排序手感与指针捕获需用户确认；`kite-preview` 无法模拟指针拖动。

## D8. 计算器 / 剪贴板

- `kite-core::calc::evaluate` 与结果置顶逻辑原样保留：`Category::Calculator`、`Action::CopyText`、`icon "="`、`accent ACCENT_CYAN (0x22D3EE)`、subtitle `"{query}  ·  回车复制结果"`、title `"= {value}"`。
- 复制：CPUI `Ui::copy_text` → 平台剪贴板；`usage.record("calc:inline")`；`notice = "已复制计算结果：{value}"`（随后以自绘状态条显示）。真实剪贴板写入待真机确认（§7 约束）。

## D9. 扩展系统（Lumen ABI v1）与插件生命周期

- `crates/kite-sdk` 重写为 `lumen-plugin-sdk` 的等价体（crate 名保留 `kite-sdk`，路径 `kite_sdk`）：`ABI_VERSION = 1`、`CPUI_VERSION = "0.4.2"`、`FfiStr`、`HostApi`、`PluginCtx`、`PluginManifest`、`Plugin` trait、`export_plugin!`、`__private::{create, render, destroy}`（`render` 内 `catch_unwind`，返回 0/1/2）、`lumen_plugin_abi_version / cpui_version / manifest / create / render / destroy` 六个导出符号。旧 GPUI SDK 内容整体废弃，`crates/kite-sdk/gpui/` 删除。
- `crates/kite-launcher/src/plugins.rs` 重写为 Lumen `PluginHost` 模式并保留 Kite 需求：
  - 发现顺序：`KITE_PLUGIN_DIR`（设置后**覆盖**发现，测试用）→ `KITE_EXTENSIONS_DIR`（优先扫描的目录）→ `%APPDATA%\Kite\extensions`（或 `KITE_DATA_DIR`/extensions）→ `<exe>/extensions/*.dll` → `<exe>/kite_ext_*.dll`（仅前缀匹配）。
  - 校验顺序：`lumen_plugin_abi_version` 存在 → ABI == 1 → `lumen_plugin_cpui_version` == `CPUI_VERSION`（精确）→ `lumen_plugin_manifest` 非空且 id/name/keyword 合法、keyword 为无空格 ASCII 且不与其他插件冲突 → `create/render/destroy` 导出齐全。错误收集到 `extension_errors` 展示在「扩展管理」红条。
  - **旧协议识别**：`lumen_plugin_abi_version` 缺失但存在 `kite_extension_entry_v1` → 明确错误「此扩展基于旧版 GPUI 协议，请升级到 CPUI 版本（重新用 kite-sdk 0.2 编译）」；两者都没有 → 视为无关 DLL 静默跳过（不误报系统 DLL）。
  - `disabled`（`settings.disabled_extensions`，按插件 id）、`pending_delete` / `pending_replace`（延迟删除/替换）、`extension_sources`、`market::validate_extension_dll`、搜索条目 `Category::Extension`（`Action::OpenExtension{ext_index, command_index:0}`）、商店安装校验均保留或适配。
  - `HostBridge` 队列命令：`CopyText / OpenUrl / Notify / SetQuery / ClosePlugin / Hide`，在 `plugins.render` 返回后 drain；`OpenUrl` 仅放行 `http://`、`https://`、`mailto:`（大小写不敏感），其它提示「仅支持打开 http/https/mailto 链接」。
  - 生命周期：查询以 `<keyword>` + 空白开头 → `ensure_active_plugin` 调 `create`；每帧把宿主 `&mut Ui` 以 `*mut c_void` 交给 `render`；Esc / 删掉关键字 / 隐藏主面板 / 关闭分离窗口 / 离开设置等 → `deactivate()` 调 `destroy`。`render` 返回 1 → 记「发生内部错误（已安全拦截）」并展示错误页（不拖垮宿主）；返回 2 / 未知状态做保守错误处理。
- 旧 ABI 的多命令（`keyword` + `keywords` 列表）改成 ABI v1 的单一 `KEYWORD`：`Plugin::ui` 里用 `ctx.query()` 取关键字后的其余输入自行处理。官方 `extensions/kite-ext-*` 是独立仓库，本轮**不迁移、不提交**；`examples/hello-plugin` 给出新 SDK 模板。
- 单实例约束见 D1。

## D10 / D11 / D12 / D13 / D14 / D15 / D16 / D17

- **D10 `KITE_DATA_DIR`**：`kite-core/src/usage.rs` 的 `config_dir()` / `cache_dir()` 在 `KITE_DATA_DIR` 非空时分别返回该目录 / `<dir>/cache`；未设置时逻辑与旧版逐字一致。这样 `settings.json`、`usage.json`、`panic.log`、`extensions/`、UWP 缓存都自动随环境变量隔离。这是对 `kite-core` 唯一的行为级改动（属于 prompt 明确要求的 Phase 2 新能力，opt-in）。
- **D11 `settings.json` 外观**：`AppSettings` 新增 `#[serde(default)] appearance: ThemePref`（`"system"|"light"|"dark"`）。旧文件无该字段 → `System`；`save()` 会写出该字段（旧版本读新文件时会忽略未知字段，向前向后均可）。其余字段/格式不变。
- **D12 依赖清理**：根 `Cargo.toml` 去掉 gpui patch/deps/`exclude crates/kite-sdk/gpui`/`image`/`raw-window-handle`；workspace 新增 `cpui = "=0.4.2"`；release profile 增加 `panic = "unwind"`（SDK `catch_unwind` 必需）；dev profile 注释改写为 CPUI 场景。删除 `crates/kite-sdk/gpui/`、`assets/shaders/`、`.cargo/config.toml`、`tools/compile_shaders.py`、`actions.rs`、`assets.rs`（旧）、`detached.rs`、`hitkit.rs`、`input_element.rs`、旧 `launcher.rs`/`plugins.rs`/`theme.rs`/`main.rs`。`assets.rs` 以新语义重建（图标名→IconName）。
- **D13 异步**：所有原 `cx.spawn/background_executor/async_channel` 后台任务改为 `std::thread + std::sync::mpsc::Sender<AppMsg> + cpui::Waker`；`AppMsg` 定义于 `launcher.rs`（Toggle / Tray / HotkeyError / Scan / UpdateChecked / UpdateInstalled / LocalInstallDone / RepoInstallDone / MarketPage / MarketVersion / LaunchDone / Quit）。线程内从不触碰 `&mut LauncherApp`；`App::update` 单线程 drain 消息。`async_channel` 仅保留给既有 `hotkey.rs`/`tray.rs` 线程，再由 `LauncherApp::ensure_listeners` 的转发线程转入 `AppMsg`。
- **D14 单实例**：互斥名保持 `Local\KiteLauncher.SingleInstance.v1`（升级替换期间旧实例占用的语义也保留）；新增 auto-reset 命名事件 `Local\KiteLauncher.Show.v1`：首实例 `CreateEventW` 并起监听线程（`OpenEventW(SYNCHRONIZE|EVENT_MODIFY_STATE)` + `WaitForSingleObject` → `AppMsg::Toggle` + `waker.wake()`）；第二实例在 `ERROR_ALREADY_EXISTS` 时 `OpenEventW(EVENT_MODIFY_STATE)` + `SetEvent` 后退出。**测试隔离**：新增环境变量 `KITE_INSTANCE_SUFFIX`（仅 ASCII 字母数字 `-` `_`，非空才生效），在互斥名与事件名后追加 `-<suffix>`；`scripts/isolated_run_test.py` 每次运行设置唯一后缀，避免与用户真实运行的 Kite（实测本机有 `%LOCALAPPDATA%\Programs\Kite\kite.exe --hidden` 常驻，占用同名互斥量）冲突。不设置该变量时名字与旧版相同。
- **D15 CLI/env**：`--no-hotkey`、`--no-tray`（隔离测试不创建托盘图标，避免影响用户真实通知区域）、`--hidden`（别名 `--tray`）、`--show`、`--version`（单行 `kite 0.4.0 · cpui 0.4.2 · plugin-abi 1`）、`-h/--help`、`--wait-pid=N`。`KITE_TEST_MODE` 保留旧语义：跳过单实例守卫、不创建托盘、默认不注册热键（`KITE_TEST_HOTKEY` 可开启）、跳过启动时静默更新检查；`KITE_TEST_MODE` 下工作线程类任务仍按需运行。`KITE_DATA_DIR` / `KITE_EXTENSIONS_DIR` / `KITE_PLUGIN_DIR` / `KITE_INSTANCE_SUFFIX` 如上。热键错误/托盘错误在首次显示时以状态条呈现；热键错误也常驻「常规」页红字。
- **D16 版本**：`[workspace.package] version` 0.3.8 → **0.4.0**（次版本升级，README 显著说明「扩展协议 v1（CPUI 0.4.2），不兼容旧 GPUI 扩展」）；`kite-sdk` 独立 semver 0.2.0；ABI `1`；CPUI `0.4.2` 精确。`update::current_version()` 取 `CARGO_PKG_VERSION` 自动跟随。
- **D17 Phase 6**：ABI v2 纯 C 绘制协议为**可选项**，本轮未做；不创建独立分支，仅在 README/migration-map 列为后续工作。

## 其它行为细节（保守沿用旧版）

- 搜索结果上限 `MAX_RESULTS = 80`；主页每页 `HOME_PAGE_SIZE = 48`；窗口尺寸常量 `WIN_W=780, WIN_H_COMPACT=514, WIN_H_EXT=684`、`SETTINGS_W=780, SETTINGS_H=640`、`DETACHED_W=920, DETACHED_H=680`。
- 搜索索引组成与顺序：Start Menu 快捷方式 + UWP（`compose_apps`）→ 已启用扩展 → `settings_data::system_tools()`（22）→ `settings_pages()`（58）→ `builtin_commands()`（2）；运行时后台重扫（启动后首次显示 + 每次唤起 + 关闭设置后），`Get-StartApps` 3 秒节流。
- 空查询首页：收藏置顶 + 按使用频率/时间排序（`kite_core::home::home_items` 原逻辑），网格仅图标 + 名称。
- 启动：`kite_core::launch::{execute,run_as_admin,reveal_in_explorer}` 保持不变，后台线程执行；启动中状态条「正在启动 {title}」（三个点脉动，基于 `ui.elapsed()` + `request_repaint_after(33ms)`）；成功隐藏、失败显示错误。取消/失败文案沿用。
- 设置→常规：热键录制、开机自启（`HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 写 `"{exe}" --hidden`；`AppSettings::load` 以注册表为准）、外观、关于/检查更新/下载并安装（Inno Setup → 启动后退出）、重启/退出/数据目录展示。
- 设置→扩展管理：已装列表（启用/禁用/卸载/重新扫描/搜索/错误红条）、提示拖入安装与 ABI 说明。
- 设置→扩展商店：GitHub `topic:kite-ext` 搜索（`market.rs` 原逻辑）、排序 Star/最近、分页（30/页，加载更多）、版本检查（`latest_tag`，缓存/限流处理）、安装校验（新 ABI + CPUI 精确版本，旧 GPUI 包提示不兼容）、`extension_sources` 记录、延迟替换。
- 托盘：沿用 `tray.rs`（左键 Show、右键菜单 显示/设置/退出；`TrayCommand` 转发到 `AppMsg::Tray`）。托盘图标来自 `assets/kite.ico`（`LoadImageW`），失败回退系统默认图标。
- `AppSettings::load/save`、`UsageStore::{load, record, search_boost, empty_query_score}`、`rank`、`calc`、`home` 等核心逻辑与单测未改（除 D10）。
- 旧 `plugins::ExtensionInputFn/ExtensionCaretFn/ExtensionMouseFn`、`HostView`、`ExtensionDescriptor` 等 API 删除；旧扩展 DLL 不能运行（提示升级）。
- 旧版 `tests` 中 launcher 的 15 个通过 + 1 ignored 全部保留（hotkey/market/update 模块逻辑未动），并新增 launcher 纯逻辑单测（Tab 循环/过滤映射、插件关键字前缀规则、星标计数、收藏规则等）。

## 待用户真机确认（§7 约束：默认不做真实桌面交互验证）

1. 真实全局热键 `Alt+Space` 注册、录制新组合键、冲突提示与回退；`KITE_TEST_HOTKEY` 测试模式；从托盘唤回。
2. 真实系统剪贴板写入（计算器 / 插件 `copy_text`）。
3. `ShellExecuteW → PowerShell Start-Process` 启动外部程序 / 管理员（UAC）/ 打开文件位置。
4. 真实拖放 `.zip`/`.dll` 到窗口安装的体验与覆盖层；收藏拖拽排序的手感。
5. 真实多窗口行为：任务栏入口、置顶（pin）、最小化、Alt+F4/关闭按钮、焦点切换、中文 IME 候选框位置。
6. 升级安装器/更新流程（Inno Setup 替换运行中的 exe）。
