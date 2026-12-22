# Kite → CPUI（CPUI 插件方案）迁移决策记录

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
| D9 | 扩展系统 | Kite 插件 ABI v1：`kite_plugin_*` + `HostApi` + `HostBridge` 队列 + `catch_unwind` | 旧 GPUI 扩展不兼容（显式报错）；不再支持旧的 `kite_extension_input_v1/_caret/_mouse_v1` |
| D10 | `KITE_DATA_DIR` 隔离 | 在 `kite-core::usage::{config_dir,cache_dir}` 增加 opt-in 环境变量覆盖 | 默认路径/行为与旧版完全一致；单测不改 |
| D11 | `settings.json` 外观字段 | 新增 `appearance: "system"｜"light"｜"dark"`（`#[serde(default)]`） | 旧文件缺字段自动按 `system` 读取，向后兼容 |
| D12 | 构建系统/渲染依赖 | 删除 GPUI/D3D11 补丁、shader、`image`、`raw-window-handle`；`cpui = "=0.4.2"` | `cargo tree` 不再含 gpui/d3d/shader |
| D13 | 异步/后台任务 | `std::thread` + `std::sync::mpsc<AppMsg>` + `cpui::Waker` | `async-channel` 仅保留给原有 hotkey/tray 线程并转发 |
| D14 | 单实例唤醒 & 测试隔离 | 保留互斥名，新增命名事件 `Local\KiteLauncher.Show.v1`；新增 `KITE_INSTANCE_SUFFIX` | 不设后缀时名字与旧版一致；测试使用独立后缀，不打扰真实运行中的 Kite |
| D15 | CLI / 环境变量 | `--no-hotkey` `--hidden`（`--tray`）`--version` `--help` `--wait-pid=`；`KITE_DATA_DIR` 等 | 旧 `KITE_TEST_MODE` 语义保留（见 D15） |
| D16 | 版本号 | workspace `0.4.0`；`kite-sdk 0.2.0`；ABI v1 / CPUI 0.4.2 | — |
| D17 | Phase 6（ABI v2 纯 C 协议） | 不在本轮执行（可选、独立分支） | 文档注明为后续工作 |
| D18 | 视觉/布局回归旧版 Kite（试运行反馈） | 整窗 155° 海军蓝渐变卡片、旧搜索栏/网格/结果行/Toast/设置页头部与行样式；见下方 D18 | 分类 Tab 与浅色主题为新增，沿用旧视觉语言 |
| D19 | ABI 命名彻底去第三方项目名（用户要求） | 导出符号改为 `kite_plugin_*`；全仓库清除外部项目名称；见下方 D19 | 中间版本 SDK 编译的 DLL 不兼容（未发布） |
| D20 | 官方/本地扩展迁移到新 SDK（用户要求） | 6 个扩展仓库重写为 CPUI 立即模式 `Plugin`（v0.2.0），构建并安装到扩展目录；见下方 D20 | 单关键字限制、JSON 编辑器简化（无折叠/行号/逐 token 高亮） |
| D21 | **重新迁移：所有扩展回归旧版布局/功能/样式（用户反馈）** | v0.2.1：JSON 自绘代码编辑器恢复语法着色/行号/折叠/底部工具栏/过滤/toast；monitor/hzero/codehelper/focus/color 按旧截图逐项对齐；见下方 D21 | 宿主 chrome/字体栅格化差异保留；单关键字不变 |
| D22 | **宿主交互修复：去掉插件视图多余的宿主参数行；恢复 Enter 打开语义与参数透传；修复首次 Ctrl+D 显示主页面** | 见下方 D22（`show_plugin` 门控、`detached_seen_open`/`settings_seen_open` 闩锁） | 输入 `keyword ` 不再自动进入；需 Enter/点击扩展结果 |
| D23 | **v0.4.1：主窗口顶部 12px 拖动手柄；7-Zip Help（.chm）图标按可见面积择优** | 见下方 D23（`main_ui` 顶部 `.drag_window()`；`icons.rs` 候选打分，`.chm` 改用 48px EXTRALARGE 图标） | 图标缓存首次渲染耗时略增（几十 ms 级） |
| D24 | **v0.4.2：路径型 `LaunchAppId` 支持「打开文件位置 / 以管理员身份运行」；收藏拖动排序修复** | 见下方 D24（`launch::app_id_path` / `supports_file_actions`；`home_body` 仅在 fresh press 创建 `FavoriteDrag`） | 真 UWP AUMID 仍不支持这两个动作；拖动仅限收藏项 |
| D25 | **v0.4.3：启动期间保持当前搜索结果（不再闪回主页）；鼠标悬停时方向键仍可移动焦点** | 见下方 D25（启动中失焦/隐藏/重新呼出/Esc/× 都保留 query+results，失败在原结果上提示；hover 只在鼠标移动时同步） | 启动中 Backspace/输入清空 query 仍会让界面回到主页（用户主动编辑） |
| D26 | **v0.4.4：主页滚到底部/翻页时，静止鼠标不再重置键盘选中位置** | 见下方 D26（hover 同步改为按指针位置是否变化，而非 hovered 索引是否变化；`hover_pointer` 替代 `hover_sync`） | 指针移动仍会选中其下项目；`recompute()` 后首次 hover 仍可选中 |
| D27 | **v0.4.5：启动后端从「每次 PowerShell Start-Process」改为直接 `ShellExecuteExW`** | 见下方 D27（`shell_execute` + `quote_windows_arg` + `shell_error_text`；`kite-core` 增加 `windows-sys`；无 `.lnk`/PE 解析） | 移除 `SEE_MASK_NOASYNC` 以免等待应用启动；DDE 型关联错误可能异步；UAC 仍待人工确认 |
| D28 | **v0.4.6：扩展管理 / 扩展商店按旧 GPUI 设计复刻（用户反馈差距过大）** | 见下方 D28（780×684；旧搜索框/页头/行/开关/版本徽标/空态/加载更多/复制开发提示词；自动翻页；`KITE_TEST_SETTINGS_TAB` 与 `kite-preview --demo-market` 测试钩子） | 当时 ABI v1 无 author/icon/accent，先按已知扩展映射；**D30 已改为 SDK 0.3 `PluginMetadata`**（旧 DLL 仍回退 DLL 名 + Plug 图标）；多命令仍无 |
| D29 | **v0.4.6：主窗消息 toast 4 s 自动消失；设置窗 × 不再把卸载提示留成常驻 toast** | 见下方 D29（`notice_seen` + `NOTICE_TTL=4s` + `request_repaint_after`；设置窗不再画 `status_overlay` notice；`close_requested`/切 tab 清 notice） | `hotkey_error` / `extension_errors` 等错误状态仍常驻；设置 footer 提示保留旧版「到下一次操作/切 tab/关闭」语义 |
| D30 | **v0.4.6：SDK 0.3 扩展元数据（作者 / 图标 / 强调色 / 项目主页），删除宿主硬编码映射** | 见下方 D30（`Plugin::AUTHOR/ICON/ACCENT/HOMEPAGE` + 可选 `kite_plugin_metadata`/`PluginMetadata`，ABI 仍 v1；host `PluginInfo` 新字段 + 设置页项目主页外链；7 个扩展仓库补元数据并重编） | 旧 SDK 0.2 插件仍加载，回退 DLL 名 + Plug + 默认色（无主页链接）；多命令仍不支持；`kite-sdk` 0.3.0 独立于宿主 0.4.6 |
| D31 | **v0.4.6：扩展管理去掉「用户安装」字样；所有扩展一律显示「卸载」** | 见下方 D31（`vX · 作者` 元信息；移除 `user_installed` 对卸载按钮/文案的 UI 门控，字段仅保留给安装/更新 bookkeeping） | `user_installed` 字段仍在（区分 %APPDATA% 安装目录与 exe 旁目录，供 source/update 记账）；无预置扩展，UI 不再区分 |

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
- `PluginHost` 同一时刻只持有一个活跃实例（与 CPUI 示例启动器的做法一致）。`Ctrl+D` 时把同一实例交给分离窗口渲染并隐藏主面板；再次用热键唤回主面板会关闭分离窗口并销毁实例（旧 GPUI 版可同时存在两个独立视图）。这是保守方案，避免跨窗口共享 `&mut Ui` 与多实例生命周期的复杂度；`docs/migration-map.md` 的 §8 相应项标「已实现（单实例约束）」。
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
- 无限滚动：旧版 `ScrollHandle::on_scroll` 在距底部 ≤ 140 px 时 `load_more_home()`。新版用 CPUI 的 `ui.scroll().children_with_response(...)` 取得滚动区域 `Response`，每帧读 `ui.scroll_metrics(&area)`：`max_offset() > 0 && max_offset - offset <= 140.0` 时自动 `load_more_home()`（阈值/页大小 48 与旧版一致）；因为没有 `on_scroll` 回调，改为每帧检查。`home_autoload_mark: Option<(offset, max_offset)>` 记录触发时的指标，避免 CPUI 滚动指标滞后一帧导致同一底部位置连续加载多页；首屏/切换查询/切 Tab 时清零。首页网格末尾仍保留「加载更多 · 还有 N 项」按钮兜底；`ScrollHandle::scroll_to_item` 改为 `ui.scroll_into_view(&selected_response)`（结果列表与首页网格选中格）。
- 回归修复（v0.4.0 试运行反馈）：① 主页网格按方向键后 `scroll_to_cursor` 未在网格中调用 `ui.scroll_into_view`，导致滚动条不跟随 → 已在 `home_body` 对选中格调用 `scroll_into_view`，新增 `home_scroll` 诊断字段与离屏集成测试 `tests/home_scroll.rs`（用 `ctx.input.push_key(Key::Down)` / `ctx.input.scroll` 注入，断言 offset>0 且 48→96 自动翻页）；② 移除键盘路径里重复的 `load_more_home()` 调用，统一由滚动指标触底自动加载。
- 真机拖动排序手感与指针捕获需用户确认；`kite-preview` 无法模拟指针拖动。

## D8. 计算器 / 剪贴板

- `kite-core::calc::evaluate` 与结果置顶逻辑原样保留：`Category::Calculator`、`Action::CopyText`、`icon "="`、`accent ACCENT_CYAN (0x22D3EE)`、subtitle `"{query}  ·  回车复制结果"`、title `"= {value}"`。
- 复制：CPUI `Ui::copy_text` → 平台剪贴板；`usage.record("calc:inline")`；`notice = "已复制计算结果：{value}"`（随后以自绘状态条显示）。真实剪贴板写入待真机确认（§7 约束）。

## D9. 扩展系统（Kite 插件 ABI v1）与插件生命周期

- `crates/kite-sdk` 重写为 `reference-plugin-sdk` 的等价体（crate 名保留 `kite-sdk`，路径 `kite_sdk`）：`ABI_VERSION = 1`、`CPUI_VERSION = "0.4.2"`、`FfiStr`、`HostApi`、`PluginCtx`、`PluginManifest`、`Plugin` trait、`export_plugin!`、`__private::{create, render, destroy}`（`render` 内 `catch_unwind`，返回 0/1/2）、`kite_plugin_abi_version / cpui_version / manifest / create / render / destroy` 六个导出符号。旧 GPUI SDK 内容整体废弃，`crates/kite-sdk/gpui/` 删除。
- `crates/kite-launcher/src/plugins.rs` 重写为 `PluginHost` 模式并保留 Kite 需求：
  - 发现顺序：`KITE_PLUGIN_DIR`（设置后**覆盖**发现，测试用）→ `KITE_EXTENSIONS_DIR`（优先扫描的目录）→ `%APPDATA%\Kite\extensions`（或 `KITE_DATA_DIR`/extensions）→ `<exe>/extensions/*.dll` → `<exe>/kite_ext_*.dll`（仅前缀匹配）。
  - 校验顺序：`kite_plugin_abi_version` 存在 → ABI == 1 → `kite_plugin_cpui_version` == `CPUI_VERSION`（精确）→ `kite_plugin_manifest` 非空且 id/name/keyword 合法、keyword 为无空格 ASCII 且不与其他插件冲突 → `create/render/destroy` 导出齐全。错误收集到 `extension_errors` 展示在「扩展管理」红条。
  - **旧协议识别**：`kite_plugin_abi_version` 缺失但存在 `kite_extension_entry_v1` → 明确错误「此扩展基于旧版 GPUI 协议，请升级到 CPUI 版本（重新用 kite-sdk 0.2 编译）」；两者都没有 → 视为无关 DLL 静默跳过（不误报系统 DLL）。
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

## D18. 视觉与布局回归旧版 Kite（v0.4.0 试运行反馈）

用户反馈「界面布局样式都尽量保留之前的 kite 版本」后，对照 `main:crates/kite-launcher/src/{launcher.rs,theme.rs,input_element.rs}` 逐项恢复旧版视觉（截图见 `docs/screenshots/`）：

- **主面板**：去掉 v0.4.0 初版自创的外边距 10 px、圆角 18 阴影卡片与左上品牌 logo；恢复旧版**整窗 155° 渐变卡片**（`theme::card_stops`：`#1B2135 → #0B0E17`，圆角 12，白 0x16 描边，`theme::overlay` 复刻旧 `theme::white(alpha)`），背景由 `ui.canvas(...).paint(|p| p.fill_gradient(...))` 在 CPU 上绘制。
- **搜索栏**（旧 `render_search`）：pt 12 / px 12 / pb 8；46 px 高、圆角 8、白 0x08 填充 + 白 0x10 描边的搜索框，内含 17 px 搜索图标、**19 px** 输入（`ui.with_theme(theme.with_font_size(19.0))`）、22 px 圆角 6 的清空按钮（白 0x0A/悬停 0x1A）、`Alt` `Space` keycap（gap 4）、24 px 圆角 6 齿轮按钮（悬停白 0x12）。分类 Tab 是迁移新增项，采用旧设置标签 chips 的视觉（28 px 高、圆角 7、accent 0x26 填充 / 0x50 描边 / accent 文字）放在搜索栏下方，不改变旧搜索栏布局。
- **首页网格**（旧 `render_home`）：列数 `floor((width - 24 + 8)/(112 + 8))`（780 px → 6 列）；格宽 112 px，pt 10 / pb 9 / px 4，列内居中 gap 7，圆角 10，选中填充 `#252D49`（旧选中渐变 `#2C3450→#1D2335` 的近似）+ accent 0x50 边框，悬停白 0x07；图标 44 px（真实图标圆角 9；SVG/glyph 使用 `icon_tile`：accent 0x26 填充 + 0x40 描边 + 0.56 倍图标）；标题 12 px medium 居中截断；整窗滚动区 px 12 / pb 10 / gap 8。去掉初版自创的收藏星标角标（收藏仍置顶）。空态恢复旧文案「主界面还是空的 / 在搜索结果中右键收藏，或使用过的应用和工具，都会出现在这里」（按分类过滤时显示对应分类文案）。
- **结果列表**（旧 `render_body`）：去掉「搜索结果 · N / 按相关度排序」汇总行与底部提示栏；滚动区 px 10 / pb 10 / gap 2；行高 54、圆角 8、px 10 / gap 12、选中 `#252D49` + accent 0x50 边框 + 左侧 3×22 accent 指示条、悬停白 0x07；图标 36 px（真实图标 36、圆角 6）；标题 14.5 semibold、副标题 11.5 muted；分类 chip 高 20 / px 8 / 圆角 4 / 10.5 medium（计算器 tint accent 0x22，其余白 0x07 + `theme::dim` 文字）；选中行尾部 15 px 回车图标，未选中留 15 px 占位（恢复旧版无右箭头）。空态旧样式（52 px 圆角盒 + 搜索图标 +「没有找到「query」」）。
- **Toast / 启动中提示**（旧 `render_toast`）：右下角 bottom 10 / right 12、高 28、圆角 6、底色 `#151B2B`（浅色为白）、白 0x1C 描边、11.5 px 文字；启动中 3 个 5 px 脉动圆点 +「正在启动 …」。右键菜单/拖拽预览同样换成小圆角 + `theme::toast_bg` + 白 alpha 描边。
- **设置窗口**（旧 `render_settings_header/footer/general/about_row`）：整窗同款 155° 渐变卡片（圆角 12）；头部 h 66 pt 12 px 24 pb 8：标题「设置」16 semibold + 标签 chips「通用 / 扩展管理 N / 扩展商店」（h 28 px 12 圆角 7，active accent 0x26 + 0x50 边框）+「已顶置」chip + 28 px 圆角 6 的 pin/min/close 图标按钮（pin 激活 accent 0x2E/0x60，close 悬停 danger 0x30）；滚动区 px 20 / pb 12 / gap 8；「通用」页恢复旧版 58 px 行（圆角 8、白 0x05 填充 + 白 0x0C 描边、34 px `icon_tile`、13.5 semibold 标题 + 11.5 muted 副标题）：开机自动启动（整行可点 + 自绘 38×22 旧式开关）、全局呼出热键（keycap 组 + 24 px 小按钮「修改/取消」+「已注册 / 注册失败：… / 录制中…」状态文字，旧版为「已注册」成功态）、新增「外观」行（沿用 chip 风格）、「关于」行（34 px 渐变 Kite 标识 + `Kite v0.4.0 · CPUI 0.4.2 · 扩展协议 ABI v1` + 更新状态色 + 检查更新/下载并安装按钮 + 配置路径）；底部 h 36 提示栏：左 `Esc 返回搜索/取消录制`，右通知状态或「更改会自动保存」+ 始终显示的「重启 Kite」按钮。扩展管理/商店的搜索框与列表行也改为白 0x05 / 白 0x0C / 圆角 8 的旧配色。
- **分离窗口**：同样整窗渐变卡片 + 旧式标题栏（Kite 标识 + 名称 + 关键字 +「已顶置」chip + pin/min/close）+ 查询输入行 + 圆角 8 的深色面板（`theme::panel_fill`）。
- **扩展视图**（旧扩展头部 + `render_body` 扩展分支）：进入插件后顶部替换为旧版扩展标签 chip（图标 + 名称 + keyword + 关闭 ×）+ 右侧 `Esc 返回搜索` + 齿轮；其下是单行参数输入（对应旧 `ExtensionInputElement` 位置），下面是 12 px 内边距的插件绘制区（圆角 8、白 0x0C 描边、`#0D111C` 深色底）。
- **Theme tokens**（`theme.rs` 重写）：深色 `background #0B0E17 / foreground #F3F5FB / muted_foreground #929BB2 / accent #7C9CFF / success #34D399 / warning #FBBF24 / danger #FB7185`，并提供 `overlay(t, alpha)`（深色=白 alpha，浅色=墨色 alpha）、`tint(hex, alpha)`、`dim(t)`、`card_stops/angle`、`panel_stops`、`toast_bg`、`accent_stops`、`brand_mark`；浅色主题为新增（保持同一套布局与 alpha 语义，白底纸感深蓝 accent `#4F6BED`）。字体/圆角基准 `font_size 13.5 / radius 8`。
- **确认的取舍**：旧版只有深色主题，新设置项「外观（跟随系统/浅色/深色）」为迁移新增；分类 Tab 为迁移新增；`KITE_INSTANCE_SUFFIX` 等测试能力不可见。设置里的「开机自启」副标题沿用旧版「登录 Windows 后自动在托盘运行 Kite，不弹出窗口」文案；关于副标题改为描述 CPUI 而非 GPUI。

## D19. ABI 命名：`kite_plugin_*`，产品中不出现外部项目名（用户要求）

用户明确要求：产品中不要出现那个仅用于技术验证的参考项目的名称。因此对迁移后的 ABI 做一次纯命名替换（行为不变）：

- `export_plugin!` 生成 `kite_plugin_abi_version` / `kite_plugin_cpui_version` / `kite_plugin_manifest` / `kite_plugin_create` / `kite_plugin_render` / `kite_plugin_destroy`（静态 manifest 变量 `__KITE_PLUGIN_MANIFEST`）；SDK 版本常量保持 `ABI_VERSION = 1`、`CPUI_VERSION = "0.4.2"`。
- 宿主 `plugins.rs` 只查找并校验 `kite_plugin_*` 符号，错误文案（如「缺少 kite_plugin_cpui_version 导出」「不是有效的 Kite 扩展（缺少 kite_plugin_abi_version 入口符号）」）同步；旧 GPUI 协议识别逻辑（仅导出 `kite_extension_entry_v1`）保持不变，仍给出「此扩展基于旧版 GPUI 协议，请升级到 CPUI 版本」。
- 清理范围：全部源码、SDK 文档、README、`docs/migration-*.md`、示例扩展（hello/legacy）、`scripts/isolated_run_test.py`；提交 `34242d0`（重命名）+ `e87c7e6`（措辞整理）。验证全仓库对旧项目名的检索无任何输出。
- **兼容性**：迁移过程中从未发布过使用旧中间符号的 DLL；本轮 6 个扩展仓库已按 `kite_plugin_*` 重新构建（v0.2.0）。若有按中间 SDK 编译的 DLL，其导出符号不匹配，宿主会把它视为无关 DLL 静默跳过（不属于旧 GPUI 协议，不会报升级提示）。
- 设置页扩展管理提示文案改为「扩展运行在 Kite 插件 ABI v1（CPUI 0.4.2）上」。（v0.4.6 按旧 GPUI 设计复刻时已移除该提示行，见 D28。）

## D20. 官方 / 本地扩展迁移到新 SDK（6 个仓库）

用户要求「修复所有扩展兼容新 sdk，之后再本地启动我看看」。除主仓库外，以下独立 git 仓库全部重写为 CPUI 立即模式 `Plugin`（`kite-sdk 0.2`、`cpui = "=0.4.2"`、`export_plugin!`、版本 `0.2.0`），各自已提交（未 push），构建产物已验证：

| 扩展仓库 | 本地路径 | 新提交 | 主关键字 | DLL / 测试 | 备注 |
| --- | --- | --- | --- | --- | --- |
| kite-ext-json | `D:\Desktop\kite-official\kite-ext-json` | `5c7f89d` | `json` | `kite_ext_json.dll` 1,942,528 B；20 tests | CPUI `textarea` 编辑器 + 实时校验/错误行高亮 + 格式化/去注释/压缩复制/转义复制/转 XML/转 TypeScript/剪贴板导入 + 完整 JS 过滤预览；URL 参数转 JSON 折叠为 `json url a=1&b=2` 或工具栏面板。**简化**：无行号、无代码折叠、无逐 token 语法高亮（CPUI 0.4.2 textarea 仅支持背景高亮），旧别名/独立 `urlparams2json` 命令取消 |
| kite-ext-monitor | `D:\Desktop\kite-official\kite-ext-monitor` | `5dbe093` | `mon` | `kite_ext_monitor.dll` 2,021,376 B；14 tests | 全功能：CPU/内存/磁盘/网络四卡片 + Top6 进程 + 暂停/继续 + 复制报告；`request_repaint_after(250ms)` + 1s 采样；离屏 ABI 点击测试验证复制报告回调 |
| kite-ext-codehelper | `D:\Desktop\kite-official\kite-ext-codehelper` | `a4a18ce` | `timestamp` | `kite_ext_codehelper.dll` 2,019,328 B；13 tests | 10 个工具全部保留并集中在标签栏：时间戳、UUID、6 哈希、Base64 编解码、URL 编解码、Unicode、进制、HTML 转义；旧多关键字折叠为插件内命令：`timestamp md5 hello`（首词为旧关键字时切页并预填剩余输入；否则整段作为当前工具输入）；自绘输入改为 CPUI `text_input` |
| kite-ext-focus | `D:\Desktop\kite-official\kite-ext-focus`（新 clone） | `9b8aa04` | `timer` | `kite_ext_focus.dll` 1,858,560 B；12 tests | 全功能：三阶段 25/5/15、自绘环形进度弧、暂停/继续/重置/下一阶段/再来一轮、轮数、复制进度、阶段完成提示 + 系统提示音；`Instant` 截止时间 + `request_repaint_after(100ms)` |
| kite-ext-color | `D:\Desktop\kite-official\kite-ext-color`（新 clone） | `f80cfab` | `color` | `kite_ext_color.dll` 2,084,352 B；11 tests | 全功能：实时预览/WCAG 对比度、HEX/RGB/HSL/HSV/CMYK 点击复制、通道 ±8、随机配色、16 色板、新增自定义 HEX/rgb 输入与 `color #ff8800` 查询解析；README 重写为新 SDK 模板指南 |
| kite-ext-hzero-crypto | `D:\WorkProjects\workspace\repos\kite-ext-hzero-crypto`（用户私有扩展） | `1b62954` | `hzero` | `kite_ext_hzero_crypto.dll` 1,913,856 B；20 tests | 加密/解密、默认/生成密钥、URL-safe、`ENC(...)` 解包、从剪贴板、复制结果、`ui.alert` 错误；保留 `src/hzero.rs` 与 Java `JAVA_VECTORS` 测试；删除 `src/edit.rs`；ID 保持 `io.xausky.kite.hzero-crypto` |

共同变更：
- `Cargo.toml`：版本 0.2.0、独立 `[workspace]`、`kite-sdk = { path = "../kite/crates/kite-sdk" }`（hzero 仓库用相对路径 `../../../../Desktop/kite-official/kite/crates/kite-sdk`）、`cpui = "=0.4.2"`（Cargo.lock 锁定 0.4.2/对应 render）；README 去除 GPUI/旧工作区说明，改为 CPUI + 新 ABI 的安装/构建/预览说明并如实列出简化项；各扩展 `docs/screenshot.png` 用新版 `kite-preview` 渲染替换（codehelper/hzero 另新增截图）。
- `.github/workflows/release.yml` 改为自包含 Windows 工作流（checkout 本扩展与 `kite-official/kite@main` 为兄弟目录 → test/build → 打包 DLL zip → 上传 artifact / tag release），不再调用旧 GPUI 的 `build-actions` staging 流程；`kite_ref: main` 需等迁移后的 Kite 主仓 push 后才可运行（当前远端 main 仍是 v0.3.8）。
- 旧 GPUI 协议的自绘输入/实体/`cx.spawn`/`kite_extension_*` 导出全部删除；剪贴板读取用 `ui.clipboard_text()`，复制/通知用 `ctx.copy_text`/`ctx.notify`，定时刷新用 `ui.request_repaint_after` + `Instant`，所有插件均由 CPUI 立即模式绘制并随宿主主题适配深浅色。
- **本地安装**：先把 `%APPDATA%\Kite\extensions` 原有 4 个旧 GPUI DLL（codehelper/hzero_crypto/json/monitor）备份到 `D:\Desktop\kite-official\extensions-backup-gpui-20261221\`，再复制 6 个新 DLL（新增 focus、color）到 `%APPDATA%\Kite\extensions`。用新宿主 `kite-preview`（`KITE_PLUGIN_DIR=%APPDATA%\Kite\extensions`、隔离 `KITE_DATA_DIR`）验证：设置→扩展管理 显示 **6 个已启用扩展、0 错误**；`--ext-keyword` 逐一为 `json/mon/timestamp/timer/color/hzero` 均输出对应 `plugin: … v0.2.0` 且无 `plugin error`；六张新预览图在 `docs/screenshots/plugin-{json,monitor,codehelper,focus,color,hzero}.png`。
- 所有扩展仓库对旧项目名的检索均为空；主 Kite 仓库仍保持干净。

## D21. 第二轮扩展迁移：回归旧版布局、功能与样式（用户反馈「面目全非且没有代码着色」）

第一轮把 JSON 编辑器简化成 plain `textarea`（无语法着色/行号/折叠/旧工具栏），其他扩展也各自换了排版。用户要求重新迁移、所有扩展对照旧版尽量保留原本布局/功能/样式。逐一对照 `git show HEAD~1` 旧源码与 `D:\Desktop\kite-official\old-shots\*` 旧截图后重做（各扩展仓库独立提交，未 push；主仓库代码未改）：

| 扩展 | v0.2.1 提交 | 测试 | 新 DLL 大小 | 回归内容 |
| --- | --- | --- | --- | --- |
| kite-ext-json | `f6e836e` | 43 passed | 2,005,504 B | **完全重写 UI**：CPUI `canvas(...).ime().track_pointer()` 自绘代码编辑器（新增 `src/editor.rs` 21 个纯逻辑测试 + 离屏交互测试）。旧版 8px 圆角深色面板；58px 行号栏（右对齐，当前行高亮）；折叠箭头 `⌄/›` 单击折叠/展开；旧色语法着色（Key `#9CDCFE`、String `#CE9178`、Number `#B5CEA8`、true/false/null `#569CD6`、标点 `#D4D4D4`、普通 `#E6EAF2`，选区 `#264F78CC`、光标 `#F59E0B`）；鼠标点击定位/拖选、Shift 点击/方向键扩选、Home/End/PageUp/PageDown、Enter、Tab 两空格、Ctrl+A/C/V/X、撤销重做 Ctrl+Z/Ctrl+Shift+Z/Ctrl+Y、IME 预编辑与候选定位；滚轮滚动只画可见行并裁剪。底部旧版工具栏：`this` + JS 过滤输入框（旧 placeholder 原文、实时只读预览、错误提示、回车/清空/点击编辑区返回）+ 8 个图标按钮（`{}` 格式化、去注释、折叠全部、展开全部、压缩复制、压缩转义复制、`<>` 转 XML、页面图标转 TypeScript，旧顺序/tooltip/hover）；右下角 toast（成功绿边 3.2s / 错误红边 4.8s，不再常驻）；旧版 10 行示例 JSON、查询 JSON/`json url ...`/首帧剪贴板自动带入；`json_core.rs` 原样保留 10 测试 |
| kite-ext-monitor | `0ef8d63` | 14 passed | 1,999,872 B | `src/view.rs` 基本重写：整高圆角面板；面板内顶部行左侧 `系统监控` 15px + 绿点实时状态、**右上**「暂停/继续」「复制报告」胶囊按钮；4 张 106px 指标卡（去掉图标，标签 + 右上色点 + 26px 数值 + 说明 + 底部 5px 轨道色条，蓝紫/绿/琥珀/青色系）；进程面板 `h_fill` 延伸到底（去掉新版的列头/斑马纹/底部说明与按钮），列宽/行高/字号/CPU 分色按旧版；采样/暂停/复制报告逻辑与测试保留 |
| kite-ext-hzero-crypto | `ddbc9c7` | 25 passed | 1,895,936 B | 恢复旧版紧凑琥珀表单：`header`（加密/解密 tab chips + 右侧 `HZERO EncryptionUtils.AES`）→ 内容/密钥两行（标签 40px + 38px 高单行输入 + URL-safe/默认/生成按钮）→ 结果面板（标题 + 元数据 + 琥珀「复制」+ 等宽结果）→ 底部 `AES/ECB/PKCS5Padding · 密钥 N 字节 · AES-128` 状态行；旧面板 160° 渐变 `#121725→#0A0D15`、琥珀 `#FBBF24`；移除上一版的大标题/textarea/大 alert/底部工具条（粘贴仍可 Ctrl+V/右键）；`src/hzero.rs` 与 Java 向量未动；新增旧截图向量等 5 个测试 |
| kite-ext-codehelper | `c967762` | 15 passed | 2,039,808 B | 对齐旧版：独立 `Palette`（`SKY #60A5FA`、面板 `#10131A`、卡片 `#15181E`、输入框 `#14171F` + 蓝边 `#325077`、复制按钮 `#1E2939/#345279/#60A5FA`）；`-12px` 外边距恢复通栏；38px 标签栏 + 分隔线、选中 tab 26px 高圆角 6 无边框蓝色 tint chip；52px 输入行/38px 输入框 + 68×26 中性「其他时区」按钮；48px 结果卡片、标签列 96–200px 自适应、12.5px 等宽值；**蓝描边无图标「复制」按钮 45×26**；小写/大写改回两个 45×28 按钮；时区面板/页脚弯引号文案按旧版；所有 10 工具功能/解析逻辑保留，新增 2 个配色/列宽测试 |
| kite-ext-focus | `8ed7525` | 12 passed | 1,882,112 B | 30px 全圆角阶段胶囊（选中 accent 0x28 底/0x55 边/accent 字，未选白 0x0A）；206px 环/半径 88/11px 轨道 + 纯 accent 弧 + 末端圆点（去掉起点点）；50px semibold 倒计时；状态/文案配色按旧源码；底部去掉图标：重置/下一阶段 40px 描边胶囊、**主按钮 150×42 渐变(accent→accent2 120°) + 深色粗体字**、复制进度为无图标文字链接；「开始专注」统一文案；保留全部计时/阶段/提示音/复制逻辑与测试 |
| kite-ext-color | `7a7a627` | 11 passed | 2,110,976 B | 对齐旧版：标题行 28px/随机配色无图标胶囊（白 0x0A 底 0x16 边）；预览卡 228×520 圆角 18、边框白 0x1E；编码卡片行距 8/44px 高圆角 11/底色 0x06 边 0x0C、标签 10px dim、复制高亮青色 `#22D3EE`；RGB 通道框 34px、± 改回 22×22 文字小方钮；色板选中改回 1px 内描边叠在色块本身（与旧图逐像素对齐）；自定义 HEX 行保留在色板下方空白处不挤压原布局；测试保留 |

- 安装：停掉正在运行的 Kite → 上一版（第一轮 v0.2.0）6 个 DLL 备份到 `D:\Desktop\kite-official\extensions-backup-v0.2.0-20261221\`（原始 GPUI DLL 备份仍在 `extensions-backup-gpui-20261221\`）→ 新 v0.2.1（hzero 0.2.0）DLL 覆盖到 `%APPDATA%\Kite\extensions`。
- 验证：`kite-preview`（debug 宿主，已含 `kite_plugin_*` ABI 与 Enter 修复）在 `KITE_PLUGIN_DIR=%APPDATA%\Kite\extensions` 下六个关键字逐一输出 `plugin: … v0.2.1`（hzero v0.2.0）、无 `plugin error`；`plugin-{json,monitor,codehelper,focus,color,hzero}.png` 与 `settings-installed.png` 已用新版重新生成并肉眼与旧截图对照（JSON 行号/着色/折叠/底部工具栏布局与旧版一致；monitor 顶部按钮/卡片/满高进程面板；hzero 紧凑琥珀表单；codehelper 旧卡片与蓝描边复制按钮；focus 渐变主按钮与胶囊；color 近逐像素一致）。
- 已知差异（源于新宿主/字体，不是扩展逻辑）：新宿主比旧版多扩展标签头下的一行搜索参数输入，内容区高度少约 30px；CPUI 字体栅格化与旧 GPUI Consolas 宽度略异（扩展内已做字距/列宽补偿）；旧版无浅色主题、新主题为对应浅色设计。JSON 详见 D21 表中的简化项（无横向滚动/拖选不自动滚动/无双击三击选词/Ctrl+方向键单字符/过滤框长文本截断/画布不暴露无障碍文本）。

## D22. 宿主交互修复（用户截图反馈）

1. **插件视图顶部多出的搜索参数行**：上一版 `plugin_page` 在扩展标签头下渲染了一行宿主 `TextInput`（搜索图标 + `json`），这是迁移初版为支持「`<keyword> <args>` 继续输入」而添加的宿主控件；旧版 GPUI Kite 进入扩展后顶部只有扩展标签 chip + `Esc 返回搜索` + 齿轮，下方直接是扩展内容（旧 `ExtensionInputElement` 是不可见的按键转发器）。该行既多余，又会在 `app.need_focus` 时用 `ui.focus` 抢走插件自绘输入控件的焦点。修复：删除 `plugin_page` 中的 TextInput 行、`changed` 重算与 focus 逻辑；插件视图直接渲染在 `px12/pb10` 内的圆角 8 面板里，键盘/IME/鼠标全部交给扩展自己的控件（JSON 编辑器自绘 `canvas.ime()`、codehelper 的 `text_input` 等）。
2. **恢复旧版 Enter 打开语义 + 保留参数**：改为新增 `LauncherApp.show_plugin: bool` 门控：输入 `json`、`json `、`json {"a":1}`、`timestamp md5 hello` 时只更新普通搜索结果，不再因为 `split_plugin_query` 前缀匹配而自动切走搜索框（否则没有宿主参数行就无法输入参数）。按下 Enter / 点击扩展搜索结果时 `activate_item(Action::OpenExtension)`：若查询以 `<keyword> ` 开头则原样保留（原始大小写与参数）供 `ctx.query()` 使用（`json {"a":1}` 自动带入编辑器、`json url a=1&b=2`、`timestamp md5 hello` 切到哈希页并预填 `hello`）；否则（只输入了关键字/模糊前缀）写入 `"{keyword} "`。然后置 `show_plugin=true`、`need_focus=false`。Esc、扩展标签 ×、隐藏、关闭设置/分离窗口、禁用/卸载/重载扩展、重新显示主面板等都会清 `show_plugin`。`kite-preview --ext-keyword` 的 preview helper 同步置 `show_plugin=true`。
   - 验证（临时 CPUI 离屏探针，注入真实字符事件，验证后已删除）：`json ` / `json {"a":1}` / `timestamp md5 hello` 输入中均 `show_plugin=false, active=None, results=1`；Enter 后 `show_plugin=true`、query 原样、active 分别为 JSON 编辑器 v0.2.1 / JSON 编辑器 v0.2.1 / 编码小助手 v0.2.1、无 plugin error；Esc 后 query 清空、show_plugin=false。
3. **首次按 Ctrl+D 显示主页面（第二次才正常）**：原因 —— `App::update` 里 `detach_extension(app)` 调用 `app.open_window(kite-detached-N, ...)`（该请求由 CPUI 排队、稍后才真正创建窗口），而同一轮 `update` 紧接着执行「用户关闭窗口」清理：`if !app.windows().contains(&detached_window(idx)) { self.detached=None; self.end_plugin(); }`。`app.windows()` 此刻尚未包含新窗口 → 误判为用户已关闭 → 清掉 `detached` 状态；随后 CPUI 创建了 `kite-detached-1` 窗口，但 `App::ui` 按 `self.detached` 匹配窗口失败 → fallback 到 `main_ui`（所以第一次弹出的是主页面）。第二次 Ctrl+D 时该窗口已在 windows 列表中存在 → 清理检查通过 → 正常渲染 `detached_ui`。修复：新增 `detached_seen_open: bool` 闩锁 —— `detach_extension` 时置 false；`update` 中若 `app.windows().contains(&detached_window)` 置 true；只有 `seen_open && !contains` 才视为用户关闭并清理。`close_requested`、`show_main`、`open_settings`、`reload_extensions`、`uninstall_extension` 重置该闩锁。设置窗口也有同样竞态（`want_open_settings` 打开后同一轮 update 就检查存在性），同样新增 `settings_seen_open` 闩锁并在 `close_settings`/Ctrl+D 唤回/`close_requested` 等处复位。
4. **截图右下角「2 个扩展加载失败」**：`%APPDATA%\Kite\extensions` 只有 6 个有效 v0.2.1 DLL，错误来自 exe 同目录的开发构建残留 `D:\.cache\cargo\release\kite_ext_{hello,legacy_extension,hzero_crypto}.dll`（此前 `cargo build examples` / 旧 hzero 构建落在共享 release 目标目录），被 `discover_extension_paths()` 的 `<exe_dir>/kite_ext_*.dll` 规则扫到：legacy 与旧 GPUI hzero 触发旧协议错误（2 个失败），hello 示例作为额外有效扩展被多加载。已把这 3 个构建残留移到 `D:\Desktop\kite-official\build-examples\stale-release-dlls\`；正式安装布局的 exe 旁不会出现这些开发产物。清理后 appdata 与 release 目录只含 6 个扩展。
5. **分离窗口（Ctrl+D）顶部也有同样的搜索参数行（用户再次反馈）**：`detached_ui` 里仍保留了上一版加的 `TextInput`（`输入参数（扩展查询）…`）。旧版分离窗口在标题栏（图标/名称/关键字 + 置顶/最小化/关闭）下面直接就是扩展界面（旧 `docs/detached.png` 可证）。已删除该输入行与 `query_changed` 回写逻辑；分离时 `DetachedState.query` 仍然保存并传给 `ctx.query()`（参数在按 Ctrl+D 前已输入）。新增离屏探针（920×680，模拟 detached 窗口）：`plugin-json-detached.png` 显示标题栏 + JSON 编辑器（整高，无搜索框），`timestamp` 分离窗同样正常。
6. **分离窗口里 JSON 编辑器不接收键盘输入（修复时顺带发现）**：CPUI 的焦点是按窗口独立的；Ctrl+D 复用同一插件实例在新窗口渲染时，JSON 自绘 canvas 的 `want_focus` 已在主窗口消费完，新窗口没有焦点 → 打字无效、必须先点一下编辑器。修复：`kite-ext-json` 在 `want_focus || !resp.focused()` 时请求 `ui.focus(&resp)`（canvas 是该插件唯一可聚焦控件，不会抢其它控件焦点），版本升 **0.2.2**，提交 `d93add1`，43 tests 通过。离屏探针验证：修复前 detached 窗口注入字符 `x` → `changed_pixels=0`；修复后 → `changed_pixels=135`（文本插入）。codehelper 等使用 CPUI `text_input().autofocus()` 的插件在分离窗口自动聚焦正常（探针 timestamp `changed_pixels=207267`）。
7. 验证汇总：`cargo test --workspace` 全绿（core 21 / launcher 26+1 ignored + home_scroll 1 / sdk 4 / doctest 1）；`cargo build --release --workspace` 0 warning；`kite-preview` 重新生成 6 张 `plugin-*.png`（已无宿主参数行，JSON 编辑器面板得到旧版整高）与 `settings-installed.png`；新增 `plugin-json-detached.png`；重启 Kite 后进程正常、无 `panic.log`。

## D23. v0.4.1：主窗口顶部拖动 + 7-Zip Help 图标过小（用户反馈）

1. **主页上边缘拖动不可用**：旧版 `hitkit.rs` 通过窗口子类化把主窗口顶部 12 px 设为原生 `HTCAPTION` 拖动条（`MAIN_TOP_DRAG_STRIP = 12.`）；迁移到 CPUI 后删除了 hitkit，主窗口无边框但没有任何 `.drag_window()` 区域（只有设置页/分离窗口的标题栏有），所以顶部空白处拖不动。修复：在 `main_ui` 的根 `ui.stack()` 最上层加一个绝对定位的 12 px 高透明容器（`left/right/top 0`、`h(12)`）并 `.drag_window()`。主窗口 header 顶部内边距正好是 `pt(12)`，该条只覆盖搜索框上方的空白边距，不遮挡输入框/按钮；与旧版 strip 高度一致。
2. **7-Zip Help 图标极小**：它是指向 `7-zip.chm` 的快捷方式。实测 shell 的 JUMBO（256）图像列表对 `.chm` 返回一个 64×64 画布，但真正画出来的只有左上角 10×10 的 glyph（opaque 77 像素）；旧 `hicon_from_image_list` 无条件返回第一个成功的 JUMBO，于是 44 px 图标框里只显示一个小点。同一文件的 EXTRALARGE（48 px）给出正常的 35×40 glyph（910 像素），`SHGetFileInfo(LARGEICON)` 为 32 px / 413 像素。修复：`icons.rs` 改为候选打分——`icon_bbox` 计算不透明包围盒，`icon_score = (可见最大边, opaque 像素数)`，`keep_better_icon` 在 `PrivateExtractIcons(64)` / JUMBO / EXTRALARGE / `ExtractIconEx` / `SHGetFileInfo(32)` 候选中择优；`bitmap_from_image_list` 同时取 JUMBO 与 EXTRALARGE 并择优，`icon_from_file`、`shell_icon`、`icon_from_app_id` 全部走该逻辑。修复后 7-Zip Help 使用 48×48（bbox 35×40）图标，`kite-preview --query '7-Zip'` 中与 7-Zip / 7-Zip File Manager 图标大小一致；7zFM 仍取 64×64（2668 像素）不变。新增单元测试 `prefers_the_icon_that_fills_its_canvas`（合成 64 画布角落 10px glyph vs 48 画布 35×40 glyph，先后顺序无关地择优）。
3. **版本与发布**：`0.4.0 → 0.4.1`（root `Cargo.toml` / `Cargo.lock` / README / 官网 / GUIDE 的当前版本引用；历史 "从 v0.4.0 起" 保留）；tag `v0.4.1` 触发 CI Build + Release（`KiteSetup-0.4.1.exe` + `kite-windows-x64.zip`）。扩展版本不变（仍兼容 v0.4.x）。

## D24. v0.4.2：Geek Uninstaller 右键菜单补全 + 收藏拖动排序修复（用户反馈）

1. **Geek Uninstaller 右键只有「收藏」，没有「打开文件位置」「以管理员身份运行」**：它来自 `Get-StartApps`（`AppID = D:\.scoop\apps\geekuninstaller\current\geek.exe`，即**完整 exe 路径**），不是开始菜单 `.lnk` —— `indexer::is_noise` 会过滤标题含 `uninstall`/`卸载` 的快捷方式（旧版也如此），所以经典桌面应用有时以 `Action::LaunchAppId` 出现。旧条件 `matches!(action, LaunchShortcut | Spawn)` 只给这两类加 Reveal/RunAsAdmin，且 `launch::reveal_in_explorer` / `run_as_admin` 对所有 `LaunchAppId` 一律报「商店应用不支持…」。
   修复（`kite-core/src/launch.rs` + `ui.rs` + `launcher.rs`）：
   - 新增 `app_id_path(app_id) -> Option<&Path>`：仅当 AppID 是**绝对路径且文件存在**时返回路径；新增 `supports_file_actions(action)`：`LaunchShortcut | Spawn` 恒真，`LaunchAppId` 仅路径型为真，其余 false。
   - `context_menu` 与 `supports_context_menu` 改用 `supports_file_actions`；`reveal_in_explorer` 对路径型 `LaunchAppId` 用 `explorer.exe /select,"<exe>"`，`run_as_admin` 用 `Start-Process -FilePath '<exe>' -Verb RunAs`。真 UWP AUMID（如 `Microsoft.WindowsCalculator_8wekyb3d8bbwe!App`）保持原拒绝逻辑。
   - 验证：新单元测试 `launch::tests::path_like_start_app_ids_support_file_actions`；离屏探针右键 Geek 结果（`--query Geek`）截图 `screenshots-work/probe/ctx-geek.png` 显示 收藏 / 打开文件位置 / 以管理员身份运行 三项；UI 仍显示「开始菜单 · 商店应用」副标题（与旧行为一致）。
2. **主页收藏项拖动排序不可用**：`home_body` 在 `resp.pressed()` 为真时**每帧**重设 `app.favorite_drag = Some(FavoriteDrag { start: 当前指针, active:false, .. })`；CPUI 的 `Response::pressed()` 在整个按住期间（指针仍在同一格内）都为真，于是 `start` 每帧跟着指针走、距离永远到不了 6px 阈值，`active` 永远 false；拖到另一格时又被重置成 inactive，松手自然不排序。修复：只在 `app.favorite_drag.is_none()` 时（fresh press）创建拖动状态；之后按住移动/跨格/松手由 `main_ui` 顶部的状态机与 `home_body` 的 `fav_rects` 完成。新增确定性离屏回归测试 `crates/kite-launcher/tests/favorite_drag.rs`（合成 6 项、收藏前 3 项；模拟按下→格内移动 4 帧→移到目标格→松手）：验证拖动在格内越过阈值后 `active=true`、`start` 不被改写、松手后收藏顺序交换并提示「已调整收藏顺序」，再做一次向下拖动到第 3 位；修复前该测试失败（顺序不变）。
3. **版本**：`0.4.1 → 0.4.2`（Cargo/README/官网/GUIDE 当前版本），tag `v0.4.2` 触发 CI Build + Release；扩展版本不变。

## D25. v0.4.3：启动期间保持搜索结果；悬停时方向键仍可移动焦点（用户反馈）

1. **「正在启动 xxx」期间程序回到主页显示**：
   - 根因：旧版 `reset_session` 在隐藏/失焦时清空 `launching`；迁移后的 `reset_state_keep_session` 不清 `launching`。启动中窗口因新应用抢焦点而自动隐藏（focus-loss）、热键/Toggle 隐藏、或 `show_main` 重新呼出时会把 query 清空 → 主页，但 `launching` 仍为 `Some` → 于是出现「主页 + 正在启动 …」；启动中按 `Esc` 或点搜索框 × 清空 query 也会同屏；启动失败走 `show_main` 会清空 query 回到主页，而不是在原搜索结果上提示原因。
   - 修复（`launcher.rs` / `ui.rs`）：启动中（`launching.is_some()`）①失焦分支只隐藏窗口，保留 query/results/launching；②`hide_main`（Toggle/热键隐藏）跳过 `reset_state_keep_session`；③`show_main` 设 `reset_session = launching.is_none()`——启动未完成时重新呼出保留原搜索 +「正在启动 …」，启动结束后下一次呼出照旧重置主页；④忽略 `Esc` 与搜索框 ×；⑤`LaunchDone Err` 若窗口已隐藏且设置未打开，直接 `show_window` + `focus_window` 恢复主窗（不经 `show_main` 的 reset），在原搜索结果上显示错误；`LaunchDone Ok` 仍隐藏（未隐藏时 `hide_main` 正常重置）。
   - 实测（CUA 操作已安装 v0.4.3）：用失效快捷方式 OpenCode（失败路径）启动；启动期间发送 `Esc` → 仍停留在 `opencode` 搜索结果（修复前会清空回主页），随后错误提示显示在原结果底部；成功路径 7-Zip 仍显示「结果 + 正在启动 7-Zip」→ 启动完成后隐藏。`README` 的启动说明同步更新。
2. **鼠标停在界面上时按方向键无法移动焦点**：`home_body` / `results_body` 每帧都把 `cursor` 强制设为当前 hover 项，方向键刚移动就被下一帧的 hover 拉回；旧版 GPUI `.on_hover` 只在指针进入/离开项时触发一次。修复：新增 `LauncherApp.hover_sync: Option<usize>` 记录上次 hover 同步到的索引；只有 hover 移到**不同**项时才把 cursor 设为该项（鼠标停在原项时方向键/Enter 正常移动/激活）；指针离开列表/网格（`hovered_index == None`）时清除记忆；`recompute()` 也重置 `hover_sync`。鼠标移到新项仍会立即选中（与旧版一致）。
   - 回归测试：新增 `crates/kite-launcher/tests/home_hover_keyboard.rs`：18 项合成网格 + 收藏前 3 项；离屏指针 hover 收藏 #1 → `cursor=1`，Down → 7、Right → 8，连续帧不回落；移到收藏 #2 → `cursor=2`；移出网格后 Left → 1；结果列表 hover 第 1 行后 Down → 第 2 行并保持。修复前同逻辑会被 hover 拉回（v0.4.2 已用 CUA 实测复现：hover 第 2 行后 Down 仍停在该行）；修复后测试通过。
3. **版本/发布**：`0.4.2 → 0.4.3`（Cargo/README/官网/GUIDE），tag `v0.4.3` 触发 CI Build + Release；扩展不变。

## D26. v0.4.4：主页滚到底部/翻页时静止鼠标重置键盘选中位置（用户反馈）

- **现象**：主页按 `Down` 滚到底部（或自动加载下一页、滚出新的一行）时，键盘选中指示会跳到别的格/像被重置。
- **根因**：D25 的 `hover_sync` 以「hovered 索引是否变化」判断 hover 是否发生。键盘/滚轮滚动会让不同的格子滑到**静止的鼠标指针**下面，`hovered_index` 每跨过一格就变一次 → 立刻把 `cursor` 设为指针下的格子；在底部自动加载（48→96 项）与滚动时尤其明显。纯键盘（鼠标不在网格上）没有此问题。离屏探针复现：鼠标停在 `(100,260)` 的索引 6 格上，连按 Down 时 cursor 应为 12,18,24,30,…，修复前在滚动开始时被拉回 12、下一次又拉回 18…。
- **修复**：`LauncherApp.hover_sync` → `hover_pointer: Option<(f32,f32)>`（上一帧布局看到的指针位置）。`home_body` / `results_body` 每帧取 `pointer_now = ui.pointer()`，只在 `pointer_now != hover_pointer` 时把 `cursor` 设为当前 hover 项，然后更新 `hover_pointer`。指针不动时，无论内容是否滚到指针下、`hovered_index` 是否变化，都不改 `cursor`；鼠标真正移动后仍立即选中其下的项。`recompute()` 清空 `hover_pointer`，保证查询/结果集变化后首次 hover 仍能选中。
- **回归测试**：新增 `crates/kite-launcher/tests/home_keyboard_paging.rs`：130 项合成网格，鼠标停在索引 6 的格上，连按 10 次 Down：cursor 依次 12,18,24,30,36,42,48,54,60,66 不回落，期间 48→96 自动加载下一页，`hover_pointer` 保持不变；修复前该序列会在滚动帧回落到 12/18…。`tests/home_hover_keyboard.rs` 的断言改为 `hover_pointer` 并继续通过（鼠标移动到另一格仍会选中；移出后 Left/Right 正常；结果列表 hover 后 Down 正常）；`favorite_drag`、`home_scroll` 回归通过。
- **版本/发布**：`0.4.3 → 0.4.4`（Cargo/README/官网/GUIDE），tag `v0.4.4` 触发 CI Build + Release；扩展不变。

## D27. v0.4.5：启动改为直接 `ShellExecuteExW`（去掉每次 PowerShell 的开销）

- **背景**：启动耗时分析显示「正在启动」的时间几乎全是每次新起 `powershell.exe -Command Start-Process …` 的固定成本（本机 PowerShell 基线 ~170–180 ms；一次成功/失败 `Start-Process` 共 ~250–330 ms）。曾评估「预热并复用 PowerShell worker」：原型把后续启动降到 9–11 ms，但常驻 worker 占 **~88 MB** 内存，且首条命令仍有 ~80–100 ms JIT 开销。用户最终选择直接 `ShellExecuteExW`。
- **实现**（`crates/kite-core/src/launch.rs` 重写；`kite-core/Cargo.toml` 增加 `windows-sys.workspace = true`，workspace 已有 `Win32_UI_Shell` / `Win32_Foundation` / `Win32_UI_WindowsAndMessaging` / `Win32_System_Registry` 等 feature）：
  - `shell_execute(file, args, verb)`：`SHELLEXECUTEINFOW { cbSize, fMask = SEE_MASK_FLAG_NO_UI, lpFile=wide(file), lpVerb=None|"runas"|…, lpParameters=joined(quote_windows_arg(args)), nShow=SW_SHOWNORMAL }` → `ShellExecuteExW`；失败取 `GetLastError` → `shell_error_text`（2/3 找不到、5/26 拒绝访问、8 内存不足、27/28–30 关联/DDE、31/1155 无关联、32 缺 DLL、740 需管理员、1223 已取消、其它 `io::Error::from_raw_os_error` 文案）→ `无法启动 {file}: {msg}`。
  - `execute`：`LaunchShortcut(path)` → `.lnk` 路径直接交给 Shell；`LaunchAppId(app_id)` → 路径型（`Get-StartApps` 经典桌面应用，如 Geek Uninstaller）直接启动该 exe，否则 `shell:AppsFolder\<AUMID>`；`OpenUri(uri)` → URI / `.msc` / `.cpl` / `shell:RecycleBinFolder` 等原样；`Spawn { program, args }` → program + 按 `CommandLineToArgvW` 规则转义后的参数串。`run_as_admin` 用 `runas` verb；`reveal_in_explorer` 仍直接 `explorer.exe /select,"<path>"`（不走 ShellExecuteEx，也无 PowerShell）。
  - **没有**手写 `.lnk` 解析或 PE 头读取：快捷方式、目标/参数/工作目录、文件关联、AppID、URI 协议全部由 Shell 自己解析；图标仍走 `icons.rs` 的 Shell 图标 API。
  - 注意：**不要**加 `SEE_MASK_NOASYNC`——实测加上后 `ShellExecuteExW` 会等目标启动/响应（7zFM 411 ms、devmgmt.msc 896 ms、Geek 1596 ms）；只保留 `SEE_MASK_FLAG_NO_UI`（避免系统错误对话框），调用在 Shell 接受请求后即返回（7zFM 80 ms、cmd 20 ms、devmgmt.msc 166 ms、Calculator AUMID 58 ms、Geek 184 ms、ms-settings 50 ms、坏快捷方式错误 14 ms，见临时 probe；受 Shell/关联/首次冷启动影响会有波动）。`SEE_MASK_FLAG_NO_UI` 下坏快捷方式（OpenCode.lnk 目标缺失）返回 1223，错误文案为「操作已被用户取消」（与旧 PowerShell 报错同义）；若未装 NO_UI 会弹系统错误框，故选 NO_UI。
- **验证**：`kite-core` 单测 25（含新 `quotes_windows_arguments_for_shell_execute`、`maps_shell_error_codes_to_messages`、`start_app_targets_use_shell_apps_folder_for_packaged_ids`、`missing_shortcut_returns_a_descriptive_error`）；`cargo test --workspace` 全绿；release 0 warning。临时 probe（已删除）实测 `.lnk`(7-Zip File Manager)、`Spawn(cmd /c exit)`、`OpenUri(devmgmt.msc / ms-settings:display)`、AUMID Calculator、路径型 AppID Geek 全部 `Ok` 且对应进程/窗口启动（测后已关闭）；缺失快捷方式返回描述性错误。CUA 实测真实 Kite：搜索 7-Zip → Enter → 7zFM 启动、Kite 隐藏（首次截图 233 ms 时已隐藏，提示很快）；搜索 OpenCode → Enter → 原结果上显示「启动失败：无法启动 …\OpenCode.lnk: 操作已被用户取消」。
- **仍未自动验证**：`runas` 的 UAC 同意/取消流程（无法自动点安全桌面弹窗）；DDE 型文件关联（如旧 Office）的异步错误回报。`Windows` 以外的 stub 保持「仅支持 Windows」。
- **版本/发布**：`0.4.4 → 0.4.5`（Cargo/README/官网/GUIDE），tag `v0.4.5` 触发 CI Build + Release；扩展不变。

## D28. v0.4.6：扩展管理 / 扩展商店按 GPUI 版设计复刻（用户反馈）

- **问题**：v0.4.x 迁移后的设置页把「扩展管理 / 扩展商店」换成了另一套设计（36 px 0x05 搜索框 + 「搜索已安装扩展（名称、关键字、DLL）…」、居中「已安装扩展 · N」+「重新扫描」、行内 `keyword + 空格` + 「已启用」pill + 「禁用 / 卸载」按钮、底部 ABI 说明；商店搜索框在最上、排序 segmented、主色 Download 按钮、pill「已安装 vX」、无页头「复制开发提示词」/无旧空态/无「已加载全部结果」，与旧 GPUI 版差距过大）。
- **基准**：`920c8d4` 的 `render_extension_row` / `render_settings_installed` / `render_settings_market` / `settings_search_box` / `render_settings_header`，以及官网旧截图 `assets/store.png`、`store-empty.png`、`settings-general.png`（已备份到 `old-shots/gpui-site/`）。
- **复刻内容**（`crates/kite-launcher/src/ui_settings.rs`）：
  - **窗口**：`SETTINGS_H` 640 → **684**（旧 `WIN_H_EXT`，设置窗口 780×684）；通用 / 关于页也随之恢复旧高度。
  - **共享搜索框** `old_search_box`：34 px 高、px 10 / gap 8、圆角 8、白 0x08 填充 + 0x10 描边、14 px `IconName::Search`（dim）、CPUI `TextInput` 的 `clearable()` 清空 ×；恢复旧 placeholder「搜索已安装的扩展（名称、关键字、作者）」「搜索扩展（名称、描述、作者）」。
  - **扩展管理**：搜索框 → 页头行（左「扩展管理」11 semibold dim +「将扩展的 .zip 安装包或 .dll 文件拖入窗口即可安装」10.5 dim；右「已安装 N 个扩展」或「匹配 M / N 个扩展」）→ 旧式行：34 px 着色图标块 + 13.5 semibold 名称与 10.5 dim 元信息（同行），**keyword keycap 紧随元信息之后放在同一行**（用户标注图要求，见下）→ 11.5 muted 描述；右侧 38×22 旧开关（accent 色，点击切换）、旧「重启生效」/「更新到 vX」tinted 小按钮（来自 `source_repo_for_file` + `latest_version_for_repo` + `file_pending_replace`；更新中… 文案）、`user_installed` 时 24 px 描边垃圾桶「卸载」（悬停 danger）；禁用行 opacity 0.6。**移除**「重新扫描」按钮与底部 ABI 说明；错误改为旧琥珀色卡片；空态「未发现扩展。到「扩展商店」安装，或将扩展的 .zip / .dll 文件拖入窗口安装。」；无匹配卡片「没有找到与“X”匹配的已安装扩展」。
    - **行高收紧（用户标注图，v0.4.6 内）**：用户标注「按照图片放置关键字，将每一项高度减少一些」：keyword keycap 从旧 GPUI 的第三行移到标题/元信息行末尾（`名称 vX · 作者 [keyword]`；当时为 `vX · 作者 · 用户安装`，D31 已去掉「用户安装」），行内列 gap 4 → 3、行上下 padding 10 → 9；行高从约 74 px 降到约 57 px，6 个已安装扩展在 780×684 内**一屏全部显示**（此前第 6 行被裁切需要滚动）。这是对旧 GPUI 布局的唯一有意偏差（按用户要求）；其余布局仍按旧版。
  - **ABI 字段缺失的映射（历史，已被 D30 取代）**：CPUI `PluginManifest` 只有 id/name/keyword/description/version，没有旧 GPUI descriptor 的 author/icon/accent/多命令。D28 当时按已知 keyword 映射旧 manifest 值（hzero → Database / 0xFBBF24 / xausky；json → Braces / 0xF59E0B；timer → Timer / 0x7C9CFF；mon → Monitor / 0x22D3EE；timestamp → Clock / 0x60A5FA；color → Palette / 0xF472B6；作者 Kite），未知扩展回退 `IconName::Plug` / 0x7C9CFF 与 DLL 名。**v0.4.6 内随后由 D30 改为 SDK 0.3 的 `PluginMetadata`（AUTHOR/ICON/ACCENT/HOMEPAGE），所有硬编码 keyword→图标/作者映射已删除**；旧 `kite-sdk 0.2` DLL 仍走空元数据回退。旧的多命令 keyword chips 仍无法还原（ABI v1 每扩展一个 keyword），只显示该 keyword。
  - **扩展商店**：页头行（左「扩展商店 · GitHub topic: kite-ext」+「共 N 个仓库」或「已加载 N / 共 M 个仓库」；右「复制开发提示词」accent chip + `Star 最多` / `最近更新` chips + `刷新`（加载时「搜索中…」））→ 搜索框 → 行：34 px accent 0x22 globe 图标块、13 semibold `full_name` + 旧版本徽标 `v{latest}` + 金色 `★ N`、11.5 muted 描述（无简介时「（该仓库没有填写简介）」）；右侧状态文字「已安装 / 可更新 vX / 待重启生效」+ 旧按钮（安装 / 更新为 accent 0x26+0x55，重新安装为灰 0x08+0x14，任一安装中整体 opacity 0.5，安装中… / 更新中…）；空态旧卡片（「正在从 GitHub 搜索 kite-ext 主题的扩展仓库…」/ 错误琥珀卡 /「没有找到与“X”匹配的扩展仓库」+ 复制开发指引提示词 callout）；底部加载区「正在加载更多…」/ 错误 +「重试」/「加载更多」/「已加载全部结果」；**移除**底部 ABI 说明；恢复「复制开发提示词」两处入口（复制 `GUIDE_PROMPT`，footer notice 用旧文案「已复制插件开发提示词，可粘贴给任意 AI Agent 并替换需求占位」）。
  - **滚动**：实现旧版商店无限滚动——距底 ≤ 180 px 自动 `load_more_market()`（抽成纯函数 `market_should_autoload(offset, max_offset, loaded, has_more, loading, loading_more, has_error)`，带单测；`max_offset == 0` 不触发）；「加载更多」保留兜底。另把此前只置位未消费的 `settings_scroll_top` 接到 CPUI `set_scroll_offset(&scroll_resp, 0.0)`：切 tab / 改搜索 / 改排序后回到顶部。
  - **工具**：`KITE_TEST_SETTINGS_TAB=installed|market`（`--help` 列出）打开设置时直接切到对应 tab，便于离屏/截图自动化；`kite-preview` 新增 `--demo-market` / `--demo-market-empty`，不联网注入 5 个演示仓库/版本与空查询，用于可复现的 `settings-market.png`、`settings-market-empty.png` 生成。
- **验证**：
  - 新增 `crates/kite-launcher/tests/settings_tabs.rs`（离屏 780×684，CPUI `Context`/`Offscreen` 驱动 pointer 点击与文本输入，无真实桌面/剪贴板/网络）：① 扩展管理空态 → 点搜索框输入 `zzzz` → 无匹配卡片（像素差 > 500）→ 点清空 × → query 清空、恢复原页面；② 预载 5 仓库的 General 页 → 点「扩展商店」tab → tab 切换且不触发网络 → 点页头「复制开发提示词」→ notice 为旧文案 → 设 `zzzzzzz` 空结果 → 点空态 callout → notice 旧文案 → loading / error 卡片渲染；③ 2 仓库 + `has_more` 短列表不自动加载，搜索更新页面。
  - `ui_settings::tests` +3：已知扩展 icon/accent 映射、作者映射、`market_should_autoload` 的 180 px 阈值与 6 个 guard。
  - 离屏截图（`kite-preview`，真实扩展目录 + `--demo-market`）更新 `docs/screenshots/settings-general.png`、`settings-general-light.png`、`settings-installed.png`、`settings-market.png`（均 780×684），与旧 `store.png` / `store-empty.png` 布局逐项对照（页头、34 px 搜索框、行高/列、按钮/状态、空态 callout、底部提示）；`settings-installed.png` 已按用户标注图更新为 keycap 同行 + 紧凑行高（6 行全显示、无滚动条）。
  - `cargo test --workspace` 全绿（core 25、launcher lib 30+1 ignored、settings_tabs 3、home 4 个离屏测试各 1、sdk 4、doctest 1+1 ignored）；release 0 warning；`kite 0.4.6 · cpui 0.4.2 · plugin-abi 1`。
- **未做**：扩展图标/作者/多命令无法从 ABI v1 manifest 恢复（需扩 ABI，未改）；旧版扩展管理/商店使用 `settings_scroll` 的历史滚动位置在某些切换时的精确还原未逐帧比对（已恢复切页/搜索/排序回顶 + 商店自动翻页）。
- **版本**：`0.4.5 → 0.4.6`（Cargo/README/官网/GUIDE），扩展仓库不变。

## D29. v0.4.6：主窗口消息 toast 自动消失（用户反馈「有的消息会常驻在下面不会自动消失」）

- **现象**：主界面右下角有时常驻「● 已卸载 Hosts 切换」等一次性通知，不自动消失（截图：主界面底部 toast 绿点 + 文案），直到再次操作或隐藏窗口。
- **根因**：
  1. CPUI 版 `app.notice` 只是状态字符串；`ui::status_overlay` 每帧只要 `notice.is_some()` 就画右下 toast，没有时间戳/超时；旧 GPUI `render_toast` 同样要等后续 reset/hide 才清空。
  2. 设置窗右上 × 走 `close_requested` 分支，只清 `settings_open` **没有清 `notice`**（只有 `close_settings` 清）；在设置里卸载扩展后点 × 关闭，`notice` 留在主窗 → 常驻 toast。
  3. 设置页也调用 `status_overlay`，`notice` 既进 footer 又画一遍右下 toast；旧版 `render_toast` 在 `settings_open` 时直接返回 None。
- **修复**：
  - `LauncherApp` 新增 `notice_seen: Option<(String, Instant)>`。`ui::status_overlay`（主窗与分离窗口调用）首次显示 notice 时记录时间；`NOTICE_TTL = Duration::from_secs(4)`（与 CPUI 内置 `ui.toast` 默认时长一致），到期前一帧 `ui.request_repaint_after(remaining)`，到期后清 `notice` 与 `notice_seen`。文本相同重复设置不重启计时；文本变化/notice 被清空后计时重置，同一文案再次出现会得到完整 4 s；`launching` 分支提前 return 前也会清理已清空 notice 的旧计时。
  - 设置窗口不再调用 `ui::status_overlay`（恢复旧 `render_toast` 的 settings_open 行为）：notice 只在 footer 显示，不再出现第二个常驻 toast；footer 语义保持旧版（下一次操作/切 tab/关闭时消失）。
  - 设置窗关闭（`close_requested`）现在与 `close_settings` 一样清 `notice`/`notice_seen`：卸载提示不会带回主窗。
  - 设置页切 tab（`switch_tab`）恢复旧 `set_settings_tab` 的 `notice = None` 并清计时。
  - `hotkey_error`、`extension_errors` 等错误状态仍按原逻辑常驻（它们是状态，不是一次性消息）；CPUI 内置 `ui.toast`（复制到剪贴板、插件 toast、打开链接失败）本身 4 s 自动消失，不受影响。
- **测试**：新增 `tests/notice_toast.rs`（离屏主窗 780×514）：新 notice 显示并记录时间；重复帧不重置时间；把 `notice_seen` 回拨 >4 s → 下一帧清除 `notice` 与 `notice_seen`；同文案重新设置获得新计时；清空 notice 清计时。`tests/settings_tabs.rs` 增加「切 tab 清 footer notice」断言。`cargo test --workspace` 全绿，release 0 warning。
- **版本**：仍为 0.4.6（未发布前与 D28 一起提交/发布）。

## D30. v0.4.6：SDK 0.3 扩展元数据（作者 / 图标 / 强调色 / 项目主页），删除宿主硬编码

- **用户要求**：「sdk 接口扩展插件的作者，图标，项目主页字段，去除 kite 源码内的硬编码」。
- **SDK（`kite-sdk` 0.2.0 → 0.3.0；ABI 仍 v1）**：
  - `Plugin` trait 新增带默认值的常量：`AUTHOR = ""`、`ICON = ""`（CPUI `IconName` 变体名）、`ACCENT = 0`（`0xRRGGBB`，0=宿主 accent）、`HOMEPAGE = ""`（http/https URL）。旧插件源码无需改（默认值保持编译）。
  - 新增 `#[repr(C)] PluginMetadata { abi_version: u32, accent: u32, author: FfiStr, icon: FfiStr, homepage: FfiStr }` + `PluginMetadata::of::<P>()`；`export_plugin!` 额外静态生成并导出 `kite_plugin_metadata() -> *const PluginMetadata`（第 7 个、可选导出）。
  - **兼容性**：原有 6 个必选导出、`PluginManifest` 布局、`ABI_VERSION = 1`、`HostApi` 全部不变；metadata 是可选导出，不参与加载校验。旧 `kite-sdk 0.2` 编译的 ABI v1 插件（以及没重编的第三方 DLL）照常加载，宿主按空元数据回退。`kite-sdk` 0.3.0 独立于宿主版本（0.4.6），与 SDK README 既有「crate 版本 ≠ ABI 版本」说明一致。
  - `examples/hello-plugin` 示例补充 `AUTHOR = "Kite"`、`ICON = "Sparkle"`、`ACCENT = 0x7C9CFF`、`HOMEPAGE`；SDK 单测新增 metadata 覆盖与默认值用例（6 个通过）。
- **宿主（`kite-launcher`）**：
  - `plugins.rs`：`PluginInfo` 新增 `author` / `icon` / `accent` / `homepage`；`load_one` 读取可选 `kite_plugin_metadata`（必须 `abi_version == 1`，否则忽略），trim 后写入；缺失/旧插件 → 空串 / 0。
  - `ui_settings.rs`：**删除** `extension_look`（keyword→icon/accent 硬编码）与 `extension_source_label`（keyword/id→作者硬编码）以及 `/ 用户先前手写的 hosts 作者兜底` 相应映射；新增 `extension_icon`（依次匹配 CPUI `IconName::ALL` 名字（大小写不敏感）、旧 `icons/*.svg` 资源名走 `assets::icon`、否则 `Plug`）、`extension_accent`（0→`theme::ACCENT`）、`extension_author`（空→DLL 名）、`extension_homepage`（仅 http/https）；行的着色图标、开关色、作者行全部取自 metadata。标题行 keycap 后新增 20 px 幽灵 `ExternalLink` 图标按钮（悬停 tooltip「项目主页：URL」；点击用 `kite_core::launch::execute(Action::OpenUri)` 以默认浏览器打开；失败写入 `app.notice`）；`installed_matches` 也匹配 author/homepage（保留并扩展了用户先前对 hosts 作者的搜索需求）。
- **扩展仓库（5 官方 + Hosts + 本地 HZERO，全部补 `AUTHOR`/`ICON`/`ACCENT`/`HOMEPAGE` 并 bump 补丁版本，重编并验证 DLL 含 `kite_plugin_metadata` 导出）**：
  - focus 0.2.1→**0.2.2**：Kite / `Timer` / `0x7C9CFF` / repo；monitor 0.2.1→**0.2.2**：Kite / `Monitor` / `0x22D3EE` / repo；json 0.2.2→**0.2.3**：Kite / `Braces` / `0xF59E0B` / repo；codehelper 0.2.1→**0.2.2**：Kite / `Clock` / `0x60A5FA` / repo；color 0.2.2→**0.2.3**：Kite / `Palette` / `0xF472B6` / repo；hosts 0.1.1→**0.1.2**：Kite / `FileConfig` / `0x34D399` / repo（Cargo 的 `kite-sdk` 版本约束改 `=0.3.0`；workflow Kite ref `v0.4.5`→`v0.4.6`）；hzero 0.2.0→**0.2.1**：xausky / `Database` / `0xFBBF24` / homepage 空（无公开仓库）。图标选型对齐旧 GPUI header 图标（timer/monitor/braces/clock/palette/database）；Hosts 用 `FileConfig` 绿色。
  - 各扩展 README / workflow 的 SDK 版本与「六个符号」说明同步为 0.3 / 6 必选 + 可选 metadata；扩展的 `Cargo.lock` 随构建更新 `kite-sdk 0.3.0`。
- **验证**：7 个扩展 `cargo build --release`（CARGO_TARGET_DIR 共享 → `D:\.cache\cargo\release\kite_ext_*.dll`）全部成功并含 `kite_plugin_metadata` 符号；旧 DLL 备份到 `extensions-backup-v0.2.x-20261222`，新 DLL 安装到 `%APPDATA%\Kite\extensions`。`kite-preview --settings --settings-tab installed` 离屏重绘（7 行全部一屏显示）：Hosts 切换 v0.1.2 · Kite [hosts] ↗、HZERO v0.2.1 · xausky [hzero]、JSON 编辑器 v0.2.3 · Kite [json] ↗、番茄钟 v0.2.2 · Kite [timer] ↗、系统监控 v0.2.2 · Kite [mon] ↗、编码小助手 v0.2.2 · Kite [timestamp] ↗、色彩转换 v0.2.3 · Kite [color] ↗；图标/强调色来自各 DLL 的 metadata（HZERO 为 Database/琥珀/xausky），不再依赖宿主 keyword 映射。SDK 单测 6、launcher 单测含新的 metadata 映射/回退/主页过滤用例，`cargo test --workspace` 全绿。
- **未做/限制**：多命令 `commands` 仍不在 ABI v1；`kite-sdk 0.2` 旧插件不会显示自定义图标/作者/主页（需用 0.3 重编）；`kite-preview --demo-market` 的商店演示数据不变（商店行仍用 GitHub 数据，非 SDK metadata）。截图（installed/general/market）与根 README/官网 GUIDE 同步更新；发版（push/tag）待用户确认。

## D31. v0.4.6：去掉扩展管理的「用户安装」字样（用户反馈）

- **用户要求**：「用户安装字样去掉，因为没有预置插件，肯定全部是用户安装」。
- **改动**（`ui_settings.rs`）：扩展管理行元信息从 `v{version} · 作者 · 用户安装` 改为 `v{version} · 作者`（不再按 `plugin.user_installed` 分支）；同时去掉「卸载」按钮的 `if plugin.user_installed` 门控——Kite 不预置任何扩展，所有发现的扩展一律显示开关与「卸载」。`PluginInfo.user_installed` 字段保留，仅用于安装/更新来源的 bookkeeping（`launcher.rs` 的已安装版本匹配与 `ensure_market_versions` 跳过非用户安装目录等内部逻辑），不再影响 UI 文案/按钮。
- **验证**：`kite-preview --settings --settings-tab installed` 重绘：7 行显示 `Hosts 切换 v0.1.2 · Kite [hosts] ↗`、`HZERO 数据库加解密 v0.2.1 · xausky [hzero]`…，均无「用户安装」，均带开关与「卸载」；`cargo test --workspace` 全绿；截图 `settings-installed.png` 更新。SDK README `author` 字段说明 / D28 行高说明同步。
- **版本**：仍 0.4.6（未发布前与 D28–D30 一起）。

## 其它行为细节（保守沿用旧版）

- 搜索结果上限 `MAX_RESULTS = 80`；主页每页 `HOME_PAGE_SIZE = 48`；窗口尺寸常量 `WIN_W=780, WIN_H_COMPACT=514, WIN_H_EXT=684`、`SETTINGS_W=780, SETTINGS_H=684`（v0.4.6 起恢复旧设置窗高度）、`DETACHED_W=920, DETACHED_H=680`。
- 搜索索引组成与顺序：Start Menu 快捷方式 + UWP（`compose_apps`）→ 已启用扩展 → `settings_data::system_tools()`（22）→ `settings_pages()`（58）→ `builtin_commands()`（2）；运行时后台重扫（启动后首次显示 + 每次唤起 + 关闭设置后），`Get-StartApps` 3 秒节流。
- 空查询首页：收藏置顶 + 按使用频率/时间排序（`kite_core::home::home_items` 原逻辑），网格仅图标 + 名称。
- 启动：`kite_core::launch::{execute,run_as_admin,reveal_in_explorer}` 保持不变，后台线程执行；启动中状态条「正在启动 {title}」（三个点脉动，基于 `ui.elapsed()` + `request_repaint_after(33ms)`）；成功隐藏、失败显示错误。取消/失败文案沿用。
- 设置→常规：热键录制、开机自启（`HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 写 `"{exe}" --hidden`；`AppSettings::load` 以注册表为准）、外观、关于/检查更新/下载并安装（Inno Setup → 启动后退出）、重启/退出/数据目录展示。
- 设置→扩展管理：已装列表（启用/禁用/卸载/搜索/错误卡片）、提示拖入安装；v0.4.6 起按旧 GPUI 版复刻（见 D28：旧开关/版本徽标/更新到 vX/重启生效/卸载描边按钮，无「重新扫描」与 ABI 说明）。
- 设置→扩展商店：GitHub `topic:kite-ext` 搜索（`market.rs` 原逻辑）、排序 Star/最近、分页（30/页，加载更多 + 距底 180 px 自动加载）、版本检查（`latest_tag`，缓存/限流处理）、安装校验（新 ABI + CPUI 精确版本，旧 GPUI 包提示不兼容）、`extension_sources` 记录、延迟替换；v0.4.6 起按旧 GPUI 版复刻（见 D28：页头复制开发提示词、旧行/旧空态/加载底部）。
- 托盘：沿用 `tray.rs`（左键 Show、右键菜单 显示/设置/退出；`TrayCommand` 转发到 `AppMsg::Tray`）。托盘图标来自 `assets/kite.ico`（`LoadImageW`），失败回退系统默认图标。
- `AppSettings::load/save`、`UsageStore::{load, record, search_boost, empty_query_score}`、`rank`、`calc`、`home` 等核心逻辑与单测未改（除 D10）。
- 旧 `plugins::ExtensionInputFn/ExtensionCaretFn/ExtensionMouseFn`、`HostView`、`ExtensionDescriptor` 等 API 删除；旧扩展 DLL 不能运行（提示升级）。
- 旧版 `tests` 中 launcher 的 15 个通过 + 1 ignored 全部保留（hotkey/market/update 模块逻辑未动），并新增 launcher 纯逻辑单测（Tab 循环/过滤映射、插件关键字前缀规则、星标计数、收藏规则等）。

## 待用户真机确认（§7 约束：默认不做真实桌面交互验证）

1. 真实全局热键 `Alt+Space` 注册、录制新组合键、冲突提示与回退；`KITE_TEST_HOTKEY` 测试模式；从托盘唤回。
2. 真实系统剪贴板写入（计算器 / 插件 `copy_text`）。
3. 启动外部程序 / 管理员（UAC）/ 打开文件位置 —— 已由 D27 改为直接 `ShellExecuteExW`，普通启动/`.lnk`/StartApps/URI/`.msc`/Spawn/打开文件位置已实测；仅 **UAC 同意/取消**仍待真机确认。
4. 真实拖放 `.zip`/`.dll` 到窗口安装的体验与覆盖层；收藏拖拽排序的手感。
5. 真实多窗口行为：任务栏入口、置顶（pin）、最小化、Alt+F4/关闭按钮、焦点切换、中文 IME 候选框位置。
6. 升级安装器/更新流程（Inno Setup 替换运行中的 exe）。
