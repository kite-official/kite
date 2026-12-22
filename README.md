# Kite

Kite 是一个用 **Rust + [CPUI 0.4.2](https://crates.io/crates/cpui)** 编写的 Windows 原生效率启动器：按下 `Alt + Space`（可在设置中自由修改）唤起面板，搜索应用、系统设置和内置命令，或者输入 `扩展关键字` 后按 Enter 进入扩展提供的自定义界面（关键字后可带参数）。整个界面由 CPUI 的**纯 CPU 立即模式软件渲染器**绘制——**不使用 WebView、不依赖 GPU / D3D11 / 着色器**，常驻低占用。

> **v0.4.6：CPUI 0.4.2 / 插件 ABI v1——不兼容旧 GPUI 扩展！**
> 从 v0.4.0 起 Kite 由 GPUI + D3D11 整体迁移到 CPUI + Kite 插件 ABI v1。旧版基于 GPUI 的扩展 DLL（只导出 `kite_extension_entry_v1`）**无法**在新宿主中运行：加载器会明确提示「此扩展基于旧版 GPUI 协议，请升级到 CPUI 版本」。扩展作者请按 [`crates/kite-sdk/README.md`](crates/kite-sdk/README.md) 与示例 [`examples/hello-plugin`](examples/hello-plugin) 用 `kite-sdk 0.2` 重新编译（新的 `Plugin` trait + `export_plugin!`，`kite_plugin_*` 导出符号）。

官网：<https://kite-official.github.io/> · 扩展开发指南（已按插件 ABI v1 / CPUI 重写）：<https://kite-official.github.io/GUIDE.md> · 下载：[Releases](https://github.com/kite-official/kite/releases/latest)

![Kite 主界面（CPUI 预览）](docs/screenshots/home-dark.png)

<p align="center">
  <img src="docs/screenshots/home-light.png" width="49%" alt="浅色主题首页" />
  <img src="docs/screenshots/results-dark.png" width="49%" alt="搜索结果" />
</p>

## 功能

- **全局唤起**：默认 `Alt + Space` 全局热键（`RegisterHotKey`，专用消息线程），**可在 设置 → 常规 点击「录制新热键」后直接按下新组合键替换**（支持 Ctrl / Alt / Shift / Win + 字母、数字、功能键、方向键等；冲突会即时提示并自动回退；也可点「取消」或按 `Esc` 放弃）；失焦自动隐藏（设置页除外）；无边框圆角卡片，拖动标题栏移动、拖动任意边缘缩放（最小 480 × 360，CPUI 原生 sizing frame）。
- **托盘与设置**：系统托盘图标（左键呼出 / 右键菜单：显示、设置、退出）；点击窗口关闭按钮即退出进程；内置设置页可开关「开机自动启动」（写入 `HKCU\...\Run`，以 `--hidden` 静默驻留托盘），设置保存在 `%APPDATA%\Kite\settings.json`。设置页与 `Ctrl + D` 分离的扩展窗口都是 CPUI 真实独立窗口：任务栏有入口，自绘标题栏带置顶 / 最小化 / 关闭按钮，切换到其他应用不会消失。
- **图标**：开始菜单快捷方式与 UWP 应用通过 `SHGetFileInfoW` / `SHGetImageList` 提取真实图标（DIB → RGBA → `cpui::Bitmap`），系统设置 / 工具 / 内置命令使用 `kite-core` 的图标名映射到 CPUI 内置矢量图标（`Theme` 深浅双色自动适配），不再使用文字占位。
- **异步独立启动**：启动应用、系统工具、打开文件位置、以管理员身份启动均在后台线程执行，不阻塞界面；启动期间面板保持可见并显示带脉动圆点的「正在启动 …」动效提示，且**保持当前搜索结果**（失焦隐藏、重新呼出、按 Esc/× 都不会切回主页）；启动成功后自动隐藏，失败时在原搜索结果上提示原因（即使启动期间窗口曾因新应用获得焦点而隐藏）。启动统一走 **Win32 ShellExecuteExW**（与在资源管理器中双击同一条 Shell 路径，由 Shell 自己解析 `.lnk`、文件关联、`shell:AppsFolder` 商店应用、URI 协议与 `.cpl` / `.msc` 面板，不手写 `.lnk`/PE 解析，也不再起 PowerShell 子进程；管理员启动用 `runas` verb 触发 UAC）。普通启动的等待时间从旧实现的 ~0.3–0.5 s 降到约 **0.02–0.2 s**，快应用可能只闪一下「正在启动」提示甚至看不到提示。
- **搜索**：开始菜单快捷方式、UWP/商店应用（`Get-StartApps`）、约 58 个常用 Windows 设置页（`ms-settings:`）、22 个系统工具、内置命令与扩展。应用列表会在启动时以及每次唤起面板（或关闭设置页）时于后台重新扫描，运行期间新安装的程序无需重启即可搜到。
- **主界面网格与收藏**：空查询时展示主界面网格（仅图标 + 名称，112 px 固定格宽、44 px 图标，与旧版一致）：在搜索结果中右键即可「收藏 / 取消收藏」；收藏置顶并支持在主界面拖动图标手动调整顺序（拖拽预览 + 右键菜单「收藏上移 / 收藏下移 / 取消收藏」降级），其余按使用次数（次数相同按最近使用）排序，未使用过的条目按默认顺序排在后面。**无限滚动与旧版一致：滚动到距底部 ≤ 140 px 时自动加载下一页（每页 48 项），也保留「加载更多」按钮兜底**；方向键/`←→↑↓` 移动选中格时列表自动跟随滚动。右键也可取消收藏或打开文件位置；收藏列表及手动顺序持久化在 `settings.json` 的 `favorites` 字段。
- **多语言匹配**：中文、英文、全拼、拼音首字母（如 `xianshi` / `xs` → 显示，`jsq` → 计算器），以及使用频率排序。
- **内置计算器**：直接输入算式（`12*(3+4)+2`），结果实时显示，回车即复制到剪贴板。
- **分类筛选**：`Tab` / `Shift + Tab` 在 全部 / 应用 / 工具 / 设置 / 扩展 间切换（也可点击搜索框下方的分类标签）；空查询网格同样按分类过滤。
- **原生扩展系统（Kite 插件 ABI v1）**：扩展是独立的 Rust `cdylib`（`kite-sdk 0.3`），通过 `#[repr(C)]` 纯数据 + `HostApi` 回调与宿主交互，在宿主交给它的 `&mut cpui::Ui` 上直接绘制自定义界面。SDK 0.3 新增扩展元数据接口：`Plugin` 的 `AUTHOR`（作者）、`ICON`（设置页图标，CPUI `IconName` 名）、`ACCENT`（强调色）与 `HOMEPAGE`（项目主页 URL），由可选导出 `kite_plugin_metadata` 提供给宿主；设置 → 扩展管理据此显示作者、着色图标与项目主页链接（不再在宿主里按关键字硬编码）。旧版 `kite-sdk 0.2` 插件没有该导出仍可加载，作者回退为 DLL 名、图标回退为通用插头图标、不显示主页链接。在搜索框输入 `关键字`（或 `关键字 参数`）并按 Enter / 点击扩展搜索结果时宿主调用 `create`，每帧调用 `ui()`，按 `Esc` / 点扩展标签上的 × / 隐藏面板时调用 `destroy`。与旧版 Kite 一致：输入过程中不会自动跳转；进入插件后顶部只显示扩展标签头，**不再有宿主的搜索参数输入行**，键盘与鼠标输入直接交给扩展自己的控件（例如 JSON 代码编辑器、编码小助手的工具输入框）。插件 panic 被 `catch_unwind` 隔离并显示错误页，不会拖垮宿主。也可以直接把本地扩展的 `.zip` 安装包或 `.dll` 文件拖入 Kite 主窗口或设置窗口安装，拖入时窗口会显示「松开以安装扩展」提示（设置 → 扩展管理 也提供「安装本地扩展」入口）。**旧版 GPUI 扩展 DLL 不能运行**，宿主会给出明确的升级提示。
- **独立窗口**：扩展打开后可按 `Ctrl + D` 把扩展视图分离为独立顶层窗口，自带标题栏（可拖动 / 缩放）与置顶、最小化、关闭按钮；标题栏下面直接是扩展自己的界面（**与旧版一致，没有额外的宿主搜索框**），键盘/IME/鼠标直接交给插件控件（JSON 编辑器在分离窗口同样自动获得焦点）；分离时已输入的参数（如 `timestamp md5 hello`）会保留并传给 `ctx.query()`。设置页（右上角齿轮、搜索「设置」或托盘「设置」）同样以独立窗口打开。
- **扩展商店**：启动器**不内置任何扩展**，所有扩展都是独立仓库，在 **设置 → 扩展商店**（GitHub `kite-ext` topic，按 Star / 最近更新排序，可搜索、分页加载）一键安装到 `%APPDATA%\Kite\extensions`（或 `KITE_DATA_DIR` 下的 `extensions`），在 **设置 → 扩展管理** 里启用 / 禁用 / 卸载 / 搜索。**扩展管理与扩展商店的页面按旧 GPUI 版设计复刻**：780×684 设置窗口、34 px 搜索框、页头摘要 + 「复制开发提示词」、旧式扩展开关/卸载行与版本徽标、商店行「已安装 / 可重新安装」、空态开发提示词卡片、底部「加载更多 / 已加载全部结果」，以及距底 180 px 自动加载下一页；扩展管理行的作者、着色图标与「项目主页」链接来自 SDK 0.3 的 `PluginMetadata`（旧插件回退为 DLL 名 / 通用图标 / 无链接）。安装前会校验 ABI 版本（`kite_plugin_abi_version`）与 CPUI 版本（需精确 0.4.2）；旧版 GPUI 扩展包会被拒绝并说明原因。
- **官方扩展**（独立仓库，**已全部迁移到 Kite 插件 ABI v1 / `kite-sdk 0.3` / CPUI 0.4.2 立即模式，并按旧版截图回归了原本的布局、功能与样式**；各仓库带 SDK 0.3 元数据：kite-ext-json **v0.2.3**、kite-ext-color **v0.2.3**，kite-ext-monitor / kite-ext-codehelper / kite-ext-focus **v0.2.2**，kite-ext-hosts **v0.1.2**，kite-ext-hzero-crypto **v0.2.1**（本地扩展）。商店里旧 GPUI 包在 v0.4.0 会被校验拒绝并提示升级，扩展更新为上述新 ABI 版本后即可在商店安装）：
  - [kite-ext-hosts](https://github.com/kite-official/kite-ext-hosts) — 主关键字 `hosts` Hosts 切换（公共配置 + 多套 hosts 方案、合并预览、带 UAC 授权与摘要校验的系统 hosts 写入；作者 Kite，设置页图标 `FileConfig`）；
  - [kite-ext-focus](https://github.com/kite-official/kite-ext-focus) — 主关键字 `timer` 番茄钟（旧版外观：胶囊阶段 chip、206px 进度环 + 圆头弧、50px 倒计时、渐变主按钮、重置/下一阶段、复制进度、完成提示音）；
  - [kite-ext-monitor](https://github.com/kite-official/kite-ext-monitor) — 主关键字 `mon` 系统监控（旧版仪表盘布局：面板内标题行 + 右上「暂停/复制报告」、四张带色点与底部强调线的指标卡、占满剩余高度的 Top 进程面板；`request_repaint_after` 1s 刷新）；
  - [kite-ext-json](https://github.com/kite-official/kite-ext-json) — 主关键字 `json` JSON 编辑器（**恢复旧版自绘代码编辑器**：语法着色 Key `#9CDCFE` / String `#CE9178` / Number `#B5CEA8` / true·false·null `#569CD6`、行号栏 + 折叠箭头/折叠展开、当前行高亮、光标/选区/鼠标定位与拖选、键盘与中文 IME、Ctrl+A/C/V/X/Z/Y 撤销重做；底部 `this` + JS 过滤输入框 + 8 个图标工具按钮（格式化 `{}`、去注释、折叠全部、展开全部、压缩复制、转义复制、转 XML、转 TypeScript）、右下角 toast；用 CPUI `canvas` + `ime()` + `key_pressed_on` 自绘实现，不再用 plain textarea）；
  - [kite-ext-codehelper](https://github.com/kite-official/kite-ext-codehelper) — 主关键字 `timestamp` 编码小助手（旧版布局：通栏面板 + 38px 标签栏（选中无边框蓝色 tint chip）+ 带蓝边的输入行 + 48px 结果卡片 + 蓝描边「复制」按钮 + 底部提示；10 个工具全部保留：时间戳/UUID/6 哈希/Base64 编解码/URL 编解码/Unicode/进制/HTML 转义；旧 `md5 hello` 形式改为 `timestamp md5 hello`）；
  - [kite-ext-color](https://github.com/kite-official/kite-ext-color) — 主关键字 `color` 色彩工作台（HEX/RGB/HSL/HSV/CMYK 点击复制、通道 ±8、随机配色、16 色预设、自定义 HEX 输入、WCAG 对比度），也是新 ABI 的扩展模板仓库；
  - [kite-ext-hzero-crypto](https://github.com/kite-official/kite-ext-hzero-crypto)（本地仓库 `D:\WorkProjects\workspace\repos\kite-ext-hzero-crypto`）— 主关键字 `hzero` HZERO 数据库字段加解密（**恢复旧版紧凑琥珀色表单**：加密/解密 chips + `HZERO EncryptionUtils.AES`、内容/密钥两行输入 + URL-safe/默认/生成、结果面板 + 复制、底部算法与密钥长度状态行；AES/ECB/PKCS5Padding、`ENC(...)` 解包、保留 Java 测试向量）。
  - **ABI v1 单关键字说明**：旧 GPUI 协议允许一个 DLL 声明多个命令关键字/别名；ABI v1 的 `PluginManifest` 只有一个 `KEYWORD`。以上扩展统一只注册主关键字，别名不再出现在搜索中；多工具扩展通过插件内标签页或 `关键字 + 工具名 + 参数`（如 `timestamp md5 hello`、`json url ...`）访问。各扩展 README 记录了与旧版的细微差异（宿主多出的搜索参数行导致内容区略矮、CPUI 字体度量差异等）。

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

Kite 启动时会在后台静默检查 [Releases](https://github.com/kite-official/kite/releases) 是否有新版本；也可以在 **设置 → 常规 → 关于与更新** 点击「检查更新」。发现新版本后点击「下载并安装」，Kite 会下载 `KiteSetup-<版本>.exe` 并静默运行（自动关闭当前实例、替换文件、安装完成后重新启动）。

### 命令行与环境变量

| 参数 / 环境变量 | 作用 |
| --- | --- |
| `--hidden`（别名 `--tray`） | 启动后不显示主面板，驻留托盘等待热键（开机自启用） |
| `--show` | 启动后显示主面板（默认） |
| `--no-hotkey` | 不注册全局热键（排查冲突 / 隔离测试） |
| `--no-tray` | 不创建托盘图标（隔离测试用） |
| `--version` / `-V` | 打印 `kite 0.4.6 · cpui 0.4.2 · plugin-abi 1` 后退出 |
| `--help` / `-h` | 帮助 |
| `--wait-pid=N` | 等待 PID N 退出后再启动（重启替换用） |
| `KITE_DATA_DIR` | 配置与数据目录（`settings.json`、`usage.json`、`panic.log`、`extensions/`）；默认 `%APPDATA%\Kite` |
| `KITE_EXTENSIONS_DIR` | 优先扫描的扩展 DLL 目录 |
| `KITE_PLUGIN_DIR` | 覆盖扩展发现目录（测试用，仅扫描该目录） |
| `KITE_INSTANCE_SUFFIX` | 给单实例互斥量 / 唤醒事件名追加 `-<后缀>`（自动化测试隔离用，不改默认名字） |
| `KITE_TEST_MODE` | 测试模式：跳过单实例守卫、不创建托盘、默认不注册热键（`KITE_TEST_HOTKEY` 可开启）、跳过启动静默更新检查 |

## 使用

| 操作 | 说明 |
| --- | --- |
| `Alt + Space`（可配置） | 唤起 / 隐藏面板；在 **设置 → 常规** 点击「录制新热键」可录制新的全局组合键 |
| 输入文字 | 搜索应用、设置、扩展；或输入算式实时计算；中文输入法 / 选区 / Ctrl+A/V/C/X 均由 CPUI 输入框提供 |
| 输入扩展关键字 | 安装扩展后输入 `关键字` 并按 **Enter**（或点击搜索结果）进入：`mon` 系统监控、`timer` 番茄钟、`color` 色彩工作台、`json` JSON 编辑器、`timestamp` 编码小助手、`hzero` 加解密、`hello` 示例扩展。关键字后可直接带参数：`json {"a":1}`、`json url a=1&b=2`、`timestamp md5 hello`。输入期间不会自动跳转，Enter 才会进入插件视图；进入后输入直接由插件控件处理（无宿主参数行） |
| `↑` / `↓`（空查询网格支持 `←` `→`） | 选择条目 / 结果 |
| `Enter` | 打开选中项 / 进入扩展自定义界面；计算器模式下复制结果 |
| `Tab` / `Shift + Tab` | 切换分类筛选：全部 / 应用 / 工具 / 设置 / 扩展 |
| `Esc` | 关闭扩展返回搜索；清除查询；键盘焦点在面板且查询为空时隐藏面板；在设置 / 分离窗口中关闭该窗口 |
| `Ctrl + D` | 扩展激活时将其分离为独立窗口（窗口内可置顶 / 最小化 / 关闭） |
| 拖动设置 / 分离窗口标题栏、拖动窗口边缘 | 移动窗口 / 调整窗口大小 |
| 拖入 `.zip` / `.dll` | 从资源管理器拖入主窗口或设置窗口，安装本地扩展 |
| 右上角齿轮 | 打开独立设置窗口（标题栏可置顶 / 最小化 / 关闭） |

若配置的全局热键已被其他程序占用，设置页热键一行会显示红色提示（程序仍会启动并显示面板，便于排查或在设置页直接修改快捷键）。托盘右键菜单可完全退出进程；关闭主窗口也会退出。

## 截图（`kite-preview` 离屏渲染，随仓库提交）

| 状态 | 截图 |
| --- | --- |
| 默认空查询网格（深色 / 浅色） | [home-dark.png](docs/screenshots/home-dark.png)、[home-light.png](docs/screenshots/home-light.png) |
| 搜索 + 中文 / 英文 / 拼音首字母 / 多词 | [results-dark.png](docs/screenshots/results-dark.png)、[results-english.png](docs/screenshots/results-english.png)、[results-pinyin.png](docs/screenshots/results-pinyin.png)、[results-multiword.png](docs/screenshots/results-multiword.png) |
| 内置计算器 `12*(3+4)+2` | [calculator.png](docs/screenshots/calculator.png) |
| 分类筛选 Tab（全部→应用/工具/设置/扩展） | [tab-apps.png](docs/screenshots/tab-apps.png)、[tab-tools.png](docs/screenshots/tab-tools.png)、[tab-settings.png](docs/screenshots/tab-settings.png)、[tab-ext.png](docs/screenshots/tab-ext.png) |
| 设置页三个分区（常规含浅色） | [settings-general.png](docs/screenshots/settings-general.png)、[settings-general-light.png](docs/screenshots/settings-general-light.png)、[settings-installed.png](docs/screenshots/settings-installed.png)、[settings-market.png](docs/screenshots/settings-market.png) |
| 扩展激活页 / 旧协议提示 / 插件 panic 错误页 | [plugin-hello.png](docs/screenshots/plugin-hello.png)、[plugin-legacy-error.png](docs/screenshots/plugin-legacy-error.png)、[plugin-panic-error.png](docs/screenshots/plugin-panic-error.png) |
| 已迁移的官方扩展（`kite_plugin_*` ABI v1） | [plugin-json.png](docs/screenshots/plugin-json.png)、[plugin-monitor.png](docs/screenshots/plugin-monitor.png)、[plugin-codehelper.png](docs/screenshots/plugin-codehelper.png)、[plugin-focus.png](docs/screenshots/plugin-focus.png)、[plugin-color.png](docs/screenshots/plugin-color.png)、[plugin-hzero.png](docs/screenshots/plugin-hzero.png) |
| 无结果空态 / 选中第 8 行滚动 | [empty.png](docs/screenshots/empty.png)、[results-selected8.png](docs/screenshots/results-selected8.png) |

> 所有截图都是 `kite-preview` 用 CPUI 软件渲染离屏输出（BMP 原图 + 供 README 展示的 PNG 预览），不含真实桌面截图。

## 架构

```text
crates/
  kite-core/       核心层（零 UI 依赖）：搜索 / 拼音 / 计算器 / 使用频率 / 设置数据 /
                   开始菜单索引 / UWP / 启动 / 收藏排序（cargo test -p kite-core 全绿）
  kite-launcher/   启动器：
    src/main.rs        CLI / 单实例互斥 + 命名事件唤醒 / 热键与托盘线程 / panic.log
    src/lib.rs         库入口（二进制与 kite-preview 共用）
    src/launcher.rs    LauncherApp 状态机 + 事件处理 + 搜索/扩展/商店/更新/启动逻辑
    src/ui.rs          主面板立即模式 UI（搜索框、分类 Tab、首页网格、结果列表、
                       计算器、插件区域、右键菜单、拖放覆盖层、启动/通知状态条）
    src/ui_settings.rs 设置窗口（常规 / 扩展管理 / 扩展商店）+ 分离扩展窗口 UI
    src/plugins.rs     Kite 插件 ABI v1 PluginHost（libloading、HostBridge、旧协议识别）
    src/icons.rs       Shell 图标提取 → cpui::Bitmap；assets/kite.ico 托盘图标
    src/assets.rs      旧 SVG 名称 → cpui::IconName 映射
    src/theme.rs       CPUI 深浅双主题 + 语义色 + 品牌标识自绘
    src/sys.rs         单实例互斥 & 命名事件
    src/hotkey.rs      全局热键解析 / 录制映射 / 冲突检测 / 重注册
    src/tray.rs        托盘图标 Win32 线程
    src/main.rs        CLI（--hidden/--no-hotkey/--no-tray/--version/--wait-pid=）
                       / 单实例互斥 + 命名事件 / 托盘 / panic.log
    src/settings.rs    settings.json（向后兼容）+ HKCU Run 开机自启
    src/market.rs      GitHub topic:kite-ext 商店客户端 & 安装器（WinHTTP）
    src/update.rs      自更新检查 / 下载 / 运行安装程序
    src/bin/kite-preview.rs  离屏预览工具（CPUI Offscreen → BMP）
  kite-sdk/         扩展 SDK 0.3.0（Kite 插件 ABI v1）：Plugin trait / export_plugin! /
                    HostApi / PluginCtx / FfiStr / PluginManifest / PluginMetadata /
                    catch_unwind
examples/
  hello-plugin/     新 ABI 最小示例（hello 关键字，按钮/复制/打开链接/关闭/panic 演示）
  legacy-extension/ 旧 GPUI 协议测试夹具（仅导出 kite_extension_entry_v1）
assets/icons/*.svg  保留作图标来源参考（不再嵌入；CPUI 使用内置矢量图标）
docs/migration-map.md        迁移前现状映射（旧 Launcher 状态字段 / 界面区块 / 依赖点）
docs/migration-decisions.md  迁移决策记录（多窗口 / Tab / 图标 / 拖拽 / ABI …）
scripts/isolated_run_test.py 私有桌面冒烟测试（CreateDesktopW + SW_HIDE）
```

**渲染**：`cpui::run_in_background(Options::new("Kite").themes(light, dark).appearance(..).locale(Locale::zh_cn()), app)`；App 只有一个 `LauncherApp`，`update()` 处理消息并操作 `AppControl`，`ui()` 按 `ui.window()` 分别绘制主面板 / 设置 / 分离扩展窗口。无 GPUI、无 D3D11、无着色器、无 WebView。

**扩展 ABI v1 速览**（沿用 `kite_plugin_*` 符号）：

- 导出：`kite_plugin_abi_version() -> u32`、`kite_plugin_cpui_version() -> FfiStr`、`kite_plugin_manifest() -> *const PluginManifest`、`kite_plugin_create(host) -> *mut c_void`、`kite_plugin_render(inst, ui, query_ptr, query_len) -> u32`（0 ok / 1 panic / 2 invalid）、`kite_plugin_destroy(inst)`。
- `ABI_VERSION = 1`，`CPUI_VERSION = "0.4.2"`：加载时精确校验 ABI 与 CPUI 版本，不匹配拒绝加载并给出明确错误。
- 跨边界只有 `#[repr(C)]` 数据（`FfiStr { ptr, len }`、`u32`、函数指针）；唯一的 Rust 类型是仅在该次 `render` 期间有效的 `&mut cpui::Ui` 不透明指针。
- 宿主回调只入队（`HostBridge`）：`CopyText / OpenUrl / Notify / SetQuery / ClosePlugin / Hide`，`render` 返回后由宿主 drain 执行；`OpenUrl` 仅放行 `http://` / `https://` / `mailto:`。
- SDK 内部 `catch_unwind` 隔离 panic；宿主按返回码显示错误页并销毁实例。

**新旧对照**（详见 `crates/kite-sdk/README.md`）：

| 旧 GPUI SDK | 新 Kite 插件 ABI v1 |
| --- | --- |
| `kite_extension_entry_v1` + `_input/_caret/_mouse_v1` | `kite_plugin_abi_version/cpui_version/manifest/create/render/destroy` |
| `ExtensionDescriptor` / 多 `commands(keyword,keywords)` | `PluginManifest` / `Plugin` 常量 `ID NAME KEYWORD DESCRIPTION VERSION` |
| `KiteStr` | `FfiStr` |
| `HostHandle` / `HostCtx` | `HostApi` / `PluginCtx` |
| `Extension::new(cx, host)` | `Plugin::new(&HostApi)` |
| `Extension::render(window, cx) -> AnyElement` | `Plugin::ui(&mut cpui::Ui, &mut PluginCtx)` |
| `export_extension!` | `export_plugin!` |

## 从源码构建

前置条件：

- Rust（stable），本仓库默认不绑定特定工具链；
- Windows 上推荐 MSVC 工具链 + Visual Studio C++ Build Tools + Windows SDK；
- CPUI 0.4.2 为纯 CPU 渲染，**不需要** `fxc.exe`、D3D 着色器编译或 GPU 驱动（旧版的 `GPUI_SHADERS_DIR` / `assets/shaders/*.cso` / `tools/compile_shaders.py` 已全部删除）。

```powershell
# 常用命令（Windows PowerShell / bash 均可）
cargo test --workspace            # kite-core + launcher + sdk（含 doctest）
cargo build --release --workspace # 产物：target/release/kite.exe（本机 CARGO_TARGET_DIR 可另行指定）

# 离屏预览（不需要桌面 / 窗口 / 输入注入，可在任何会话运行）
cargo run -p kite-launcher --bin kite-preview -- out.bmp --query jsq
cargo run -p kite-launcher --bin kite-preview -- out.bmp --settings --settings-tab market
cargo run -p kite-launcher --bin kite-preview -- out.bmp --ext-keyword hello
#   [--query <text>] [--settings] [--settings-tab general|installed|market]
#   [--tab all|apps|tools|settings|ext] [--light] [--selected N] [--scale F] [--frames N]
#   [--ext-keyword <kw>]   扩展 DLL 目录通过 KITE_PLUGIN_DIR 或 KITE_EXTENSIONS_DIR 指定
```

打包发布包（在 `dist/` 生成 zip 与解压目录）：

```powershell
python tools/package.py `
  --launcher target/release/kite.exe `
  --output dist/kite-windows-x64.zip
```

发布包只含启动器本身，扩展全部外置、通过扩展商店安装。

### 测试与验证

- `cargo test --workspace`：`kite-core` 21 个既有单测全部保留通过；`kite-launcher` 的 hotkey/market/update 既有单测 + 新增 launcher 纯逻辑单测（分类 Tab 循环与过滤映射、插件关键字前缀规则、星标计数、收藏规则等）；`kite-sdk` 单测 + doctest。
- `kite-preview`：见上；`docs/screenshots/` 中的图片即由它输出（BMP 原图 + PNG 预览）。`--demo-market` / `--demo-market-empty` 可不联网生成商店演示截图；设置页离屏测试见 `crates/kite-launcher/tests/settings_tabs.rs`；`KITE_TEST_SETTINGS_TAB=installed|market` 可在打开设置时直接切到对应 tab。
- `scripts/isolated_run_test.py`（以 CPUI 示例启动器的私有桌面脚本为模板改写）：`CreateDesktopW("KiteTest-<pid>")` + `CreateProcessW(STARTUPINFO.lpDesktop, SW_HIDE)` + 独立临时 `KITE_DATA_DIR` / `KITE_EXTENSIONS_DIR` / `KITE_PLUGIN_DIR` / `KITE_INSTANCE_SUFFIX`，断言 `--version` 正常、首实例 `--no-hotkey --hidden` 常驻且默认不显示窗口、第二实例自行退出并唤醒首实例显示 `Kite` 窗口、`panic.log` 不存在；清理 `TerminateProcess` + `CloseDesktop`，不触碰用户真实桌面上的任何窗口或输入。
  ```powershell
  python scripts/isolated_run_test.py --exe D:\path\to\kite.exe
  ```
- 不做的自动化：真实桌面键盘/鼠标注入、全屏截图、把测试窗口显示给用户。真实热键 `Alt+Space`、剪贴板实际写入、`ShellExecuteW` 启动外部程序、UAC、真实拖拽与多窗口任务栏行为列为**待用户真机确认**（详见 `docs/migration-decisions.md`）。

### CI

- `.github/workflows/build.yml` 调用独立仓库 [kite-build-actions](https://github.com/kite-official/kite-build-actions) 的可复用工作流 `build-launcher.yml`（固定 Rust 1.100.0）。
- 每次 push / PR 构建并上传 `kite-windows-x64` 工件；推送 `v*` 标签时自动创建/更新 GitHub Release 并附带 `kite-windows-x64.zip` 与 `KiteSetup-<版本>.exe`。当前版本 **v0.4.6**（CPUI / 插件 ABI v1）。
- 开启 `build_setup: true` 后 CI 用 Inno Setup 6 编译 `installer/kite.iss`，产出 `KiteSetup-<版本>.exe`。
- 构建不再需要任何着色器步骤。扩展仓库各自带有自包含的 `.github/workflows/release.yml`：检出本扩展与 `kite-official/kite`（兄弟目录）→ 固定 Rust 1.100.0 → `cargo test` / `cargo build --release` → 打包 `kite-ext-<name>-windows-x64.zip` → 上传 artifact；推送 `v*` 标签时自动发布 GitHub Release。扩展商店按 Release 提供新 ABI 版本。

## 开发扩展

> **先看** [`crates/kite-sdk/README.md`](crates/kite-sdk/README.md)：ABI 符号表、`Plugin` trait / `export_plugin!` 示例、`PluginCtx` 服务、生命周期、panic 隔离、版本校验、新旧对照与迁移步骤。完整可运行示例：[`examples/hello-plugin`](examples/hello-plugin)。

最小扩展（独立 `cdylib` crate，依赖 `kite-sdk = { path = "…/crates/kite-sdk" }` 与 `cpui = "=0.4.2"`）：

```rust
use cpui::Ui;
use kite_sdk::{export_plugin, HostApi, Plugin, PluginCtx};

struct Hello;

impl Plugin for Hello {
    const ID: &'static str = "hello";
    const NAME: &'static str = "Hello 示例";
    const KEYWORD: &'static str = "hello";
    const DESCRIPTION: &'static str = "Kite CPUI 示例扩展";

    fn new(_host: &HostApi) -> Self { Self }

    fn ui(&mut self, ui: &mut Ui<'_>, ctx: &mut PluginCtx<'_>) {
        ui.heading(format_args!("Hello, {}", ctx.query()));
        if ui.button("复制问候").primary().clicked() {
            ctx.copy_text("Hello from Kite");
        }
    }
}

export_plugin!(Hello);
```

构建后得到 `kite_ext_hello.dll`，放进 `%APPDATA%\Kite\extensions`、`kite.exe` 同级 `extensions/`，或用 `KITE_PLUGIN_DIR` 指向它，然后在 Kite 搜索框输入 `hello` 并按 Enter 即可进入扩展界面。`examples/legacy-extension` 是旧 GPUI 协议测试夹具，用于验证宿主对旧 DLL 的明确不兼容提示。

> 注意：`crates/kite-sdk/README.md` 与 `docs/migration-decisions.md` 是本轮 ABI 的权威说明；官网 [`GUIDE.md`](https://kite-official.github.io/GUIDE.md) 已按插件 ABI v1 / CPUI 重写，可作为 Agent 开发扩展的完整教程。`kite-ext-*` 是独立 git 仓库，均已迁移为 v0.2.x 并发布 Release；新扩展可基于模板仓库 [kite-ext-color](https://github.com/kite-official/kite-ext-color) 开始。

## 已知限制与待真机确认

- **旧 GPUI 扩展不兼容**：必须用 `kite-sdk 0.3` 按 ABI v1 重写并重新发布，宿主会明确提示。6 个官方扩展 + HZERO 本地扩展已在各自仓库完成迁移、重做旧版布局并更新到带元数据的 SDK 0.3 版本（`kite_plugin_*` 符号 + 可选 `kite_plugin_metadata`）；本机在备份旧 DLL 后安装了新版本。用旧 `kite-sdk 0.2` 编译的 ABI v1 插件仍可加载，但扩展管理页没有作者/图标/主页元数据，会回退为 DLL 名 + 通用图标（要显示自定义元数据需用 SDK 0.3 重新编译）。
- **ABI v1 单关键字限制**：每个扩展 DLL 只暴露一个 `KEYWORD`；旧扩展的多关键字/别名不再直接触发搜索项（详见各扩展 README 与 `docs/migration-decisions.md` D20/D21）。JSON 编辑器已恢复旧版自绘编辑器（语法着色、行号、折叠、选区/光标、底部筛选 + 图标工具栏）；与旧版的差异仅为：无横向滚动、拖选不自动滚动、无双击/三击选词、Ctrl+←/→ 按单字符移动、过滤框长文本截断显示、画布不暴露无障碍文本；URL 参数功能折叠为 `json url ...`。其余扩展已按旧截图回归布局与样式（monitor 面板填满剩余高度、hzero 恢复紧凑表单、codehelper/focus/color 对齐旧版配色与控件）。
- **同时只有一个活跃插件实例**：`Ctrl+D` 分离后由分离窗口继续渲染同一实例；此时用热键唤回主面板会关闭分离窗口并销毁实例（旧版 GPUI 可同时保留两个独立视图）。
- **拖拽排序**：CPUI 无内置拖放持有 API，收藏拖动由自绘指针状态机实现，并保留右键「收藏上移 / 收藏下移」降级；真机手感与触控/高 DPI 指针捕获待确认。首页网格的无限滚动已按旧版恢复（`ui.scroll_metrics` 检测距底部 ≤ 140 px 自动加载下一页，`ui.scroll_into_view` 让键盘选中项跟随滚动；`home_autoload_mark` 避免陈旧滚动指标在同一位置连跳多页），并有离屏回归测试 `tests/home_scroll.rs` 验证键盘滚动与滚轮触底加载。
- **Win 键录制**：CPUI 0.4.2 的修饰键状态不包含 Super，录制含 Win 的组合键通过 `GetAsyncKeyState(VK_LWIN/VK_RWIN)` 采样；手写 `settings.json` 中的 `win+…` 配置仍按旧版解析。仅按修饰键不会产生组合键，需再按一个基础键。
- **`KITE_TEST_DROP` / `KITE_TEST_OPEN_SETTINGS` 测试钩子已移除**（依赖 GPUI 的平台事件注入）；拖放使用 CPUI 原生 `dropped_files()`，可用 `kite-preview` 的覆盖层/设置页与真实桌面手工验证。设置页另提供「安装本地扩展」文件选择入口。
- **待真机确认**（按迁移提示 §7 默认不做真实桌面交互）：真实全局热键注册/录制/冲突回退；真实剪贴板写入；**管理员启动的 UAC 确认/取消**（`runas` 已接入，但 UAC 弹窗无法自动点）；真实拖放安装；多窗口任务栏入口、置顶、最小化、焦点切换；中文 IME 候选框位置；升级安装器/自更新替换运行中的 `kite.exe`。（普通启动、`.lnk`、StartApps、URI、`.msc`、Spawn、打开文件位置与失败提示已在 v0.4.5 实测通过。）
- **Phase 6（ABI v2 纯 C 绘制协议）** 为可选后续工作，本轮未开始。

## 迁移文档

- [`docs/migration-map.md`](docs/migration-map.md)：迁移前基线（测试数量/耗时）、旧 `Launcher` 66 个状态字段与 21 个界面区块清单（含行号）、每文件 GPUI/Win32 依赖点、目标模块映射、§8 功能对齐清单。
- [`docs/migration-decisions.md`](docs/migration-decisions.md)：所有影响正确性的选择与理由（D1–D31）、取舍与回退方案、待真机确认项。
- [`docs/verification.md`](docs/verification.md)：基线 / 最终测试数量与耗时、依赖树检查、预览命令与截图矩阵、私有桌面冒烟输出（5/5 PASSED）、示例扩展 ABI 探针结果。

## 许可

[MIT](LICENSE)
