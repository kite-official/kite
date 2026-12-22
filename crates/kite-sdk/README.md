# Kite 插件 SDK（Kite 插件 ABI v1）

`kite-sdk` 是 [Kite](https://kite-official.github.io/) 启动器的 Rust 扩展开发包：用 Rust + [CPUI](https://crates.io/crates/cpui) 0.4.2 编写原生插件，编译为 `cdylib` DLL，由 Kite 在运行时加载。

- crate 名称：`kite-sdk`，Rust 路径：`kite_sdk`
- crate 版本：`0.3.0`（独立发版，不跟随启动器版本；`publish = false`）
- ABI 版本：`ABI_VERSION = 1`（导出 6 个必选 `kite_plugin_*` 符号 + 可选的 `kite_plugin_metadata`）
- 元数据：`Plugin::AUTHOR` / `ICON` / `ACCENT` / `HOMEPAGE` → `PluginMetadata`（SDK 0.3 新增，可选导出；旧 SDK 0.2 插件没有它仍可加载）
- CPUI 版本：`CPUI_VERSION = "0.4.2"`（必须与宿主完全一致）

> **重要：旧版 GPUI 扩展 DLL 无法在新版 CPUI 宿主中运行，必须重写并重新编译。**
> 旧版 `kite-sdk` 0.1 的扩展（只导出 `kite_extension_entry_v1`）会被新宿主识别为「旧版 GPUI 协议不兼容」，不会加载。详见文末[新旧对照表](#9-新旧对照表)。

---

## 1. 插件是什么

插件是一个独立的 Rust 动态库（Windows 下为 `.dll`），由 Kite 用 `libloading` 在运行时加载。

与旧版 GPUI 扩展不同，新版插件**不再接触 GPUI**，而是用 CPUI 的即时模式 UI 在启动器的内容区域里绘制界面：

1. 用户在搜索框输入 `关键字 + 空格`（例如 `hello `）后，宿主创建插件实例；
2. 宿主把内容区域（约 **640 × 410 逻辑像素**，位于搜索栏与底栏之间，跟随启动器当前主题）交给插件，**每帧**调用一次 `Plugin::ui(&mut Ui<'_>, &mut PluginCtx<'_>)`；
3. 插件用 CPUI 控件任意绘制界面，并通过 `PluginCtx` 使用宿主服务（复制文本、打开链接、通知、改写查询、关闭/隐藏启动器）；
4. 用户离开插件（`ctx.close()`、清空查询、按 `Esc`、切走）或隐藏启动器时，宿主销毁插件实例。

插件与宿主在同一进程内运行，是原生代码：SDK 的 `catch_unwind` 能拦截 Rust panic，但无法防御未定义行为或直接崩溃。**请只加载可信来源的 DLL。**

---

## 2. 快速开始

完整可运行示例见 [`examples/hello-plugin/`](../../examples/hello-plugin/)（关键字 `hello `）。

`Cargo.toml`：

```toml
[package]
name = "kite-ext-hello"
version = "0.1.0"
edition = "2024"

[lib]
crate-type = ["cdylib"]

[dependencies]
kite-sdk = { path = "../../crates/kite-sdk" }
cpui = "=0.4.2"
```

`src/lib.rs`：

```rust
use cpui::Ui;
use kite_sdk::{export_plugin, HostApi, Plugin, PluginCtx};

struct HelloPlugin {
    clicks: u32,
}

impl Plugin for HelloPlugin {
    const ID: &'static str = "hello";
    const NAME: &'static str = "Hello";
    const KEYWORD: &'static str = "hello";
    const DESCRIPTION: &'static str = "A minimal extension";
    const VERSION: &'static str = "0.1.0";
    const AUTHOR: &'static str = "Your Name";
    const ICON: &'static str = "Sparkle";           // CPUI IconName 变体名（见 IconName::ALL）
    const ACCENT: u32 = 0x7C9CFF;                     // 设置页图标/开关强调色 0xRRGGBB
    const HOMEPAGE: &'static str = "https://github.com/you/kite-ext-hello";

    fn new(_host: &HostApi) -> Self {
        Self { clicks: 0 }
    }

    fn ui(&mut self, ui: &mut Ui<'_>, ctx: &mut PluginCtx<'_>) {
        ui.heading(format_args!("Hello, {}", ctx.query()));
        ui.text(format_args!("Clicked {} times", self.clicks));
        if ui.button("点我 +1").primary().clicked() {
            self.clicks += 1;
        }
        if ui.button("复制问候").clicked() {
            ctx.copy_text("Hello from Kite");
        }
        if ui.button("打开文档").clicked() {
            ctx.open_url("https://kite-official.github.io/GUIDE.md");
        }
        if ui.button("关闭扩展").clicked() {
            ctx.close();
        }
    }
}

export_plugin!(HelloPlugin);
```

构建后得到 `kite_ext_hello.dll`：

```bash
cargo build --release --manifest-path examples/hello-plugin/Cargo.toml
```

安装与运行：

1. 把生成的 `kite_ext_hello.dll` 复制到 Kite 的扩展目录（如 `%APPDATA%\Kite\extensions\` 或 `kite.exe` 同级的 `extensions\`），或设置环境变量 `KITE_PLUGIN_DIR` 指向 DLL 所在目录；
2. 重启 Kite，在设置页的「扩展」卡片中确认已加载；
3. 在搜索框输入 `hello `（关键字 + 空格）即可进入插件；之后输入的文字就是 `ctx.query()`。

> DLL 文件名由包名决定：`kite-ext-hello` → `kite_ext_hello.dll`。产物在 target 目录的 `release/` 下；若设置了 `CARGO_TARGET_DIR`，则在 `$CARGO_TARGET_DIR/release/`。

---

## 3. ABI v1 契约

边界是**纯 C ABI**：`extern "C"` 函数 + `#[repr(C)]` 结构体。

- 唯一跨边界的 Rust 类型是 `cpui::Ui`：它以不透明裸指针传入 `kite_plugin_render`，**仅在本次 `render` 调用期间有效**；SDK 在插件侧把它还原为 `&mut Ui<'_>`。
- 字符串用 `FfiStr { ptr: *const u8, len: usize }` 借用 UTF-8 字节；宿主只在调用期间借用，不发生所有权转移。
- `HostApi` 是一张 `#[repr(C)]` 的回调函数表，其中 `host` 是宿主传回的不透明指针；插件必须原样传回，不要解引用。
- 因为 `Ui` 是跨 DLL 传递的 Rust 类型，**插件必须使用与宿主完全相同版本的 `cpui`（`=0.4.2`）以及兼容的 Rust 编译器**编译。

### 3.1 版本校验（精确匹配）

宿主加载 DLL 时依次解析并校验：

| 符号 | 要求 |
| --- | --- |
| `kite_plugin_abi_version()` | 返回值必须等于 `ABI_VERSION`，即 **`1`** |
| `kite_plugin_cpui_version()` | 返回值必须等于 `CPUI_VERSION`，即 **`"0.4.2"`**（与宿主编译所用 CPUI 完全一致） |
| `kite_plugin_manifest()` | 必须可解析且非空：`id` / `name` / `keyword` 非空，`keyword` 为无空格的 ASCII 文本且不与其他已加载插件重复；`manifest.abi_version` 由 SDK 填入 `ABI_VERSION`（`1`） |
| `kite_plugin_metadata()`（可选，SDK 0.3+） | 若存在则读取 `PluginMetadata`（`abi_version` 必须为 `1`）；缺失或版本不匹配时按空元数据回退，不影响加载 |

任何一项不匹配或缺少必需符号，DLL 都不会被加载，宿主会在设置页的「扩展」卡片中给出错误原因。因此：

- 依赖里写 **`cpui = "=0.4.2"`**（精确版本），不要用 `^0.4.2` 或更新的版本；
- 建议使用与宿主相同的 Rust 工具链与目标（Windows x64 / MSVC）构建；
- SDK 的 crate 版本（`0.3.0`）与 ABI 版本（`1`）是两回事：ABI v1 期间 SDK 小版本升级不会改变必选导出符号与调用约定。SDK 0.3 新增的 `kite_plugin_metadata` 是**可选**导出，旧 SDK 0.2 编译的插件没有它仍能加载。

### 3.2 导出符号表

`export_plugin!(MyPlugin);` 会生成下列 **6 个必选** C 符号 + **1 个可选**元数据符号（名字保持 `kite_plugin_*`，与 Kite 插件 ABI v1 一致）：

| 符号 | 签名 | 作用 |
| --- | --- | --- |
| `kite_plugin_abi_version` | `extern "C" fn() -> u32` | 返回 `ABI_VERSION`（`1`） |
| `kite_plugin_cpui_version` | `extern "C" fn() -> FfiStr` | 返回 `CPUI_VERSION`（`"0.4.2"`） |
| `kite_plugin_manifest` | `extern "C" fn() -> *const PluginManifest` | 返回静态 `PluginManifest`：`abi_version` / `id` / `name` / `keyword` / `description` / `version` |
| `kite_plugin_create` | `extern "C" fn(host: *const HostApi) -> *mut c_void` | 进入插件时创建实例并调用 `Plugin::new`；`host` 为空或 `new` panic 时返回空指针 |
| `kite_plugin_render` | `extern "C" fn(instance: *mut c_void, ui: *mut c_void, query_ptr: *const u8, query_len: usize) -> u32` | 每帧绘制，调用 `Plugin::ui`；返回 `0` 成功 / `1` 插件 panic / `2` 参数错误 |
| `kite_plugin_destroy` | `extern "C" fn(instance: *mut c_void)` | 销毁插件实例（空指针安全）；离开插件或隐藏启动器时调用 |
| `kite_plugin_metadata`（可选，SDK 0.3+） | `extern "C" fn() -> *const PluginMetadata` | 返回静态 `PluginMetadata`：`abi_version` / `accent` / `author` / `icon` / `homepage`；仅用于 设置 → 扩展管理 的作者、着色图标与项目主页链接，不参与加载校验 |

说明：

- 一个 DLL 只应调用一次 `export_plugin!`；重复导出同名 `no_mangle` 符号会导致编译/链接失败。
- 不要手写这些 `#[unsafe(no_mangle)]` 函数，交给宏生成即可。
- 新宿主**只识别 `kite_plugin_*` 符号**；旧版的 `kite_extension_entry_v1` / `kite_extension_input_v1` / `kite_extension_mouse_v1` / `kite_extension_caret_v1` 不再被调用。

### 3.3 `PluginManifest` 字段

| 字段 | 类型 | 来源 | 约束 |
| --- | --- | --- | --- |
| `abi_version` | `u32` | 自动填 `ABI_VERSION` | 必须为 `1` |
| `id` | `FfiStr` | `Plugin::ID` | 稳定、唯一、小写、无空格，如 `"qr"` |
| `name` | `FfiStr` | `Plugin::NAME` | 显示名称，不能为空 |
| `keyword` | `FfiStr` | `Plugin::KEYWORD` | 唤起关键字：小写、无空格、不能与其他已加载插件重复 |
| `description` | `FfiStr` | `Plugin::DESCRIPTION` | 搜索结果与设置页中的一句话描述 |
| `version` | `FfiStr` | `Plugin::VERSION` | 插件版本，默认 `"0.1.0"` |

### 3.4 `PluginMetadata` 字段（SDK 0.3+，可选导出）

由 `export_plugin!` 额外导出为 `kite_plugin_metadata()`；旧 SDK 0.2 插件没有该符号，宿主按「空值/0」处理：作者回退 DLL 名、图标回退通用插头图标、强调色回退宿主 accent、不显示主页链接。

| 字段 | 类型 | 来源 | 说明 |
| --- | --- | --- | --- |
| `abi_version` | `u32` | 自动填 `ABI_VERSION` | 必须为 `1`，否则宿主忽略整份元数据 |
| `accent` | `u32` | `Plugin::ACCENT` | 设置页图标块与开关的强调色 `0xRRGGBB`；`0` = 宿主 accent |
| `author` | `FfiStr` | `Plugin::AUTHOR` | 作者/发布者，显示在 `vX · 作者 · 用户安装`；空 = 回退 DLL 名 |
| `icon` | `FfiStr` | `Plugin::ICON` | CPUI `IconName` 变体名（如 `"Timer"`、`"Braces"`、`"Palette"`、`"Database"`、`"FileConfig"`；大小写不敏感；也接受旧 `icons/timer.svg` 资源名）；空/未知 = 通用插头图标 |
| `homepage` | `FfiStr` | `Plugin::HOMEPAGE` | 项目主页 URL；仅 `http://` / `https://` 会在扩展管理行显示外链图标（tooltip 显示 URL，点击用默认浏览器打开） |

---

## 4. `Plugin` trait

```rust
pub trait Plugin: 'static {
    const ID: &'static str;
    const NAME: &'static str;
    const KEYWORD: &'static str;
    const DESCRIPTION: &'static str;
    const VERSION: &'static str = "0.1.0";
    const AUTHOR: &'static str = "";    // 作者（设置页）；空 = 回退 DLL 名
    const ICON: &'static str = "";      // CPUI IconName 变体名，如 "Timer"；空 = 通用插头图标
    const ACCENT: u32 = 0;              // 强调色 0xRRGGBB；0 = 宿主 accent
    const HOMEPAGE: &'static str = "";  // 项目主页 https://…；空 = 不显示链接

    fn new(host: &HostApi) -> Self;
    fn ui(&mut self, ui: &mut Ui<'_>, ctx: &mut PluginCtx<'_>);
}
```

- **`new(host: &HostApi) -> Self`**：用户进入关键字模式时调用一次。`host` 是原始宿主服务表（也可在 `ui` 里通过 `ctx.host()` 取得）；`HostApi` 是 `Copy` 的，且只在插件实例存活期间有效。在这里初始化状态、读取所需环境。
- **`ui(&mut self, ui: &mut Ui<'_>, ctx: &mut PluginCtx<'_>)`**：每帧调用一次。CPUI 是**即时模式**：每次都要把完整界面画出来，不要缓存控件或元素。用 `ui.heading / ui.text / ui.button / ui.row / ui.column / ui.text_input` 等控件绘制；控件交互（`clicked()`、`changed()` 等）在本次调用中直接读取。
- **状态**放在 `Self` 里，随实例创建/销毁；`ui` 不调用时不会重绘，需要刷新时让宿主重新渲染（例如由控件交互驱动）。
- `VERSION` 有默认值 `"0.1.0"`，可按需覆盖。`AUTHOR` / `ICON` / `ACCENT` / `HOMEPAGE` 都有默认值（空 / 0），只影响 设置 → 扩展管理 的展示；建议填写以在扩展管理页显示作者、专属图标与项目主页链接。
- 不要在 `ui` 里做长时间阻塞或耗时计算；它运行在宿主 UI 线程上。

---

## 5. `PluginCtx` 宿主服务

`PluginCtx` 是宿主传给 `ui` 的每帧上下文：

| 方法 | 说明 |
| --- | --- |
| `query() -> &str` | 用户输入中**关键字之后**、去掉前导空格的文本。例如输入 `hello qr code` 得到 `"qr code"`；只有关键字时为空串。 |
| `copy_text(&str)` | 把文本复制到系统剪贴板；宿主显示确认 toast。 |
| `open_url(&str)` | 用系统默认程序打开链接。当前宿主只允许 `http://`、`https://` 与 `mailto:`，其他协议会被拒绝并提示。 |
| `notify(&str)` | 在启动器底部显示一条短暂的 toast 提示。 |
| `set_query(&str)` | 用给定文本替换搜索框中关键字之后的内容（并保持焦点）。 |
| `close()` | 离开插件，返回普通搜索（清空查询）。 |
| `hide()` | 隐藏启动器；下次打开时是全新会话。 |
| `host() -> &HostApi` | 原始宿主服务表，供高级用法（直接读取 `abi_version` / `cpui_version` 或自行调用回调）。 |

这些回调最终由宿主执行；副作用（复制、打开链接、关闭/隐藏等）在宿主处理完本次绘制后生效。插件在 `ui` 中调用它们不会重入宿主状态。

`HostApi` 的 C 布局（`#[repr(C)]`）：

```rust
#[repr(C)]
pub struct HostApi {
    pub abi_version: u32,
    pub cpui_version: FfiStr,
    pub host: *mut c_void,
    pub copy_text: Option<CopyTextFn>,
    pub open_url: Option<OpenUrlFn>,
    pub notify: Option<NotifyFn>,
    pub set_query: Option<SetQueryFn>,
    pub close: Option<CloseFn>,
    pub hide: Option<HideFn>,
}
```

普通插件不需要直接碰 `HostApi`：`PluginCtx` 已经把它封装成安全方法。所有回调都是 `Option`，SDK 在缺失时安全跳过。

---

## 6. 生命周期

```
输入 `keyword ` ──► kite_plugin_create(&HostApi) ──► Plugin::new  (仅一次)
                          │
                          ▼
              每一帧重绘 ──► kite_plugin_render(instance, ui, query_ptr, query_len)
                          │      └─► Plugin::ui(&mut Ui, &mut PluginCtx)  (返回 0 / 1 / 2)
                          ▼
   ctx.close() / Esc / 清空查询 / 离开关键字模式 / 隐藏启动器
                          │
                          ▼
               kite_plugin_destroy(instance) ──► 释放插件实例（Drop）
```

- **创建**：用户输入 `KEYWORD` + 空格进入插件时，宿主调用 `kite_plugin_create`，SDK 调用一次 `Plugin::new(&HostApi)` 并把插件实例与 `HostApi` 一起装箱。`create` 失败（`host` 为空或 `new` panic）时返回空指针，宿主不会进入插件并给出错误提示。
- **每帧**：进入后宿主在每次重绘时调用 `kite_plugin_render`，把当前查询文本与内容区域 `Ui` 指针传进来；SDK 构造 `PluginCtx { query, api }` 后调用 `Plugin::ui`。
- **销毁**：退出插件（`ctx.close()`、按 `Esc` 退出扩展/返回搜索、清空查询、离开关键字模式）或隐藏启动器（`ctx.hide()`、失焦、再次按热键等）时，宿主调用 `kite_plugin_destroy`，SDK 释放实例并触发 `Drop`。
- **再次进入**：重新 `create`，状态从头开始（`HelloPlugin` 的 `clicks` 归零）。
- 插件空闲时不被创建，不持有资源；不要依赖后台线程在实例销毁后继续访问 `ui` 或 `ctx`。

---

## 7. Panic 隔离与返回码

SDK 在 `create` 与 `render` 边界用 `std::panic::catch_unwind`（配合 `AssertUnwindSafe`）捕获插件代码的 panic，**绝不会让 Rust panic 跨过 `extern "C"` 边界**（跨 C ABI 展开是未定义行为）。

`kite_plugin_render` 的返回值：

| 返回值 | 含义 | 触发条件 |
| --- | --- | --- |
| `0` | 成功 | `Plugin::ui` 正常返回 |
| `1` | 插件 panic | `Plugin::ui` 中发生 panic，已被 SDK 拦截；宿主结束该插件实例并提示「扩展「名称」发生内部错误（已安全拦截）」，**宿主不会崩溃**；离开该关键字后回到普通搜索 |
| `2` | 参数错误 | `instance` 或 `ui` 为空指针，或 `query_ptr/query_len` 不是合法 UTF-8 |

`kite_plugin_create`：`host` 为空指针，或 `Plugin::new` 中发生 panic 时返回空指针（宿主按创建失败处理）。
`kite_plugin_destroy`：空指针安全，只做正常的实例析构；**不要在 `Drop` 中 panic**（析构不在 `catch_unwind` 保护内）。

> 构建插件时请保持默认的 `panic = "unwind"`，**不要在插件的 `[profile.release]` 里设置 `panic = "abort"`**，否则 `catch_unwind` 无法拦截 panic，返回码 `1` 的隔离保证会失效。
> 另外，`cdylib` 会静态链接自己的 `std`，所以宿主通过 `std::panic::set_hook` 安装的钩子捕获不到插件内部的 panic（会走插件自己的默认钩子输出）；这是正常现象，宿主应以 `kite_plugin_render` 的返回值（`1`）为准。

示例：`examples/hello-plugin` 在 `ctx.query()` 包含 `panic` 时故意 `panic!("hello plugin test panic")`。输入 `hello panic` 即可验证：`kite_plugin_render` 返回 `1`，宿主安全拦截并提示，而不是崩溃。

---

## 8. 构建、安装与调试

```bash
# 在 kite 仓库根目录
cargo build --release --manifest-path examples/hello-plugin/Cargo.toml
cargo build --release --manifest-path examples/legacy-extension/Cargo.toml
```

- 产物：`<target-dir>/release/kite_ext_<name>.dll`（如 `kite_ext_hello.dll`、`kite_ext_legacy_extension.dll`）。
- `<target-dir>` 默认为各自 crate 的 `target/`；若设置了 `CARGO_TARGET_DIR`，则在 `$CARGO_TARGET_DIR/release/`。
- 示例 crate 是独立 workspace（Cargo.toml 带空的 `[workspace]` 表），不会被编进启动器 workspace；构建产物不要提交到仓库。
- 如果要看插件导出了哪些符号，可用 `dumpbin /exports kite_ext_hello.dll`、`llvm-nm` 或 `objdump -p`；SDK 生成的符号见[导出符号表](#32-导出符号表)。

宿主按以下顺序发现 DLL（路径去重）：

1. 环境变量 `KITE_PLUGIN_DIR`：**设置后只扫描该目录**（覆盖其余发现逻辑，适合本地开发与自动化测试）；
2. 环境变量 `KITE_EXTENSIONS_DIR`：未设置 `KITE_PLUGIN_DIR` 时首先扫描的目录；
3. `%APPDATA%\Kite\extensions\*.dll`（或 `%KITE_DATA_DIR%\extensions\*.dll`；扩展商店/拖入安装的默认目录）；
4. `kite.exe` 同级的 `extensions\*.dll`；
5. `kite.exe` 同级的 `kite_ext_*.dll`（cargo 构建输出布局）。

放置 DLL 或设置环境变量后重启 Kite，在 **设置 → 扩展** 中查看加载状态与错误；在搜索框输入 `hello ` 进入示例插件。开发期常见错误：

| 现象 | 可能原因 |
| --- | --- |
| 加载失败，ABI 版本校验不通过 | 插件不是用当前 `kite-sdk`（ABI v1）编译的，或旧版 GPUI DLL 未替换 |
| 加载失败，CPUI 版本校验不通过 | 依赖不是 `cpui = "=0.4.2"`，或宿主与插件用了不同 CPUI 版本 |
| 提示「旧版 GPUI 协议不兼容」 | DLL 只导出了 `kite_extension_entry_v1`，需要用新 SDK 重写并重新编译 |
| 加载失败，缺少必需符号 | `crate-type` 不是 `cdylib`，或没有调用 `export_plugin!` |
| 输入关键字无反应 | `KEYWORD` 为空/含空格/大写，或与已加载插件重复；查看设置页错误 |

---

## 9. 新旧对照表

旧版扩展基于 GPUI（`kite-sdk` 0.1，`Extension` trait）；新版基于 CPUI（`kite-sdk` 0.3，Kite 插件 ABI v1，`Plugin` trait）。

| 旧版（GPUI，`kite-sdk` 0.1） | 新版（CPUI，`kite-sdk` 0.3 / ABI v1） | 说明 |
| --- | --- | --- |
| `kite_extension_entry_v1`（以及可选的 `kite_extension_input_v1` / `kite_extension_mouse_v1` / `kite_extension_caret_v1`） | `kite_plugin_abi_version` / `kite_plugin_cpui_version` / `kite_plugin_manifest` / `kite_plugin_create` / `kite_plugin_render` / `kite_plugin_destroy` | 旧版是单一入口返回 `ExtensionDescriptor`；新版是一组固定的 `kite_plugin_*` C 符号，由 `export_plugin!` 自动生成，宿主只识别这组 `kite_plugin_*` 导出符号。 |
| `ExtensionDescriptor` | `PluginManifest` + `PluginMetadata` | `PluginManifest`：`id` / `name` / `keyword` / `description` / `version`；旧版的 `author` / `icon` / `accent` 在 SDK 0.3 以 `PluginMetadata`（`AUTHOR` / `ICON` / `ACCENT` / `HOMEPAGE`）恢复；`commands` / 多命令仍取消。 |
| `KiteStr` | `FfiStr` | 都是 `(ptr, len)` UTF-8 借用串；`from_static` 用法相同，读取改用 `unsafe { ffi_str.to_string() }`。 |
| `HostHandle` / `HostCtx` | `HostApi` / `PluginCtx` | `HostApi` 是 `#[repr(C)]` 回调表（`Copy`）；`PluginCtx` 是每帧传给 `ui` 的安全封装（`query` / `copy_text` / `open_url` / `notify` / `set_query` / `close` / `hide` / `host`）。 |
| `Extension::new(cx: &mut Context<Self>, host: &ExtensionHost)` | `Plugin::new(host: &HostApi)` | 不再需要 GPUI 实体与 `Context`；插件就是一个普通 `Self` 状态值。 |
| `Extension::render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement` | `Plugin::ui(&mut self, ui: &mut Ui<'_>, ctx: &mut PluginCtx<'_>)` | 从「返回 GPUI 元素树」改为「用 CPUI 即时模式直接绘制」；每帧由宿主调用一次。 |
| `export_extension! { extension: ..., id: ..., name: ..., version: ..., author: ..., description: ..., icon: ..., accent: ..., commands: [...] }` | `export_plugin!(MyPlugin);` | 旧宏携带大量元数据参数与 `commands` 列表；新宏只需插件类型，元数据写在 `Plugin` 的关联常量里。 |
| 多命令关键字列表：`CommandDescriptor.keyword` / `keywords` / `title` / `subtitle` / `icon` / `accent`，`ExtensionDescriptor::commands` | 单个 `KEYWORD` 常量 + `Plugin::ui` 自行处理剩余查询（`ctx.query()`） | 一个 DLL 只对应**一个**关键字；旧的「一个扩展多个命令 / 别名」需拆成多个 DLL，或在 `ui()` 内按 `ctx.query()` 自行分发。 |
| `ExtensionHost::keyword()` / `ExtensionHost::args()` | `PluginCtx::query()` | 触发关键字固定为 `Plugin::KEYWORD`；`query()` 只返回关键字之后（去掉前导空格）的文本。 |
| `ExtensionHost::copy_to_clipboard(cx, text)` / `close(cx)` / `notify(cx)` | `PluginCtx::copy_text(text)` / `close()` / `notify(text)` | 新 API 不再需要 `cx: &mut App`，直接在 `ui` 里调用 `ctx`。 |
| （旧版无直接对应，需自行调用系统 Shell） | `PluginCtx::open_url(url)` | 新版由宿主打开 `http://` / `https://` / `mailto:` 链接；另有 `set_query` / `hide` / `host`。 |
| `kite_sdk::gpui` 重导出、`kite_sdk::prelude::*` | 无；改为 `use cpui::{Ui, IconName, ...}` | 新版 SDK 不再重导出 UI 框架；`cpui` 是独立依赖（`=0.4.2`）。 |
| `Extension` 是 GPUI view：`cx.listener(...)`、`cx.notify()`、定时任务、`canvas` 等；鼠标/键盘/IME 由宿主经 `kite_extension_input_v1` / `mouse_v1` / `caret_v1` 转发 | `Plugin` 是 CPUI 即时模式组件：交互由 CPUI 控件（`button().clicked()`、`text_input()`、`textarea()` 等）直接提供 | 新版不再需要事件转发符号；输入、焦点、鼠标、IME 均由 CPUI 与宿主处理。 |

### 结论

> **旧版 GPUI 扩展 DLL 无法在新版 CPUI 宿主中运行。** 新宿主只加载导出 `kite_plugin_*` 的 ABI v1 DLL；只导出 `kite_extension_entry_v1` 的旧 DLL 会得到明确的「旧版 GPUI 协议不兼容」错误（见 [`examples/legacy-extension/`](../../examples/legacy-extension/) 测试替身）。即使忽略符号差异，旧扩展的 GPUI 视图代码也无法在新宿主的 CPUI 渲染管线中绘制。**所有旧扩展都必须基于 `kite-sdk` 0.3 重写为 `Plugin` 并重新编译。**

### 迁移步骤

1. 更新 `Cargo.toml`：`kite-sdk` 换成本仓库的 0.2（或对应发布版本），添加 `cpui = "=0.4.2"`，保留 `[lib] crate-type = ["cdylib"]`；
2. 把 `Extension` 实现改为 `Plugin`：元数据移入 `ID` / `NAME` / `KEYWORD` / `DESCRIPTION` / `VERSION` 常量，`export_extension!` 换成 `export_plugin!(MyPlugin);`；
3. 把 `render(&mut self, window, cx)` 改写为 `ui(&mut self, ui, ctx)`：用 CPUI 控件重建界面；把 `cx.listener` 等事件处理改成「检查 `clicked()` / `changed()` 后直接修改 `self`」；
4. 把 `host.keyword()` / `host.args()` 换成 `ctx.query()`；旧版多个命令合并进同一个 `ui()` 按 `query` 分发（或拆成多个 DLL）；`host.copy_to_clipboard(cx, …)` / `host.close(cx)` / `host.notify(cx)` 换成 `ctx.copy_text(…)` / `ctx.close()` / `ctx.notify(…)`；
5. 重新编译、复制 DLL、重启 Kite 验证。旧 DLL 请从扩展目录中移除或替换。

---

## 10. 示例与注意事项

| 路径 | 说明 |
| --- | --- |
| [`examples/hello-plugin/`](../../examples/hello-plugin/) | `kite-ext-hello`：关键字 `hello `，演示标题、计数器、复制、打开链接、关闭扩展；输入 `hello panic` 触发受控 panic 以验证宿主隔离。**新扩展的推荐起点。** |
| [`examples/legacy-extension/`](../../examples/legacy-extension/) | `kite-ext-legacy-extension`：**测试替身**，只导出旧版 `kite_extension_entry_v1`，用于验证宿主报「旧版 GPUI 协议不兼容」。不是扩展模板。 |

注意事项：

- **仅限可信 DLL**：插件与宿主同进程，panic 可以被拦截，但段错误、越界、未定义行为会直接拖垮 Kite。
- **CPUI 版本必须精确一致**：`cpui = "=0.4.2"`，不要同时依赖两个不同版本的 CPUI（会导致 `Ui` 布局不一致）。
- **只支持 Windows 10/11 x64**；插件使用 MSVC 工具链构建。
- **持久化**：宿主不提供数据目录 API；需要保存数据的插件可自行写入 `%APPDATA%\Kite`（或 `%KITE_DATA_DIR%`）下自己的子目录，并处理读写失败。
- **线程**：`new` / `ui` 在宿主 UI 线程上调用；不要在 `ui` 里阻塞等待，也不要让后台线程在实例销毁后访问插件状态。
- **一个 DLL 一个插件**：一个 `cdylib` 只能调用一次 `export_plugin!`，对应一个 `Plugin` 实现。
- **ID 与关键字**：`ID` 稳定唯一；`KEYWORD` 小写、无空格、不与其他已加载插件重复；`ctx.query()` 是关键字之后的原文（仅去掉前导空格），适合作为输入（如 `hello <内容>`）。

---

## 11. 仓库内相关文件

| 文件 | 说明 |
| --- | --- |
| [`crates/kite-sdk/src/lib.rs`](src/lib.rs) | SDK 实现：`ABI_VERSION`、`CPUI_VERSION`、`FfiStr`、`HostApi`、`PluginCtx`、`PluginManifest`、`PluginMetadata`、`Plugin`、`__private`、`export_plugin!` |
| [`crates/kite-sdk/Cargo.toml`](Cargo.toml) | 包定义：`kite-sdk` 0.3.0，依赖 `cpui = "=0.4.2"` |
| [`examples/hello-plugin/`](../../examples/hello-plugin/) | 可构建的 CPUI 示例插件 |
| [`examples/legacy-extension/`](../../examples/legacy-extension/) | 旧版 GPUI 协议 DLL 测试替身 |
