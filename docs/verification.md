# 迁移验证记录（Phase 0 → Phase 5）

环境：Windows，Rust 1.100.1（2026-11-25），CPUI `=0.4.2`，构建目录 `CARGO_TARGET_DIR=D:\\.cache\\cargo`。
所有验证均为只读观察 / 离屏渲染 / 私有桌面；**没有**在用户真实桌面注入键盘鼠标、截屏或抢焦点。

## 1. 基线（`main` @ 920c8d4，v0.3.8）

| 命令 | 结果 |
| --- | --- |
| `cargo test --workspace` | `kite-core` 21 passed；`kite-launcher` 15 passed + 1 ignored（hotkey 真实 RegisterHotKey）；`kite-sdk` 2 passed；doc-tests 0；编译约 1m17s；0 warning |
| `cargo build --release --workspace` | 成功，耗时 2m37s，产物 `kite.exe` |

## 2. 最终状态（`migrate/cpui`，v0.4.0）

### 2.1 单元测试

```
$ cargo test --workspace
kite-core       21 passed; 0 failed
kite-launcher   26 passed; 0 failed; 1 ignored   (旧 15 + 新增 11 个纯逻辑单测)
kite-launcher tests/home_scroll.rs   1 passed; 0 failed   (离屏滚动 / 无限滚动回归)
kite-sdk         4 passed; 0 failed
doc-tests        1 passed; 0 failed; 1 ignored
0 warning
```

> v0.4.0 试运行后的补充（提交 "v0.4.0 polish: restore old Kite layout/style; fix home grid keyboard scroll and automatic infinite scroll"）：
> `tests/home_scroll.rs` 用 CPUI `Offscreen` + `ctx.input.push_key(Key::Down)` / `ctx.input.scroll` 注入输入，使用 130 个合成条目构造首页网格并断言：
> ① 起始 offset=0 且 `max_offset > 0`；② 连按 7 次 Down（6 列 → cursor 42，第一页最后一行）后 `app.home_scroll.offset > 0`（选中格被 `scroll_into_view` 滚入视野），且触底自动把结果从 48 条扩到 96 条（恰一页，`home_autoload_mark` 防陈旧指标连跳）；③ 滚轮向底部滚动同样自动加载下一页。测试全程离屏，不开窗口、不注入全局输入。
> 截图已按恢复后的旧版 Kite 视觉重新生成（`docs/screenshots/` 全部 20 张）。

`kite-core` 单测数量与基线持平（21，未删改任何断言）；launcher 的 hotkey / market / update 既有测试保留；新增测试覆盖：

- `CategoryTab` 循环（Tab / Shift+Tab 双向）与分类过滤映射（All / App / Tool+Command / Setting / Extension，计算器仅在全部）；
- `plugin_rest` 关键字前缀规则（必须有空白、大小写不敏感、支持全角空格、关键字紧邻不算）；
- `stars_label` 星标计数格式化；
- 收藏规则（计算器不可收藏、无需右键菜单）；
- `theme::themes` 深浅主题区分；
- `assets::icon` 图标名映射；
- `icons::box_resize_rgba` 降采样；
- `plugins` 哨兵/版本常量；
- `kite-sdk` ABI 常量与 `PluginManifest` 编译期布局测试、doctest。

### 2.2 发布构建与依赖检查

```
$ cargo build --release --workspace
Finished `release` profile [optimized] target(s) in ~1m09s   # 0 warning / 0 error

$ cargo tree -p kite-launcher | rg -i "gpui|d3d|shader"
(无输出)

$ cargo tree -p kite-launcher | rg "cpui v"
├── cpui v0.4.2
│   └── cpui v0.4.2 (*)
```

`cargo check --workspace --all-targets`：0 warning / 0 error。

`--version` 输出：

```
$ kite.exe --version
kite 0.4.0 · cpui 0.4.2 · plugin-abi 1
```

### 2.3 离屏预览（`kite-preview`，CPUI `Offscreen` → BMP → 提交的 PNG）

`docs/screenshots/` 共 20 张（780×514 主面板 / 780×640 设置窗口 / 780×684 扩展页），全部由 `kite-preview.exe` 离屏渲染真实 `LauncherApp` 得到；
预览使用隔离的 `KITE_DATA_DIR`（默认设置、无用户收藏）与 `KITE_PLUGIN_DIR`（空目录 / hello DLL / legacy DLL）。对应命令：

| 截图 | 命令参数 |
| --- | --- |
| `home-dark.png` / `home-light.png` | （无参数） / `--light` |
| `results-dark.png` | `--query 微信` |
| `results-english.png` | `--query notepad` |
| `results-pinyin.png` | `--query wx` |
| `results-multiword.png` | `--query "wang luo"` |
| `calculator.png` | `--query "12*(3+4)+2"` → 显示 `= 86` |
| `tab-apps.png` / `tab-tools.png` / `tab-settings.png` / `tab-ext.png` | `--tab apps|tools|settings|ext`（ext 加载 hello DLL） |
| `settings-general.png` / `settings-general-light.png` | `--settings --settings-tab general [--light]` |
| `settings-installed.png` | `--settings --settings-tab installed`（`KITE_PLUGIN_DIR` = hello DLL 目录） |
| `settings-market.png` | `--settings --settings-tab market` |
| `plugin-hello.png` | `--ext-keyword hello --frames 4`（`KITE_PLUGIN_DIR` = hello DLL 目录；输出 `plugin: Hello 示例 (hello) v0.1.0`） |
| `plugin-panic-error.png` | `--ext-keyword hello --query "hello panic" --frames 2`（输出 `plugin error: 扩展「Hello 示例」发生内部错误（已安全拦截）`，宿主未崩溃） |
| `plugin-legacy-error.png` | `KITE_PLUGIN_DIR` = legacy DLL 目录，`--settings --settings-tab installed` → 红条「此扩展基于旧版 GPUI 协议，请升级到 CPUI 版本（重新用 kite-sdk 0.2 编译）」 |
| `empty.png` | `--query zzzz没有这个应用` |
| `results-selected8.png` | `--query e --selected 7`（`scroll_into_view` 生效，滚动到第 8 行） |

肉眼检查记录：默认空查询网格仅图标 + 名称（深浅色均正常）；中文 / 英文 / 拼音首字母 / 多词结果列表、分类标签高亮、计算器 `= 86` 置顶；设置页三个分区 / 浅色主题、已安装扩展行（启用/禁用/卸载按钮）、商店初始态；hello 扩展页（标题/计数按钮/复制/打开文档/关闭扩展）；panic 隔离错误页；旧协议 DLL 错误红条 + 右下角提示；无结果空态；选中第 8 行滚动。

> 另：在本机真实 `%APPDATA%\Kite\extensions` 已安装 4 个旧 GPUI 扩展（codehelper / hzero_crypto / json / monitor）的情况下运行 `kite-preview`（未隔离插件目录）时，stderr 逐个打印「此扩展基于旧版 GPUI 协议，请升级到 CPUI 版本（重新用 kite-sdk 0.2 编译）」——真实环境下的旧协议识别得到验证，且宿主正常继续运行。

### 2.4 私有桌面冒烟（`scripts/isolated_run_test.py`）

```
$ python -X utf8 scripts/isolated_run_test.py --exe D:\.cache\cargo\release\kite.exe --timeout 25
... env: KITE_DATA_DIR / KITE_EXTENSIONS_DIR / KITE_PLUGIN_DIR / KITE_INSTANCE_SUFFIX isolated; KITE_TEST_MODE unset
... instance: mutex 'Local\KiteLauncher.SingleInstance.v1-kite-test-12644' + matching show event
[PASS] 1. --version → 'kite 0.4.0 · cpui 0.4.2 · plugin-abi 1'，exit 0，0.04s
[PASS] 2. 首实例 `--no-hotkey --no-tray --hidden` 在私有桌面常驻 3s，主窗口 'Kite' 存在且从 0.05s 起一直隐藏
[PASS] 3. 第二实例自行退出（0.05s，exit 0），首实例 'Kite' 窗口在 0.26s 后变为可见
[PASS] 4. <KITE_DATA_DIR>/panic.log 不存在
[PASS] 5. 清理：TerminateProcess、句柄/桌面关闭、无测试启动的 kite.exe 残留、临时目录已删除
== summary: 5/5 checks passed, 0 failed ==
PASSED
```

说明：本机当时有用户自己常驻的 `%LOCALAPPDATA%\Programs\Kite\kite.exe --hidden`（pid 15188，旧 GPUI 版本，占用默认互斥名）。测试脚本使用 `KITE_INSTANCE_SUFFIX` 生成每次运行唯一的互斥/事件名，明确打印「pre-existing kite.exe pid(s) not started by this test: [15188] (left alone)」且未触碰该进程；未设置该变量的正式运行仍使用原互斥名/事件名。

### 2.5 示例扩展（`examples/`，独立构建，不占工作区成员）

- `examples/hello-plugin`（`kite-ext-hello` → `kite_ext_hello.dll`）：导出恰好 6 个符号 `kite_plugin_abi_version / cpui_version / manifest / create / render / destroy`；SDK 探针验证 `abi_version()==1`、`cpui_version()=="0.4.2"`、manifest 字段、`render(null ui)→2`、非法 UTF-8→2、`"world"→0`、`"hello panic"→1`（宿主仍存活）、`PluginCtx` 六个回调（copy_text / open_url / notify / set_query / close / hide）按序到达队列、所有回调为 None 时仍正常返回 0。
- `examples/legacy-extension`（→ `kite_ext_legacy_extension.dll`）：只导出 `kite_extension_entry_v1`；宿主按旧协议给出明确不兼容错误（见 2.3 / 2.4 截图）。
- 由 `KITE_PLUGIN_DIR` 指向构建产物后，`kite-preview --ext-keyword hello` 正常加载并渲染出文字与按钮（见 `plugin-hello.png`）。

### 2.6 约束自查

- 源码无 `gpui` / `gpui_platform` / `windows-sys` 之外的新 GPU 路径；`crates/kite-sdk/gpui`、`assets/shaders`、`.cargo/config.toml`、`tools/compile_shaders.py`、`hitkit.rs`、`input_element.rs`、`actions.rs`、`detached.rs` 已删除。
- `kite-core` 无 UI 依赖（仅依赖 `pinyin` / `serde` / `serde_json`），唯一改动为 `usage.rs` 的 `KITE_DATA_DIR` opt-in 覆盖。
- `extensions/kite-ext-*` 独立仓库未触碰、未提交；`.workbuddy/` 与 `*.miora` 未触碰。
- 仓库内没有临时 BMP / `target` / 测试数据目录被提交（预览 BMP 与临时数据位于仓库之外；`docs/screenshots` 仅 PNG）。

### 2.8 扩展生态迁移（6 个独立仓库，`kite_plugin_*` ABI v1，v0.2.0）

| 仓库 | 提交 | 关键字 | cargo test | release DLL（大小） | 新宿主预览 |
| --- | --- | --- | --- | --- | --- |
| kite-ext-json | `5c7f89d` | `json` | 20 passed | `kite_ext_json.dll` 1,942,528 B | `plugin: JSON 编辑器 (json) v0.2.0` |
| kite-ext-monitor | `5dbe093` | `mon` | 14 passed | `kite_ext_monitor.dll` 2,021,376 B | `plugin: 系统监控 (mon) v0.2.0` |
| kite-ext-codehelper | `a4a18ce` | `timestamp` | 13 passed | `kite_ext_codehelper.dll` 2,019,328 B | `plugin: 编码小助手 (timestamp) v0.2.0` |
| kite-ext-focus | `9b8aa04` | `timer` | 12 passed | `kite_ext_focus.dll` 1,858,560 B | `plugin: 番茄钟 (timer) v0.2.0` |
| kite-ext-color | `f80cfab` | `color` | 11 passed | `kite_ext_color.dll` 2,084,352 B | `plugin: 色彩转换 (color) v0.2.0` |
| kite-ext-hzero-crypto | `1b62954` | `hzero` | 20 passed | `kite_ext_hzero_crypto.dll` 1,913,856 B | `plugin: HZERO 数据库加解密 (hzero) v0.2.0` |

- 以上均从各自仓库 `target\release\` 复制到 `%APPDATA%\Kite\extensions`；旧 4 个 GPUI DLL 备份在 `D:\Desktop\kite-official\extensions-backup-gpui-20261221\`。
- 新宿主（release `kite.exe` / debug `kite-preview.exe`，均为改名后的 `kite_plugin_*` ABI）在 `KITE_PLUGIN_DIR=%APPDATA%\Kite\extensions` 下实测：6 个插件全部加载成功（`--ext-keyword` 逐一预览输出对应 `plugin: … v0.2.0`、无 `plugin error`），设置→扩展管理 显示 6 个已启用扩展、0 错误（`docs/screenshots/settings-installed.png`）；六张新预览图 `docs/screenshots/plugin-*.png` 已肉眼检查。
- 命名检查：主仓库及各扩展仓库对旧项目名的检索均为空；宿主/SDK 导出符号统一 `kite_plugin_*`；`hello` 示例按新符号重建后仍被宿主正常加载、`legacy` 仍给出旧 GPUI 协议提示。
- 修复（用户反馈「编码小助手能打开，json 编辑器无法打开」）：真实键盘路径下输入 `json` 后按 Enter（点击搜索结果同理）时，`activate_item(Action::OpenExtension)` 只设置了 `need_focus`、没有把查询规范化为带尾随空格的 `json `，而 `split_plugin_query` 要求 `<keyword> ` 前缀带空白，导致插件视图不激活；编码小助手能打开是因为用户手动输入了带空格的 `timestamp `。现 `activate_item` 对未带尾随空格的扩展结果一律写入 `"{keyword} "`、重置游标并重算；用 CPUI `Offscreen` 注入真实键盘事件（逐字符 `input.text.push` + `Key::Enter`）回归验证：修复前 `json` / `timestamp` 按 Enter 后 `active=None, query` 不变；修复后二者 `query="json "` / `"timestamp "`、`active=Some("JSON 编辑器 (json) v0.2.0")` / `Some("编码小助手 (timestamp) v0.2.0")`、无 plugin error（临时探针测试，验证后已删除以免依赖本机已安装扩展）。release 重建后已重启 Kite（pid 3548）。
- 各扩展 README 明确记录了 ABI v1 单关键字约束与功能简化（JSON：无行号/折叠/逐 token 高亮；旧别名折叠为插件内命令；其余扩展基本保留全部纯逻辑与功能，采样/计时改为 `request_repaint_after` + `Instant`，输入改为 CPUI 原生控件）。

### 2.9 第二轮扩展迁移：回归旧版布局/功能/样式（v0.2.1，主机代码未改）

用户反馈 JSON 编辑器被改得面目全非且没有代码着色，要求所有扩展重新检查、尽量保留原布局/功能/样式。各扩展对照 `git show HEAD~1`（旧 GPUI 源码）与 `D:\Desktop\kite-official\old-shots\*`（旧截图）重做/对齐后重新提交：

| 扩展 | 提交 | 版本 | cargo test | 新 DLL（大小） | 预览 `plugin:` 行 |
| --- | --- | --- | --- | --- | --- |
| kite-ext-json | `f6e836e` | 0.2.1 | 43 passed（含 editor.rs 21） | `kite_ext_json.dll` 2,005,504 B | `JSON 编辑器 (json) v0.2.1` |
| kite-ext-monitor | `0ef8d63` | 0.2.1 | 14 passed | `kite_ext_monitor.dll` 1,999,872 B | `系统监控 (mon) v0.2.1` |
| kite-ext-codehelper | `c967762` | 0.2.1 | 15 passed | `kite_ext_codehelper.dll` 2,039,808 B | `编码小助手 (timestamp) v0.2.1` |
| kite-ext-focus | `8ed7525` | 0.2.1 | 12 passed | `kite_ext_focus.dll` 1,882,112 B | `番茄钟 (timer) v0.2.1` |
| kite-ext-color | `7a7a627` | 0.2.1 | 11 passed | `kite_ext_color.dll` 2,110,976 B | `色彩转换 (color) v0.2.1` |
| kite-ext-hzero-crypto | `ddbc9c7` | 0.2.0 | 25 passed | `kite_ext_hzero_crypto.dll` 1,895,936 B | `HZERO 数据库加解密 (hzero) v0.2.0` |

- 安装：停止运行中的 Kite → 第一轮 v0.2.0 的 6 个 DLL 备份到 `extensions-backup-v0.2.0-20261221\` → 新 DLL 覆盖 `%APPDATA%\Kite\extensions`。用 `kite-preview`（`KITE_PLUGIN_DIR=%APPDATA%\Kite\extensions`、隔离 `KITE_DATA_DIR`）逐一验证以上 6 行 `plugin:` 输出且无 `plugin error`；重新生成 `docs/screenshots/plugin-{json,monitor,codehelper,focus,color,hzero}.png`、`settings-installed.png` 并肉眼对照旧截图。
- JSON 编辑器复核：`docs/screenshots/plugin-json.png` 与旧版 `old-shots/json-old-screenshot.png` 布局一致 —— 深色圆角编辑器面板、左侧行号 1–10 与 `⌄` 折叠箭头、Key 蓝（`#9CDCFE`）/String 橙（`#CE9178`）/Number 绿（`#B5CEA8`）/`true` 蓝紫（`#569CD6`）着色、底部 `this` + JS 过滤框 + 8 个图标工具按钮；编辑/折叠/选择/复制/IME/撤销与工具栏通过 43 个测试 + 离屏交互测试验证。
- 各扩展仓库 `git status --short` 为空、旧项目名检索为 0；主仓库仍为 `kite_plugin_*` ABI，release 已含 Enter/点击打开扩展结果的修复。重建记录见 `docs/migration-decisions.md` D21。

### 2.10 宿主交互修复（见 D22）

- 删除插件视图内多余的宿主搜索参数行（`plugin_page` 只渲染插件内容；截图 `plugin-json.png` 等已重新生成）。
- 新增 `show_plugin` 门控恢复旧版 Enter 打开语义并保留参数：离屏探针（真实字符注入）验证 `json `、`json {"a":1}`、`timestamp md5 hello` 输入期间停在搜索结果（`show_plugin=false`），Enter 后进入插件视图且 query 原样保留、插件激活（JSON 编辑器 v0.2.1 / 编码小助手 v0.2.1）、无 plugin error，Esc 返回搜索并清空。
- 新增 `detached_seen_open` / `settings_seen_open` 闩锁，修复 `open_window` 请求排队期间被「用户关闭窗口」清理误判导致首次 Ctrl+D 弹出主页面、第二次才正常的问题。
- 清掉 `D:\.cache\cargo\release` 里遗留的 3 个开发构建 `kite_ext_*.dll`（移到 `build-examples\stale-release-dlls\`），右下角「2 个扩展加载失败」提示不再出现。
- 分离窗口（Ctrl+D）同样移除宿主搜索参数行（`detached_ui` 只保留标题栏 + 插件界面，参数由 `DetachedState.query` 传入）；新增 `docs/screenshots/plugin-json-detached.png`（920×680 离屏模拟 detached 窗口：标题栏 + 整高 JSON 编辑器，无搜索框）。
- 顺带修复分离窗口内 JSON 编辑器打字无效：CPUI 焦点按窗口独立，同一插件实例在新窗口渲染时 canvas 未聚焦；`kite-ext-json` 改为未聚焦时重新 `ui.focus`（v0.2.2，`d93add1`，43 tests）。离屏探针：detached 注入 `x` 修复前 changed_pixels=0，修复后 135；timestamp 分离窗 207267（正常）。
- `cargo test --workspace` 全绿、release 重建 0 warning、旧项目名检索为 0；Kite 已重启。

### 2.11 v0.4.1 修复（D23）

- 主页顶部拖动：`main_ui` 根 stack 顶部新增 12 px `.drag_window()` 透明手柄（旧 `hitkit.rs` 的 `MAIN_TOP_DRAG_STRIP = 12`）；header 的 `pt(12)` 保证不遮挡搜索框；布局/截图无变化。
- 7-Zip Help（`7-zip.chm`）图标：`icons.rs` 候选评分 + JUMBO/EXTRALARGE 择优；`icon_from_shortcut("7-Zip Help.lnk")` 实测由修复前 `64×64, bbox 10×10, opaque 77` 变为 `48×48, bbox 35×40, opaque 910`；`7zFM.exe` 仍为 `64×64, opaque 2668`；`kite-preview --query '7-Zip'` 渲染检查三个 7-Zip 图标视觉一致；新增单元测试 `icons::tests::prefers_the_icon_that_fills_its_canvas`。
- `cargo test --workspace` 全绿、`cargo build --release --workspace` 0 warning；`kite 0.4.1 · cpui 0.4.2 · plugin-abi 1`；tag `v0.4.1` CI 成功并发布。

### 2.12 v0.4.2 修复（D24）

- **经典 StartApps 条目的右键菜单**：`kite-core::launch::app_id_path` + `supports_file_actions`，路径型 `LaunchAppId`（如 Geek Uninstaller = `geek.exe` 全路径）在右键菜单中显示「打开文件位置」「以管理员身份运行」，`reveal_in_explorer` / `run_as_admin` 走 exe 路径；打包 AUMID 仍拒绝。单元测试 `path_like_start_app_ids_support_file_actions`；离屏右键 `Geek` 结果截图确认三项菜单（收藏 / 打开文件位置 / 以管理员身份运行）。
- **收藏拖动排序**：`home_body` 仅在 `favorite_drag.is_none()` 时创建拖动状态，修复按住期间每帧被 `resp.pressed()` 重置 `start/active` 的问题。新增 `tests/favorite_drag.rs`：合成 6 项 / 收藏前 3 项，离屏模拟按下→格内移动→移到目标→松手，断言顺序交换（0→1 与 0→2）并出现「已调整收藏顺序」提示；修复前失败、修复后通过。
- 测试：core 22、launcher 27+1 ignored、favorite_drag 1、home_scroll 1、sdk 4、doctest 1+1 ignored 全绿；release 构建 0 warning；`kite 0.4.2 · cpui 0.4.2 · plugin-abi 1`；tag `v0.4.2` CI 成功并发布。

### 2.13 v0.4.3 修复（D25）

- 启动期间保持当前结果：`main_ui` 失焦在 `launching.is_some()` 时仅隐藏；`hide_main` 启动中不 reset；`show_main` 启动中不设 `reset_session`；启动中忽略 Esc 与 ×；`LaunchDone Err` 隐藏时直接恢复主窗（不 reset）并在原结果上显示错误。CUA 实测（已安装 v0.4.3）：失效快捷方式 OpenCode 启动期间按 Esc → 仍停留在 `opencode` 搜索结果，随后错误提示出现在原结果底部；7-Zip 成功路径仍为「结果 + 正在启动 7-Zip」→ 隐藏。
- 悬停 + 方向键：新增 `hover_sync` 使 hover 只在进入不同项时同步 cursor。新离屏测试 `tests/home_hover_keyboard.rs`（网格 hover→Down/Right 不回落、换项仍选中、移出后 Left、结果列表 hover 后 Down 保持）通过；v0.4.2 已用 CUA 复现旧行为（hover 第 2 行后 Down 仍停在 hover 行）。
- 测试：core 22、launcher 27+1 ignored、favorite_drag 1、home_hover_keyboard 1、home_scroll 1、sdk 4、doctest 1+1 ignored 全绿；release 0 warning；`kite 0.4.3 · cpui 0.4.2 · plugin-abi 1`；tag `v0.4.3` CI 成功并发布；本机安装目录已更新为 v0.4.3。

### 2.14 v0.4.4 修复（D26）

- 主页滚动/翻页时静止鼠标不再重置键盘选中：hover 同步改为按指针位置是否变化（`hover_pointer`），内容滚到静止指针下不会改 `cursor`；鼠标移动仍可选中其下项目。
- 新离屏回归测试 `tests/home_keyboard_paging.rs`：130 项合成网格、鼠标停在索引 6 格上、连按 10 次 Down → cursor 12,18,…,66 不回落、48→96 自动翻页、`hover_pointer` 不变。修复前探针复现：滚动帧 cursor 被拉回 12/18…。
- `home_hover_keyboard`（改用 `hover_pointer` 断言）、`favorite_drag`、`home_scroll` 均通过；`cargo test --workspace` 全绿、release 0 warning；`kite 0.4.4 · cpui 0.4.2 · plugin-abi 1`；tag `v0.4.4` CI 成功并发布；本机安装目录已更新为 v0.4.4。

### 2.15 v0.4.5 启动后端改为 `ShellExecuteExW`（D27）

- `kite-core::launch` 不再通过 PowerShell `Start-Process`：`ShellExecuteExW`（`SEE_MASK_FLAG_NO_UI`，不加 `SEE_MASK_NOASYNC`）直接交给 Shell 处理 `.lnk`、`shell:AppsFolder\<AUMID>`、URI/`.msc`/`.cpl`、Spawn 程序+转义参数、`runas` 提权；错误码映射中文提示；无 `.lnk`/PE 解析。`kite-core` 新增 `windows-sys` 依赖（workspace 已有 feature）。
- 临时 probe（已删除）实测耗时：7zFM `.lnk` 80 ms、`cmd /c exit` 20 ms、`devmgmt.msc` 166 ms、Calculator AUMID 58 ms、Geek 路径型 AppID 184 ms、`ms-settings:display` 50 ms、坏快捷方式错误 14 ms；对比旧 PowerShell 每次 ~250–330 ms。测试后已关闭 `7zFM` / `mmc` / `CalculatorApp` / `geek` 进程。
- CUA 实测真实 Kite：搜索 7-Zip → Enter → 7zFM 启动、Kite 隐藏（很快）；搜索 OpenCode → Enter → 原结果上提示「启动失败：无法启动 …\OpenCode.lnk: 操作已被用户取消」。UAC 同意/取消无法自动测试，仍待真机确认。
- 测试：core 25、launcher 27+1 ignored、favorite_drag/home_hover_keyboard/home_keyboard_paging/home_scroll 各 1、sdk 4、doctest 1+1 ignored 全绿；release 0 warning；`kite 0.4.5 · cpui 0.4.2 · plugin-abi 1`；tag `v0.4.5` CI 成功并发布；本机安装目录已更新为 v0.4.5。

### 2.16 v0.4.6：扩展管理 / 扩展商店复刻 GPUI 设计（D28）

- 设置窗口恢复 780×684；`ui_settings.rs` 中扩展管理/商店按 920c8d4 的 GPUI `render_settings_installed` / `render_settings_market` / `render_extension_row` / `settings_search_box` 重写（34 px 搜索框、旧页头/行/开关/版本徽标/更新到/重启生效/卸载、空态/错误/加载更多/已加载全部结果、复制开发提示词、商店距底 180 px 自动翻页；`settings_scroll_top` 生效）。
- 新增离屏测试 `crates/kite-launcher/tests/settings_tabs.rs`（3 个，全部通过）：扩展管理搜索输入→无匹配→清空 ×；商店 tab 切换（预载不触发网络）、页头/空态复制提示词、loading/error 卡片；短列表不自动加载。`ui_settings::tests`（`market_should_autoload` 阈值与 guards；metadata 映射/回退/搜索见 2.18）。`cargo test --workspace` 全绿；release 0 warning。
- 离屏截图（`kite-preview`；真实扩展目录 + `--demo-market` / `--demo-market-empty`）更新 `docs/screenshots/settings-general.png`、`settings-general-light.png`、`settings-installed.png`、`settings-market.png`，均 780×684；对照旧 `old-shots/gpui-site/store.png`、`store-empty.png`：页头/搜索框/5 行仓库/版本徽标/★/已安装+重新安装/已加载全部结果/空态 callout 布局一致；安装版 6 行旧式图标+开关+卸载。
- 用户标注图调整（v0.4.6 内）：keyword keycap 移到标题/元信息同行末尾；列 gap 4→3、行 py 10→9；离屏复测 `settings-installed-v046b` 6 项全部一屏显示、无滚动条；其余 tabs 截图与测试不受影响。
- 工具：`KITE_TEST_SETTINGS_TAB=installed|market`；`kite-preview --demo-market`/`--demo-market-empty`。
- 未覆盖：多命令仍不在 ABI v1；旧 `kite-sdk 0.2` 插件回退 DLL 名 + Plug 图标（SDK 0.3 元数据见 2.18）；真实桌面点击/复制/开关/卸载/安装等交互由用户在主屏幕确认（自动验证仅覆盖离屏点击与状态渲染）。
- 版本：`kite 0.4.6 · cpui 0.4.2 · plugin-abi 1`。

### 2.18 v0.4.6：SDK 0.3 扩展元数据（D30）

- `kite-sdk` 0.2.0 → 0.3.0（ABI 仍 v1）：`Plugin` 新增默认常量 `AUTHOR` / `ICON` / `ACCENT` / `HOMEPAGE`；新增 `PluginMetadata` 与可选导出 `kite_plugin_metadata`（`abi_version`, `accent`, `author`, `icon`, `homepage`）；`export_plugin!` 同时导出原 6 个必选符号。旧 SDK 0.2 DLL 无该导出仍加载、回退空元数据。
- 宿主：`PluginInfo` 新增 author/icon/accent/homepage，`load_one` 读取可选 metadata；`ui_settings.rs` 删除 keyword→icon/accent/author 硬编码映射，改为 `extension_icon`（CPUI `IconName` 名/旧 icons 路径/Plug 回退）、`extension_accent`、`extension_author`（空→DLL 名）、`extension_homepage`（仅 http/https）；行内显示元数据来源的作者/着色图标/开关色，标题行新增「项目主页」ExternalLink 图标（tooltip + 默认浏览器打开，失败 notice）；搜索也匹配 author/homepage。
- 7 个扩展仓库补元数据并 bump + 重编 + 安装：focus 0.2.2（Timer/0x7C9CFF/Kite）、monitor 0.2.2（Monitor/0x22D3EE/Kite）、json 0.2.3（Braces/0xF59E0B/Kite）、codehelper 0.2.2（Clock/0x60A5FA/Kite）、color 0.2.3（Palette/0xF472B6/Kite）、hosts 0.1.2（FileConfig/0x34D399/Kite）、hzero 0.2.1（Database/0xFBBF24/xausky，无主页）。DLL 均含 `kite_plugin_metadata` 符号；旧 DLL 备份 `extensions-backup-v0.2.x-20261222`。
- 离屏重绘 `settings-installed.png`：7 行全部一屏显示（Hosts 切换 v0.1.2 · Kite [hosts] ↗、HZERO v0.2.1 · xausky [hzero]、JSON 编辑器 v0.2.3 · Kite [json] ↗…）；`settings-general*.png`、`settings-market.png`（扩展管理计数 7）同步刷新。SDK 单测 6（含 metadata overrides/defaults）；launcher 单测 30+1 ignored（含 `extension_metadata_drives_icon_accent_author_and_homepage`、`installed_search_matches_metadata_author_and_homepage`）；`cargo test --workspace` 全绿、release 0 warning；`kite 0.4.6 · cpui 0.4.2 · plugin-abi 1`。
- 文档：根 README、`crates/kite-sdk/README.md`、官网 `GUIDE.md`（SDK 0.3 表/`PluginMetadata` 字段/示例/兼容说明）、各扩展 README/workflow 同步。
- 未覆盖：真实点击项目主页链接打开浏览器未自动验证（沿用 v0.4.5 的 ShellExecuteEx OpenUri 路径；只允许 http/https）；SDK 0.2 旧插件（第三方）不会显示自定义 metadata（回退）；多命令仍不支持。

### 2.17 v0.4.6：主窗消息 toast 自动消失（D29）

- `LauncherApp.notice_seen` + `status_overlay` 的 4 s TTL（`NOTICE_TTL`，匹配 CPUI `ui.toast` 默认）→ 主窗/分离窗一次性 notice 到期自动清除，并以 `request_repaint_after` 驱动重绘；文本变化重置计时、相同文本重复设置不重置、同一文案再次出现重新计时。
- 设置窗不再调用 `status_overlay`（notice 只在 footer）；设置窗 ×（`close_requested`）与切 tab 清 `notice`/`notice_seen`，卸载提示不再带回主窗变成常驻 toast；`hotkey_error`/`extension_errors` 仍常驻。
- 新增 `tests/notice_toast.rs`（离屏 780×514）：新 notice 可见并记录时间 → 重复帧不重置 → 回拨 5 s 下一帧清除 notice 与计时 → 同文案重新设置重新计时 → 清空重置；`tests/settings_tabs.rs` 增加切 tab 清 notice 断言。`cargo test --workspace` 全绿。
- 其余离屏测试与截图见 2.16；本项未改变布局。

### 2.19 v0.4.6：扩展管理去掉「用户安装」字样（D31）

- 扩展管理元信息改为 `v{version} · 作者`（删除「· 用户安装」后缀）；「卸载」按钮不再按 `user_installed` 门控，7 个扩展全部显示开关与卸载；`user_installed` 仅保留用于安装/更新 bookkeeping。
- 离屏 `kite-preview --settings --settings-tab installed` 复测 7 行（Hosts v0.1.2 · Kite、HZERO v0.2.1 · xausky、JSON v0.2.3 · Kite…）均无「用户安装」；`settings-installed.png` 更新；`cargo test --workspace` 全绿。
- 本项未改变行高/布局；版本仍 0.4.6。

### 2.7 待用户真机确认（未在真实桌面自动化）

真实 `Alt+Space` 热键注册 / 录制 / 冲突回退；真实系统剪贴板写入；**管理员启动的 UAC 同意/取消**（普通启动、`.lnk`、StartApps、URI、`.msc`、Spawn、打开文件位置已在 v0.4.5 实测）；真实拖放 `.zip/.dll` 的安装体验；多窗口任务栏入口 / 置顶 / 最小化 / 焦点切换；中文 IME 候选框位置；Inno Setup 安装 / 自更新替换正在运行的 exe。
