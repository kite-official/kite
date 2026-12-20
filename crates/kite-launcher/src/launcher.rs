//! The launcher view: search field, results, extension host area and all
//! keyboard / mouse interactions.

use crate::actions;
use crate::detached::{DetachedExtension, DetachedMeta};
use crate::hitkit;
use crate::hotkey::{self, Hotkey};
use crate::icons::AppIcons;
use crate::input_element::{self, ExtensionInputElement, InputElement, SettingsSearchElement};
use crate::market;
use crate::plugins::{self, LoadedExtension};
use crate::settings::{self, AppSettings};
use crate::theme;
use crate::tray::{TrayCommand, TrayIcon};
use crate::update;
use kite_core::indexer;
use kite_core::search::{Action, Category, SearchItem};
use kite_core::settings_data;
use kite_core::usage::UsageStore;
use kite_core::{rank, uwp};
use kite_sdk::gpui::{
    Animation, AnimationExt, AnyWindowHandle, App, Bounds, ClickEvent, Context, Entity, EntityInputHandler, ExternalPaths, FileDropEvent, FocusHandle, Focusable,
    FontWeight, Image, IntoElement, Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, Point, Render, ScrollHandle, SharedString, ShapedLine, StyleRefinement, Subscription, Task, TitlebarOptions, UTF16Selection, Window, WindowBackgroundAppearance, WindowBounds, WindowControlArea, WindowKind, WindowOptions, ClipboardItem, div, img, point,
    prelude::*, px, rgb, size, svg,
};
use kite_sdk::HostView;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

// Window geometry (logical pixels). The card fills the whole window: the
// window itself is transparent only outside the rounded corners, so there is
// no opaque padding ring around it.
pub const WIN_W: f32 = 780.;
pub const WIN_H_COMPACT: f32 = 514.;
pub const WIN_H_EXT: f32 = 684.;
const MAX_RESULTS: usize = 80;
/// Minimum interval between background `Get-StartApps` lookups (the Start
/// Menu shortcut scan itself always runs, since it is a cheap directory walk).
const START_APPS_REFRESH_INTERVAL: Duration = Duration::from_secs(3);
/// Home grid cells rendered per infinite-scroll page.
const HOME_PAGE_SIZE: usize = 48;
const GRID_CELL_W: f32 = 112.;
const GRID_GAP: f32 = 8.;
/// Prompt copied from the extension store entries so users can paste it into
/// any AI agent together with their feature request.
const GUIDE_PROMPT: &str = "根据 https://kite-official.github.io/GUIDE.md 指引，开发一款 kite 插件，需求如下。\n<你的需求写这里>";

// ---------------------------------------------------------------------------
// Settings toggles
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum ToggleKind {
    Autostart,
}

// ---------------------------------------------------------------------------
// Active extension state
// ---------------------------------------------------------------------------

struct ActiveExtension {
    view: Entity<HostView>,
    /// Optional `kite_extension_input_v1` entry point exported by the DLL.
    input: Option<plugins::ExtensionInputFn>,
    /// Optional `kite_extension_caret_v1` entry point used to place the IME
    /// candidate window next to the extension's caret.
    caret: Option<plugins::ExtensionCaretFn>,
    /// Optional `kite_extension_mouse_v1` entry point. The launcher and the
    /// DLL link separate copies of gpui, so mouse events have to be forwarded
    /// and re-dispatched inside the DLL for `on_click` handlers to fire.
    mouse: Option<plugins::ExtensionMouseFn>,
    name: String,
    icon: String,
    accent: u32,
    keyword: String,
    /// The keyword or alias the user actually typed (lower-case).
    trigger: String,
}

// ---------------------------------------------------------------------------
// Result context menu (right click)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct ContextMenuState {
    index: usize,
    position: Point<kite_sdk::gpui::Pixels>,
}

#[derive(Clone, Copy)]
enum ContextAction {
    ToggleFavorite,
    Reveal,
    RunAsAdmin,
}

/// Payload carried while dragging a favorite cell on the home grid. `from` is
/// the index into `AppSettings::favorites`.
#[derive(Clone)]
struct FavoriteDrag {
    from: usize,
    title: SharedString,
    icon: SharedString,
    accent: u32,
    image: Option<Arc<Image>>,
}

/// Floating preview that follows the cursor while reordering favorites.
struct FavoriteDragPreview {
    title: SharedString,
    icon: SharedString,
    accent: u32,
    image: Option<Arc<Image>>,
}

/// Inline calculator results are ephemeral and cannot be persisted.
fn can_favorite_item(item: &SearchItem) -> bool {
    item.category != Category::Calculator
}

fn supports_context_menu(item: &SearchItem) -> bool {
    matches!(&item.action, Action::LaunchShortcut(_) | Action::Spawn { .. }) || can_favorite_item(item)
}

// ---------------------------------------------------------------------------
// GitHub extension marketplace state
// ---------------------------------------------------------------------------

/// Latest release version lookup for a repository in the marketplace.
#[derive(Clone, Debug)]
enum VersionState {
    /// Request is queued or in flight.
    Loading,
    /// Normalized version without leading `v` (e.g. `0.1.2`).
    Ready(String),
    /// No release / network or rate-limit failure; hidden until refreshed.
    Unavailable,
}

struct MarketState {
    sort: market::MarketSort,
    /// Free-text filter appended to the `topic:kite-ext` qualifier.
    query: String,
    /// A fresh search (first page) is in flight.
    loading: bool,
    /// The next page is being requested while scrolling.
    loading_more: bool,
    loaded: bool,
    error: Option<String>,
    repos: Vec<market::Repo>,
    /// Total matches reported by GitHub for the current query.
    total_count: u64,
    /// Highest page number already folded into `repos` (0 before the first page).
    page: u32,
    has_more: bool,
    /// Repository currently being downloaded/installed.
    busy_repo: Option<String>,
    /// Latest release tag per repository `full_name`, fetched lazily and
    /// cached for the session so the list/update checks stay rate-limit friendly.
    versions: HashMap<String, VersionState>,
}

impl Default for MarketState {
    fn default() -> Self {
        Self {
            sort: market::MarketSort::Stars,
            query: String::new(),
            loading: false,
            loading_more: false,
            loaded: false,
            error: None,
            repos: Vec::new(),
            total_count: 0,
            page: 0,
            has_more: false,
            busy_repo: None,
            versions: HashMap::new(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    General,
    /// 扩展管理：已安装的扩展
    Extensions,
    /// 扩展商店：GitHub `kite-ext` 主题仓库
    Market,
}

/// Which settings search box a keystroke / IME event belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SettingsField {
    /// 扩展管理（已安装扩展）搜索框
    Installed,
    /// 扩展商店搜索框
    Market,
}

// ---------------------------------------------------------------------------
// Update check state (设置 → 关于)
// ---------------------------------------------------------------------------

#[derive(Default)]
struct UpdateState {
    /// A check request is in flight.
    checking: bool,
    /// At least one check finished (successfully or not).
    checked: bool,
    /// A newer release was found.
    available: Option<update::UpdateInfo>,
    error: Option<String>,
    /// The setup executable is being downloaded.
    downloading: bool,
    /// The setup was started; the launcher is about to quit.
    installing: bool,
}

// ---------------------------------------------------------------------------
// Installed-app refresh
// ---------------------------------------------------------------------------

/// One step of a background app rescan: the Start Menu shortcut list is
/// delivered first (fast), the Store/UWP list later once PowerShell returns.
enum AppScanEvent {
    Shortcuts(Vec<SearchItem>),
    StartApps(Vec<uwp::StartApp>),
}

// ---------------------------------------------------------------------------
// Launcher entity
// ---------------------------------------------------------------------------

/// Convert a UTF-16 offset inside `text` to a UTF-8 byte offset.
fn utf16_to_byte_offset(text: &str, utf16: usize) -> usize {
    let mut count = 0usize;
    for (index, ch) in text.char_indices() {
        if count >= utf16 {
            return index;
        }
        count += ch.len_utf16();
    }
    text.len()
}

/// Measure the caret x offset of `index` inside `text` by shaping it with the
/// window's current text style (used when the cached layout is stale).
fn caret_x_for_text(
    text: &str,
    index: usize,
    font_size: kite_sdk::gpui::Pixels,
    window: &mut Window,
) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let style = window.text_style();
    let run = kite_sdk::gpui::TextRun {
        len: text.len(),
        font: style.font(),
        color: style.color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window
        .text_system()
        .shape_line(text.to_string().into(), font_size, &[run], None);
    line.x_for_index(index.min(text.len())).as_f32()
}

pub struct Launcher {
    // Declared first so a running plugin is dropped before its DLL library.
    active_extension: Option<ActiveExtension>,

    // --- Text input state (the launcher itself is the search input entity) ---
    pub(crate) focus_handle: FocusHandle,
    pub(crate) content: SharedString,
    pub(crate) placeholder: SharedString,
    pub(crate) selected_range: Range<usize>,
    pub(crate) selection_reversed: bool,
    pub(crate) marked_range: Option<Range<usize>>,
    pub(crate) is_selecting: bool,
    pub(crate) last_layout: Option<ShapedLine>,
    pub(crate) last_bounds: Option<Bounds<kite_sdk::gpui::Pixels>>,
    /// IME composition range inside `market.query` (settings → Extensions).
    pub(crate) market_marked_range: Option<Range<usize>>,
    /// Bounds of the marketplace search field, for IME candidate placement.
    pub(crate) market_last_bounds: Option<Bounds<kite_sdk::gpui::Pixels>>,
    /// Filter text of the installed-extensions search box (settings → 扩展管理).
    pub(crate) installed_query: String,
    /// IME composition range inside `installed_query`.
    pub(crate) installed_marked_range: Option<Range<usize>>,
    /// Bounds of the installed-extensions search field.
    pub(crate) installed_last_bounds: Option<Bounds<kite_sdk::gpui::Pixels>>,

    // --- Search state ---
    all_items: Vec<SearchItem>,
    app_count: usize,
    /// Start Menu `.lnk` entries from the most recent scan (Store apps are
    /// merged in when the app section of `all_items` is composed).
    app_shortcuts: Vec<SearchItem>,
    /// Store / packaged apps from the last `Get-StartApps` result.
    uwp_apps: Vec<uwp::StartApp>,
    /// A background app rescan is running.
    apps_refresh_in_flight: bool,
    /// Another rescan was requested while one was running.
    apps_refresh_pending: bool,
    /// Start of the last `Get-StartApps` lookup (throttles PowerShell spawns).
    last_start_apps_fetch: Option<Instant>,
    results: Vec<SearchItem>,
    cursor: usize,
    context_menu: Option<ContextMenuState>,
    usage: UsageStore,
    scroll_handle: ScrollHandle,
    /// Number of home-grid entries currently materialized (infinite scroll).
    home_limit: usize,
    /// Total number of home-grid entries available.
    home_total: usize,
    /// Grid columns computed on the last home render (keyboard navigation).
    grid_cols: usize,

    // --- Extensions & runtime ---
    extensions: Vec<LoadedExtension>,
    /// Modules unloaded from the active list (uninstalled / reloaded) whose
    /// libraries stay mapped for this process so views/descriptors remain
    /// valid until exit.
    retired_extensions: Vec<LoadedExtension>,
    market: MarketState,
    /// Monotonic token shared with in-flight market requests so stale results
    /// (older query / sort / page) are dropped.
    market_generation: Arc<AtomicU64>,
    update: UpdateState,
    suppressed_trigger: Option<String>,
    hotkey_error: Option<String>,
    /// True while the settings page waits for the user to press a new hotkey.
    hotkey_recording: bool,
    /// App-level keystroke interceptor installed only during hotkey recording.
    hotkey_record_sub: Option<Subscription>,
    /// Hotkey config active before recording started (restored on cancel/failure).
    hotkey_before_record: Option<String>,
    extension_errors: Vec<String>,
    hidden: bool,
    size_dirty: bool,
    refocus_requested: bool,
    bootstrapped: bool,
    start_hidden: bool,
    notice: Option<String>,
    /// Status text (e.g. "正在启动 终端") shown in an animated indicator while
    /// an asynchronous launch (external app / context-menu action) is in
    /// flight. The launcher stays visible until the job finishes, and the
    /// text doubles as the guard against duplicate launches from repeated
    /// key presses.
    launching: Option<String>,
    /// Highlight the footer's restart button because a change only takes
    /// effect after restarting the launcher.
    restart_hint: bool,

    // --- Icons, settings & tray ---
    app_icons: AppIcons,
    settings: AppSettings,
    settings_open: bool,
    /// Whether the standalone settings window is pinned above other windows.
    settings_pinned: bool,
    settings_tab: SettingsTab,
    settings_scroll: ScrollHandle,
    /// Whether keystrokes are routed to the marketplace search box.
    market_search_focused: bool,
    /// Whether keystrokes are routed to the installed-extensions search box.
    installed_search_focused: bool,
    tray_error: Option<String>,
    _tray: Option<TrayIcon>,
    _window_slot: Rc<RefCell<Option<AnyWindowHandle>>>,
    _activation_sub: Option<Subscription>,
    _hotkey_task: Task<()>,
    _tray_task: Task<()>,
    _apps_task: Option<Task<()>>,
    _update_task: Option<Task<()>>,
    /// Automated-test hook task (`KITE_TEST_DROP` in `KITE_TEST_MODE`).
    _test_drop_task: Option<Task<()>>,
}

impl Launcher {
    pub fn new(
        cx: &mut App,
        window_slot: Rc<RefCell<Option<AnyWindowHandle>>>,
        hotkey_rx: async_channel::Receiver<()>,
        hotkey_error: Option<String>,
        tray_rx: async_channel::Receiver<TrayCommand>,
        tray_icon: Option<TrayIcon>,
        tray_error: Option<String>,
        start_hidden: bool,
    ) -> Self {
        let focus_handle = cx.focus_handle();

        // 1. Settings + extensions (native GPUI DLLs). Pending file operations
        // from the previous session (uninstall / update of locked DLLs) run
        // before any extension is mapped.
        let mut settings = AppSettings::load();
        plugins::process_pending_ops(&mut settings);
        let (extensions, extension_errors) = plugins::load_extensions(&settings.disabled_extensions, &[]);
        for error in &extension_errors {
            eprintln!("[kite] 扩展加载失败: {error}");
        }

        // 2. Start Menu shortcuts + cached Store/UWP apps.
        let app_shortcuts = indexer::start_menu_shortcuts();
        let uwp_apps = uwp::load_start_apps_cache().unwrap_or_default();
        let apps = indexer::compose_apps(&app_shortcuts, &uwp_apps);
        let app_count = apps.len();

        // 3. Assemble the search index: apps, extensions, tools, settings, commands.
        let mut all_items = apps;
        for (index, extension) in extensions.iter().enumerate() {
            if extension.enabled {
                all_items.extend(extension.search_items(index));
            }
        }
        all_items.extend(settings_data::system_tools());
        all_items.extend(settings_data::settings_pages());
        all_items.extend(settings_data::builtin_commands());

        // 4. Global hotkey → UI channel.
        let slot_for_hotkey = window_slot.clone();
        let hotkey_task = cx.spawn(async move |cx| {
            while hotkey_rx.recv().await.is_ok() {
                let handle = slot_for_hotkey
                    .borrow()
                    .clone()
                    .and_then(|handle| handle.downcast::<Launcher>());
                if let Some(handle) = handle {
                    let _ = handle.update(cx, |launcher, window, cx| launcher.on_hotkey(window, cx));
                }
            }
        });

        // 4b. Tray menu / click commands.
        let slot_for_tray = window_slot.clone();
        let tray_task = cx.spawn(async move |cx| {
            while let Ok(command) = tray_rx.recv().await {
                if matches!(command, TrayCommand::Quit) {
                    cx.update(|cx| cx.quit());
                    break;
                }
                let handle = slot_for_tray
                    .borrow()
                    .clone()
                    .and_then(|handle| handle.downcast::<Launcher>());
                if let Some(handle) = handle {
                    let _ = handle.update(cx, |launcher, window, cx| {
                        launcher.on_tray_command(command, window, cx);
                    });
                }
            }
        });

        // 5. Fresh app scan in the background: programs installed while Kite
        // was not running (or whose Store apps were not in the cached list)
        // show up without needing a restart. The same rescan runs whenever
        // the launcher is summoned.
        let slot_for_apps = window_slot.clone();
        let apps_task = cx.spawn(async move |cx| {
            for _ in 0..30 {
                let handle = slot_for_apps
                    .borrow()
                    .clone()
                    .and_then(|handle| handle.downcast::<Launcher>());
                if let Some(handle) = handle {
                    if handle
                        .update(cx, |launcher, _window, cx| launcher.refresh_installed_apps(cx))
                        .is_ok()
                    {
                        break;
                    }
                }
                cx.background_executor().timer(Duration::from_millis(100)).await;
            }
        });

        // 6. Silent update check against the GitHub releases of kite-official/kite
        // (skipped for automated test runs so they never touch the network).
        let update_task = if std::env::var_os("KITE_TEST_MODE").is_some() {
            None
        } else {
            let slot_for_update = window_slot.clone();
            let (tx, rx) = async_channel::unbounded::<Result<update::CheckOutcome, String>>();
            std::thread::spawn(move || {
                let _ = tx.send_blocking(update::check());
            });
            Some(cx.spawn(async move |cx| {
                let Ok(result) = rx.recv().await else {
                    return;
                };
                for _ in 0..30 {
                    let handle = slot_for_update
                        .borrow()
                        .clone()
                        .and_then(|handle| handle.downcast::<Launcher>());
                    if let Some(handle) = handle {
                        let result = result.clone();
                        if handle
                            .update(cx, |launcher, _window, cx| {
                                launcher.apply_update_check(result, cx)
                            })
                            .is_ok()
                        {
                            break;
                        }
                    }
                    cx.background_executor().timer(Duration::from_millis(150)).await;
                }
            }))
        };

        let slot_for_test_drop = window_slot.clone();
        let mut launcher = Self {
            active_extension: None,
            focus_handle,
            content: "".into(),
            placeholder: "搜索应用、设置，或输入关键字…".into(),            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            is_selecting: false,
            last_layout: None,
            last_bounds: None,
            market_marked_range: None,
            market_last_bounds: None,
            installed_query: String::new(),
            installed_marked_range: None,
            installed_last_bounds: None,
            all_items,
            app_count,
            app_shortcuts,
            uwp_apps,
            apps_refresh_in_flight: false,
            apps_refresh_pending: false,
            last_start_apps_fetch: None,
            results: Vec::new(),
            cursor: 0,
            context_menu: None,
            usage: UsageStore::load(),
            scroll_handle: ScrollHandle::new(),
            home_limit: HOME_PAGE_SIZE,
            home_total: 0,
            grid_cols: 6,
            extensions,
            retired_extensions: Vec::new(),
            market: MarketState::default(),
            market_generation: Arc::new(AtomicU64::new(0)),
            update: UpdateState::default(),
            suppressed_trigger: None,
            hotkey_error,
            hotkey_recording: false,
            hotkey_record_sub: None,
            hotkey_before_record: None,
            extension_errors,
            hidden: start_hidden,
            size_dirty: false,
            refocus_requested: false,
            bootstrapped: false,
            start_hidden,
            notice: None,
            launching: None,
            restart_hint: false,
            app_icons: AppIcons::new(),
            settings,
            settings_open: false,
            settings_pinned: false,
            settings_tab: SettingsTab::General,
            settings_scroll: ScrollHandle::new(),
            market_search_focused: false,
            installed_search_focused: false,
            tray_error,
            _tray: tray_icon,
            _window_slot: window_slot,
            _activation_sub: None,
            _hotkey_task: hotkey_task,
            _tray_task: tray_task,
            _apps_task: Some(apps_task),
            _update_task: update_task,
            _test_drop_task: None,
        };
        launcher.recompute();

        // Automated test hook: `KITE_TEST_DROP` holds one or more file paths
        // (separated by `;`). Under `KITE_TEST_MODE` the launcher injects a
        // synthetic platform file-drop sequence through the regular GPUI
        // dispatch path, so local extension drops can be exercised on an
        // isolated desktop where OLE drag & drop cannot be driven by a mouse.
        // `KITE_TEST_OPEN_SETTINGS` opens the standalone settings window first
        // so a drop onto the settings page can be exercised as well.
        if std::env::var_os("KITE_TEST_MODE").is_some() {
            if let Some(value) = std::env::var_os("KITE_TEST_DROP") {
                let paths: Vec<std::path::PathBuf> = std::env::split_paths(&value).collect();
                let open_settings_first = std::env::var_os("KITE_TEST_OPEN_SETTINGS").is_some();
                if !paths.is_empty() {
                    let slot = slot_for_test_drop.clone();
                    let task = cx.spawn(async move |cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(900))
                            .await;
                        let position = point(px(320.), px(200.));
                        let mut entered = false;
                        for _ in 0..30 {
                            let handle = slot.borrow().clone();
                            if let Some(handle) = handle {
                                let paths = paths.clone();
                                if cx.update(|cx| {
                                    cx.update_window(handle, |root, window, cx| {
                                        if open_settings_first {
                                            if let Ok(view) = root.downcast::<Launcher>() {
                                                view.update(cx, |launcher, cx| {
                                                    launcher.open_settings(window, cx);
                                                });
                                            }
                                        }
                                        let paths = ExternalPaths(paths.into_iter().collect());
                                        window.dispatch_event(
                                            PlatformInput::FileDrop(FileDropEvent::Entered {
                                                position,
                                                paths,
                                            }),
                                            cx,
                                        );
                                        window.dispatch_event(
                                            PlatformInput::FileDrop(FileDropEvent::Pending {
                                                position,
                                            }),
                                            cx,
                                        );
                                    })
                                    .is_ok()
                                }) {
                                    entered = true;
                                    break;
                                }
                            }
                            cx.background_executor()
                                .timer(Duration::from_millis(100))
                                .await;
                        }
                        if !entered {
                            return;
                        }
                        cx.background_executor()
                            .timer(Duration::from_millis(2000))
                            .await;
                        for _ in 0..30 {
                            let handle = slot.borrow().clone();
                            if let Some(handle) = handle {
                                if cx.update(|cx| {
                                    cx.update_window(handle, |_root, window, cx| {
                                        window.dispatch_event(
                                            PlatformInput::FileDrop(FileDropEvent::Submit {
                                                position,
                                            }),
                                            cx,
                                        );
                                    })
                                    .is_ok()
                                }) {
                                    break;
                                }
                            }
                            cx.background_executor()
                                .timer(Duration::from_millis(100))
                                .await;
                        }
                    });
                    launcher._test_drop_task = Some(task);
                }
            }
        }
        launcher
    }

    // -----------------------------------------------------------------------
    // Index / search maintenance
    // -----------------------------------------------------------------------

    fn recompute(&mut self) {
        let query = self.content.trim().to_string();

        if query.is_empty() {
            self.home_limit = HOME_PAGE_SIZE;
            self.reload_home();
            self.scroll_handle.scroll_to_item(0);
            return;
        }

        self.home_total = 0;
        let mut candidates: Vec<SearchItem> = Vec::new();
        // Inline calculator result first.
        if let Some(value) = kite_core::calc::evaluate(&query) {
            candidates.push(SearchItem::new(
                "calc:inline",
                format!("= {}", value),
                format!("{}  ·  回车复制结果", query),
                Category::Calculator,
                "=",
                theme::ACCENT_CYAN,
                Action::CopyText(value.clone()),
                &[],
                &[],
            ));
        }
        candidates.extend(
            rank(&self.all_items, &query, &self.usage)
                .into_iter()
                .map(|index| self.all_items[index].clone()),
        );
        candidates.truncate(MAX_RESULTS);
        self.results = candidates;
        if self.cursor >= self.results.len() {
            self.cursor = self.results.len().saturating_sub(1);
        }
        self.scroll_handle.scroll_to_item(0);
    }

    /// Rebuild the home grid from favorites and usage stats while keeping the
    /// scroll position (used by favorite toggles and infinite-scroll paging).
    fn reload_home(&mut self) {
        let ordered = kite_core::home::home_items(&self.all_items, &self.settings.favorites, &self.usage);
        self.home_total = ordered.len();
        self.results = ordered.into_iter().take(self.home_limit).collect();
        if self.cursor >= self.results.len() {
            self.cursor = self.results.len().saturating_sub(1);
        }
    }

    fn load_more_home(&mut self) {
        if self.results.len() >= self.home_total {
            return;
        }
        self.home_limit = self.home_limit.saturating_add(HOME_PAGE_SIZE);
        self.reload_home();
    }

    fn is_home_mode(&self) -> bool {
        self.active_extension.is_none() && !self.settings_open && self.content.trim().is_empty()
    }

    /// Re-scan installed programs (Start Menu shortcuts and, throttled, Store
    /// apps) on a background thread and fold the result into the search
    /// index. Called on startup and every time the launcher is summoned, so
    /// software installed while Kite is running appears without a restart.
    fn refresh_installed_apps(&mut self, cx: &mut Context<Self>) {
        if self.apps_refresh_in_flight {
            // Coalesce bursts of requests (repeated hotkey toggles) into one
            // trailing rescan once the running one finishes.
            self.apps_refresh_pending = true;
            return;
        }
        self.apps_refresh_in_flight = true;
        let fetch_start_apps = self
            .last_start_apps_fetch
            .is_none_or(|at| at.elapsed() >= START_APPS_REFRESH_INTERVAL);
        if fetch_start_apps {
            self.last_start_apps_fetch = Some(Instant::now());
        }
        let (tx, rx) = async_channel::unbounded::<AppScanEvent>();
        std::thread::spawn(move || {
            let shortcuts = indexer::start_menu_shortcuts();
            if tx
                .send_blocking(AppScanEvent::Shortcuts(shortcuts))
                .is_err()
            {
                return;
            }
            if !fetch_start_apps {
                return;
            }
            let apps = uwp::fetch_start_apps();
            if !apps.is_empty() {
                uwp::save_start_apps_cache(&apps);
                let _ = tx.send_blocking(AppScanEvent::StartApps(apps));
            }
        });
        cx.spawn(async move |this, cx| {
            while let Ok(event) = rx.recv().await {
                let _ = this.update(cx, |launcher, cx| {
                    match event {
                        AppScanEvent::Shortcuts(items) => launcher.app_shortcuts = items,
                        AppScanEvent::StartApps(apps) => launcher.uwp_apps = apps,
                    }
                    launcher.apply_app_list(cx);
                });
            }
            let _ = this.update(cx, |launcher, cx| {
                launcher.apps_refresh_in_flight = false;
                if std::mem::take(&mut launcher.apps_refresh_pending) {
                    launcher.refresh_installed_apps(cx);
                }
            });
        })
        .detach();
    }

    /// Recompose the app section of `all_items` from the latest shortcut and
    /// Store app lists, keeping every non-app entry (extensions, tools,
    /// settings, commands) untouched.
    fn apply_app_list(&mut self, cx: &mut Context<Self>) {
        let apps = indexer::compose_apps(&self.app_shortcuts, &self.uwp_apps);
        if self.all_items.get(..self.app_count) == Some(apps.as_slice()) {
            return;
        }
        let selected_id = if self.content.trim().is_empty() {
            None
        } else {
            self.results.get(self.cursor).map(|item| item.id.clone())
        };
        let app_count = apps.len();
        let others = self.all_items.split_off(self.app_count);
        self.all_items = apps;
        self.all_items.extend(others);
        self.app_count = app_count;
        self.recompute();
        if let Some(id) = selected_id {
            if let Some(index) = self.results.iter().position(|item| item.id == id) {
                self.cursor = index;
            }
        }
        cx.notify();
    }

    #[allow(dead_code)]
    fn match_trigger(&self, query_lower: &str) -> Option<(usize, usize, String)> {
        for (ext_index, extension) in self.extensions.iter().enumerate() {
            for (command_index, command) in extension.commands.iter().enumerate() {
                if command.keyword.to_lowercase() == query_lower {
                    return Some((ext_index, command_index, query_lower.to_string()));
                }
                if let Some(term) = command.keywords.iter().find(|term| term.as_str() == query_lower) {
                    return Some((ext_index, command_index, term.clone()));
                }
            }
        }
        None
    }

    // -----------------------------------------------------------------------
    // Extension management (enable / disable / uninstall / install)
    // -----------------------------------------------------------------------

    /// Rebuild the search index after extensions changed (apps are kept as-is).
    fn rebuild_index(&mut self) {
        let mut all_items: Vec<SearchItem> = self.all_items[..self.app_count].to_vec();
        for (index, extension) in self.extensions.iter().enumerate() {
            if extension.enabled {
                all_items.extend(extension.search_items(index));
            }
        }
        all_items.extend(settings_data::system_tools());
        all_items.extend(settings_data::settings_pages());
        all_items.extend(settings_data::builtin_commands());
        self.all_items = all_items;
        self.recompute();
    }

    /// Re-scan extension folders and reload all active extensions. Previously
    /// loaded modules are retired instead of unloaded so descriptors already
    /// handed to views remain valid for the rest of the process lifetime.
    fn reload_extensions(&mut self, cx: &mut Context<Self>) {
        self.close_extension_state(false);
        let old = std::mem::take(&mut self.extensions);
        self.retired_extensions.extend(old);
        let skip: Vec<std::path::PathBuf> = self
            .settings
            .pending_delete
            .iter()
            .map(std::path::PathBuf::from)
            .collect();
        let (extensions, errors) = plugins::load_extensions(&self.settings.disabled_extensions, &skip);
        for error in &errors {
            eprintln!("[kite] 扩展加载失败: {error}");
        }
        self.extensions = extensions;
        self.extension_errors = errors;
        self.rebuild_index();
        cx.notify();
    }

    fn toggle_extension(&mut self, extension_id: String, cx: &mut Context<Self>) {
        let Some(extension) = self
            .extensions
            .iter_mut()
            .find(|item| item.descriptor.id() == extension_id)
        else {
            return;
        };
        let name = extension.descriptor.name().to_string();
        extension.enabled = !extension.enabled;
        let enabled = extension.enabled;
        if enabled {
            self.settings.disabled_extensions.retain(|id| id != &extension_id);
        } else if !self.settings.disabled_extensions.contains(&extension_id) {
            self.settings.disabled_extensions.push(extension_id);
        }
        self.settings.save();
        self.rebuild_index();
        self.restart_hint = true;
        self.notice = Some(if enabled {
            format!("已启用 {name}，重启 Kite 后生效")
        } else {
            format!("已禁用 {name}，重启 Kite 后生效")
        });
        cx.notify();
    }

    fn uninstall_extension(&mut self, extension_id: String, cx: &mut Context<Self>) {
        let Some(position) = self
            .extensions
            .iter()
            .position(|item| item.descriptor.id() == extension_id)
        else {
            return;
        };
        let extension = self.extensions.remove(position);
        let name = extension.descriptor.name().to_string();
        let path = extension.path.clone();
        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("")
            .to_string();
        // Keep the library mapped until exit so any view still referencing the
        // descriptor cannot crash on a freed DLL.
        self.retired_extensions.push(extension);

        self.settings.disabled_extensions.retain(|id| id != &extension_id);
        self.settings
            .extension_sources
            .retain(|source| !source.file.eq_ignore_ascii_case(&file_name));
        let removed_now = match std::fs::remove_file(&path) {
            Ok(()) => true,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
            Err(_) => false,
        };
        let path_text = path.to_string_lossy().to_string();
        if !removed_now && !self.settings.pending_delete.contains(&path_text) {
            self.settings.pending_delete.push(path_text.clone());
        }
        // Drop any staged update targeting the file we just uninstalled.
        self.settings.pending_replace.retain(|item| {
            if item.to.eq_ignore_ascii_case(&path_text) {
                let _ = std::fs::remove_file(&item.from);
                false
            } else {
                true
            }
        });
        self.settings.save();
        self.reload_extensions(cx);
        if removed_now {
            self.notice = Some(format!("已卸载 {name}"));
        } else {
            self.restart_hint = true;
            self.notice = Some(format!("已卸载 {name}，重启 Kite 后清理残留文件"));
        }
        cx.notify();
    }

    fn finish_install(&mut self, outcome: market::InstallOutcome, cx: &mut Context<Self>) {
        let deferred_count = outcome.deferred.len();
        for (from, to) in &outcome.deferred {
            if !self.settings.pending_replace.iter().any(|item| item.from == *from) {
                self.settings.pending_replace.push(settings::PendingReplace {
                    from: from.clone(),
                    to: to.clone(),
                });
            }
        }
        // Remember which repo provided each installed DLL so 扩展管理 can
        // compare the local version against the latest release.
        let mut touched_files: Vec<String> = outcome.installed_files.clone();
        for (_, to) in &outcome.deferred {
            if let Some(name) = std::path::Path::new(to).file_name().and_then(|name| name.to_str()) {
                if !touched_files
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(name))
                {
                    touched_files.push(name.to_string());
                }
            }
        }
        let mut sources_changed = false;
        for file in &touched_files {
            if let Some(source) = self
                .settings
                .extension_sources
                .iter_mut()
                .find(|source| source.file.eq_ignore_ascii_case(file))
            {
                if source.repo != outcome.repo || source.tag != outcome.tag {
                    source.repo = outcome.repo.clone();
                    source.tag = outcome.tag.clone();
                    sources_changed = true;
                }
            } else {
                self.settings.extension_sources.push(settings::ExtensionSource {
                    file: file.clone(),
                    repo: outcome.repo.clone(),
                    tag: outcome.tag.clone(),
                });
                sources_changed = true;
            }
        }
        if deferred_count > 0 || sources_changed {
            self.settings.save();
        }
        let version = update::normalize_version(&outcome.tag);
        if !version.is_empty() {
            self.market
                .versions
                .insert(outcome.repo.clone(), VersionState::Ready(version));
        }
        self.reload_extensions(cx);
        // Re-installing an extension that was previously disabled should make
        // it available again.
        let mut enabled_any = false;
        for extension in self.extensions.iter_mut() {
            let file_name = extension
                .path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            let installed = outcome
                .installed_files
                .iter()
                .any(|file| file.eq_ignore_ascii_case(file_name));
            if installed && !extension.enabled {
                extension.enabled = true;
                let id = extension.descriptor.id().to_string();
                self.settings.disabled_extensions.retain(|item| item != &id);
                enabled_any = true;
            }
        }
        if enabled_any {
            self.settings.save();
            self.rebuild_index();
        }
        if deferred_count > 0 {
            self.restart_hint = true;
        }
        let is_local = outcome.repo.is_empty();
        let (display_name, version_label) = if is_local {
            // Local installs have no repository; use the loaded extension's
            // own name/version for the toast.
            let loaded = self.extensions.iter().find_map(|extension| {
                let file_name = extension
                    .path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("");
                touched_files
                    .iter()
                    .any(|file| file.eq_ignore_ascii_case(file_name))
                    .then(|| {
                        let name = extension.descriptor.name().to_string();
                        let version = extension.descriptor.version().to_string();
                        if version.is_empty() {
                            name
                        } else {
                            format!("{name} {version}")
                        }
                    })
            });
            let fallback = touched_files
                .first()
                .cloned()
                .unwrap_or_else(|| "扩展".to_string());
            (loaded.unwrap_or(fallback), String::new())
        } else {
            (
                outcome
                    .repo
                    .rsplit('/')
                    .next()
                    .unwrap_or(&outcome.repo)
                    .to_string(),
                outcome.tag.clone(),
            )
        };
        let label = if version_label.is_empty() {
            display_name
        } else {
            format!("{display_name} {version_label}")
        };
        self.notice = Some(if outcome.installed_files.is_empty() && deferred_count > 0 {
            format!("已安装 {label}，重启 Kite 后替换旧版本")
        } else if deferred_count > 0 {
            format!("已安装 {label}，部分文件需重启 Kite 后生效")
        } else {
            format!("已安装 {label}")
        });
        cx.notify();
    }

    /// Install extension archives / DLLs dropped onto the window from Explorer.
    fn install_local_paths(&mut self, paths: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let total = paths.len();
        self.notice = Some("正在安装扩展…".to_string());
        cx.notify();
        let (tx, rx) = async_channel::unbounded();
        std::thread::spawn(move || {
            let results = paths
                .into_iter()
                .map(|path| {
                    let result = market::install_local_file(&path);
                    (path, result)
                })
                .collect::<Vec<_>>();
            let _ = tx.send_blocking(results);
        });
        cx.spawn(async move |this, cx| {
            let Ok(results) = rx.recv().await else {
                return;
            };
            let _ = this.update(cx, |launcher, cx| {
                let mut installed = 0usize;
                let mut errors: Vec<String> = Vec::new();
                for (path, result) in results {
                    match result {
                        Ok(outcome) => {
                            launcher.finish_install(outcome, cx);
                            installed += 1;
                        }
                        Err(error) => {
                            let message = if total > 1 {
                                let name = path
                                    .file_name()
                                    .and_then(|name| name.to_str())
                                    .map(str::to_string)
                                    .unwrap_or_else(|| path.to_string_lossy().to_string());
                                format!("{name}：{error}")
                            } else {
                                error
                            };
                            errors.push(message);
                        }
                    }
                }
                if !errors.is_empty() {
                    let joined = errors.join("；");
                    if installed == 0 {
                        launcher.notice = Some(format!("安装失败：{joined}"));
                    } else if let Some(notice) = launcher.notice.clone() {
                        launcher.notice = Some(format!("{notice}（{joined}）"));
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn install_repo(&mut self, repo_full_name: String, cx: &mut Context<Self>) {
        if self.market.busy_repo.is_some() {
            return;
        }
        self.market.busy_repo = Some(repo_full_name.clone());
        self.notice = Some(format!("正在下载 {repo_full_name}…"));
        cx.notify();
        let (tx, rx) = async_channel::unbounded();
        let repo = repo_full_name;
        std::thread::spawn(move || {
            let result = market::install_from_release(&repo);
            let _ = tx.send_blocking(result);
        });
        cx.spawn(async move |this, cx| {
            let Ok(result) = rx.recv().await else {
                return;
            };
            let _ = this.update(cx, |launcher, cx| {
                launcher.market.busy_repo = None;
                match result {
                    Ok(outcome) => launcher.finish_install(outcome, cx),
                    Err(error) => {
                        launcher.notice = Some(format!("安装失败：{error}"));
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// Start a fresh marketplace search (page 1) for the current query + sort.
    /// A non-zero `debounce_ms` waits before hitting the network so fast typing
    /// does not burn through GitHub's unauthenticated search rate limit.
    fn start_market_search(&mut self, cx: &mut Context<Self>, debounce_ms: u64) {
        let generation = self.market_generation.fetch_add(1, Ordering::SeqCst) + 1;
        let generation_arc = self.market_generation.clone();
        let sort = self.market.sort;
        let query = self.market.query.clone();
        self.market.loading = true;
        self.market.loading_more = false;
        self.market.error = None;
        self.market.loaded = false;
        self.market.page = 0;
        self.market.has_more = false;
        self.market.total_count = 0;
        self.market.repos.clear();
        cx.notify();
        cx.spawn(async move |this, cx| {
            if debounce_ms > 0 {
                cx.background_executor()
                    .timer(Duration::from_millis(debounce_ms))
                    .await;
                // Superseded by newer keystrokes: skip the network call entirely.
                if generation_arc.load(Ordering::SeqCst) != generation {
                    return;
                }
            }
            let (tx, rx) = async_channel::unbounded();
            std::thread::spawn(move || {
                let result = market::search_repositories(sort, &query, 1);
                let _ = tx.send_blocking(result);
            });
            let Ok(result) = rx.recv().await else {
                return;
            };
            let _ = this.update(cx, |launcher, cx| {
                if launcher.market_generation.load(Ordering::SeqCst) != generation {
                    return;
                }
                launcher.market.loading = false;
                match result {
                    Ok(page) => {
                        launcher.market.repos = page.repos;
                        launcher.market.total_count = page.total_count;
                        launcher.market.page = 1;
                        launcher.market.has_more = page.has_more;
                        launcher.market.loaded = true;
                        launcher.adopt_market_sources();
                        launcher.ensure_market_versions(cx);
                    }
                    Err(error) => {
                        launcher.market.error = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn refresh_market(&mut self, cx: &mut Context<Self>) {
        // Allow previously failed/unavailable version lookups to retry.
        self.market
            .versions
            .retain(|_, state| matches!(state, VersionState::Ready(_)));
        self.start_market_search(cx, 0);
    }

    // -----------------------------------------------------------------------
    // Settings search boxes (扩展管理 / 扩展商店)
    // -----------------------------------------------------------------------

    /// The search box that currently receives keystrokes, if any.
    fn active_settings_field(&self) -> Option<SettingsField> {
        if !self.settings_open {
            return None;
        }
        match self.settings_tab {
            SettingsTab::Extensions if self.installed_search_focused => Some(SettingsField::Installed),
            SettingsTab::Market if self.market_search_focused => Some(SettingsField::Market),
            _ => None,
        }
    }

    pub(crate) fn settings_query(&self, field: SettingsField) -> &str {
        match field {
            SettingsField::Market => &self.market.query,
            SettingsField::Installed => &self.installed_query,
        }
    }

    pub(crate) fn settings_search_focused(&self, field: SettingsField) -> bool {
        match field {
            SettingsField::Market => self.market_search_focused,
            SettingsField::Installed => self.installed_search_focused,
        }
    }

    pub(crate) fn focus_settings_search(&mut self, field: SettingsField, cx: &mut Context<Self>) {
        let (market, installed) = match field {
            SettingsField::Market => (true, false),
            SettingsField::Installed => (false, true),
        };
        if self.market_search_focused == market && self.installed_search_focused == installed {
            return;
        }
        self.market_search_focused = market;
        self.installed_search_focused = installed;
        cx.notify();
    }

    pub(crate) fn set_settings_search_bounds(
        &mut self,
        field: SettingsField,
        bounds: Bounds<kite_sdk::gpui::Pixels>,
    ) {
        match field {
            SettingsField::Market => self.market_last_bounds = Some(bounds),
            SettingsField::Installed => self.installed_last_bounds = Some(bounds),
        }
    }

    fn settings_marked_range(&self, field: SettingsField) -> Option<Range<usize>> {
        match field {
            SettingsField::Market => self.market_marked_range.clone(),
            SettingsField::Installed => self.installed_marked_range.clone(),
        }
    }

    fn take_settings_marked_range(&mut self, field: SettingsField) -> Option<Range<usize>> {
        match field {
            SettingsField::Market => self.market_marked_range.take(),
            SettingsField::Installed => self.installed_marked_range.take(),
        }
    }

    fn set_settings_marked_range(&mut self, field: SettingsField, range: Option<Range<usize>>) {
        match field {
            SettingsField::Market => self.market_marked_range = range,
            SettingsField::Installed => self.installed_marked_range = range,
        }
    }

    /// Type into a settings search box. `mark` is true for IME preedit
    /// updates, which replace the previous composition range instead of being
    /// appended (otherwise every pinyin update would be duplicated).
    fn replace_settings_query(
        &mut self,
        field: SettingsField,
        new_text: &str,
        mark: bool,
        cx: &mut Context<Self>,
    ) {
        let sanitized = new_text.replace(['\n', '\r', '\t'], " ");
        let current = self.settings_query(field).to_string();
        let (mut start, mut end) = match self.settings_marked_range(field) {
            Some(range) => (range.start.min(current.len()), range.end.min(current.len())),
            None => (current.len(), current.len()),
        };
        while start > 0 && !current.is_char_boundary(start) {
            start -= 1;
        }
        while end > start && !current.is_char_boundary(end) {
            end -= 1;
        }
        end = end.max(start);
        let mut query = String::with_capacity(current.len() + sanitized.len());
        query.push_str(&current[..start]);
        query.push_str(&sanitized);
        query.push_str(&current[end..]);
        if query.chars().count() > 60 {
            query = query.chars().take(60).collect();
        }
        self.set_settings_marked_range(
            field,
            if mark && !sanitized.is_empty() {
                Some(start..start + sanitized.len())
            } else {
                None
            },
        );
        self.set_settings_query(field, query, cx);
    }

    fn set_settings_query(&mut self, field: SettingsField, query: String, cx: &mut Context<Self>) {
        match field {
            SettingsField::Market => {
                if self.market.query == query {
                    return;
                }
                self.market.query = query;
                self.settings_scroll.scroll_to_item(0);
                self.start_market_search(cx, 420);
            }
            SettingsField::Installed => {
                if self.installed_query == query {
                    return;
                }
                self.installed_query = query;
                self.settings_scroll.scroll_to_item(0);
                cx.notify();
            }
        }
    }

    fn set_market_sort(&mut self, sort: market::MarketSort, cx: &mut Context<Self>) {
        if self.market.sort == sort && self.market.loaded && !self.market.loading {
            return;
        }
        self.market.sort = sort;
        self.settings_scroll.scroll_to_item(0);
        self.start_market_search(cx, 0);
    }

    /// Request the next page of results (infinite scroll).
    fn load_more_market(&mut self, cx: &mut Context<Self>) {
        if self.market.loading
            || self.market.loading_more
            || !self.market.has_more
            || self.market.page == 0
        {
            return;
        }
        let generation = self.market_generation.load(Ordering::SeqCst);
        let sort = self.market.sort;
        let query = self.market.query.clone();
        let next_page = self.market.page + 1;
        self.market.loading_more = true;
        self.market.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (tx, rx) = async_channel::unbounded();
            std::thread::spawn(move || {
                let result = market::search_repositories(sort, &query, next_page);
                let _ = tx.send_blocking(result);
            });
            let Ok(result) = rx.recv().await else {
                return;
            };
            let _ = this.update(cx, |launcher, cx| {
                if launcher.market_generation.load(Ordering::SeqCst) != generation {
                    return;
                }
                launcher.market.loading_more = false;
                match result {
                    Ok(page) => {
                        for repo in page.repos {
                            let duplicate = launcher
                                .market
                                .repos
                                .iter()
                                .any(|existing| existing.full_name.eq_ignore_ascii_case(&repo.full_name));
                            if !duplicate {
                                launcher.market.repos.push(repo);
                            }
                        }
                        launcher.market.page = next_page;
                        launcher.market.total_count = page.total_count;
                        launcher.market.has_more = page.has_more;
                        launcher.adopt_market_sources();
                        launcher.ensure_market_versions(cx);
                    }
                    Err(error) => {
                        launcher.market.error = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn set_settings_tab(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        if self.settings_tab == tab {
            return;
        }
        if self.hotkey_recording {
            self.cancel_hotkey_record();
            self.notice = None;
        }
        self.settings_tab = tab;
        self.settings_scroll.scroll_to_item(0);
        self.installed_search_focused = tab == SettingsTab::Extensions;
        self.market_search_focused = tab == SettingsTab::Market;
        if tab == SettingsTab::Market && !self.market.loaded && !self.market.loading {
            self.refresh_market(cx);
        }
        if matches!(tab, SettingsTab::Extensions | SettingsTab::Market) {
            self.ensure_market_versions(cx);
        }
        cx.notify();
    }

    // -----------------------------------------------------------------------
    // Extension versions & fast restart
    // -----------------------------------------------------------------------

    fn restart_launcher(&mut self, cx: &mut Context<Self>) {
        match crate::relaunch() {
            Ok(()) => cx.quit(),
            Err(error) => {
                self.restart_hint = true;
                self.notice = Some(format!("重启失败：{error}"));
                cx.notify();
            }
        }
    }

    fn latest_version_for_repo(&self, repo: &str) -> Option<String> {
        match self.market.versions.get(repo) {
            Some(VersionState::Ready(version)) => Some(version.clone()),
            _ => None,
        }
    }

    fn installed_version_for_file(&self, file_name: &str) -> Option<String> {
        self.extensions.iter().find_map(|extension| {
            let matches = extension
                .path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.eq_ignore_ascii_case(file_name));
            matches.then(|| extension.descriptor.version().to_string())
        })
    }

    fn file_pending_replace(&self, file_name: &str) -> bool {
        self.settings.pending_replace.iter().any(|item| {
            std::path::Path::new(&item.to)
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.eq_ignore_ascii_case(file_name))
        })
    }

    fn source_repo_for_file(&self, file_name: &str) -> Option<String> {
        if let Some(source) = self
            .settings
            .extension_sources
            .iter()
            .find(|source| source.file.eq_ignore_ascii_case(file_name))
        {
            // Locally installed extensions have no GitHub repository.
            if source.repo.is_empty() {
                return None;
            }
            return Some(source.repo.clone());
        }
        self.market
            .repos
            .iter()
            .find(|repo| market::expected_dll_name(repo).eq_ignore_ascii_case(file_name))
            .map(|repo| repo.full_name.clone())
    }

    /// Match freshly loaded marketplace repos against user-installed DLLs
    /// that predate the source bookkeeping, so they can be checked for updates.
    fn adopt_market_sources(&mut self) {
        let mut changed = false;
        for repo in &self.market.repos {
            let expected = market::expected_dll_name(repo);
            let installed = self.extensions.iter().any(|extension| {
                extension.user_installed
                    && extension
                        .path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.eq_ignore_ascii_case(&expected))
            });
            if !installed {
                continue;
            }
            let known = self
                .settings
                .extension_sources
                .iter()
                .any(|source| source.file.eq_ignore_ascii_case(&expected));
            if !known {
                self.settings
                    .extension_sources
                    .push(settings::ExtensionSource {
                        file: expected,
                        repo: repo.full_name.clone(),
                        tag: String::new(),
                    });
                changed = true;
            }
        }
        if changed {
            self.settings.save();
        }
    }

    /// Fetch latest release tags for repos shown in the marketplace and for
    /// installed extensions with a known source. Results are cached per repo.
    fn ensure_market_versions(&mut self, cx: &mut Context<Self>) {
        let mut pending: Vec<String> = Vec::new();
        let consider = |name: &str, versions: &HashMap<String, VersionState>, pending: &mut Vec<String>| {
            if !name.is_empty()
                && !versions.contains_key(name)
                && !pending
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(name))
            {
                pending.push(name.to_string());
            }
        };
        for repo in &self.market.repos {
            consider(&repo.full_name, &self.market.versions, &mut pending);
        }
        for source in &self.settings.extension_sources {
            consider(&source.repo, &self.market.versions, &mut pending);
        }
        for extension in &self.extensions {
            if !extension.user_installed {
                continue;
            }
            let Some(file_name) = extension.path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if let Some(repo) = self.source_repo_for_file(file_name) {
                consider(&repo, &self.market.versions, &mut pending);
            }
        }
        if pending.is_empty() {
            return;
        }
        for name in &pending {
            self.market
                .versions
                .insert(name.clone(), VersionState::Loading);
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (tx, rx) = async_channel::unbounded::<(String, Result<String, String>)>();
            std::thread::spawn(move || {
                let mut stop = false;
                for name in pending {
                    if stop {
                        let _ = tx.send_blocking((name, Err("rate limited".into())));
                        continue;
                    }
                    let result = market::latest_tag(&name);
                    let limited = result
                        .as_ref()
                        .err()
                        .is_some_and(|error| error.contains("频繁") || error.contains("受限"));
                    let _ = tx.send_blocking((name, result));
                    if limited {
                        stop = true;
                    }
                }
            });
            while let Ok((name, result)) = rx.recv().await {
                let _ = this.update(cx, |launcher, cx| {
                    let state = match result {
                        Ok(tag) => {
                            let version = update::normalize_version(&tag);
                            if version.is_empty() {
                                VersionState::Unavailable
                            } else {
                                VersionState::Ready(version)
                            }
                        }
                        Err(_) => VersionState::Unavailable,
                    };
                    launcher.market.versions.insert(name, state);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    // -----------------------------------------------------------------------
    // Extension lifecycle
    // -----------------------------------------------------------------------

    fn close_extension_state(&mut self, suppress: bool) {
        if let Some(active) = self.active_extension.take() {
            if suppress {
                self.suppressed_trigger = Some(self.content.trim().to_lowercase());
            }
            self.size_dirty = true;
            drop(active);
        }
    }

    fn open_extension(
        &mut self,
        ext_index: usize,
        command_index: usize,
        trigger: String,
        args: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(extension) = self.extensions.get(ext_index) else {
            return;
        };
        if !extension.enabled {
            return;
        }
        let extension_name = extension.descriptor.name().to_string();
        let extension_id = extension.descriptor.id().to_string();
        let Some(command) = extension.commands.get(command_index) else {
            return;
        };
        let command_icon = command.icon.clone();
        let command_accent = command.accent;
        let command_keyword = command.keyword.clone();
        let item_id = format!("ext:{}:{}", extension_id, command_keyword);

        let weak_launcher = cx.entity().downgrade();
        let view = plugins::open_extension_view(
            cx,
            &self.extensions,
            ext_index,
            command_index,
            args,
            move |cx| {
                if let Some(launcher) = weak_launcher.upgrade() {
                    let _ = launcher.update(cx, |launcher, cx| launcher.on_plugin_close(cx));
                }
            },
        );
        let Some((view, input, caret, mouse)) = view else {
            self.notice = Some(format!("无法打开扩展：{extension_name}"));
            cx.notify();
            return;
        };

        self.usage.record(&item_id);
        self.active_extension = Some(ActiveExtension {
            view,
            input,
            caret,
            mouse,
            name: extension_name,
            icon: command_icon,
            accent: command_accent,
            keyword: command_keyword,
            trigger,
        });
        self.suppressed_trigger = None;
        self.notice = None;
        self.size_dirty = true;
        self.refocus_requested = true;
        cx.notify();
    }

    /// Forward a key/text event to the active extension DLL (when it exports
    /// `kite_extension_input_v1`). Returns false when no extension is open.
    fn forward_extension_input(&mut self, kind: u32, text: &str, cx: &mut Context<Self>) -> bool {
        let Some(active) = self.active_extension.as_ref() else {
            return false;
        };
        let Some(input) = active.input else {
            return true;
        };
        let view = active.view.clone();
        let instance = view.read(cx).instance_ptr();
        if instance.is_null() {
            return true;
        }
        // SAFETY: `instance` belongs to the loaded extension DLL and `input`
        // is its own exported entry point; the extension only borrows `text`
        // for the duration of the call.
        unsafe {
            input(instance, kind, text.as_ptr(), text.len(), cx);
        }
        true
    }

    /// The active extension's optional `kite_extension_mouse_v1` entry point.
    ///
    /// Mouse events are forwarded instead of being dispatched by the launcher
    /// because the launcher and the DLL link separate copies of gpui: listeners
    /// registered inside the DLL never match the launcher's events (their
    /// `TypeId`s differ), so `on_click` handlers would never fire.
    pub(crate) fn extension_mouse_fn(&self) -> Option<plugins::ExtensionMouseFn> {
        self.active_extension.as_ref().and_then(|active| active.mouse)
    }

    /// Ask the active extension where its caret is (window logical pixels),
    /// so the IME candidate window can be placed next to it.
    fn extension_caret_bounds(&self, cx: &mut Context<Self>) -> Option<[f32; 4]> {
        let active = self.active_extension.as_ref()?;
        let caret = active.caret?;
        let view = active.view.clone();
        let instance = view.read(cx).instance_ptr();
        if instance.is_null() {
            return None;
        }
        let mut out = [0f32; 4];
        // SAFETY: `instance` belongs to the loaded extension DLL and `caret`
        // is its own exported entry point; `out` is a valid 4-float buffer.
        let ok = unsafe { caret(instance, cx, &mut out) };
        ok.then_some(out)
    }

    /// Called by the extension itself through `ExtensionHost::close`.
    fn on_plugin_close(&mut self, cx: &mut Context<Self>) {
        if self.active_extension.is_none() {
            return;
        }
        self.close_extension_state(true);
        self.refocus_requested = true;
        self.cursor = 0;
        self.recompute();
        cx.notify();
    }

    /// Esc while an extension is open: return to search with the trigger kept.
    fn close_extension_by_user(&mut self, cx: &mut Context<Self>) -> bool {
        if self.active_extension.is_none() {
            return false;
        }
        self.close_extension_state(true);
        self.refocus_requested = true;
        self.cursor = 0;
        self.recompute();
        cx.notify();
        true
    }

    // -----------------------------------------------------------------------
    // Editing helpers
    // -----------------------------------------------------------------------

    pub(crate) fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        let offset = offset.min(self.content.len());
        self.content[..offset]
            .char_indices()
            .next_back()
            .map(|(index, _)| index)
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        let offset = offset.min(self.content.len());
        self.content[offset..]
            .char_indices()
            .nth(1)
            .map(|(index, _)| offset + index)
            .unwrap_or(self.content.len())
    }

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        if self.selection_reversed {
            self.selected_range.start = offset;
        } else {
            self.selected_range.end = offset;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn index_for_mouse_position(&self, position: Point<kite_sdk::gpui::Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }
        let (Some(bounds), Some(line)) = (self.last_bounds.as_ref(), self.last_layout.as_ref()) else {
            return 0;
        };
        if position.y < bounds.top() {
            return 0;
        }
        if position.y > bounds.bottom() {
            return self.content.len();
        }
        line.closest_index_for_x(position.x - bounds.left())
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;
        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }
        utf8_offset.min(self.content.len())
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let offset = offset.min(self.content.len());
        let mut utf16_offset = 0;
        let mut utf8_count = 0;
        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }
        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    fn set_content_silently(&mut self, text: &str, window: &mut Window) {
        self.content = text.to_string().into();
        let end = self.content.len();
        self.selected_range = end..end;
        self.selection_reversed = false;
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
    }

    fn refresh_after_edit(&mut self, cx: &mut Context<Self>) {
        self.context_menu = None;
        let trimmed = self.content.trim().to_lowercase();

        // Close the active extension when the query stops starting with its trigger.
        if let Some(active) = self.active_extension.as_ref() {
            let trigger = active.trigger.clone();
            let still_active = trimmed == trigger
                || trimmed
                    .strip_prefix(&trigger)
                    .is_some_and(|rest| rest.starts_with(' '));
            if !still_active {
                self.close_extension_state(false);
            }
        }

        self.notice = None;

        // Typing an extension keyword only filters the results; the custom
        // extension view is opened on Enter (or click), never automatically.
        if self.active_extension.is_none() && self.suppressed_trigger.as_deref() != Some(trimmed.as_str()) {
            self.suppressed_trigger = None;
        }
        self.cursor = 0;
        self.recompute();
        cx.notify();
    }

    fn clear_query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.content.is_empty() && self.active_extension.is_none() {
            return;
        }
        self.content = "".into();
        self.selected_range = 0..0;
        self.selection_reversed = false;
        self.marked_range = None;
        self.close_extension_state(false);
        self.suppressed_trigger = None;
        self.notice = None;
        self.cursor = 0;
        window.notify_text_input_changed(&self.focus_handle);
        self.refocus_requested = true;
        self.recompute();
        cx.notify();
    }

    // -----------------------------------------------------------------------
    // Window visibility & hotkey
    // -----------------------------------------------------------------------

    fn reset_session(&mut self, window: &mut Window) {
        self.cancel_hotkey_record();
        self.close_extension_state(false);
        self.content = "".into();
        self.selected_range = 0..0;
        self.selection_reversed = false;
        self.marked_range = None;
        self.is_selecting = false;
        self.last_layout = None;
        self.last_bounds = None;
        self.suppressed_trigger = None;
        self.notice = None;
        self.launching = None;
        self.context_menu = None;
        self.settings_open = false;
        self.settings_pinned = false;
        self.settings_tab = SettingsTab::General;
        self.market_search_focused = false;
        self.installed_search_focused = false;
        self.cursor = 0;
        window.notify_text_input_changed(&self.focus_handle);
    }

    fn hide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hidden {
            return;
        }
        if self.settings_open {
            // The standalone settings window is closing: restore the launcher
            // panel's tool-window style while the window still exists.
            hitkit::set_standalone_window(window, false);
        }
        self.context_menu = None;
        self.hidden = true;
        self.reset_session(window);
        self.size_dirty = true;
        self.recompute();
        cx.notify();
        hitkit::hide_window(window);
    }

    fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.hidden = false;
        self.reset_session(window);
        self.size_dirty = true;
        self.recompute();
        // Pick up programs installed while the panel was hidden.
        self.refresh_installed_apps(cx);
        self.refocus_requested = true;
        // Every summon starts centered on the monitor under the cursor. The
        // window is about to shrink back to the compact search height, so
        // center for that size instead of the current one.
        hitkit::center_on_cursor_monitor(window, WIN_H_COMPACT);
        hitkit::show_window(window);
        window.activate_window();
        cx.notify();
    }

    fn on_hotkey(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hidden {
            self.show(window, cx);
        } else if self.settings_open {
            // The standalone settings window is open: the hotkey summons the
            // launcher panel again instead of dismissing the settings.
            self.close_settings(window, cx);
            window.activate_window();
        } else {
            self.hide(window, cx);
        }
    }

    fn on_tray_command(&mut self, command: TrayCommand, window: &mut Window, cx: &mut Context<Self>) {
        match command {
            TrayCommand::Show => self.show(window, cx),
            TrayCommand::Settings => {
                self.show(window, cx);
                self.open_settings(window, cx);
            }
            TrayCommand::Quit => cx.quit(),
        }
    }

    // -----------------------------------------------------------------------
    // Settings page
    // -----------------------------------------------------------------------

    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.context_menu = None;
        if self.settings_open {
            return;
        }
        self.close_extension_state(false);
        self.content = "".into();
        self.selected_range = 0..0;
        self.selection_reversed = false;
        self.marked_range = None;
        self.is_selecting = false;
        self.notice = None;
        self.settings_open = true;
        self.settings_pinned = false;
        self.settings_tab = SettingsTab::General;
        self.market_search_focused = false;
        self.installed_search_focused = false;
        // Settings behaves like the detached extension window (Ctrl + D): a
        // regular standalone window that stays open when another application
        // is focused, so files can be dragged in from Explorer.
        hitkit::set_standalone_window(window, true);
        hitkit::center_on_cursor_monitor(window, WIN_H_EXT);
        self.size_dirty = true;
        if !self.market.loaded && !self.market.loading {
            self.refresh_market(cx);
        }
        self.ensure_market_versions(cx);
        window.activate_window();
        cx.notify();
    }

    fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.settings_open {
            return;
        }
        self.cancel_hotkey_record();
        hitkit::set_standalone_window(window, false);
        hitkit::center_on_cursor_monitor(window, WIN_H_COMPACT);
        self.settings_open = false;
        self.settings_pinned = false;
        self.market_search_focused = false;
        self.installed_search_focused = false;
        self.notice = None;
        self.size_dirty = true;
        self.refocus_requested = true;
        self.cursor = 0;
        self.recompute();
        // The user may have installed something while settings were open.
        self.refresh_installed_apps(cx);
        cx.notify();
    }

    fn toggle_settings_pin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_pinned = !self.settings_pinned;
        hitkit::set_topmost(window, self.settings_pinned);
        cx.notify();
    }

    fn toggle_setting(&mut self, kind: ToggleKind, cx: &mut Context<Self>) {
        match kind {
            ToggleKind::Autostart => {
                let next = !self.settings.autostart;
                match settings::set_autostart(next) {
                    Ok(()) => {
                        self.settings.autostart = next;
                        self.settings.save();
                        self.notice = Some(if next {
                            "已开启开机自动启动".to_string()
                        } else {
                            "已关闭开机自动启动".to_string()
                        });
                    }
                    Err(error) => {
                        self.notice = Some(error);
                    }
                }
            }
        }
        cx.notify();
    }

    /// Enter hotkey recording mode: temporarily release the global hotkey so
    /// the combination currently in use can be captured without toggling the
    /// window, then swallow every keystroke until a combination or Esc arrives.
    fn begin_hotkey_record(&mut self, cx: &mut Context<Self>) {
        if self.hotkey_recording {
            return;
        }
        self.hotkey_recording = true;
        self.hotkey_before_record = Some(self.settings.hotkey.clone());
        hotkey::unregister();

        let entity = cx.entity();
        let sub = cx.intercept_keystrokes(move |event, _window, cx| {
            // Swallow the key so it neither triggers a keybinding nor text input.
            cx.stop_propagation();
            let keystroke = event.keystroke.clone();
            entity.update(cx, |launcher, cx| {
                launcher.on_hotkey_record_keystroke(keystroke, cx);
            });
        });
        self.hotkey_record_sub = Some(sub);
        self.notice = Some("请按下新的快捷键，按 Esc 取消".to_string());
        cx.notify();
    }

    /// Restore the global hotkey that was active before recording started.
    fn restore_hotkey_after_record(&mut self) -> Option<String> {
        let previous = self
            .hotkey_before_record
            .take()
            .unwrap_or_else(|| self.settings.hotkey.clone());
        match Hotkey::parse(&previous) {
            Some(spec) => match hotkey::register(&spec) {
                Ok(()) => {
                    self.hotkey_error = None;
                    None
                }
                Err(error) => {
                    self.hotkey_error = Some(error.clone());
                    Some(error)
                }
            },
            None => {
                self.hotkey_error = Some(format!("无法解析快捷键配置：{previous}"));
                None
            }
        }
    }

    /// Cancel recording (Esc, closing settings, hiding the window …) and put
    /// the previous hotkey back in place.
    fn cancel_hotkey_record(&mut self) {
        if !self.hotkey_recording {
            return;
        }
        self.hotkey_recording = false;
        self.hotkey_record_sub = None;
        self.restore_hotkey_after_record();
    }

    fn abort_hotkey_record(&mut self, cx: &mut Context<Self>) {
        if !self.hotkey_recording {
            return;
        }
        self.cancel_hotkey_record();
        self.notice = Some("已取消修改快捷键".to_string());
        cx.notify();
    }

    fn on_hotkey_record_keystroke(&mut self, keystroke: Keystroke, cx: &mut Context<Self>) {
        if !self.hotkey_recording {
            return;
        }
        let no_modifier = !keystroke.modifiers.control
            && !keystroke.modifiers.alt
            && !keystroke.modifiers.shift
            && !keystroke.modifiers.platform;
        if keystroke.key.eq_ignore_ascii_case("escape") && no_modifier {
            self.abort_hotkey_record(cx);
            return;
        }
        let Some(spec) = Hotkey::from_keystroke(&keystroke) else {
            self.notice =
                Some("不支持的按键，请使用字母、数字、功能键或方向键等".to_string());
            cx.notify();
            return;
        };
        if !spec.has_modifier() {
            self.notice =
                Some("快捷键需包含 Ctrl、Alt、Shift 或 Win 中的至少一个修饰键".to_string());
            cx.notify();
            return;
        }

        self.hotkey_recording = false;
        self.hotkey_record_sub = None;
        self.hotkey_before_record = None;

        match hotkey::register(&spec) {
            Ok(()) => {
                self.settings.hotkey = spec.to_config();
                self.settings.save();
                self.hotkey_error = None;
                self.notice = Some(format!("已更新全局快捷键为 {}", spec.display()));
            }
            Err(error) => {
                self.notice = Some(format!("无法设置快捷键：{error}"));
                if let Some(restore_error) = self.restore_hotkey_after_record() {
                    self.hotkey_error = Some(restore_error);
                }
            }
        }
        cx.notify();
    }

    // -----------------------------------------------------------------------
    // Update check (设置 → 关于)
    // -----------------------------------------------------------------------

    fn apply_update_check(
        &mut self,
        result: Result<update::CheckOutcome, String>,
        cx: &mut Context<Self>,
    ) {
        self.update.checking = false;
        self.update.checked = true;
        match result {
            Ok(update::CheckOutcome::UpToDate) => {
                self.update.available = None;
                self.update.error = None;
            }
            Ok(update::CheckOutcome::Available(info)) => {
                self.update.available = Some(info);
                self.update.error = None;
            }
            Err(error) => {
                self.update.error = Some(error);
            }
        }
        cx.notify();
    }

    /// Manual "检查更新" button in the settings page.
    fn check_for_updates(&mut self, cx: &mut Context<Self>) {
        if self.update.checking || self.update.downloading || self.update.installing {
            return;
        }
        self.update.checking = true;
        self.update.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (tx, rx) = async_channel::unbounded::<Result<update::CheckOutcome, String>>();
            std::thread::spawn(move || {
                let _ = tx.send_blocking(update::check());
            });
            let Ok(result) = rx.recv().await else {
                return;
            };
            let _ = this.update(cx, |launcher, cx| launcher.apply_update_check(result, cx));
        })
        .detach();
    }

    /// Download the setup of the available release, start it and quit so Inno
    /// Setup can replace the running executable.
    fn install_update(&mut self, cx: &mut Context<Self>) {
        let Some(info) = self.update.available.clone() else {
            return;
        };
        if self.update.downloading || self.update.installing {
            return;
        }
        self.update.downloading = true;
        self.update.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (tx, rx) = async_channel::unbounded::<Result<(), String>>();
            std::thread::spawn(move || {
                let result =
                    update::download_setup(&info).and_then(|path| update::run_installer(&path));
                let _ = tx.send_blocking(result);
            });
            let Ok(result) = rx.recv().await else {
                return;
            };
            match result {
                Ok(()) => {
                    let _ = this.update(cx, |launcher, cx| {
                        launcher.update.downloading = false;
                        launcher.update.installing = true;
                        launcher.notice = Some("安装程序已启动，Kite 即将重启…".to_string());
                        cx.notify();
                    });
                    // Give the installer a moment before releasing the executable.
                    cx.background_executor()
                        .timer(Duration::from_millis(900))
                        .await;
                    let _ = this.update(cx, |_launcher, cx| cx.quit());
                }
                Err(error) => {
                    let _ = this.update(cx, |launcher, cx| {
                        launcher.update.downloading = false;
                        launcher.update.error = Some(error);
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    // -----------------------------------------------------------------------
    // Detached extension window (Ctrl + D)
    // -----------------------------------------------------------------------

    fn detached_bounds(&self, cx: &mut Context<Self>) -> Bounds<kite_sdk::gpui::Pixels> {
        let target_w = 920.0_f32;
        let target_h = 680.0_f32;
        if let Some(display) = cx.primary_display() {
            let visible = display.visible_bounds();
            let w = target_w.min((visible.size.width.as_f32() - 48.0).max(480.0));
            let h = target_h.min((visible.size.height.as_f32() - 64.0).max(360.0));
            let x = visible.origin.x + (visible.size.width - px(w)) / 2.0;
            let y = visible.origin.y + px(((visible.size.height.as_f32() - h) / 2.0).max(24.0));
            return Bounds::new(point(x, y), size(px(w), px(h)));
        }
        Bounds::new(point(px(320.0), px(120.0)), size(px(target_w), px(target_h)))
    }

    fn on_detach(&mut self, _: &actions::Detach, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
            return;
        }
        let Some(active) = self.active_extension.take() else {
            return;
        };
        let view = active.view.clone();
        let mouse = active.mouse;
        let meta = DetachedMeta {
            name: active.name.clone(),
            icon: active.icon.clone(),
            accent: active.accent,
            keyword: active.keyword.clone(),
        };
        let bounds = self.detached_bounds(cx);
        let title = meta.name.clone();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(title.into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            kind: WindowKind::PopUp,
            focus: true,
            show: true,
            is_resizable: true,
            is_minimizable: true,
            is_movable: true,
            window_background: WindowBackgroundAppearance::Transparent,
            window_min_size: Some(size(px(460.), px(340.))),
            ..Default::default()
        };
        let slot: Rc<RefCell<Option<AnyWindowHandle>>> = Rc::new(RefCell::new(None));
        let slot_for_window = slot.clone();
        let view_for_new = view.clone();
        let opening = cx.open_window(options, move |window, cx| {
            *slot_for_window.borrow_mut() = Some(window.window_handle());
            let slot_for_view = slot_for_window.clone();
            let meta_for_view = meta.clone();
            cx.new(move |cx| {
                DetachedExtension::new(cx, view_for_new, meta_for_view, slot_for_view, mouse)
            })
        });
        cx.spawn(async move |_this, _cx| {
            if let Err(error) = opening.await {
                eprintln!("[kite] 无法创建扩展独立窗口: {error}");
            }
        })
        .detach();
        drop(view);
        self.close_extension_state(false);
        self.hide(window, cx);
    }

    // -----------------------------------------------------------------------
    // Activation
    // -----------------------------------------------------------------------

    fn activate_index(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.results.get(index).cloned() else {
            return;
        };
        self.activate_item(item, window, cx);
    }

    fn activate_item(&mut self, item: SearchItem, window: &mut Window, cx: &mut Context<Self>) {
        match item.action.clone() {
            Action::CopyText(text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                self.usage.record(&item.id);
                self.notice = Some(format!("已复制计算结果：{text}"));
                cx.notify();
            }
            Action::OpenExtension {
                ext_index,
                command_index,
            } => {
                let Some(extension) = self.extensions.get(ext_index) else {
                    return;
                };
                let Some(command) = extension.commands.get(command_index) else {
                    return;
                };
                let keyword = command.keyword.to_lowercase();
                let mut terms = command.keywords.clone();
                terms.push(keyword.clone());

                let raw = self.content.trim();
                let entered = raw.to_lowercase();
                let typed_trigger = terms.iter().find(|term| {
                    entered == **term
                        || entered
                            .strip_prefix(term.as_str())
                            .is_some_and(|rest| rest.starts_with(' '))
                });
                let (trigger, args) = if let Some(term) = typed_trigger {
                    // Keep the original casing of the typed arguments (base64,
                    // case-sensitive inputs, …) instead of the lowercased query.
                    let args = raw
                        .get(term.len()..)
                        .filter(|rest| rest.starts_with(char::is_whitespace))
                        .map(str::trim)
                        .unwrap_or_default()
                        .to_string();
                    (term.clone(), args)
                } else {
                    // Opened from a search result whose text was only a prefix:
                    // normalise the query to the command keyword.
                    self.set_content_silently(&keyword, window);
                    (keyword, String::new())
                };
                self.open_extension(ext_index, command_index, trigger, &args, cx);
            }
            Action::OpenSettings => {
                self.open_settings(window, cx);
            }
            Action::Hide => self.hide(window, cx),
            action => {
                let launch_action = action.clone();
                let usage_id = item.id.clone();
                let status = format!("正在启动 {}", item.title);
                self.launch_in_background(window, cx, Some(usage_id), status, move || {
                    kite_core::launch::execute(&launch_action)
                        .map_err(|error| format!("启动失败：{error}"))
                });
            }
        }
    }

    /// Run a process-launching job on a background thread so slow shell calls
    /// (PowerShell startup, UAC prompts, unresponsive apps, …) never block
    /// the UI thread. The launcher stays visible and shows an animated
    /// indicator (`self.launching`) while the job runs; once it succeeds the
    /// window hides, and if it fails the error notice is shown in place.
    fn launch_in_background(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        usage_id: Option<String>,
        status: String,
        job: impl FnOnce() -> Result<(), String> + Send + 'static,
    ) {
        if self.launching.is_some() {
            return;
        }
        self.launching = Some(status);
        self.notice = None;
        cx.notify();
        let (tx, rx) = async_channel::unbounded();
        std::thread::spawn(move || {
            let result = job();
            let _ = tx.send_blocking(result);
        });
        cx.spawn_in(window, async move |_this, cx| {
            let Ok(result) = rx.recv().await else {
                return;
            };
            let _ = cx.update_root(|root, window, cx| {
                if let Ok(view) = root.downcast::<Launcher>() {
                    view.update(cx, |launcher, cx| {
                        launcher.launching = None;
                        match result {
                            Ok(()) => {
                                if let Some(id) = usage_id {
                                    launcher.usage.record(&id);
                                }
                                if !launcher.hidden {
                                    launcher.hide(window, cx);
                                } else {
                                    cx.notify();
                                }
                            }
                            Err(error) => {
                                if launcher.hidden {
                                    launcher.show(window, cx);
                                }
                                launcher.notice = Some(error);
                                cx.notify();
                            }
                        }
                    });
                }
            });
        })
        .detach();
    }

    // -----------------------------------------------------------------------
    // Action handlers
    // -----------------------------------------------------------------------

    /// Copy the GUIDE.md extension-development prompt to the clipboard.
    fn copy_guide_prompt(&mut self, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(GUIDE_PROMPT.to_string()));
        self.notice = Some("已复制插件开发提示词，可粘贴给任意 AI Agent 并替换需求占位".to_string());
        cx.notify();
    }

    fn on_up(&mut self, _: &actions::Up, _window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
            return;
        }
        if self.active_extension.is_some() {
            self.forward_extension_input(input_element::INPUT_UP, "", cx);
            return;
        }
        if self.context_menu.take().is_some() {
            cx.notify();
            return;
        }
        if self.active_extension.is_some() || self.results.is_empty() {
            return;
        }
        if self.is_home_mode() {
            let step = self.grid_cols.max(1);
            let previous = self.cursor.saturating_sub(step);
            if previous != self.cursor {
                self.cursor = previous;
                self.scroll_handle.scroll_to_item(self.cursor);
                cx.notify();
            }
            return;
        }
        self.cursor = if self.cursor == 0 {
            self.results.len() - 1
        } else {
            self.cursor - 1
        };
        self.scroll_handle.scroll_to_item(self.cursor);
        cx.notify();
    }

    fn on_down(&mut self, _: &actions::Down, _window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
            return;
        }
        if self.active_extension.is_some() {
            self.forward_extension_input(input_element::INPUT_DOWN, "", cx);
            return;
        }
        if self.context_menu.take().is_some() {
            cx.notify();
            return;
        }
        if self.active_extension.is_some() || self.results.is_empty() {
            return;
        }
        if self.is_home_mode() {
            let step = self.grid_cols.max(1);
            let next = (self.cursor + step).min(self.results.len() - 1);
            if next != self.cursor {
                self.cursor = next;
                self.scroll_handle.scroll_to_item(self.cursor);
                cx.notify();
            }
            return;
        }
        self.cursor = (self.cursor + 1) % self.results.len();
        self.scroll_handle.scroll_to_item(self.cursor);
        cx.notify();
    }

    fn on_activate(&mut self, _: &actions::Activate, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
            return;
        }
        if self.active_extension.is_some() {
            self.forward_extension_input(input_element::INPUT_ENTER, "", cx);
            return;
        }
        if self.context_menu.take().is_some() {
            cx.notify();
            return;
        }
        self.activate_index(self.cursor, window, cx);
    }

    fn on_dismiss(&mut self, _: &actions::Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        if self.context_menu.take().is_some() {
            cx.notify();
            return;
        }
        if self.settings_open {
            self.close_settings(window, cx);
            return;
        }
        if self.close_extension_by_user(cx) {
            return;
        }
        self.hide(window, cx);
    }

    fn on_backspace(&mut self, _: &actions::Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
            if let Some(field) = self.active_settings_field() {
                if let Some(range) = self.take_settings_marked_range(field) {
                    let current = self.settings_query(field).to_string();
                    let start = range.start.min(current.len());
                    let end = range.end.min(current.len()).max(start);
                    let mut query = String::new();
                    query.push_str(&current[..start]);
                    query.push_str(&current[end..]);
                    self.set_settings_query(field, query, cx);
                } else {
                    let mut query = self.settings_query(field).to_string();
                    if query.pop().is_some() {
                        self.set_settings_query(field, query, cx);
                    }
                }
            }
            return;
        }
        if self.active_extension.is_some() {
            self.forward_extension_input(input_element::INPUT_BACKSPACE, "", cx);
            return;
        }
        if self.context_menu.take().is_some() {
            cx.notify();
            return;
        }
        if self.selected_range.is_empty() {
            let previous = self.previous_boundary(self.cursor_offset());
            if previous == self.cursor_offset() {
                window.play_system_bell();
                return;
            }
            self.select_to(previous, window, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn on_delete(&mut self, _: &actions::Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
            return;
        }
        if self.active_extension.is_some() {
            self.forward_extension_input(input_element::INPUT_DELETE, "", cx);
            return;
        }
        if self.selected_range.is_empty() {
            let next = self.next_boundary(self.cursor_offset());
            if next == self.cursor_offset() {
                window.play_system_bell();
                return;
            }
            self.select_to(next, window, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn on_left(&mut self, _: &actions::Left, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
            return;
        }
        if self.active_extension.is_some() {
            self.forward_extension_input(input_element::INPUT_LEFT, "", cx);
            return;
        }
        if self.is_home_mode() && !self.results.is_empty() {
            if self.cursor > 0 {
                self.cursor -= 1;
                self.scroll_handle.scroll_to_item(self.cursor);
                cx.notify();
            }
            return;
        }
        if self.selected_range.is_empty() {
            let offset = self.previous_boundary(self.cursor_offset());
            self.move_to(offset, window, cx);
        } else {
            let start = self.selected_range.start;
            self.move_to(start, window, cx);
        }
    }

    fn on_right(&mut self, _: &actions::Right, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
            return;
        }
        if self.active_extension.is_some() {
            self.forward_extension_input(input_element::INPUT_RIGHT, "", cx);
            return;
        }
        if self.is_home_mode() && !self.results.is_empty() {
            if self.cursor + 1 < self.results.len() {
                self.cursor += 1;
                self.scroll_handle.scroll_to_item(self.cursor);
                cx.notify();
            }
            return;
        }
        if self.selected_range.is_empty() {
            let offset = self.next_boundary(self.cursor_offset());
            self.move_to(offset, window, cx);
        } else {
            let end = self.selected_range.end;
            self.move_to(end, window, cx);
        }
    }

    fn on_select_left(&mut self, _: &actions::SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
            return;
        }
        if self.active_extension.is_some() {
            self.forward_extension_input(input_element::INPUT_SELECT_LEFT, "", cx);
            return;
        }
        let offset = self.previous_boundary(self.cursor_offset());
        self.select_to(offset, window, cx);
    }

    fn on_select_right(&mut self, _: &actions::SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
            return;
        }
        if self.active_extension.is_some() {
            self.forward_extension_input(input_element::INPUT_SELECT_RIGHT, "", cx);
            return;
        }
        let offset = self.next_boundary(self.cursor_offset());
        self.select_to(offset, window, cx);
    }

    fn on_select_all(&mut self, _: &actions::SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
            return;
        }
        if self.active_extension.is_some() {
            self.forward_extension_input(input_element::INPUT_SELECT_ALL, "", cx);
            return;
        }
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn on_home(&mut self, _: &actions::Home, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
            return;
        }
        if self.active_extension.is_some() {
            self.forward_extension_input(input_element::INPUT_HOME, "", cx);
            return;
        }
        self.move_to(0, window, cx);
    }

    fn on_end(&mut self, _: &actions::End, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
            return;
        }
        if self.active_extension.is_some() {
            self.forward_extension_input(input_element::INPUT_END, "", cx);
            return;
        }
        let end = self.content.len();
        self.move_to(end, window, cx);
    }

    fn on_paste(&mut self, _: &actions::Paste, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
            if let Some(field) = self.active_settings_field() {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.replace_settings_query(field, &text, false, cx);
                }
            }
            return;
        }
        if self.active_extension.is_some() {
            self.forward_extension_input(input_element::INPUT_PASTE, "", cx);
            return;
        }
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let single_line = text.replace(['\n', '\r'], " ");
            self.replace_text_in_range(None, &single_line, window, cx);
        }
    }

    fn on_copy(&mut self, _: &actions::Copy, _window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
            return;
        }
        if self.active_extension.is_some() {
            self.forward_extension_input(input_element::INPUT_COPY, "", cx);
            return;
        }
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }

    fn on_cut(&mut self, _: &actions::Cut, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
            return;
        }
        if self.active_extension.is_some() {
            self.forward_extension_input(input_element::INPUT_CUT, "", cx);
            return;
        }
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_text_in_range(None, "", window, cx);
        }
    }

    // -----------------------------------------------------------------------
    // Rendering
    // -----------------------------------------------------------------------

    fn setting_toggle_row(
        &self,
        id: &'static str,
        icon: &'static str,
        accent: u32,
        title: &'static str,
        subtitle: &'static str,
        value: bool,
        kind: ToggleKind,
        cx: &mut Context<Self>,
    ) -> kite_sdk::gpui::AnyElement {
        div()
            .id(id)
            .w_full()
            .h(px(58.))
            .flex_none()
            .rounded(px(8.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(12.))
            .cursor_pointer()
            .bg(theme::white(0x05))
            .border_1()
            .border_color(theme::white(0x0C))
            .hover(|style| style.bg(theme::white(0x09)))
            .on_click(cx.listener(move |this: &mut Launcher, _: &ClickEvent, _window, cx| {
                this.toggle_setting(kind, cx);
            }))
            .child(icon_tile(icon, accent, 34., 8., 14.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::text())
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(theme::text_muted())
                            .child(subtitle),
                    ),
            )
            .child(
                div()
                    .relative()
                    .w(px(38.))
                    .h(px(22.))
                    .flex_none()
                    .rounded_full()
                    .bg(if value { rgb(accent) } else { theme::white(0x16) })
                    .child(
                        div()
                            .absolute()
                            .top(px(3.))
                            .left(px(if value { 19. } else { 3. }))
                            .size(px(16.))
                            .rounded_full()
                            .bg(theme::white(0xF2)),
                    ),
            )
            .into_any_element()
    }

    fn render_settings(&mut self, cx: &mut Context<Self>) -> kite_sdk::gpui::AnyElement {
        match self.settings_tab {
            SettingsTab::General => self.render_settings_general(cx),
            SettingsTab::Extensions => self.render_settings_installed(cx),
            SettingsTab::Market => self.render_settings_market(cx),
        }
    }

    fn render_settings_scroll(
        &self,
        content: kite_sdk::gpui::Div,
    ) -> kite_sdk::gpui::AnyElement {
        div()
            .id("settings-scroll")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_y_scroll()
            .track_scroll(&self.settings_scroll)
            .child(content)
            .into_any_element()
    }

    fn about_row(&mut self, cx: &mut Context<Self>) -> kite_sdk::gpui::AnyElement {
        let version = env!("CARGO_PKG_VERSION");
        let status_line = |text: String, color: kite_sdk::gpui::Rgba| {
            div()
                .text_size(px(11.5))
                .text_color(color)
                .child(text)
                .into_any_element()
        };

        let available = self.update.available.clone();
        let status = if self.update.installing {
            status_line("安装程序已启动，Kite 即将重启…".to_string(), rgb(theme::ACCENT_CYAN))
        } else if let Some(info) = &available {
            if self.update.downloading {
                status_line(
                    format!(
                        "正在下载 {}（{:.1} MB）…",
                        info.asset_name,
                        info.asset_size as f64 / 1_048_576.0
                    ),
                    theme::text_muted(),
                )
            } else {
                status_line(
                    format!("发现新版本 {}（当前 v{version}）", info.tag),
                    rgb(theme::ACCENT),
                )
            }
        } else if self.update.checking {
            status_line("正在检查更新…".to_string(), theme::text_muted())
        } else if let Some(error) = &self.update.error {
            status_line(format!("检查失败：{error}"), rgb(theme::WARN))
        } else if self.update.checked {
            status_line("已是最新版本".to_string(), rgb(theme::SUCCESS))
        } else {
            status_line("启动时自动检查更新".to_string(), theme::text_muted())
        };

        let buttons = match &available {
            Some(info) if !self.update.downloading && !self.update.installing => settings_button(
                "update-install",
                format!("下载并安装 v{}", info.version),
                true,
                false,
                |launcher, cx| launcher.install_update(cx),
                cx,
            ),
            Some(_) => settings_button(
                "update-install",
                if self.update.downloading { "下载中…" } else { "安装中…" }.to_string(),
                true,
                true,
                |launcher, cx| launcher.install_update(cx),
                cx,
            ),
            None => settings_button(
                "update-check",
                if self.update.checking { "检查中…" } else { "检查更新" }.to_string(),
                false,
                self.update.checking,
                |launcher, cx| launcher.check_for_updates(cx),
                cx,
            ),
        };

        div()
            .w_full()
            .flex_none()
            .rounded(px(8.))
            .p(px(12.))
            .flex()
            .items_center()
            .gap(px(12.))
            .bg(theme::white(0x05))
            .border_1()
            .border_color(theme::white(0x0C))
            .child(
                div()
                    .size(px(34.))
                    .flex_none()
                    .rounded(px(8.))
                    .bg(theme::accent_gradient())
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(svg().path("icons/kite.svg").size(px(18.)).text_color(theme::white(0xF5))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme::text())
                                    .child("Kite"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(theme::text_dim())
                                    .child(format!("v{version} · SDK v{}", kite_sdk::SDK_VERSION)),
                            ),
                    )
                    .child(status)
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(theme::text_muted())
                            .child("Rust · GPUI · 原生渲染，无 WebView · 设置保存于 %APPDATA%\\Kite\\settings.json"),
                    ),
            )
            .child(buttons)
            .into_any_element()
    }

    // ---- General tab -------------------------------------------------------

    fn render_settings_general(&mut self, cx: &mut Context<Self>) -> kite_sdk::gpui::AnyElement {
        let autostart = self.settings.autostart;
        let hotkey = Hotkey::parse(&self.settings.hotkey).unwrap_or_default();
        let hotkey_error = self.hotkey_error.clone();
        let tray_error = self.tray_error.clone();
        let recording = self.hotkey_recording;

        let autostart_row = self.setting_toggle_row(
            "setting-autostart",
            "icons/power.svg",
            theme::WARN,
            "开机自动启动",
            "登录 Windows 后自动在托盘运行 Kite，不弹出窗口",
            autostart,
            ToggleKind::Autostart,
            cx,
        );

        let hotkey_status = if recording {
            div()
                .text_size(px(11.))
                .text_color(rgb(theme::ACCENT_CYAN))
                .child("录制中…")
                .into_any_element()
        } else {
            match &hotkey_error {
                Some(error) => div()
                    .text_size(px(11.))
                    .text_color(rgb(theme::WARN))
                    .child(format!("注册失败：{error}"))
                    .into_any_element(),
                None => div()
                    .text_size(px(11.))
                    .text_color(rgb(theme::SUCCESS))
                    .child("已注册")
                    .into_any_element(),
            }
        };

        let hotkey_controls: Vec<kite_sdk::gpui::AnyElement> = if recording {
            let cancel_button = div()
                .id("hotkey-cancel")
                .h(px(24.))
                .px(px(8.))
                .rounded(px(5.))
                .flex()
                .items_center()
                .cursor_pointer()
                .border_1()
                .border_color(theme::white(0x14))
                .bg(theme::white(0x07))
                .hover(|style| style.bg(theme::white(0x16)))
                .text_size(px(11.))
                .text_color(theme::text_muted())
                .on_click(cx.listener(|this: &mut Launcher, _: &ClickEvent, _window, cx| {
                    this.abort_hotkey_record(cx);
                }))
                .child("取消")
                .into_any_element();
            vec![
                div()
                    .h(px(24.))
                    .px(px(8.))
                    .rounded(px(5.))
                    .flex()
                    .items_center()
                    .bg(theme::tint(theme::ACCENT, 0x22))
                    .border_1()
                    .border_color(theme::tint(theme::ACCENT, 0x55))
                    .text_size(px(11.))
                    .text_color(theme::accent())
                    .child("请按下新快捷键…")
                    .into_any_element(),
                cancel_button,
            ]
        } else {
            let edit_button = div()
                .id("hotkey-edit")
                .h(px(24.))
                .px(px(8.))
                .rounded(px(5.))
                .flex()
                .items_center()
                .cursor_pointer()
                .border_1()
                .border_color(theme::white(0x14))
                .bg(theme::white(0x07))
                .hover(|style| style.bg(theme::white(0x16)))
                .text_size(px(11.))
                .text_color(theme::text_muted())
                .on_click(cx.listener(|this: &mut Launcher, _: &ClickEvent, _window, cx| {
                    this.begin_hotkey_record(cx);
                }))
                .child("修改")
                .into_any_element();
            let mut controls: Vec<kite_sdk::gpui::AnyElement> = hotkey
                .display_parts()
                .into_iter()
                .map(|part| kbd(part).into_any_element())
                .collect();
            controls.push(edit_button);
            controls
        };

        let hotkey_subtitle = if recording {
            "请按下新的快捷键（Esc 取消）"
        } else {
            "在任意应用中呼出或隐藏 Kite"
        };
        let hotkey_row = div()
            .w_full()
            .h(px(58.))
            .flex_none()
            .rounded(px(8.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(12.))
            .bg(theme::white(0x05))
            .border_1()
            .border_color(theme::white(0x0C))
            .child(icon_tile("icons/keyboard.svg", theme::ACCENT_CYAN, 34., 8., 14.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::text())
                            .child("全局呼出热键"),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(theme::text_muted())
                            .child(hotkey_subtitle),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .children(hotkey_controls),
            )
            .child(hotkey_status);

        let tray_warning = tray_error.map(|error| {
            div()
                .w_full()
                .flex_none()
                .rounded(px(8.))
                .px(px(12.))
                .py(px(9.))
                .flex()
                .items_center()
                .gap(px(8.))
                .bg(theme::tint(theme::WARN, 0x14))
                .border_1()
                .border_color(theme::tint(theme::WARN, 0x40))
                .text_size(px(11.5))
                .text_color(rgb(theme::WARN))
                .child(format!("托盘图标不可用：{error}"))
                .into_any_element()
        });

        let content = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .w_full()
            .px(px(20.))
            .pb(px(12.))
            .child(section_title("常规"))
            .child(autostart_row)
            .child(hotkey_row)
            .children(tray_warning)
            .child(section_title("关于"))
            .child(self.about_row(cx));
        self.render_settings_scroll(content)
    }

    // ---- Extensions tab ----------------------------------------------------

    fn render_extension_row(
        &self,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Option<kite_sdk::gpui::AnyElement> {
        let extension = self.extensions.get(index)?;
        let descriptor = extension.descriptor;
        let extension_id = descriptor.id().to_string();
        let name = descriptor.name().to_string();
        let version_text = descriptor.version().to_string();
        let author = descriptor.author().to_string();
        let description = descriptor.description().to_string();
        let enabled = extension.enabled;
        let user_installed = extension.user_installed;
        let file_name = extension
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("")
            .to_string();
        let source_repo = self.source_repo_for_file(&file_name);
        let latest_version = source_repo
            .as_deref()
            .and_then(|repo| self.latest_version_for_repo(repo));
        let update_available = latest_version
            .as_deref()
            .is_some_and(|latest| update::is_newer(latest, &version_text));
        let pending_restart = self.file_pending_replace(&file_name);
        let busy_update = source_repo
            .as_deref()
            .is_some_and(|repo| self.market.busy_repo.as_deref() == Some(repo));
        let meta_text = if user_installed {
            format!("v{version_text} · {author} · 用户安装")
        } else {
            format!("v{version_text} · {author}")
        };
        let icon = extension
            .commands
            .first()
            .map(|command| command.icon.clone())
            .filter(|icon| !icon.is_empty())
            .unwrap_or_else(|| descriptor.icon().to_string());
        let accent = extension
            .commands
            .first()
            .map(|command| command.accent)
            .filter(|accent| *accent != 0)
            .unwrap_or(descriptor.accent);
        let mut keyword_chips: Vec<kite_sdk::gpui::AnyElement> = Vec::new();
        for command in &extension.commands {
            keyword_chips.push(kbd(command.keyword.clone()).into_any_element());
        }
        let id_for_toggle = extension_id.clone();
        let id_for_uninstall = extension_id.clone();
        let mut version_controls: Vec<kite_sdk::gpui::AnyElement> = Vec::new();
        if pending_restart {
            version_controls.push(
                div()
                    .id(SharedString::from(format!("ext-restart-{extension_id}")))
                    .h(px(24.))
                    .px(px(8.))
                    .rounded(px(5.))
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .cursor_pointer()
                    .border_1()
                    .border_color(theme::tint(theme::ACCENT, 0x55))
                    .bg(theme::tint(theme::ACCENT, 0x22))
                    .hover(|style| style.bg(theme::tint(theme::ACCENT, 0x33)))
                    .on_click(cx.listener(|this: &mut Launcher, _: &ClickEvent, _window, cx| {
                        this.restart_launcher(cx);
                    }))
                    .child(svg().path("icons/rotate.svg").size(px(12.)).text_color(theme::accent()))
                    .child(div().text_size(px(11.)).text_color(theme::accent()).child("重启生效"))
                    .into_any_element(),
            );
        } else if update_available {
            if busy_update {
                version_controls.push(
                    div()
                        .text_size(px(10.5))
                        .text_color(theme::text_muted())
                        .child("更新中…")
                        .into_any_element(),
                );
            } else if let (Some(latest), Some(repo)) = (latest_version.clone(), source_repo.clone()) {
                version_controls.push(
                    div()
                        .id(SharedString::from(format!("ext-update-{extension_id}")))
                        .h(px(24.))
                        .px(px(8.))
                        .rounded(px(5.))
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .cursor_pointer()
                        .border_1()
                        .border_color(theme::tint(theme::WARN, 0x55))
                        .bg(theme::tint(theme::WARN, 0x22))
                        .hover(|style| style.bg(theme::tint(theme::WARN, 0x33)))
                        .on_click(cx.listener(move |this: &mut Launcher, _: &ClickEvent, _window, cx| {
                            this.install_repo(repo.clone(), cx);
                        }))
                        .child(svg().path("icons/update.svg").size(px(12.)).text_color(rgb(theme::WARN)))
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(theme::WARN))
                                .child(format!("更新到 v{latest}")),
                        )
                        .into_any_element(),
                );
            }
        }
        Some(
            div()
                .w_full()
                .flex_none()
                .rounded(px(8.))
                .px(px(12.))
                .py(px(10.))
                .flex()
                .items_center()
                .gap(px(12.))
                .bg(theme::white(0x05))
                .border_1()
                .border_color(theme::white(0x0C))
                .when(!enabled, |el| el.opacity(0.6))
                .child(icon_tile(&icon, accent, 34., 8., 14.))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .text_size(px(13.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme::text())
                                        .child(name),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(theme::text_dim())
                                        .child(meta_text),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(theme::text_muted())
                                .child(description),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .flex_wrap()
                                .children(keyword_chips),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .id(SharedString::from(format!("ext-toggle-{extension_id}")))
                                .relative()
                                .w(px(38.))
                                .h(px(22.))
                                .flex_none()
                                .rounded_full()
                                .cursor_pointer()
                                .bg(if enabled { rgb(accent) } else { theme::white(0x16) })
                                .on_click(cx.listener(move |this: &mut Launcher, _: &ClickEvent, _window, cx| {
                                    this.toggle_extension(id_for_toggle.clone(), cx);
                                }))
                                .child(
                                    div()
                                        .absolute()
                                        .top(px(3.))
                                        .left(px(if enabled { 19. } else { 3. }))
                                        .size(px(16.))
                                        .rounded_full()
                                        .bg(theme::white(0xF2)),
                                ),
                        )
                        .children(version_controls)
                        .when(user_installed, |el| {
                            el.child(
                                div()
                                    .id(SharedString::from(format!("ext-uninstall-{extension_id}")))
                                    .h(px(24.))
                                    .px(px(8.))
                                    .rounded(px(5.))
                                    .flex()
                                    .items_center()
                                    .gap(px(5.))
                                    .cursor_pointer()
                                    .border_1()
                                    .border_color(theme::white(0x14))
                                    .hover(|style| {
                                        style
                                            .bg(theme::tint(theme::DANGER, 0x22))
                                            .border_color(theme::tint(theme::DANGER, 0x50))
                                    })
                                    .on_click(cx.listener(move |this: &mut Launcher, _: &ClickEvent, _window, cx| {
                                        this.uninstall_extension(id_for_uninstall.clone(), cx);
                                    }))
                                    .child(svg().path("icons/trash.svg").size(px(12.)).text_color(theme::text_muted()))
                                    .child(div().text_size(px(11.)).text_color(theme::text_muted()).child("卸载")),
                            )
                        }),
                )
                .into_any_element(),
        )
    }

    /// Whether an installed extension matches the filter text (id, name,
    /// author, description and command keywords, case-insensitive).
    fn extension_matches_query(&self, index: usize, needle: &str) -> bool {
        let Some(extension) = self.extensions.get(index) else {
            return false;
        };
        if needle.is_empty() {
            return true;
        }
        let descriptor = extension.descriptor;
        let mut haystack = format!(
            "{} {} {} {}",
            descriptor.id(),
            descriptor.name(),
            descriptor.author(),
            descriptor.description()
        );
        for command in &extension.commands {
            haystack.push(' ');
            haystack.push_str(&command.keyword);
            haystack.push(' ');
            haystack.push_str(&command.title);
            for alias in &command.keywords {
                haystack.push(' ');
                haystack.push_str(alias);
            }
        }
        haystack.to_lowercase().contains(needle)
    }

    /// Search box shared by 扩展管理 and 扩展商店.
    fn settings_search_box(
        &self,
        field: SettingsField,
        placeholder: &'static str,
        cx: &mut Context<Self>,
    ) -> kite_sdk::gpui::AnyElement {
        let focused = self.settings_search_focused(field);
        let query = self.settings_query(field).to_string();
        let (box_id, clear_id) = match field {
            SettingsField::Installed => ("installed-search", "installed-search-clear"),
            SettingsField::Market => ("market-search", "market-search-clear"),
        };
        let clear_button = if query.is_empty() {
            div().size(px(0.)).into_any_element()
        } else {
            div()
                .id(clear_id)
                .size(px(20.))
                .flex_none()
                .rounded(px(5.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|style| style.bg(theme::white(0x18)))
                .on_click(cx.listener(move |this: &mut Launcher, _: &ClickEvent, _window, cx| {
                    this.set_settings_query(field, String::new(), cx);
                }))
                .child(svg().path("icons/close.svg").size(px(10.)).text_color(theme::text_muted()))
                .into_any_element()
        };
        div()
            .id(box_id)
            .w_full()
            .h(px(34.))
            .flex_none()
            .rounded(px(8.))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .cursor_text()
            .bg(theme::white(0x08))
            .border_1()
            .border_color(if focused {
                theme::tint(theme::ACCENT, 0x55)
            } else {
                theme::white(0x10)
            })
            .on_click(cx.listener(move |this: &mut Launcher, _: &ClickEvent, _window, cx| {
                this.focus_settings_search(field, cx);
            }))
            .child(svg().path("icons/search.svg").size(px(14.)).text_color(theme::text_dim()))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .child(SettingsSearchElement {
                        launcher: cx.entity(),
                        field,
                        placeholder,
                    }),
            )
            .child(clear_button)
            .into_any_element()
    }

    // ---- 扩展管理（已安装扩展） -------------------------------------------

    fn render_settings_installed(&mut self, cx: &mut Context<Self>) -> kite_sdk::gpui::AnyElement {
        let extension_count = self.extensions.len();
        let query = self.installed_query.clone();
        let needle = query.trim().to_lowercase();

        let mut rows: Vec<kite_sdk::gpui::AnyElement> = Vec::new();
        let mut matched = 0usize;
        for index in 0..extension_count {
            if !self.extension_matches_query(index, &needle) {
                continue;
            }
            matched += 1;
            if let Some(row) = self.render_extension_row(index, cx) {
                rows.push(row);
            }
        }
        for error in &self.extension_errors {
            rows.push(
                div()
                    .w_full()
                    .flex_none()
                    .rounded(px(8.))
                    .px(px(12.))
                    .py(px(9.))
                    .bg(theme::tint(theme::WARN, 0x14))
                    .border_1()
                    .border_color(theme::tint(theme::WARN, 0x40))
                    .text_size(px(11.5))
                    .text_color(rgb(theme::WARN))
                    .child(error.clone())
                    .into_any_element(),
            );
        }
        if extension_count == 0 && rows.is_empty() {
            rows.push(
                div()
                    .text_size(px(11.5))
                    .text_color(theme::text_dim())
                    .child("未发现扩展。到「扩展商店」安装，或将扩展的 .zip / .dll 文件拖入窗口安装。")
                    .into_any_element(),
            );
        } else if matched == 0 && !needle.is_empty() {
            rows.push(
                div()
                    .w_full()
                    .flex_none()
                    .rounded(px(8.))
                    .px(px(12.))
                    .py(px(14.))
                    .bg(theme::white(0x04))
                    .border_1()
                    .border_color(theme::white(0x0A))
                    .text_size(px(11.5))
                    .text_color(theme::text_muted())
                    .child(format!("没有找到与“{}”匹配的已安装扩展", query.trim()))
                    .into_any_element(),
            );
        }

        let count_label = if needle.is_empty() {
            format!("已安装 {extension_count} 个扩展")
        } else {
            format!("匹配 {matched} / {extension_count} 个扩展")
        };
        let search_box = self.settings_search_box(
            SettingsField::Installed,
            "搜索已安装的扩展（名称、关键字、作者）",
            cx,
        );

        let content = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .w_full()
            .px(px(20.))
            .pb(px(12.))
            .child(search_box)
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pt(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme::text_dim())
                                    .child("扩展管理"),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(theme::text_dim())
                                    .child("将扩展的 .zip 安装包或 .dll 文件拖入窗口即可安装"),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(theme::text_dim())
                            .child(count_label),
                    ),
            )
            .children(rows);
        self.render_settings_scroll(content)
    }

    // ---- 扩展商店（GitHub topic: kite-ext） -------------------------------

    fn render_settings_market(&mut self, cx: &mut Context<Self>) -> kite_sdk::gpui::AnyElement {
        // ---- Infinite scroll: request the next page when close to the bottom.
        {
            let offset_y = self.settings_scroll.offset().y;
            let max_y = self.settings_scroll.max_offset().y;
            if self.market.loaded
                && self.market.has_more
                && !self.market.loading
                && !self.market.loading_more
                && self.market.error.is_none()
                && max_y > px(0.)
                && max_y + offset_y <= px(180.)
            {
                self.load_more_market(cx);
            }
        }

        let market_sort = self.market.sort;
        let market_query = self.market.query.clone();
        let market_loading = self.market.loading;
        let market_loading_more = self.market.loading_more;
        let market_loaded = self.market.loaded;
        let market_error = self.market.error.clone();
        let market_repos = self.market.repos.clone();
        let market_total = self.market.total_count;
        let market_has_more = self.market.has_more;
        let busy_repo = self.market.busy_repo.clone();
        let any_busy = busy_repo.is_some();

        let search_box = self.settings_search_box(
            SettingsField::Market,
            "搜索扩展（名称、描述、作者）",
            cx,
        );

        let mut sort_chips: Vec<kite_sdk::gpui::AnyElement> = Vec::new();
        for (option, chip_id) in [
            (market::MarketSort::Stars, "market-sort-stars"),
            (market::MarketSort::Updated, "market-sort-updated"),
        ] {
            let active = market_sort == option;
            sort_chips.push(
                div()
                    .id(chip_id)
                    .h(px(22.))
                    .px(px(8.))
                    .rounded(px(5.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .border_1()
                    .bg(if active { theme::tint(theme::ACCENT, 0x22) } else { theme::white(0x07) })
                    .border_color(if active { theme::tint(theme::ACCENT, 0x55) } else { theme::white(0x10) })
                    .text_size(px(11.))
                    .text_color(if active { theme::accent() } else { theme::text_muted() })
                    .hover(|style| style.bg(theme::white(0x14)))
                    .on_click(cx.listener(move |this: &mut Launcher, _: &ClickEvent, _window, cx| {
                        this.set_market_sort(option, cx);
                    }))
                    .child(option.label())
                    .into_any_element(),
            );
        }
        let refresh_label = if market_loading { "搜索中…" } else { "刷新" };
        let refresh_button = div()
            .id("market-refresh")
            .h(px(22.))
            .px(px(8.))
            .rounded(px(5.))
            .flex()
            .items_center()
            .gap(px(5.))
            .cursor_pointer()
            .border_1()
            .border_color(theme::white(0x12))
            .bg(theme::white(0x07))
            .hover(|style| style.bg(theme::white(0x14)))
            .on_click(cx.listener(|this: &mut Launcher, _: &ClickEvent, _window, cx| {
                if this.market.loading {
                    return;
                }
                this.refresh_market(cx);
            }))
            .child(svg().path("icons/update.svg").size(px(11.)).text_color(theme::text_muted()))
            .child(div().text_size(px(11.)).text_color(theme::text_muted()).child(refresh_label));

        // Persistent entry point: copies the agent prompt for developing a
        // Kite extension instead of navigating away.
        let skill_link = div()
            .id("market-skill-link")
            .h(px(22.))
            .px(px(8.))
            .rounded(px(5.))
            .flex()
            .items_center()
            .gap(px(5.))
            .cursor_pointer()
            .border_1()
            .border_color(theme::tint(theme::ACCENT, 0x40))
            .bg(theme::tint(theme::ACCENT, 0x16))
            .hover(|style| style.bg(theme::tint(theme::ACCENT, 0x2C)))
            .on_click(cx.listener(|this: &mut Launcher, _: &ClickEvent, _window, cx| {
                this.copy_guide_prompt(cx);
            }))
            .child(svg().path("icons/clipboard.svg").size(px(11.)).text_color(theme::accent()))
            .child(div().text_size(px(11.)).text_color(theme::accent()).child("复制开发提示词"));

        let loaded_label = if market_loaded && !market_repos.is_empty() {
            if market_has_more {
                format!("已加载 {} / 共 {} 个仓库", market_repos.len(), market_total)
            } else {
                format!("共 {} 个仓库", market_total)
            }
        } else if market_loaded && market_total == 0 && market_query.trim().is_empty() {
            String::new()
        } else if market_loaded {
            String::new()
        } else {
            String::new()
        };

        let market_heading = div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .pt(px(4.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .min_w(px(0.))
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::text_dim())
                            .child("扩展商店 · GitHub topic: kite-ext"),
                    )
                    .when(!loaded_label.is_empty(), |el| {
                        el.child(
                            div()
                                .text_size(px(10.5))
                                .text_color(theme::text_dim())
                                .child(loaded_label.clone()),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(skill_link)
                    .children(sort_chips)
                    .child(refresh_button),
            );

        let mut market_rows: Vec<kite_sdk::gpui::AnyElement> = Vec::new();
        if market_repos.is_empty() {
            if market_loading {
                market_rows.push(
                    div()
                        .w_full()
                        .flex_none()
                        .rounded(px(8.))
                        .px(px(12.))
                        .py(px(14.))
                        .flex()
                        .items_center()
                        .bg(theme::white(0x04))
                        .border_1()
                        .border_color(theme::white(0x0A))
                        .text_size(px(11.5))
                        .text_color(theme::text_muted())
                        .child("正在从 GitHub 搜索 kite-ext 主题的扩展仓库…")
                        .into_any_element(),
                );
            } else if let Some(error) = &market_error {
                market_rows.push(
                    div()
                        .w_full()
                        .flex_none()
                        .rounded(px(8.))
                        .px(px(12.))
                        .py(px(10.))
                        .bg(theme::tint(theme::WARN, 0x14))
                        .border_1()
                        .border_color(theme::tint(theme::WARN, 0x40))
                        .text_size(px(11.5))
                        .text_color(rgb(theme::WARN))
                        .child(error.clone())
                        .into_any_element(),
                );
            } else if market_loaded {
                let empty_text = if market_query.trim().is_empty() {
                    "暂未找到包含 kite-ext 主题的仓库".to_string()
                } else {
                    format!("没有找到与“{}”匹配的扩展仓库", market_query.trim())
                };
                market_rows.push(
                    div()
                        .w_full()
                        .flex_none()
                        .rounded(px(8.))
                        .px(px(12.))
                        .py(px(14.))
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(px(8.))
                        .bg(theme::white(0x04))
                        .border_1()
                        .border_color(theme::white(0x0A))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(theme::text_muted())
                                .child(empty_text),
                        )
                        .child(
                            div()
                                .id("market-skill-empty")
                                .h(px(24.))
                                .px(px(10.))
                                .rounded(px(5.))
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .cursor_pointer()
                                .border_1()
                                .border_color(theme::tint(theme::ACCENT, 0x44))
                                .bg(theme::tint(theme::ACCENT, 0x16))
                                .hover(|style| style.bg(theme::tint(theme::ACCENT, 0x2A)))
                                .text_size(px(11.5))
                                .text_color(theme::accent())
                                .on_click(cx.listener(
                                    |this: &mut Launcher, _: &ClickEvent, _window, cx| {
                                        this.copy_guide_prompt(cx);
                                    },
                                ))
                                .child(svg().path("icons/clipboard.svg").size(px(11.)).text_color(theme::accent()))
                                .child(
                                    "没有找到想要的扩展？复制开发指引提示词，粘贴给任意 AI Agent 帮你开发扩展",
                                ),
                        )
                        .into_any_element(),
                );
            }
        }
        for repo in &market_repos {
            let expected_dll = market::expected_dll_name(repo);
            let installed_version = self.installed_version_for_file(&expected_dll);
            let installed = installed_version.is_some();
            let latest_version = self.latest_version_for_repo(&repo.full_name);
            let update_available = match (&installed_version, &latest_version) {
                (Some(current), Some(latest)) => update::is_newer(latest, current),
                _ => false,
            };
            let pending_restart = installed && self.file_pending_replace(&expected_dll);
            let busy = busy_repo.as_deref() == Some(repo.full_name.as_str());
            let description = repo
                .description
                .clone()
                .map(|text| text.trim().to_string())
                .filter(|text| !text.is_empty())
                .unwrap_or_else(|| "（该仓库没有填写简介）".to_string());
            let repo_for_click = repo.full_name.clone();
            let install_button = if busy {
                let label = if installed { "更新中…" } else { "安装中…" };
                div()
                    .h(px(26.))
                    .px(px(10.))
                    .flex_none()
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .bg(theme::white(0x08))
                    .border_1()
                    .border_color(theme::white(0x12))
                    .text_size(px(11.5))
                    .text_color(theme::text_muted())
                    .child(label)
                    .into_any_element()
            } else if pending_restart {
                div()
                    .id(SharedString::from(format!("market-restart-{}", repo.full_name)))
                    .h(px(26.))
                    .px(px(10.))
                    .flex_none()
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .cursor_pointer()
                    .bg(theme::tint(theme::ACCENT, 0x22))
                    .border_1()
                    .border_color(theme::tint(theme::ACCENT, 0x55))
                    .hover(|style| style.bg(theme::tint(theme::ACCENT, 0x33)))
                    .text_size(px(11.5))
                    .text_color(theme::accent())
                    .on_click(cx.listener(|this: &mut Launcher, _: &ClickEvent, _window, cx| {
                        this.restart_launcher(cx);
                    }))
                    .child(svg().path("icons/rotate.svg").size(px(12.)).text_color(theme::accent()))
                    .child("重启生效")
                    .into_any_element()
            } else {
                let label = if update_available {
                    "更新"
                } else if installed {
                    "重新安装"
                } else {
                    "安装"
                };
                let accent = update_available || !installed;
                div()
                    .id(SharedString::from(format!("market-install-{}", repo.full_name)))
                    .h(px(26.))
                    .px(px(10.))
                    .flex_none()
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .bg(if accent { theme::tint(theme::ACCENT, 0x26) } else { theme::white(0x08) })
                    .border_1()
                    .border_color(if accent { theme::tint(theme::ACCENT, 0x55) } else { theme::white(0x14) })
                    .when(any_busy, |el| el.opacity(0.5))
                    .hover(|style| style.bg(theme::white(0x18)))
                    .text_size(px(11.5))
                    .text_color(if accent { theme::accent() } else { theme::text_muted() })
                    .on_click(cx.listener(move |this: &mut Launcher, _: &ClickEvent, _window, cx| {
                        this.install_repo(repo_for_click.clone(), cx);
                    }))
                    .child(label)
                    .into_any_element()
            };

            let mut heading_extra: Vec<kite_sdk::gpui::AnyElement> = Vec::new();
            if let Some(latest) = &latest_version {
                heading_extra.push(
                    div()
                        .h(px(18.))
                        .px(px(6.))
                        .rounded(px(4.))
                        .flex()
                        .items_center()
                        .bg(theme::white(0x0A))
                        .border_1()
                        .border_color(theme::white(0x12))
                        .text_size(px(10.))
                        .text_color(theme::text_dim())
                        .child(format!("v{latest}"))
                        .into_any_element(),
                );
            }

            let (installed_label, installed_color) = if installed {
                if pending_restart {
                    ("待重启生效".to_string(), rgb(theme::ACCENT))
                } else if update_available {
                    let latest = latest_version.clone().unwrap_or_default();
                    (format!("可更新 v{latest}"), rgb(theme::WARN))
                } else {
                    ("已安装".to_string(), rgb(theme::SUCCESS))
                }
            } else {
                (String::new(), rgb(theme::SUCCESS))
            };

            market_rows.push(
                div()
                    .w_full()
                    .flex_none()
                    .rounded(px(8.))
                    .px(px(12.))
                    .py(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .bg(theme::white(0x05))
                    .border_1()
                    .border_color(theme::white(0x0C))
                    .child(
                        div()
                            .size(px(34.))
                            .flex_none()
                            .rounded(px(8.))
                            .bg(theme::tint(theme::ACCENT, 0x22))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(svg().path("icons/globe.svg").size(px(17.)).text_color(theme::accent())),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme::text())
                                            .child(repo.full_name.clone()),
                                    )
                                    .children(heading_extra)
                                    .child(
                                        div()
                                            .text_size(px(10.5))
                                            .text_color(rgb(theme::WARN))
                                            .child(format!("★ {}", repo.stargazers_count)),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .truncate()
                                    .text_size(px(11.5))
                                    .text_color(theme::text_muted())
                                    .child(description),
                            ),
                    )
                    .when(installed, |el| {
                        el.child(
                            div()
                                .flex_none()
                                .text_size(px(10.5))
                                .text_color(installed_color)
                                .child(installed_label),
                        )
                    })
                    .child(install_button)
                    .into_any_element(),
            );
        }

        // Footer row under the list: loading / load-more / retry / all loaded.
        if !market_repos.is_empty() {
            if market_loading_more {
                market_rows.push(
                    div()
                        .w_full()
                        .flex_none()
                        .py(px(8.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.))
                        .text_color(theme::text_muted())
                        .child("正在加载更多…")
                        .into_any_element(),
                );
            } else if let Some(error) = &market_error {
                let error_for_click = error.clone();
                market_rows.push(
                    div()
                        .w_full()
                        .flex_none()
                        .rounded(px(8.))
                        .px(px(12.))
                        .py(px(9.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .bg(theme::tint(theme::WARN, 0x14))
                        .border_1()
                        .border_color(theme::tint(theme::WARN, 0x40))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .text_size(px(11.5))
                                .text_color(rgb(theme::WARN))
                                .child(error_for_click),
                        )
                        .child(
                            div()
                                .id("market-load-more-retry")
                                .h(px(24.))
                                .px(px(8.))
                                .flex_none()
                                .rounded(px(5.))
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .border_1()
                                .border_color(theme::white(0x14))
                                .text_size(px(11.))
                                .text_color(theme::text_muted())
                                .hover(|style| style.bg(theme::white(0x14)))
                                .on_click(cx.listener(|this: &mut Launcher, _: &ClickEvent, _window, cx| {
                                    this.load_more_market(cx);
                                }))
                                .child("重试"),
                        )
                        .into_any_element(),
                );
            } else if market_has_more {
                market_rows.push(
                    div()
                        .w_full()
                        .flex_none()
                        .flex()
                        .justify_center()
                        .py(px(4.))
                        .child(
                            div()
                                .id("market-load-more")
                                .h(px(28.))
                                .px(px(14.))
                                .rounded(px(6.))
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .border_1()
                                .border_color(theme::white(0x12))
                                .bg(theme::white(0x07))
                                .text_size(px(11.5))
                                .text_color(theme::text_muted())
                                .hover(|style| style.bg(theme::white(0x16)))
                                .on_click(cx.listener(|this: &mut Launcher, _: &ClickEvent, _window, cx| {
                                    this.load_more_market(cx);
                                }))
                                .child("加载更多"),
                        )
                        .into_any_element(),
                );
            } else if market_loaded {
                market_rows.push(
                    div()
                        .w_full()
                        .flex_none()
                        .py(px(8.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.))
                        .text_color(theme::text_dim())
                        .child("已加载全部结果")
                        .into_any_element(),
                );
            }
        }

        let content = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .w_full()
            .px(px(20.))
            .pb(px(12.))
            .child(market_heading)
            .child(search_box)
            .children(market_rows);
        self.render_settings_scroll(content)
    }

    fn render_settings_footer(&mut self, cx: &mut Context<Self>) -> kite_sdk::gpui::AnyElement {
        let status = if let Some(notice) = &self.notice {
            let is_error = notice.contains("失败") || notice.contains("无法") || notice.contains("错误");
            let color = if is_error { rgb(theme::WARN) } else { rgb(theme::SUCCESS) };
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(div().size(px(5.)).rounded_full().bg(color))
                .child(div().text_size(px(11.5)).text_color(color).child(notice.clone()))
                .into_any_element()
        } else {
            div()
                .text_size(px(10.5))
                .text_color(theme::white(0x26))
                .child("更改会自动保存")
                .into_any_element()
        };
        let restart_hint = self.restart_hint;
        let restart_color = if restart_hint { theme::accent() } else { theme::text_muted() };
        let restart_button = div()
            .id("settings-restart")
            .h(px(24.))
            .px(px(8.))
            .rounded(px(5.))
            .flex()
            .items_center()
            .gap(px(5.))
            .cursor_pointer()
            .border_1()
            .border_color(if restart_hint {
                theme::tint(theme::ACCENT, 0x55)
            } else {
                theme::white(0x14)
            })
            .bg(if restart_hint {
                theme::tint(theme::ACCENT, 0x22)
            } else {
                theme::white(0x07)
            })
            .hover(|style| style.bg(theme::white(0x18)))
            .on_click(cx.listener(|this: &mut Launcher, _: &ClickEvent, _window, cx| {
                this.restart_launcher(cx);
            }))
            .child(svg().path("icons/rotate.svg").size(px(11.)).text_color(restart_color))
            .child(div().text_size(px(11.)).text_color(restart_color).child("重启 Kite"))
            .into_any_element();
        div()
            .h(px(36.))
            .w_full()
            .flex_none()
            .px(px(18.))
            .flex()
            .items_center()
            .justify_between()
            .child(hint(
                "Esc",
                if self.hotkey_recording {
                    "取消录制"
                } else {
                    "返回搜索"
                },
            ))
            .child(div().flex().items_center().gap(px(10.)).child(status).child(restart_button))
            .into_any_element()
    }

    fn settings_button(&self, cx: &mut Context<Self>) -> kite_sdk::gpui::AnyElement {
        let settings_open = self.settings_open;
        div()
            .id("win-settings")
            .occlude()
            .size(px(24.))
            .flex_none()
            .rounded(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .when(settings_open, |el| {
                el.bg(theme::tint(theme::ACCENT, 0x26))
                    .border_1()
                    .border_color(theme::tint(theme::ACCENT, 0x48))
            })
            .when(!settings_open, |el| el.hover(|style| style.bg(theme::white(0x12))))
            .active(|style| style.opacity(0.7))
            .on_click(cx.listener(|this: &mut Launcher, _: &ClickEvent, window, cx| {
                if this.settings_open {
                    this.close_settings(window, cx);
                } else {
                    this.open_settings(window, cx);
                }
            }))
            .child(
                svg()
                    .path("icons/settings.svg")
                    .size(px(14.))
                    .text_color(if settings_open { theme::accent() } else { theme::text_muted() }),
            )
            .into_any_element()
    }

    fn render_settings_header(&mut self, cx: &mut Context<Self>) -> kite_sdk::gpui::AnyElement {
        let active_tab = self.settings_tab;
        let extension_count = self.extensions.len();
        let mut tabs: Vec<kite_sdk::gpui::AnyElement> = Vec::new();
        for (tab, tab_id, label) in [
            (SettingsTab::General, "settings-tab-general", "通用".to_string()),
            (
                SettingsTab::Extensions,
                "settings-tab-extensions",
                format!("扩展管理 {extension_count}"),
            ),
            (SettingsTab::Market, "settings-tab-market", "扩展商店".to_string()),
        ] {
            let active = tab == active_tab;
            tabs.push(
                div()
                    .id(tab_id)
                    .occlude()
                    .h(px(28.))
                    .px(px(12.))
                    .rounded(px(7.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .border_1()
                    .bg(if active { theme::tint(theme::ACCENT, 0x26) } else { theme::white(0x06) })
                    .border_color(if active {
                        theme::tint(theme::ACCENT, 0x50)
                    } else {
                        theme::white(0x0E)
                    })
                    .text_size(px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if active { theme::accent() } else { theme::text_muted() })
                    .hover(|style| style.bg(theme::white(0x14)))
                    .on_click(cx.listener(move |this: &mut Launcher, _: &ClickEvent, _window, cx| {
                        this.set_settings_tab(tab, cx);
                    }))
                    .child(label)
                    .into_any_element(),
            );
        }

        // The settings page lives in its own standalone window (like the
        // detached extension window), so its header carries the window
        // controls: pin, minimize and close.
        let pinned = self.settings_pinned;
        let pin_button = div()
            .id("settings-pin")
            .occlude()
            .size(px(28.))
            .rounded(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .border_1()
            .when(pinned, |el| {
                el.bg(theme::tint(theme::ACCENT, 0x2E))
                    .border_color(theme::tint(theme::ACCENT, 0x60))
            })
            .when(!pinned, |el| {
                el.border_color(theme::transparent_border())
                    .hover(|style| style.bg(theme::white(0x12)))
            })
            .active(|style| style.opacity(0.7))
            .on_click(cx.listener(|this: &mut Launcher, _: &ClickEvent, window, cx| {
                this.toggle_settings_pin(window, cx);
            }))
            .child(
                svg()
                    .path("icons/pin.svg")
                    .size(px(14.))
                    .text_color(if pinned { theme::accent() } else { theme::text_muted() }),
            );
        let min_button = div()
            .id("settings-min")
            .occlude()
            .size(px(28.))
            .rounded(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|style| style.bg(theme::white(0x12)))
            .active(|style| style.opacity(0.7))
            .on_click(cx.listener(|_this: &mut Launcher, _: &ClickEvent, window, _cx| {
                window.minimize_window();
            }))
            .child(svg().path("icons/minimize.svg").size(px(13.)).text_color(theme::text_muted()));
        let close_button = div()
            .id("settings-close")
            .occlude()
            .size(px(28.))
            .rounded(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|style| style.bg(theme::tint(theme::DANGER, 0x30)))
            .active(|style| style.opacity(0.7))
            .on_click(cx.listener(|this: &mut Launcher, _: &ClickEvent, window, cx| {
                this.hide(window, cx);
            }))
            .child(svg().path("icons/close.svg").size(px(12.)).text_color(theme::text_muted()));

        div()
            .h(px(66.))
            .w_full()
            .flex_none()
            .pt(px(12.))
            .px(px(24.))
            .pb(px(8.))
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::text())
                    .child("设置"),
            )
            .child(div().flex().items_center().gap(px(6.)).children(tabs))
            .child(div().flex_1())
            .when(pinned, |el| {
                el.child(
                    div()
                        .h(px(20.))
                        .px(px(7.))
                        .rounded(px(6.))
                        .bg(theme::tint(theme::ACCENT, 0x22))
                        .flex()
                        .items_center()
                        .text_size(px(10.))
                        .text_color(theme::accent())
                        .child("已顶置"),
                )
            })
            .child(pin_button)
            .child(min_button)
            .child(close_button)
            .into_any_element()
    }

    fn render_search(&mut self, cx: &mut Context<Self>) -> kite_sdk::gpui::AnyElement {
        if let Some(active) = &self.active_extension {
            let icon = active.icon.clone();
            let accent = active.accent;
            let name = active.name.clone();
            let keyword = active.keyword.clone();
            let settings_button = self.settings_button(cx);
            let tab = div()
                .id("extension-tab")
                .occlude()
                .h(px(38.))
                .min_w(px(0.))
                .flex()
                .items_center()
                .gap(px(8.))
                .pl(px(8.))
                .pr(px(6.))
                .rounded(px(10.))
                .bg(theme::white(0x0A))
                .border_1()
                .border_color(theme::white(0x14))
                .child(icon_tile(&icon, accent, 22., 6., 12.))
                .child(
                    div()
                        .min_w(px(0.))
                        .overflow_hidden()
                        .text_size(px(13.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::text())
                        .child(name),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(11.5))
                        .text_color(theme::text_dim())
                        .child(keyword),
                )
                .child(
                    div()
                        .id("extension-close")
                        .size(px(22.))
                        .flex_none()
                        .rounded(px(6.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|style| style.bg(theme::white(0x18)))
                        .on_click(cx.listener(|this: &mut Launcher, _: &ClickEvent, _window, cx| {
                            this.close_extension_by_user(cx);
                        }))
                        .child(svg().path("icons/close.svg").size(px(10.)).text_color(theme::text_muted())),
                );
            return div()
                .pt(px(12.))
                .px(px(12.))
                .pb(px(8.))
                .w_full()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(tab)
                .child(div().flex_1())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .child(kbd("Esc"))
                        .child(div().text_size(px(11.)).text_color(theme::text_dim()).child("返回搜索")),
                )
                .child(settings_button)
                .into_any_element();
        }
        let clear_button = if self.content.is_empty() {
            div().size(px(0.)).into_any_element()
        } else {
            div()
                .id("search-clear")
                .size(px(22.))
                .rounded(px(6.))
                .bg(theme::white(0x0A))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|style| style.bg(theme::white(0x1A)))
                .active(|style| style.opacity(0.75))
                .on_click(cx.listener(|this: &mut Launcher, _: &ClickEvent, window, cx| {
                    this.clear_query(window, cx);
                }))
                .child(svg().path("icons/close.svg").size(px(10.)).text_color(theme::text_muted()))
                .into_any_element()
        };
        let settings_button = self.settings_button(cx);

        let element = InputElement { launcher: cx.entity() };

        div()
            .pt(px(12.))
            .px(px(12.))
            .pb(px(8.))
            .w_full()
            .flex_none()
            .child(
                div()
                    .id("search-box")
                    .occlude()
                    .h(px(46.))
                    .w_full()
                    .rounded(px(8.))
                    .bg(theme::white(0x08))
                    .border_1()
                    .border_color(theme::white(0x10))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(12.))
                    .cursor_text()
                    .child(svg().path("icons/search.svg").size(px(17.)).text_color(theme::text_dim()))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .text_size(px(19.))
                            .line_height(px(28.))
                            .text_color(theme::text())
                            .font_family("Microsoft YaHei UI")
                            .child(element),
                    )
                    .child(clear_button)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .child(kbd("Alt"))
                            .child(kbd("Space")),
                    )
                    .child(settings_button),
            )
            .into_any_element()
    }

    /// Empty-query home view: favorites first, then other previously used
    /// items ordered by use count. Grid of icon + name cells with infinite
    /// scrolling in pages of `HOME_PAGE_SIZE` cells.
    fn render_home(&mut self, window: &mut Window, cx: &mut Context<Self>) -> kite_sdk::gpui::AnyElement {
        // Infinite scroll: materialize the next page when close to the bottom.
        if !self.results.is_empty() && self.results.len() < self.home_total {
            // `offset().y` is negative while scrolled down; the remaining
            // distance to the bottom is `max_offset().y + offset().y`.
            let offset_y = self.scroll_handle.offset().y;
            let max_y = self.scroll_handle.max_offset().y;
            if max_y > px(0.) && max_y + offset_y <= px(140.) {
                self.load_more_home();
            }
        }

        if self.results.is_empty() {
            return div()
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .child(
                    div()
                        .size(px(52.))
                        .rounded(px(13.))
                        .bg(theme::white(0x06))
                        .border_1()
                        .border_color(theme::white(0x0C))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(svg().path("icons/apps.svg").size(px(24.)).text_color(theme::text_dim())),
                )
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::text())
                        .child("主界面还是空的"),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme::text_dim())
                        .child("在搜索结果中右键收藏，或使用过的应用和工具，都会出现在这里"),
                )
                .into_any_element();
        }

        let width = window.viewport_size().width.as_f32();
        let cols = (((width - 24. + GRID_GAP) / (GRID_CELL_W + GRID_GAP)).floor() as usize).max(1);
        self.grid_cols = cols;

        let app_icon_images: Vec<Option<Arc<Image>>> = {
            let cache = &mut self.app_icons;
            self.results.iter().map(|item| cache.get(item)).collect()
        };
        let launcher = cx.entity();
        let mut cells: Vec<kite_sdk::gpui::AnyElement> = Vec::with_capacity(self.results.len());
        for (index, item) in self.results.iter().enumerate() {
            let selected = index == self.cursor;
            let accent = item.accent;
            let title = item.title.clone();
            let icon = item.icon.clone();
            let image = app_icon_images.get(index).and_then(|image| image.clone());
            // Favorites come first on the grid, so the index in `favorites`
            // is also the drop target position used for manual reordering.
            let favorite_position = self.settings.favorites.iter().position(|id| id == &item.id);
            let cell = div()
                .id(SharedString::from(format!("home-{index}-{}", item.id)))
                .w(px(GRID_CELL_W))
                .pt(px(10.))
                .pb(px(9.))
                .px(px(4.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(7.))
                .rounded(px(10.))
                .border_1()
                .cursor_pointer()
                .when(selected, |el| {
                    el.bg(theme::selected_row_gradient()).border_color(theme::tint(theme::ACCENT, 0x50))
                })
                .when(!selected, |el| el.border_color(theme::transparent_border()))
                .hover(|style| {
                    if selected {
                        style
                    } else {
                        style.bg(theme::white(0x07))
                    }
                })
                .on_hover(cx.listener(move |this: &mut Launcher, hovered: &bool, _window, cx| {
                    if *hovered && this.active_extension.is_none() && !this.settings_open && this.cursor != index {
                        this.cursor = index;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this: &mut Launcher, _: &ClickEvent, window, cx| {
                    if this.active_extension.is_none() && !this.settings_open && this.content.trim().is_empty() {
                        this.context_menu = None;
                        this.activate_index(index, window, cx);
                    }
                }))
                .when_some(favorite_position, |el, fav_pos| {
                    let drag = FavoriteDrag {
                        from: fav_pos,
                        title: title.clone().into(),
                        icon: icon.clone().into(),
                        accent,
                        image: image.clone(),
                    };
                    let launcher_drop = launcher.clone();
                    el.on_drag(drag, move |drag: &FavoriteDrag, _offset, _window, cx| {
                        cx.new(|_| FavoriteDragPreview {
                            title: drag.title.clone(),
                            icon: drag.icon.clone(),
                            accent: drag.accent,
                            image: drag.image.clone(),
                        })
                    })
                    .drag_over::<FavoriteDrag>(move |style: StyleRefinement, drag: &FavoriteDrag, _, _| {
                        if drag.from == fav_pos {
                            style
                        } else {
                            style
                                .bg(theme::tint(theme::ACCENT, 0x22))
                                .border_color(theme::tint(theme::ACCENT, 0x90))
                        }
                    })
                    .on_drop::<FavoriteDrag>(move |drag: &FavoriteDrag, _window, cx| {
                        let from = drag.from;
                        launcher_drop.update(cx, |this, cx| this.move_favorite(from, fav_pos, cx));
                    })
                })
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this: &mut Launcher, event: &MouseDownEvent, _window, cx| {
                        if this.active_extension.is_some() || this.settings_open {
                            return;
                        }
                        let can_open_menu = this.results.get(index).is_some_and(supports_context_menu);
                        if !can_open_menu {
                            this.context_menu = None;
                            cx.notify();
                            return;
                        }
                        this.cursor = index;
                        this.context_menu = Some(ContextMenuState {
                            index,
                            position: event.position,
                        });
                        cx.notify();
                    }),
                )
                .child(match image {
                    Some(image) => img(image).size(px(44.)).flex_none().rounded(px(9.)).into_any_element(),
                    None => icon_tile(&icon, accent, 44., 9., 18.),
                })
                .child(
                    div()
                        .w_full()
                        .truncate()
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme::text())
                        .text_center()
                        .child(title),
                );
            cells.push(cell.into_any_element());
        }

        let scroll_handle = self.scroll_handle.clone();
        div()
            .id("home-scroll")
            .flex()
            .flex_wrap()
            .items_start()
            .content_start()
            .justify_center()
            .gap(px(GRID_GAP))
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_y_scroll()
            .track_scroll(&scroll_handle)
            .px(px(12.))
            .pb(px(10.))
            .children(cells)
            .into_any_element()
    }

    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> kite_sdk::gpui::AnyElement {
        if let Some(active) = &self.active_extension {
            let view = active.view.clone();
            return div()
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .px(px(12.))
                .pb(px(10.))
                .flex()
                .flex_col()
                .child(ExtensionInputElement { launcher: cx.entity() })
                .child(
                    div()
                        .flex_1()
                        .min_h(px(0.))
                        .w_full()
                        .rounded(px(8.))
                        .overflow_hidden()
                        .border_1()
                        .border_color(theme::white(0x0C))
                        .bg(theme::panel_background())
                        .child(view),
                )
                .into_any_element();
        }

        if self.content.trim().is_empty() {
            return self.render_home(window, cx);
        }

        if self.results.is_empty() {
            let query = self.content.trim().to_string();
            let (title, hint) = if query.is_empty() {
                ("这里空空如也".to_string(), "输入其它关键字试试")
            } else {
                (
                    format!("没有找到「{}」", query),
                    "试试应用名、拼音首字母，或输入 mon / timer 后按回车打开扩展",
                )
            };
            return div()
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .child(
                    div()
                        .size(px(44.))
                        .rounded(px(8.))
                        .bg(theme::white(0x06))
                        .border_1()
                        .border_color(theme::white(0x0C))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(svg().path("icons/search.svg").size(px(19.)).text_color(theme::text_dim())),
                )
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::text())
                        .child(title),
                )
                .child(div().text_size(px(12.)).text_color(theme::text_dim()).child(hint))
                .into_any_element();
        }

        let app_icon_images: Vec<Option<Arc<Image>>> = {
            let cache = &mut self.app_icons;
            self.results.iter().map(|item| cache.get(item)).collect()
        };
        let mut rows: Vec<kite_sdk::gpui::AnyElement> = Vec::with_capacity(self.results.len());
        for (index, item) in self.results.iter().enumerate() {
            let selected = index == self.cursor;
            let is_calc = item.category == Category::Calculator;
            let accent = item.accent;
            let title = item.title.clone();
            let subtitle = item.subtitle.clone();
            let icon = item.icon.clone();
            let category_label = item.category.label();
            let category_chip = div()
                .h(px(20.))
                .px(px(8.))
                .rounded(px(4.))
                .flex()
                .items_center()
                .text_size(px(10.5))
                .font_weight(FontWeight::MEDIUM)
                .bg(if is_calc {
                    theme::tint(accent, 0x22)
                } else {
                    theme::white(0x07)
                })
                .text_color(if is_calc { rgb(accent) } else { theme::text_dim() })
                .child(category_label);

            let row_id = SharedString::from(format!("row-{index}-{}", item.id));
            let row = div()
                .id(row_id)
                .relative()
                .h(px(54.))
                .w_full()
                .flex_none()
                .rounded(px(8.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(12.))
                .cursor_pointer()
                .border_1()
                .when(selected, |el| {
                    el.bg(theme::selected_row_gradient()).border_color(theme::tint(theme::ACCENT, 0x50))
                })
                .when(!selected, |el| el.border_color(theme::transparent_border()))
                .hover(|style| {
                    if selected {
                        style
                    } else {
                        style.bg(theme::white(0x07))
                    }
                })
                .when(selected, |el| {
                    el.child(
                        div()
                            .absolute()
                            .left(px(0.))
                            .top(px(16.))
                            .w(px(3.))
                            .h(px(22.))
                            .rounded_full()
                            .bg(theme::accent_gradient()),
                    )
                })
                .on_hover(cx.listener(move |this: &mut Launcher, hovered: &bool, _window, cx| {
                    if *hovered && this.active_extension.is_none() && this.cursor != index {
                        this.cursor = index;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this: &mut Launcher, _: &ClickEvent, window, cx| {
                    if this.active_extension.is_none() && !this.settings_open {
                        this.context_menu = None;
                        this.activate_index(index, window, cx);
                    }
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this: &mut Launcher, event: &MouseDownEvent, _window, cx| {
                        if this.active_extension.is_some() || this.settings_open {
                            return;
                        }
                        let can_open_menu = this.results.get(index).is_some_and(supports_context_menu);
                        if !can_open_menu {
                            this.context_menu = None;
                            cx.notify();
                            return;
                        }
                        this.cursor = index;
                        this.context_menu = Some(ContextMenuState {
                            index,
                            position: event.position,
                        });
                        cx.notify();
                    }),
                )
                .child(match app_icon_images.get(index).and_then(|image| image.clone()) {
                    Some(image) => img(image)
                        .size(px(36.))
                        .flex_none()
                        .rounded(px(6.))
                        .into_any_element(),
                    None => icon_tile(&icon, accent, 36., 6., 15.),
                })
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .w_full()
                                .truncate()
                                .text_size(px(14.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::text())
                                .child(title),
                        )
                        .child(
                            div()
                                .w_full()
                                .truncate()
                                .text_size(px(11.5))
                                .text_color(theme::text_muted())
                                .child(subtitle),
                        ),
                )
                .child(category_chip)
                .child(if selected {
                    svg()
                        .path("icons/enter.svg")
                        .size(px(15.))
                        .text_color(theme::accent())
                        .into_any_element()
                } else {
                    div().size(px(15.)).into_any_element()
                });
            rows.push(row.into_any_element());
        }

        let scroll_handle = self.scroll_handle.clone();
        div()
            .id("results-scroll")
            .flex()
            .flex_col()
            .gap(px(2.))
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_y_scroll()
            .track_scroll(&scroll_handle)
            .px(px(10.))
            .pb(px(10.))
            .children(rows)
            .into_any_element()
    }

    fn run_context_action(
        &mut self,
        kind: ContextAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = self.context_menu.take() else {
            return;
        };
        let Some(item) = self.results.get(menu.index).cloned() else {
            cx.notify();
            return;
        };
        if matches!(kind, ContextAction::ToggleFavorite) {
            self.toggle_favorite(&item, cx);
            return;
        }
        let action = item.action.clone();
        match kind {
            ContextAction::ToggleFavorite => unreachable!(),
            ContextAction::Reveal => {
                let status = format!("正在打开 {} 的位置", item.title);
                self.launch_in_background(window, cx, None, status, move || {
                    kite_core::launch::reveal_in_explorer(&action)
                });
            }
            ContextAction::RunAsAdmin => {
                let usage_id = item.id.clone();
                let status = format!("正在以管理员身份启动 {}", item.title);
                self.launch_in_background(window, cx, Some(usage_id), status, move || {
                    kite_core::launch::run_as_admin(&action)
                });
            }
        }
    }

    /// Add or remove `item` from the persisted favorites list. On the home
    /// grid the list is reordered immediately; search results stay untouched
    /// so the scroll position and cursor do not jump.
    fn toggle_favorite(&mut self, item: &SearchItem, cx: &mut Context<Self>) {
        if !can_favorite_item(item) {
            return;
        }
        if let Some(position) = self.settings.favorites.iter().position(|id| id == &item.id) {
            self.settings.favorites.remove(position);
            self.settings.save();
            self.notice = Some(format!("已移除收藏：{}", item.title));
        } else {
            self.settings.favorites.push(item.id.clone());
            self.settings.save();
            self.notice = Some(format!("已收藏：{}", item.title));
        }
        if self.content.trim().is_empty() {
            self.reload_home();
        }
        cx.notify();
    }

    /// Reorder favorites after a drag on the home grid. Both indices address
    /// `settings.favorites`; the moved item keeps the cursor.
    fn move_favorite(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let len = self.settings.favorites.len();
        if from >= len || to >= len || from == to {
            return;
        }
        let id = self.settings.favorites.remove(from);
        self.settings.favorites.insert(to, id);
        self.settings.save();
        if self.content.trim().is_empty() {
            self.reload_home();
            let moved = self.settings.favorites[to].clone();
            if let Some(index) = self.results.iter().position(|item| item.id == moved) {
                self.cursor = index;
            }
            self.notice = Some("已调整收藏顺序".to_string());
        }
        cx.notify();
    }

    fn render_context_menu(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<kite_sdk::gpui::AnyElement> {
        let menu = self.context_menu?;
        let item = self.results.get(menu.index)?.clone();
        if !supports_context_menu(&item) {
            return None;
        }
        let action = item.action.clone();
        let can_favorite = can_favorite_item(&item);
        let is_favorite = self.settings.favorites.iter().any(|id| id == &item.id);
        let can_reveal = matches!(action, Action::LaunchShortcut(_) | Action::Spawn { .. });
        let can_admin = can_reveal;
        let rows = (can_favorite as usize) + (can_reveal as usize) + (can_admin as usize);
        if rows == 0 {
            return None;
        }
        let viewport = window.viewport_size();
        let menu_w = 188.0_f32;
        let menu_h = 10.0 + rows as f32 * 32.0 + (rows.saturating_sub(1)) as f32 * 2.0;
        let x = menu
            .position
            .x
            .as_f32()
            .min(viewport.width.as_f32() - menu_w - 8.0)
            .max(8.0);
        let y = menu
            .position
            .y
            .as_f32()
            .min(viewport.height.as_f32() - menu_h - 8.0)
            .max(8.0);

        let mut menu_el = div()
            .id("context-menu")
            .occlude()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(menu_w))
            .py(px(5.))
            .px(px(5.))
            .rounded(px(8.))
            .bg(theme::panel_background())
            .border_1()
            .border_color(theme::white(0x1E))
            .flex()
            .flex_col()
            .gap(px(2.));

        if can_favorite {
            let (favorite_id, favorite_label) = if is_favorite {
                ("ctx-unfavorite", "取消收藏")
            } else {
                ("ctx-favorite", "收藏")
            };
            let icon_color = if is_favorite { theme::accent() } else { theme::text_muted() };
            menu_el = menu_el.child(
                div()
                    .id(favorite_id)
                    .occlude()
                    .h(px(32.))
                    .w_full()
                    .px(px(8.))
                    .rounded(px(5.))
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .cursor_pointer()
                    .hover(|style| style.bg(theme::white(0x10)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this: &mut Launcher, _: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.run_context_action(ContextAction::ToggleFavorite, window, cx);
                        }),
                    )
                    .child(svg().path("icons/star.svg").size(px(14.)).text_color(icon_color))
                    .child(div().text_size(px(12.5)).text_color(theme::text()).child(favorite_label)),
            );
        }

        if can_reveal {
            menu_el = menu_el.child(
                div()
                    .id("ctx-reveal")
                    .occlude()
                    .h(px(32.))
                    .w_full()
                    .px(px(8.))
                    .rounded(px(5.))
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .cursor_pointer()
                    .hover(|style| style.bg(theme::white(0x10)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this: &mut Launcher, _: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.run_context_action(ContextAction::Reveal, window, cx);
                        }),
                    )
                    .child(svg().path("icons/folder.svg").size(px(14.)).text_color(theme::text_muted()))
                    .child(div().text_size(px(12.5)).text_color(theme::text()).child("打开文件位置")),
            );
        }
        if can_admin {
            menu_el = menu_el.child(
                div()
                    .id("ctx-admin")
                    .occlude()
                    .h(px(32.))
                    .w_full()
                    .px(px(8.))
                    .rounded(px(5.))
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .cursor_pointer()
                    .hover(|style| style.bg(theme::white(0x10)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this: &mut Launcher, _: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.run_context_action(ContextAction::RunAsAdmin, window, cx);
                        }),
                    )
                    .child(svg().path("icons/shield.svg").size(px(14.)).text_color(theme::text_muted()))
                    .child(div().text_size(px(12.5)).text_color(theme::text()).child("以管理员身份启动")),
            );
        }
        Some(menu_el.into_any_element())
    }

    /// Bottom-right toast shown while an asynchronous launch is in flight:
    /// three pulsing dots followed by the status text, so the user can tell
    /// the launcher is busy starting the app before it hides itself.
    fn render_launching_toast(&self, status: &str) -> kite_sdk::gpui::AnyElement {
        let accent = theme::accent();
        let dots = div().flex().items_center().gap(px(3.)).with_animation(
            "kite-launching-dots",
            Animation::new(Duration::from_millis(900)).repeat(),
            move |element, delta| {
                let mut row = element;
                for index in 0..3 {
                    let phase = (delta + index as f32 / 6.0) % 1.0;
                    let wave = 0.5 - 0.5 * (phase * std::f32::consts::TAU).cos();
                    row = row.child(
                        div()
                            .size(px(5.))
                            .rounded_full()
                            .bg(accent)
                            .opacity(0.25 + 0.75 * wave),
                    );
                }
                row
            },
        );
        div()
            .id("kite-launching")
            .absolute()
            .bottom(px(10.))
            .right(px(12.))
            .h(px(28.))
            .px(px(10.))
            .rounded(px(6.))
            .bg(rgb(0x151B2B))
            .border_1()
            .border_color(theme::white(0x1C))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(dots)
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(theme::text())
                    .child(status.to_string()),
            )
            .into_any_element()
    }

    fn render_toast(&mut self, _cx: &mut Context<Self>) -> Option<kite_sdk::gpui::AnyElement> {
        if self.settings_open {
            return None;
        }
        if let Some(status) = &self.launching {
            return Some(self.render_launching_toast(status));
        }
        let (text, is_error) = if let Some(notice) = &self.notice {
            let is_error = notice.contains("失败")
                || notice.contains("无法")
                || notice.contains("错误")
                || notice.contains("取消")
                || notice.contains("不支持");
            (notice.clone(), is_error)
        } else if !self.extension_errors.is_empty() {
            (format!("{} 个扩展加载失败，可在设置中查看", self.extension_errors.len()), true)
        } else if let Some(error) = &self.hotkey_error {
            (error.clone(), true)
        } else {
            return None;
        };
        let color = if is_error { rgb(theme::WARN) } else { rgb(theme::SUCCESS) };
        Some(
            div()
                .id("kite-toast")
                .absolute()
                .bottom(px(10.))
                .right(px(12.))
                .h(px(28.))
                .px(px(10.))
                .rounded(px(6.))
                .bg(rgb(0x151B2B))
                .border_1()
                .border_color(theme::white(0x1C))
                .flex()
                .items_center()
                .gap(px(6.))
                .child(div().size(px(5.)).rounded_full().bg(color))
                .child(div().text_size(px(11.5)).text_color(color).child(text))
                .into_any_element(),
        )
    }

    fn render_card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> kite_sdk::gpui::AnyElement {
        if self.size_dirty {
            self.size_dirty = false;
            let target_height = if self.active_extension.is_some() || self.settings_open {
                WIN_H_EXT
            } else {
                WIN_H_COMPACT
            };
            let current = window.viewport_size();
            let width = if current.width.as_f32() > 200.0 {
                current.width
            } else {
                px(WIN_W)
            };
            if (current.height.as_f32() - target_height).abs() > 1.0 {
                window.resize(size(width, px(target_height)));
            }
        }
        if self.refocus_requested {
            self.refocus_requested = false;
            let focus = self.focus_handle.clone();
            window.defer(cx, move |window, cx| {
                window.focus(&focus, cx);
            });
        }

        // Whole header band is a native caption drag region (HTCAPTION via
        // WindowControlArea::Drag). Interactive controls inside the band
        // (search box, tabs, buttons) call `.occlude()` so they stay clickable;
        // everything else — title, paddings, spacers — moves the window.
        let header_height = if self.settings_open {
            66.
        } else if self.active_extension.is_some() {
            58.
        } else {
            66.
        };
        let card = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .w_full()
            .min_h(px(0.))
            .rounded(px(12.))
            .overflow_hidden()
            .bg(theme::card_background())
            .border_1()
            .border_color(theme::white(0x16))
            .child(
                div()
                    .id("title-drag")
                    .window_control_area(WindowControlArea::Drag)
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .right(px(0.))
                    .h(px(header_height)),
            );

        if self.settings_open {
            let header = self.render_settings_header(cx);
            let body = self.render_settings(cx);
            let footer = self.render_settings_footer(cx);
            return card.child(header).child(body).child(footer).into_any_element();
        }

        let search = self.render_search(cx);
        let body = self.render_body(window, cx);
        card.child(search).child(body).into_any_element()
    }
}

impl EntityInputHandler for Launcher {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        if self.active_extension.is_some() {
            actual_range.replace(0..0);
            return Some(String::new());
        }
        if self.settings_open {
            let query = self
                .active_settings_field()
                .map(|field| self.settings_query(field).to_string())
                .unwrap_or_default();
            let len = query.encode_utf16().count();
            actual_range.replace(0..len);
            return Some(query);
        }
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        if self.active_extension.is_some() {
            return Some(UTF16Selection {
                range: 0..0,
                reversed: false,
            });
        }
        if self.settings_open {
            let len = self
                .active_settings_field()
                .map(|field| self.settings_query(field).encode_utf16().count())
                .unwrap_or(0);
            return Some(UTF16Selection {
                range: len..len,
                reversed: false,
            });
        }
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_extension.is_some() {
            return;
        }
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> Option<usize> {
        if self.active_extension.is_some() {
            return Some(0);
        }
        if self.settings_open {
            let len = self
                .active_settings_field()
                .map(|field| self.settings_query(field).encode_utf16().count())
                .unwrap_or(0);
            return Some(len);
        }
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(&self, _window: &mut Window, _cx: &mut Context<Self>) -> Option<Range<usize>> {
        if self.active_extension.is_some() {
            return None;
        }
        if self.settings_open {
            let field = self.active_settings_field()?;
            let range = self.settings_marked_range(field)?;
            let query = self.settings_query(field);
            let start = query[..range.start.min(query.len())].encode_utf16().count();
            let end = start
                + query[range.start.min(query.len())..range.end.min(query.len())]
                    .encode_utf16()
                    .count();
            return Some(start..end);
        }
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_extension.is_some() {
            return;
        }
        if self.settings_open {
            if let Some(field) = self.active_settings_field() {
                if self.take_settings_marked_range(field).is_some() {
                    cx.notify();
                }
            }
            return;
        }
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        self.refresh_after_edit(cx);
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_extension.is_some() {
            self.forward_extension_input(input_element::INPUT_TEXT, new_text, cx);
            return;
        }
        if self.settings_open {
            if let Some(field) = self.active_settings_field() {
                self.replace_settings_query(field, new_text, false, cx);
            }
            return;
        }
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());
        let new_text = new_text.replace(['\n', '\r'], " ");
        self.content =
            (self.content[0..range.start].to_owned() + &new_text + &self.content[range.end..]).into();
        let caret = range.start + new_text.len();
        self.selected_range = caret..caret;
        self.selection_reversed = false;
        self.marked_range.take();
        window.notify_text_input_changed(&self.focus_handle);
        self.refresh_after_edit(cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_extension.is_some() {
            // IME composition (preedit) updates arrive here; forwarding them
            // would insert every intermediate pinyin string into the
            // extension. Only the committed result (delivered through
            // `replace_text_in_range`) is forwarded.
            return;
        }
        if self.settings_open {
            // IME preedit: replace the previous composition range instead of
            // appending, so pinyin updates are not duplicated.
            if let Some(field) = self.active_settings_field() {
                self.replace_settings_query(field, new_text, true, cx);
            }
            return;
        }
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());
        let new_text = new_text.replace(['\n', '\r'], " ");
        self.content =
            (self.content[0..range.start].to_owned() + &new_text + &self.content[range.end..]).into();
        if !new_text.is_empty() {
            self.marked_range = Some(range.start..range.start + new_text.len());
        } else {
            self.marked_range = None;
        }
        let insertion_start_utf16 = self.offset_to_utf16(range.start);
        let inserted_length_utf16 = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|selected| {
                self.range_from_utf16(
                    &(insertion_start_utf16 + selected.start.min(inserted_length_utf16)
                        ..insertion_start_utf16 + selected.end.min(inserted_length_utf16)),
                )
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.selection_reversed = false;
        window.notify_text_input_changed(&self.focus_handle);
        self.refresh_after_edit(cx);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<kite_sdk::gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<kite_sdk::gpui::Pixels>> {
        if self.active_extension.is_some() {
            // Extensions render their own caret; report it so the IME
            // candidate window appears next to it instead of a screen corner.
            let [x, y, width, height] = self.extension_caret_bounds(cx)?;
            return Some(Bounds::from_corners(
                point(px(x), px(y)),
                point(px(x + width.max(1.0)), px(y + height.max(1.0))),
            ));
        }
        if self.settings_open {
            // Settings search box: the caret sits at the end of the query.
            let field = self.active_settings_field()?;
            let target = match field {
                SettingsField::Market => self.market_last_bounds?,
                SettingsField::Installed => self.installed_last_bounds?,
            };
            let query = self.settings_query(field).to_string();
            let index = utf16_to_byte_offset(&query, range_utf16.end);
            let x = caret_x_for_text(&query, index, px(12.5), window);
            return Some(Bounds::from_corners(
                point(target.left() + px(x), target.top()),
                point(target.left() + px(x) + px(1.), target.bottom()),
            ));
        }
        let range = self.range_from_utf16(&range_utf16);
        let x = match self.last_layout.as_ref() {
            Some(line) if line.text == self.content => line.x_for_index(range.start).as_f32(),
            _ => {
                // The cached layout is stale (or shows the placeholder while
                // the query is empty); measure the query directly so the IME
                // candidate window still lands next to the caret.
                let content = self.content.to_string();
                let font_size = window.text_style().font_size.to_pixels(window.rem_size());
                caret_x_for_text(&content, range.start, font_size, window)
            }
        };
        Some(Bounds::from_corners(
            point(bounds.left() + px(x), bounds.top()),
            point(bounds.left() + px(x) + px(1.), bounds.bottom()),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<kite_sdk::gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<kite_sdk::gpui::Pixels>> {
        self.bounds_for_range(range_utf16, bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        point: Point<kite_sdk::gpui::Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        if self.settings_open || self.active_extension.is_some() {
            return None;
        }
        let line_point = self.last_bounds?.localize(&point)?;
        let last_layout = self.last_layout.as_ref()?;
        if last_layout.text != self.content {
            return None;
        }
        let utf8_index = last_layout.closest_index_for_x(line_point.x);
        Some(self.offset_to_utf16(utf8_index))
    }
}

impl Render for FavoriteDragPreview {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(GRID_CELL_W))
            .pt(px(10.))
            .pb(px(9.))
            .px(px(4.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(7.))
            .rounded(px(10.))
            .bg(theme::panel_background())
            .border_1()
            .border_color(theme::tint(theme::ACCENT, 0x70))
            .opacity(0.9)
            .child(match self.image.clone() {
                Some(image) => img(image).size(px(44.)).flex_none().rounded(px(9.)).into_any_element(),
                None => icon_tile(&self.icon, self.accent, 44., 9., 18.),
            })
            .child(
                div()
                    .w_full()
                    .truncate()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::text())
                    .text_center()
                    .child(self.title.clone()),
            )
    }
}

impl Focusable for Launcher {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Launcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.bootstrapped {
            self.bootstrapped = true;
            hitkit::prepare_window(window, false);
            if self.start_hidden {
                self.hidden = true;
                hitkit::hide_window(window);
            } else {
                // Same code path as a later summon: centered on the monitor
                // under the cursor, on the work area.
                hitkit::center_on_cursor_monitor(window, WIN_H_COMPACT);
            }
            let subscription = cx.observe_window_activation(window, |this, window, cx| {
                // Clicking outside the launcher dismisses it, just like a
                // native spotlight panel. Plugin views run in the same window,
                // so this never interferes with extension interaction. The
                // standalone settings window stays open like a detached
                // extension window so files can be dragged in from Explorer.
                if !window.is_window_active() && !this.hidden && !this.settings_open {
                    this.hide(window, cx);
                }
            });
            self._activation_sub = Some(subscription);
            self.refocus_requested = true;
        }

        let card = self.render_card(window, cx);
        let focus_handle = self.focus_handle.clone();

        let mut overlay: Vec<kite_sdk::gpui::AnyElement> = Vec::new();
        if let Some(menu) = self.render_context_menu(window, cx) {
            overlay.push(
                div()
                    .id("ctx-backdrop")
                    .occlude()
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .right(px(0.))
                    .bottom(px(0.))
                    .bg(theme::black(0x01))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this: &mut Launcher, _: &MouseDownEvent, _window, cx| {
                        if this.context_menu.take().is_some() {
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(MouseButton::Right, cx.listener(|this: &mut Launcher, _: &MouseDownEvent, _window, cx| {
                        if this.context_menu.take().is_some() {
                            cx.notify();
                        }
                    }))
                    .into_any_element(),
            );
            overlay.push(menu);
        }
        if self.context_menu.is_none() {
            if let Some(toast) = self.render_toast(cx) {
                overlay.push(toast);
            }
        }

        // Full-window drop target for installing extensions from local .zip /
        // .dll files dragged in from Explorer. It is painted last so its
        // hitbox is hovered everywhere in the window (even over `.occlude()`
        // controls); it has normal hitbox behavior and stays transparent
        // unless a file drag is in progress, so it never steals clicks.
        let dragging_files = cx.active_drag_is::<ExternalPaths>();
        let drop_overlay = div()
            .id("ext-drop-overlay")
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .right(px(0.))
            .bottom(px(0.))
            .rounded(px(12.))
            .hover(|style| style)
            .on_drop::<ExternalPaths>(cx.listener(
                |this: &mut Launcher, paths: &ExternalPaths, _window, cx| {
                    this.install_local_paths(paths.paths().to_vec(), cx);
                },
            ))
            .when(dragging_files, |el| {
                el.border_1()
                    .border_color(theme::tint(theme::ACCENT, 0xA0))
                    .bg(theme::tint(theme::ACCENT, 0x22))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(8.))
                            .px(px(28.))
                            .py(px(20.))
                            .rounded(px(14.))
                            .bg(rgb(0x151B2B))
                            .border_1()
                            .border_color(theme::white(0x22))
                            .child(
                                div()
                                    .size(px(44.))
                                    .rounded(px(12.))
                                    .bg(theme::tint(theme::ACCENT, 0x2A))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        svg()
                                            .path("icons/archive.svg")
                                            .size(px(22.))
                                            .text_color(theme::accent()),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme::text())
                                    .child("松开以安装扩展"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(theme::text_muted())
                                    .child("支持 .zip 安装包或 .dll 扩展文件"),
                            ),
                    )
            });
        overlay.push(drop_overlay.into_any_element());

        div()
            .id("kite-root")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .font_family("Microsoft YaHei UI")
            .text_size(px(14.))
            .text_color(theme::text())
            .track_focus(&focus_handle)
            .on_action(cx.listener(Self::on_detach))
            .on_action(cx.listener(Self::on_up))
            .on_action(cx.listener(Self::on_down))
            .on_action(cx.listener(Self::on_activate))
            .on_action(cx.listener(Self::on_dismiss))
            .on_action(cx.listener(Self::on_backspace))
            .on_action(cx.listener(Self::on_delete))
            .on_action(cx.listener(Self::on_left))
            .on_action(cx.listener(Self::on_right))
            .on_action(cx.listener(Self::on_select_left))
            .on_action(cx.listener(Self::on_select_right))
            .on_action(cx.listener(Self::on_select_all))
            .on_action(cx.listener(Self::on_home))
            .on_action(cx.listener(Self::on_end))
            .on_action(cx.listener(Self::on_paste))
            .on_action(cx.listener(Self::on_copy))
            .on_action(cx.listener(Self::on_cut))
            .child(card)
            .children(overlay)
    }
}

// ---------------------------------------------------------------------------
// Small presentational helpers
// ---------------------------------------------------------------------------

/// A keyboard-key hint chip used for shortcuts and key hints.
fn kbd(label: impl Into<SharedString>) -> impl IntoElement {
    div()
        .h(px(20.))
        .px(px(6.))
        .rounded(px(4.))
        .bg(theme::white(0x0A))
        .border_1()
        .border_color(theme::white(0x12))
        .flex()
        .items_center()
        .justify_center()
        .font_family("Segoe UI")
        .text_size(px(10.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme::text_muted())
        .child(label.into())
}

/// Footer hint: a key chip followed by its action label.
fn hint(key: &'static str, label: &'static str) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(5.))
        .child(kbd(key))
        .child(
            div()
                .text_size(px(11.))
                .text_color(theme::text_dim())
                .child(label),
        )
}

/// Tinted glass icon tile showing an embedded SVG icon (`icons/...`) or a
/// single glyph as fallback.
pub(crate) fn icon_tile(icon: &str, accent: u32, size_px: f32, radius: f32, font_size: f32) -> kite_sdk::gpui::AnyElement {
    let glyph: kite_sdk::gpui::AnyElement = if icon.starts_with("icons/") {
        svg()
            .path(SharedString::from(icon.to_string()))
            .size(px(size_px * 0.56))
            .text_color(rgb(accent))
            .into_any_element()
    } else {
        div()
            .text_size(px(font_size))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(accent))
            .child(icon.to_string())
            .into_any_element()
    };
    div()
        .size(px(size_px))
        .flex_none()
        .rounded(px(radius))
        .bg(theme::tint(accent, 0x26))
        .border_1()
        .border_color(theme::tint(accent, 0x40))
        .flex()
        .items_center()
        .justify_center()
        .child(glyph)
        .into_any_element()
}

/// Small section caption used by the settings page.
fn section_title(title: &str) -> impl IntoElement {
    div()
        .pt(px(4.))
        .pb(px(1.))
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::text_dim())
        .child(title.to_string())
}

/// Compact action button used by the settings page.
fn settings_button(
    id: &'static str,
    label: String,
    primary: bool,
    disabled: bool,
    action: fn(&mut Launcher, &mut Context<Launcher>),
    cx: &mut Context<Launcher>,
) -> kite_sdk::gpui::AnyElement {
    let mut button = div()
        .id(id)
        .h(px(28.))
        .px(px(12.))
        .flex_none()
        .rounded(px(6.))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .border_1()
        .child(label);
    if primary {
        button = button
            .bg(theme::accent_gradient())
            .border_color(theme::transparent_border())
            .text_color(theme::white(0xFF));
    } else {
        button = button
            .bg(theme::white(0x08))
            .border_color(theme::white(0x14))
            .text_color(theme::text());
    }
    if disabled {
        button = button.opacity(0.55);
    } else if primary {
        button = button
            .cursor_pointer()
            .hover(|style| style.opacity(0.85))
            .on_click(cx.listener(move |this: &mut Launcher, _: &ClickEvent, _window, cx| {
                action(this, cx)
            }));
    } else {
        button = button
            .cursor_pointer()
            .hover(|style| style.bg(theme::white(0x12)))
            .on_click(cx.listener(move |this: &mut Launcher, _: &ClickEvent, _window, cx| {
                action(this, cx)
            }));
    }
    button.into_any_element()
}

/// Mouse selection handling for the text input. GPUI calls these on the focused
/// input handler entity registered by `InputElement`.
impl Launcher {
    pub(crate) fn begin_selection(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.button != MouseButton::Left {
            return;
        }
        self.is_selecting = true;
        window.request_virtual_keyboard();
        let index = self.index_for_mouse_position(event.position);
        if event.modifiers.shift {
            self.select_to(index, window, cx);
        } else {
            self.move_to(index, window, cx);
        }
    }

    pub(crate) fn update_selection(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_selecting {
            let index = self.index_for_mouse_position(event.position);
            self.select_to(index, window, cx);
        }
    }

    pub(crate) fn end_selection(&mut self, _: &MouseUpEvent, _window: &mut Window, _cx: &mut Context<Self>) {
        self.is_selecting = false;
    }
}
