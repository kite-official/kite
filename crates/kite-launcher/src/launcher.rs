//! Launcher application state, event handling and domain logic.
//!
//! All UI state is plain data on [`LauncherApp`]; the immediate-mode drawing
//! lives in [`crate::ui`] (main panel) and [`crate::ui_settings`] (settings and
//! detached-extension windows). Background work (app scans, marketplace
//! requests, installs, updates, launches) runs on plain threads and reports
//! back through the [`AppMsg`] channel plus the CPUI [`Waker`].

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use cpui::{App, AppControl, Appearance, Locale, Options, Waker, Window};
use kite_core::indexer;
use kite_core::search::{Action, Category, SearchItem};
use kite_core::settings_data;
use kite_core::usage::UsageStore;
use kite_core::{rank, uwp};

use crate::hotkey::{self, Hotkey};
use crate::icons::AppIcons;
use crate::market::{self, MarketSort};
use crate::plugins::{self, HostBridge, HostCommand, PluginHost};
use crate::settings::{self, AppSettings, ThemePref};
use crate::sys;
use crate::theme;
use crate::tray::{TrayCommand, TrayIcon};
use crate::update;

// Window geometry (logical pixels). The card fills the whole window; the
// window is transparent only outside the rounded corners.
pub const WIN_W: f32 = 780.0;
pub const WIN_H_COMPACT: f32 = 514.0;
pub const WIN_H_EXT: f32 = 684.0;
pub const SETTINGS_W: f32 = 780.0;
/// Same height as the old GPUI settings window (`WIN_H_EXT`, 780 × 684).
pub const SETTINGS_H: f32 = 684.0;
pub const DETACHED_W: f32 = 920.0;
pub const DETACHED_H: f32 = 680.0;
pub const MAX_RESULTS: usize = 80;
pub const HOME_PAGE_SIZE: usize = 48;
/// Minimum interval between background `Get-StartApps` lookups (the Start
/// Menu shortcut scan itself always runs, since it is a cheap directory walk).
const START_APPS_REFRESH_INTERVAL: Duration = Duration::from_secs(3);
/// Prompt copied from the extension store entries so users can paste it into
/// any AI agent together with their feature request.
pub const GUIDE_PROMPT: &str = "根据 https://kite-official.github.io/GUIDE.md 指引，开发一款 kite 插件，需求如下。\n<你的需求写这里>";

/// The CPUI window id of the standalone settings window.
pub fn settings_window() -> Window {
    Window::named("settings")
}

/// The CPUI window id of a detached extension window.
pub fn detached_window(ext_index: usize) -> Window {
    Window::named(("kite-detached", ext_index))
}

// ---------------------------------------------------------------------------
// Small enums / plain data
// ---------------------------------------------------------------------------

/// Category filter tabs of the main panel (Tab / Shift+Tab cycles them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CategoryTab {
    All,
    App,
    Tool,
    Setting,
    Extension,
}

impl CategoryTab {
    pub const ALL: [CategoryTab; 5] = [
        CategoryTab::All,
        CategoryTab::App,
        CategoryTab::Tool,
        CategoryTab::Setting,
        CategoryTab::Extension,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CategoryTab::All => "全部",
            CategoryTab::App => "应用",
            CategoryTab::Tool => "工具",
            CategoryTab::Setting => "设置",
            CategoryTab::Extension => "扩展",
        }
    }

    /// Whether an item of `category` is visible under this tab. The calculator
    /// entry lives in "全部" only; built-in commands count as 工具.
    pub fn matches(self, category: Category) -> bool {
        match self {
            CategoryTab::All => true,
            CategoryTab::App => category == Category::App,
            CategoryTab::Tool => matches!(category, Category::Tool | Category::Command),
            CategoryTab::Setting => category == Category::Setting,
            CategoryTab::Extension => category == Category::Extension,
            #[allow(unreachable_patterns)]
            _ => false,
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|t| *t == self).unwrap_or(0)
    }

    pub fn next(self) -> CategoryTab {
        let i = self.index();
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    pub fn previous(self) -> CategoryTab {
        let i = self.index();
        Self::ALL[(i + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    /// 扩展管理：已安装的扩展
    Extensions,
    /// 扩展商店：GitHub `kite-ext` 主题仓库
    Market,
}

impl SettingsTab {
    pub const ALL: [SettingsTab; 3] = [
        SettingsTab::General,
        SettingsTab::Extensions,
        SettingsTab::Market,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SettingsTab::General => "常规",
            SettingsTab::Extensions => "扩展管理",
            SettingsTab::Market => "扩展商店",
        }
    }
}

/// Latest release version lookup for a repository in the marketplace.
#[derive(Clone, Debug)]
pub enum VersionState {
    /// Request is queued or in flight.
    Loading,
    /// Normalized version without leading `v` (e.g. `0.1.2`).
    Ready(String),
    /// No release / network or rate-limit failure; hidden until refreshed.
    Unavailable,
}

pub struct MarketState {
    pub sort: MarketSort,
    /// Free-text filter appended to the `topic:kite-ext` qualifier.
    pub query: String,
    /// A fresh search (first page) is in flight.
    pub loading: bool,
    /// The next page is being requested.
    pub loading_more: bool,
    pub loaded: bool,
    pub error: Option<String>,
    pub repos: Vec<market::Repo>,
    /// Total matches reported by GitHub for the current query.
    pub total_count: u64,
    /// Highest page number already folded into `repos` (0 before the first page).
    pub page: u32,
    pub has_more: bool,
    /// Repository currently being downloaded/installed.
    pub busy_repo: Option<String>,
    /// Latest release tag per repository `full_name`, fetched lazily and
    /// cached for the session.
    pub versions: HashMap<String, VersionState>,
}

impl Default for MarketState {
    fn default() -> Self {
        Self {
            sort: MarketSort::Stars,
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

/// Update check state (设置 → 常规 → 关于与更新).
#[derive(Default)]
pub struct UpdateState {
    /// A check request is in flight.
    pub checking: bool,
    /// At least one check finished (successfully or not).
    pub checked: bool,
    /// A newer release was found.
    pub available: Option<update::UpdateInfo>,
    pub error: Option<String>,
    /// The setup executable is being downloaded.
    pub downloading: bool,
    /// The setup was started; the launcher is about to quit.
    pub installing: bool,
}

/// Right-click menu target: an index into the current result list (works on
/// the home grid too, since the grid is also stored in `results`).
#[derive(Clone, Copy, Debug)]
pub struct ContextMenuState {
    pub index: usize,
    pub position: (f32, f32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextAction {
    ToggleFavorite,
    Reveal,
    RunAsAdmin,
    FavoriteUp,
    FavoriteDown,
}

/// Payload carried while dragging a favorite cell on the home grid. `from` is
/// the index into `AppSettings::favorites`.
#[derive(Clone)]
pub struct FavoriteDrag {
    pub from: usize,
    pub start: (f32, f32),
    pub active: bool,
    pub title: String,
    pub accent: u32,
    pub icon: String,
}

/// State of a detached extension window (`Ctrl+D`).
#[derive(Clone)]
pub struct DetachedState {
    pub ext_index: usize,
    pub keyword: String,
    pub query: String,
}

/// Inline calculator results are ephemeral and cannot be persisted.
pub fn can_favorite_item(item: &SearchItem) -> bool {
    item.category != Category::Calculator
}

pub fn supports_context_menu(item: &SearchItem) -> bool {
    kite_core::launch::supports_file_actions(&item.action) || can_favorite_item(item)
}

/// One step of a background app rescan: the Start Menu shortcut list is
/// delivered first (fast), the Store/UWP list later once PowerShell returns.
pub enum AppScan {
    Shortcuts(Vec<SearchItem>),
    StartApps(Vec<uwp::StartApp>),
    Finished,
}

/// Messages posted to the CPUI app from Win32 listeners and worker threads.
pub enum AppMsg {
    /// Toggle the launcher (global hotkey, or a second launch asking to show).
    Toggle,
    /// Tray menu / icon command.
    Tray(TrayCommand),
    /// The global hotkey could not be registered; shown once when the window opens.
    HotkeyError(String),
    /// Background app rescan progress.
    Scan(AppScan),
    UpdateChecked(Result<update::CheckOutcome, String>),
    UpdateInstalled(Result<(), String>),
    LocalInstallDone(Vec<(PathBuf, Result<market::InstallOutcome, String>)>),
    RepoInstallDone(Result<market::InstallOutcome, String>),
    MarketPage {
        generation: u64,
        page: u32,
        result: Result<market::SearchPage, String>,
    },
    MarketVersion {
        repo: String,
        result: Result<String, String>,
    },
    LaunchDone {
        usage_id: Option<String>,
        result: Result<(), String>,
    },
    Quit,
}

/// Format a star count compactly (`1234` → `1.2k`).
pub fn stars_label(count: u64) -> String {
    if count >= 1000 {
        format!("{:.1}k", count as f64 / 1000.0)
    } else {
        count.to_string()
    }
}

/// If `query` starts with `<keyword>` followed by whitespace, returns the
/// remainder after the whitespace (leading spaces/CJK space removed).
pub fn plugin_rest<'a>(query: &'a str, keyword: &str) -> Option<&'a str> {
    let bytes = query.as_bytes();
    let kw = keyword.as_bytes();
    if bytes.len() > kw.len() && bytes[..kw.len()].eq_ignore_ascii_case(kw) {
        let rest = &query[kw.len()..];
        let trimmed = rest.trim_start_matches([' ', '\u{3000}']);
        if trimmed.len() != rest.len() {
            return Some(trimmed);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// LauncherApp
// ---------------------------------------------------------------------------

pub struct LauncherApp {
    // Field order matters: the bridge outlives the plugin host (the host holds
    // the HostApi pointers into it).
    bridge: Arc<HostBridge>,
    pub plugins: PluginHost,
    pub tx: Sender<AppMsg>,
    rx: Option<Receiver<AppMsg>>,
    pub waker: Option<Waker>,
    window_opened: bool,
    listeners_spawned: bool,
    pub start_visible: bool,
    pub hotkey_enabled: bool,
    pub test_mode: bool,
    hotkey_rx: Option<async_channel::Receiver<()>>,
    tray_rx: Option<async_channel::Receiver<TrayCommand>>,
    pub tray_error: Option<String>,
    _tray: Option<TrayIcon>,
    pub hotkey_error: Option<String>,
    quit_requested: bool,

    // --- Search state ---
    pub query: String,
    pub results: Vec<SearchItem>,
    pub cursor: usize,
    pub tab: CategoryTab,
    pub all_items: Vec<SearchItem>,
    pub app_count: usize,
    pub app_shortcuts: Vec<SearchItem>,
    pub uwp_apps: Vec<uwp::StartApp>,
    pub apps_refresh_in_flight: bool,
    pub apps_refresh_pending: bool,
    pub last_start_apps_fetch: Option<Instant>,
    pub usage: UsageStore,
    pub home_limit: usize,
    pub home_total: usize,
    pub grid_cols: usize,
    /// Set when the result list should scroll the cursor into view on the next frame.
    pub scroll_to_cursor: bool,
    /// Set when the list should jump back to the top on the next frame.
    pub scroll_to_top: bool,
    /// Diagnostics from the last home-grid frame: `(scroll offset, max offset)`
    /// in logical pixels. Used by the offscreen scroll/infinite-scroll tests.
    pub home_scroll: Option<(f32, f32)>,
    /// Scroll metrics at which the infinite scroll last loaded a page. The
    /// metrics lag one layout behind a page append, so this prevents loading
    /// several pages in a row from the same stale bottom position.
    pub home_autoload_mark: Option<(f32, f32)>,

    // --- Session / overlay state ---
    pub need_focus: bool,
    pub need_reposition: bool,
    pub reset_session: bool,
    pub ever_focused: bool,
    pub hidden: bool,
    pub notice: Option<String>,
    /// Main-window toast timer: the notice text last shown and when it first
    /// appeared. `status_overlay` clears `notice` after `NOTICE_TTL` (4 s);
    /// a changed text starts a new timer, while settings keeps its own footer.
    pub notice_seen: Option<(String, Instant)>,
    pub launching: Option<String>,
    pub restart_hint: bool,
    pub context_menu: Option<ContextMenuState>,

    // --- Extensions & runtime ---
    pub active_plugin: Option<usize>,
    /// True while the host shows a plugin view (entered via Enter / clicking an
    /// extension search result). Typing `keyword ` in the search box alone no
    /// longer switches views, so arguments such as `json {"a":1}` or
    /// `timestamp md5 hello` can be typed before pressing Enter (old Kite flow).
    pub show_plugin: bool,
    pub plugin_error: Option<String>,
    pub plugin_error_keyword: Option<String>,
    pub extension_errors: Vec<String>,
    pub detached: Option<DetachedState>,
    /// True once CPUI has reported the detached window as open. `app.windows()`
    /// lags behind `open_window`, so the "user closed the window" cleanup must
    /// wait until the window has actually been seen open at least once.
    pub detached_seen_open: bool,
    /// Same "seen open" latch for the settings window.
    pub settings_seen_open: bool,
    /// Whether the detached extension window is pinned above other windows.
    pub detached_pinned: bool,
    pub market: MarketState,
    pub market_generation: Arc<AtomicU64>,
    pub update: UpdateState,
    pub settings: AppSettings,
    pub settings_open: bool,
    pub settings_pinned: bool,
    pub settings_tab: SettingsTab,
    pub installed_query: String,
    pub hotkey_recording: bool,
    pub hotkey_before_record: Option<String>,

    // --- Icons ---
    pub app_icons: AppIcons,

    // --- Favorite drag reorder ---
    pub favorite_drag: Option<FavoriteDrag>,
    /// Rects of the favorite cells from the last rendered home frame:
    /// `(favorite_index, rect)`.
    pub fav_rects: Vec<(usize, cpui::Rect)>,
    pub drag_was_down: bool,
    /// Last pointer position seen by the home grid / result list layout.
    /// Hover moves the selection only when the pointer actually moved, not
    /// when keyboard scrolling slides a different item under a stationary
    /// pointer (which used to snap the selection to the hovered tile after a
    /// page of the home grid loaded).
    pub hover_pointer: Option<(f32, f32)>,
    /// Pending scroll reset for the settings window's scroll area.
    pub settings_scroll_top: bool,

    /// Offscreen preview override: pretend `App::ui` was called for this window.
    pub preview_window: Option<Window>,
    /// Set from `activate_item(Action::OpenSettings)`, consumed after the frame.
    pub(crate) pending_open_settings: bool,
    /// Set after a frame when the settings window should be opened in `update`.
    want_open_settings: bool,
    /// Set after a frame when Ctrl+D asked to detach the active plugin.
    pub want_detach: bool,
}

impl LauncherApp {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        tx: Sender<AppMsg>,
        rx: Receiver<AppMsg>,
        start_visible: bool,
        hotkey_enabled: bool,
        test_mode: bool,
        hotkey_rx: Option<async_channel::Receiver<()>>,
        tray_rx: Option<async_channel::Receiver<TrayCommand>>,
        tray_icon: Option<TrayIcon>,
        tray_error: Option<String>,
        hotkey_error: Option<String>,
    ) -> Self {
        // 1. Settings + extensions (Kite 插件 ABI v1 DLLs). Pending file operations
        // from the previous session run before any extension is mapped.
        let mut settings = AppSettings::load();
        plugins::process_pending_ops(&mut settings);
        let bridge = Arc::new(HostBridge::default());
        let skip: Vec<PathBuf> = settings
            .pending_delete
            .iter()
            .map(PathBuf::from)
            .collect();
        let plugins = PluginHost::load(bridge.clone(), &settings.disabled_extensions, &skip);
        let extension_errors = plugins.errors().to_vec();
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
        all_items.extend(plugins.search_items());
        all_items.extend(settings_data::system_tools());
        all_items.extend(settings_data::settings_pages());
        all_items.extend(settings_data::builtin_commands());

        let notice = hotkey_error.clone().or_else(|| tray_error.clone());
        let mut launcher = Self {
            bridge,
            plugins,
            tx,
            rx: Some(rx),
            waker: None,
            window_opened: false,
            listeners_spawned: false,
            start_visible,
            hotkey_enabled,
            test_mode,
            hotkey_rx,
            tray_rx,
            tray_error,
            _tray: tray_icon,
            hotkey_error,
            quit_requested: false,
            query: String::new(),
            results: Vec::new(),
            cursor: 0,
            tab: CategoryTab::All,
            all_items,
            app_count,
            app_shortcuts,
            uwp_apps,
            apps_refresh_in_flight: false,
            apps_refresh_pending: false,
            last_start_apps_fetch: None,
            usage: UsageStore::load(),
            home_limit: HOME_PAGE_SIZE,
            home_total: 0,
            grid_cols: 6,
            scroll_to_cursor: false,
            scroll_to_top: false,
            home_scroll: None,
            home_autoload_mark: None,
            need_focus: start_visible,
            need_reposition: false,
            reset_session: false,
            ever_focused: false,
            hidden: !start_visible,
            notice,
            notice_seen: None,
            launching: None,
            restart_hint: false,
            context_menu: None,
            active_plugin: None,
            show_plugin: false,
            plugin_error: None,
            plugin_error_keyword: None,
            extension_errors,
            detached: None,
            detached_seen_open: false,
            settings_seen_open: false,
            detached_pinned: true,
            market: MarketState::default(),
            market_generation: Arc::new(AtomicU64::new(0)),
            update: UpdateState::default(),
            settings,
            settings_open: false,
            settings_pinned: false,
            settings_tab: SettingsTab::General,
            installed_query: String::new(),
            hotkey_recording: false,
            hotkey_before_record: None,
            app_icons: AppIcons::new(),
            favorite_drag: None,
            fav_rects: Vec::new(),
            drag_was_down: false,
            hover_pointer: None,
            settings_scroll_top: false,
            preview_window: None,
            pending_open_settings: false,
            want_open_settings: false,
            want_detach: false,
        };
        launcher.recompute();
        launcher
    }

    /// Builds an instance fixed in the given state for offscreen rendering
    /// (previews, docs, tests). It never opens a window or registers global
    /// listeners, and worker threads are never started in this mode.
    pub fn preview(theme_choice: ThemePref, query: &str, settings_open: bool, selected: usize) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut app = Self::new(tx, rx, true, false, true, None, None, None, None, None);
        app.test_mode = true;
        app.settings.appearance = theme_choice;
        app.query = query.to_string();
        app.cursor = selected;
        if settings_open {
            app.settings_open = true;
            app.preview_window = Some(settings_window());
            app.settings_tab = SettingsTab::General;
        }
        app.recompute();
        if selected < app.results.len() {
            app.cursor = selected;
        }
        app
    }

    /// Force the previewed window (`MAIN`, settings or a detached window).
    pub fn set_preview_window(&mut self, window: Window) {
        self.preview_window = Some(window);
    }

    /// Preview entry: set an arbitrary query (e.g. `hello panic`) and recompute.
    pub fn preview_set_query(&mut self, query: &str) {
        self.query = query.to_string();
        self.cursor = 0;
        self.plugin_error = None;
        self.plugin_error_keyword = None;
        self.show_plugin = true;
        self.recompute();
    }

    /// Preview entry: open the plugin whose keyword is `keyword` (`kw ` query).
    pub fn preview_enter_plugin(&mut self, keyword: &str) {
        self.query = format!("{keyword} ");
        self.cursor = 0;
        self.plugin_error = None;
        self.plugin_error_keyword = None;
        self.show_plugin = true;
        self.recompute();
    }

    pub fn appearance(&self) -> Appearance {
        self.settings.appearance.to_appearance()
    }

    pub fn preview_results(&self) -> Vec<(String, String, String)> {
        self.results
            .iter()
            .map(|e| {
                (
                    e.id.clone(),
                    e.title.clone(),
                    e.category.label().to_string(),
                )
            })
            .collect()
    }

    pub fn preview_plugin_state(&self) -> (Option<String>, Option<String>) {
        let active = self
            .active_plugin
            .and_then(|idx| self.plugins.plugin(idx))
            .map(|p| format!("{} ({}) v{}", p.name, p.keyword, p.version));
        (active, self.plugin_error.clone())
    }

    // -----------------------------------------------------------------------
    // Window options
    // -----------------------------------------------------------------------

    pub fn main_window_options(&self, visible: bool) -> Options {
        let (light, dark) = theme::themes();
        Options::new("Kite")
            .size(WIN_W, WIN_H_COMPACT)
            .min_size(480.0, 360.0)
            .resizable(true)
            .decorations(false)
            .transparent(true)
            .always_on_top(true)
            .skip_taskbar(true)
            .focused(true)
            .visible(visible)
            .centered()
            .themes(light, dark)
            .appearance(self.appearance())
            .locale(Locale::zh_cn())
    }

    pub fn settings_window_options(&self) -> Options {
        let (light, dark) = theme::themes();
        Options::new("Kite 设置")
            .size(SETTINGS_W, SETTINGS_H)
            .min_size(520.0, 420.0)
            .resizable(true)
            .decorations(false)
            .transparent(true)
            .always_on_top(self.settings_pinned)
            .skip_taskbar(false)
            .focused(true)
            .visible(true)
            .centered()
            .themes(light, dark)
            .appearance(self.appearance())
            .locale(Locale::zh_cn())
    }

    pub fn detached_window_options(&self, name: &str) -> Options {
        let (light, dark) = theme::themes();
        Options::new(format!("{name} — Kite 扩展"))
            .size(DETACHED_W, DETACHED_H)
            .min_size(460.0, 340.0)
            .resizable(true)
            .decorations(false)
            .transparent(true)
            .always_on_top(true)
            .skip_taskbar(false)
            .focused(true)
            .visible(true)
            .centered()
            .themes(light, dark)
            .appearance(self.appearance())
            .locale(Locale::zh_cn())
    }

    // -----------------------------------------------------------------------
    // Listeners / waker
    // -----------------------------------------------------------------------

    /// Installs the waker and starts the Win32 listener threads once. Called
    /// from `update` (and lazily from `ui` for hosts that only draw frames).
    pub fn ensure_listeners(&mut self, waker: Waker) {
        if self.waker.is_none() {
            self.waker = Some(waker.clone());
        }
        if self.listeners_spawned || self.test_mode {
            return;
        }
        self.listeners_spawned = true;
        // Single-instance show event → Toggle.
        sys::spawn_show_listener(self.tx.clone(), waker.clone());
        // Global hotkey channel → Toggle.
        if let Some(rx) = self.hotkey_rx.take() {
            let tx = self.tx.clone();
            let waker = waker.clone();
            thread::Builder::new()
                .name("kite-hotkey-forward".into())
                .spawn(move || {
                    while rx.recv_blocking().is_ok() {
                        let _ = tx.send(AppMsg::Toggle);
                        waker.wake();
                    }
                })
                .ok();
        }
        // Tray commands → AppMsg::Tray.
        if let Some(rx) = self.tray_rx.take() {
            let tx = self.tx.clone();
            let waker = waker.clone();
            thread::Builder::new()
                .name("kite-tray-forward".into())
                .spawn(move || {
                    while let Ok(command) = rx.recv_blocking() {
                        let _ = tx.send(AppMsg::Tray(command));
                        waker.wake();
                    }
                })
                .ok();
        }
        // Silent update check on startup (skipped in automated test runs).
        if !self.test_mode {
            self.check_for_updates();
        }
    }

    /// `update()` (or the offscreen preview loop) only draws while hidden if
    /// something wakes the app; keep a waker copy ready for worker threads.
    pub fn wake(&self) {
        if let Some(waker) = &self.waker {
            waker.wake();
        }
    }

    fn spawn_job(&self, job: impl FnOnce() -> AppMsg + Send + 'static) {
        let tx = self.tx.clone();
        let waker = self.waker.clone();
        thread::spawn(move || {
            let msg = job();
            let _ = tx.send(msg);
            if let Some(waker) = waker {
                waker.wake();
            }
        });
    }

    // -----------------------------------------------------------------------
    // Index / search maintenance
    // -----------------------------------------------------------------------

    pub fn recompute(&mut self) {
        // Results/index change: let the next frame treat the pointer as fresh,
        // so hovering an item in the new list still selects it.
        self.hover_pointer = None;
        let query = self.query.trim().to_string();

        if query.is_empty() {
            self.home_limit = HOME_PAGE_SIZE;
            self.reload_home();
            return;
        }

        self.home_total = 0;
        let mut candidates: Vec<SearchItem> = Vec::new();
        // Inline calculator result first (shown under the 全部 tab).
        if self.tab == CategoryTab::All {
            if let Some(value) = kite_core::calc::evaluate(&query) {
                candidates.push(SearchItem::new(
                    "calc:inline",
                    format!("= {value}"),
                    format!("{}  ·  回车复制结果", query),
                    Category::Calculator,
                    "=",
                    theme::ACCENT_CYAN,
                    Action::CopyText(value.clone()),
                    &[],
                    &[],
                ));
            }
        }
        candidates.extend(
            rank(&self.all_items, &query, &self.usage)
                .into_iter()
                .map(|index| self.all_items[index].clone())
                .filter(|item| self.tab.matches(item.category)),
        );
        candidates.truncate(MAX_RESULTS);
        self.results = candidates;
        if self.cursor >= self.results.len() {
            self.cursor = self.results.len().saturating_sub(1);
        }
        self.scroll_to_cursor = true;
    }

    /// Rebuild the home grid from favorites and usage stats while keeping the
    /// scroll position (used by favorite toggles and infinite-scroll paging).
    pub fn reload_home(&mut self) {
        let ordered: Vec<SearchItem> = kite_core::home::home_items(&self.all_items, &self.settings.favorites, &self.usage)
            .into_iter()
            .filter(|item| self.tab.matches(item.category))
            .collect();
        self.home_total = ordered.len();
        self.results = ordered.into_iter().take(self.home_limit).collect();
        if self.home_limit <= HOME_PAGE_SIZE {
            // Back at the first page (new query/tab/session): forget the mark.
            self.home_autoload_mark = None;
        }
        if self.cursor >= self.results.len() {
            self.cursor = self.results.len().saturating_sub(1);
        }
    }

    pub fn load_more_home(&mut self) {
        if self.results.len() >= self.home_total {
            return;
        }
        self.home_limit = self.home_limit.saturating_add(HOME_PAGE_SIZE);
        self.reload_home();
    }

    pub fn is_home_mode(&self) -> bool {
        self.active_plugin.is_none() && self.query.trim().is_empty()
    }

    pub fn set_tab(&mut self, tab: CategoryTab) {
        if self.tab == tab {
            return;
        }
        self.tab = tab;
        self.cursor = 0;
        self.recompute();
        self.scroll_to_top = true;
    }

    pub fn cycle_tab(&mut self, backwards: bool) {
        let next = if backwards { self.tab.previous() } else { self.tab.next() };
        self.set_tab(next);
    }

    /// Re-scan installed programs on a background thread and fold the result
    /// into the search index. Called on startup and every time Kite is shown.
    pub fn refresh_installed_apps(&mut self) {
        if self.test_mode {
            return;
        }
        if self.apps_refresh_in_flight {
            // Coalesce bursts of requests into one trailing rescan.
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
        let tx = self.tx.clone();
        let waker = self.waker.clone();
        thread::spawn(move || {
            let send = |msg: AppMsg| {
                let _ = tx.send(msg);
                if let Some(waker) = &waker {
                    waker.wake();
                }
            };
            let shortcuts = indexer::start_menu_shortcuts();
            send(AppMsg::Scan(AppScan::Shortcuts(shortcuts)));
            if fetch_start_apps {
                let apps = uwp::fetch_start_apps();
                if !apps.is_empty() {
                    uwp::save_start_apps_cache(&apps);
                    send(AppMsg::Scan(AppScan::StartApps(apps)));
                }
            }
            send(AppMsg::Scan(AppScan::Finished));
        });
    }

    /// Recompose the app section of `all_items` from the latest shortcut and
    /// Store app lists, keeping every non-app entry untouched.
    fn apply_app_list(&mut self) {
        let apps = indexer::compose_apps(&self.app_shortcuts, &self.uwp_apps);
        if self.all_items.get(..self.app_count) == Some(apps.as_slice()) {
            return;
        }
        let selected_id = if self.query.trim().is_empty() {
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
    }

    /// Rebuild the search index after extensions changed (apps are kept as-is).
    fn rebuild_index(&mut self) {
        let mut all_items: Vec<SearchItem> = self.all_items[..self.app_count].to_vec();
        all_items.extend(self.plugins.search_items());
        all_items.extend(settings_data::system_tools());
        all_items.extend(settings_data::settings_pages());
        all_items.extend(settings_data::builtin_commands());
        self.all_items = all_items;
        self.recompute();
    }

    // -----------------------------------------------------------------------
    // Extension management (enable / disable / uninstall / install)
    // -----------------------------------------------------------------------

    /// Re-scan extension folders and reload all plugins. The active plugin is
    /// deactivated first; replacing the host unloads the previous DLLs.
    pub fn reload_extensions(&mut self) {
        self.end_plugin();
        self.show_plugin = false;
        self.detached = None;
        self.detached_seen_open = false;
        let skip: Vec<PathBuf> = self
            .settings
            .pending_delete
            .iter()
            .map(PathBuf::from)
            .collect();
        let host = PluginHost::load(self.bridge.clone(), &self.settings.disabled_extensions, &skip);
        for error in host.errors() {
            eprintln!("[kite] 扩展加载失败: {error}");
        }
        self.extension_errors = host.errors().to_vec();
        self.plugins = host;
        self.rebuild_index();
    }

    pub fn toggle_extension(&mut self, extension_id: &str) {
        let Some(index) = (0..self.plugins.len())
            .find(|&i| self.plugins.plugin(i).is_some_and(|p| p.id == extension_id))
        else {
            return;
        };
        let Some(info) = self.plugins.plugin(index).cloned() else {
            return;
        };
        let enabled = !info.enabled;
        self.plugins.set_enabled(index, enabled);
        if enabled {
            self.settings
                .disabled_extensions
                .retain(|id| id != extension_id);
            if self.active_plugin == Some(index) {
                // nothing active for a previously disabled plugin
            }
        } else if !self.settings.disabled_extensions.iter().any(|id| id == extension_id) {
            self.settings.disabled_extensions.push(extension_id.to_string());
        }
        if !enabled && self.active_plugin == Some(index) {
            self.end_plugin();
            self.show_plugin = false;
        }
        self.settings.save();
        self.rebuild_index();
        self.restart_hint = true;
        self.notice = Some(if enabled {
            format!("已启用 {}，重启 Kite 后生效", info.name)
        } else {
            format!("已禁用 {}，重启 Kite 后生效", info.name)
        });
    }

    pub fn uninstall_extension(&mut self, extension_id: &str) {
        let Some(index) = (0..self.plugins.len())
            .find(|&i| self.plugins.plugin(i).is_some_and(|p| p.id == extension_id))
        else {
            return;
        };
        let Some(info) = self.plugins.plugin(index).cloned() else {
            return;
        };
        let name = info.name.clone();
        let path = info.path.clone();
        let file_name = info.dll_name.clone();

        if self.active_plugin == Some(index) || self.detached.as_ref().is_some_and(|d| d.ext_index == index) {
            self.end_plugin();
            self.show_plugin = false;
            self.detached = None;
            self.detached_seen_open = false;
        }
        self.settings.disabled_extensions.retain(|id| id != extension_id);
        self.settings
            .extension_sources
            .retain(|source| !source.file.eq_ignore_ascii_case(&file_name));
        // Drop the host first so the DLL is unmapped before deleting the file.
        let mut skip: Vec<PathBuf> = self
            .settings
            .pending_delete
            .iter()
            .map(PathBuf::from)
            .collect();
        skip.push(path.clone());
        let host = PluginHost::load(self.bridge.clone(), &self.settings.disabled_extensions, &skip);
        self.extension_errors = host.errors().to_vec();
        self.plugins = host;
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
        self.rebuild_index();
        if removed_now {
            self.notice = Some(format!("已卸载 {name}"));
        } else {
            self.restart_hint = true;
            self.notice = Some(format!("已卸载 {name}，重启 Kite 后清理残留文件"));
        }
    }

    pub fn finish_install(&mut self, outcome: market::InstallOutcome) {
        let deferred_count = outcome.deferred.len();
        for (from, to) in &outcome.deferred {
            if !self.settings.pending_replace.iter().any(|item| item.from == *from) {
                self.settings.pending_replace.push(settings::PendingReplace {
                    from: from.clone(),
                    to: to.clone(),
                });
            }
        }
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
        self.reload_extensions();
        // Re-installing an extension that was previously disabled should make
        // it available again.
        let mut enabled_any = false;
        for index in 0..self.plugins.len() {
            let Some(info) = self.plugins.plugin(index).cloned() else {
                continue;
            };
            let installed = outcome
                .installed_files
                .iter()
                .any(|file| file.eq_ignore_ascii_case(&info.dll_name));
            if installed && !info.enabled {
                self.plugins.set_enabled(index, true);
                self.settings.disabled_extensions.retain(|item| item != &info.id);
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
            let loaded = self.plugins.plugins().find_map(|plugin| {
                touched_files
                    .iter()
                    .any(|file| file.eq_ignore_ascii_case(&plugin.dll_name))
                    .then(|| {
                        if plugin.version.is_empty() {
                            plugin.name.clone()
                        } else {
                            format!("{} {}", plugin.name, plugin.version)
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
    }

    /// Install extension archives / DLLs dropped onto a window from Explorer.
    pub fn install_local_paths(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        self.notice = Some("正在安装扩展…".to_string());
        let tx = self.tx.clone();
        let waker = self.waker.clone();
        thread::spawn(move || {
            let results = paths
                .into_iter()
                .map(|path| {
                    let result = market::install_local_file(&path);
                    (path, result)
                })
                .collect::<Vec<_>>();
            let _ = tx.send(AppMsg::LocalInstallDone(results));
            if let Some(waker) = waker {
                waker.wake();
            }
        });
    }

    pub fn install_repo(&mut self, repo_full_name: String) {
        if self.market.busy_repo.is_some() {
            return;
        }
        self.market.busy_repo = Some(repo_full_name.clone());
        self.notice = Some(format!("正在下载 {repo_full_name}…"));
        self.spawn_job(move || AppMsg::RepoInstallDone(market::install_from_release(&repo_full_name)));
    }

    /// Start a fresh marketplace search (page 1) for the current query + sort.
    /// A non-zero `debounce_ms` waits before hitting the network so fast typing
    /// does not burn through GitHub's unauthenticated search rate limit.
    pub fn start_market_search(&mut self, debounce_ms: u64) {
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
        self.settings_scroll_top = true;
        let tx = self.tx.clone();
        let waker = self.waker.clone();
        thread::spawn(move || {
            if debounce_ms > 0 {
                thread::sleep(Duration::from_millis(debounce_ms));
                // Superseded by newer keystrokes: skip the network call entirely.
                if generation_arc.load(Ordering::SeqCst) != generation {
                    return;
                }
            }
            let result = market::search_repositories(sort, &query, 1);
            let _ = tx.send(AppMsg::MarketPage {
                generation,
                page: 1,
                result,
            });
            if let Some(waker) = waker {
                waker.wake();
            }
        });
    }

    pub fn refresh_market(&mut self) {
        // Allow previously failed/unavailable version lookups to retry.
        self.market
            .versions
            .retain(|_, state| matches!(state, VersionState::Ready(_)));
        self.start_market_search(0);
    }

    pub fn set_market_query(&mut self, query: String) {
        if self.market.query == query {
            return;
        }
        self.market.query = query;
        self.settings_scroll_top = true;
        self.start_market_search(420);
    }

    pub fn set_market_sort(&mut self, sort: MarketSort) {
        if self.market.sort == sort && self.market.loaded && !self.market.loading {
            return;
        }
        self.market.sort = sort;
        self.settings_scroll_top = true;
        self.start_market_search(0);
    }

    /// Request the next page of results.
    pub fn load_more_market(&mut self) {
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
        self.spawn_job(move || AppMsg::MarketPage {
            generation,
            page: next_page,
            result: market::search_repositories(sort, &query, next_page),
        });
    }

    // -----------------------------------------------------------------------
    // Marketplace source / version bookkeeping
    // -----------------------------------------------------------------------

    pub fn latest_version_for_repo(&self, repo: &str) -> Option<String> {
        match self.market.versions.get(repo) {
            Some(VersionState::Ready(version)) => Some(version.clone()),
            _ => None,
        }
    }

    pub fn installed_version_for_file(&self, file_name: &str) -> Option<String> {
        self.plugins.plugins().find_map(|plugin| {
            plugin
                .dll_name
                .eq_ignore_ascii_case(file_name)
                .then(|| plugin.version.clone())
        })
    }

    pub fn file_pending_replace(&self, file_name: &str) -> bool {
        self.settings.pending_replace.iter().any(|item| {
            std::path::Path::new(&item.to)
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.eq_ignore_ascii_case(file_name))
        })
    }

    pub fn source_repo_for_file(&self, file_name: &str) -> Option<String> {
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
    pub fn adopt_market_sources(&mut self) {
        let mut changed = false;
        let repos = self.market.repos.clone();
        for repo in &repos {
            let expected = market::expected_dll_name(repo);
            let installed = self.plugins.plugins().any(|plugin| {
                plugin.user_installed && plugin.dll_name.eq_ignore_ascii_case(&expected)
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
    pub fn ensure_market_versions(&mut self) {
        let mut pending: Vec<String> = Vec::new();
        let consider = |name: &str, versions: &HashMap<String, VersionState>, pending: &mut Vec<String>| {
            if !name.is_empty()
                && !versions.contains_key(name)
                && !pending.iter().any(|existing| existing.eq_ignore_ascii_case(name))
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
        for plugin in self.plugins.plugins() {
            if !plugin.user_installed {
                continue;
            }
            if let Some(repo) = self.source_repo_for_file(&plugin.dll_name) {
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
        let tx = self.tx.clone();
        let waker = self.waker.clone();
        thread::spawn(move || {
            let mut stop = false;
            for name in pending {
                let result = if stop {
                    Err("rate limited".to_string())
                } else {
                    let result = market::latest_tag(&name);
                    let limited = result
                        .as_ref()
                        .err()
                        .is_some_and(|error| error.contains("频繁") || error.contains("受限"));
                    if limited {
                        stop = true;
                    }
                    result
                };
                let _ = tx.send(AppMsg::MarketVersion { repo: name, result });
                if let Some(waker) = &waker {
                    waker.wake();
                }
            }
        });
    }

    // -----------------------------------------------------------------------
    // Extension lifecycle (Kite 插件 ABI v1)
    // -----------------------------------------------------------------------

    /// Leave the active plugin: destroy the instance and clear error state.
    pub fn end_plugin(&mut self) {
        self.plugins.deactivate();
        self.active_plugin = None;
    }

    /// Return the `(index, rest)` of the plugin whose `<keyword> ` prefix
    /// matches the current query.
    pub fn split_plugin_query(&self) -> Option<(usize, String)> {
        for (idx, plugin) in self.plugins.plugins().enumerate() {
            if let Some(rest) = plugin_rest(&self.query, &plugin.keyword) {
                return Some((idx, rest.to_string()));
            }
        }
        None
    }

    pub fn has_plugin_prefix(&self) -> bool {
        self.split_plugin_query().is_some()
    }

    /// Close the plugin and clear the query, returning to the launcher home.
    pub fn close_plugin_to_search(&mut self, keep_focus: bool) {
        self.end_plugin();
        self.show_plugin = false;
        self.plugin_error = None;
        self.plugin_error_keyword = None;
        self.query.clear();
        self.cursor = 0;
        self.recompute();
        if keep_focus {
            self.need_focus = true;
        }
    }

    /// Handle queued plugin callbacks after the plugin's frame returned.
    pub fn handle_plugin_commands(
        &mut self,
        ui: &mut cpui::Ui<'_>,
        keyword: &str,
        commands: Vec<HostCommand>,
    ) {
        for command in commands {
            match command {
                HostCommand::CopyText(text) => {
                    let chars = text.chars().count();
                    ui.copy_text(text);
                    ui.toast(format!("已复制到剪贴板 · {chars} 字符")).success();
                }
                HostCommand::OpenUrl(url) => {
                    let lower = url.to_ascii_lowercase();
                    let allowed = lower.starts_with("http://")
                        || lower.starts_with("https://")
                        || lower.starts_with("mailto:");
                    if !allowed {
                        ui.toast("仅支持打开 http/https/mailto 链接").danger();
                        continue;
                    }
                    if let Err(err) = kite_core::launch::execute(&Action::OpenUri(url)) {
                        ui.toast(format!("无法打开链接：{err}")).danger();
                    }
                }
                HostCommand::Notify(message) => {
                    ui.toast(message);
                }
                HostCommand::SetQuery(text) => {
                    self.query = format!("{keyword} {text}");
                    self.need_focus = true;
                }
                HostCommand::ClosePlugin => {
                    self.close_plugin_to_search(true);
                    return;
                }
                HostCommand::Hide => {
                    self.end_plugin();
                    self.show_plugin = false;
                    self.reset_session = false;
                    self.clear_query_and_home();
                    self.hidden = true;
                    ui.hide_window();
                    return;
                }
            }
        }
    }

    fn clear_query_and_home(&mut self) {
        self.query.clear();
        self.cursor = 0;
        self.context_menu = None;
        self.home_limit = HOME_PAGE_SIZE;
        self.recompute();
    }

    /// Entering (or switching to) a plugin keyword: create a fresh instance.
    /// Returns false (and records the error) when creation fails.
    pub fn ensure_active_plugin(&mut self, idx: usize) -> bool {
        if self.active_plugin == Some(idx) {
            return true;
        }
        let Some(keyword) = self.plugins.plugin(idx).map(|p| p.keyword.clone()) else {
            return false;
        };
        if self.plugin_error.is_some() && self.plugin_error_keyword.as_deref() == Some(keyword.as_str()) {
            return false;
        }
        match self.plugins.activate(idx) {
            Ok(()) => {
                self.active_plugin = Some(idx);
                self.plugin_error = None;
                self.plugin_error_keyword = None;
                true
            }
            Err(err) => {
                self.active_plugin = None;
                self.plugin_error = Some(err);
                self.plugin_error_keyword = Some(keyword);
                false
            }
        }
    }

    /// Render the active plugin instance into `ui` and drain its queued host
    /// commands afterwards. On a panic/invalid return the instance is
    /// destroyed and the error is recorded (the UI then shows the error page).
    pub fn render_plugin_frame(&mut self, ui: &mut cpui::Ui<'_>, keyword: &str, rest: &str) -> bool {
        match self.plugins.render(ui, rest) {
            Ok(()) => {
                let commands = self.plugins.bridge.drain();
                if !commands.is_empty() {
                    self.handle_plugin_commands(ui, keyword, commands);
                }
                self.plugin_error.is_none()
            }
            Err(err) => {
                self.end_plugin();
                self.plugin_error = Some(err);
                self.plugin_error_keyword = Some(keyword.to_string());
                false
            }
        }
    }

    // -----------------------------------------------------------------------
    // Launching / activation
    // -----------------------------------------------------------------------

    pub fn activate_index(&mut self, ui: &mut cpui::Ui<'_>, index: usize) {
        let Some(item) = self.results.get(index).cloned() else {
            return;
        };
        self.activate_item(ui, item);
    }

    pub fn activate_item(&mut self, ui: &mut cpui::Ui<'_>, item: SearchItem) {
        self.context_menu = None;
        match item.action.clone() {
            Action::CopyText(text) => {
                ui.copy_text(text.clone());
                self.usage.record(&item.id);
                self.notice = Some(format!("已复制计算结果：{text}"));
            }
            Action::OpenExtension { ext_index, .. } => {
                let Some(keyword) = self.plugins.plugin(ext_index).map(|p| p.keyword.clone()) else {
                    return;
                };
                let raw = self.query.trim().to_string();
                let entered = raw.to_lowercase();
                if entered.starts_with(&format!("{keyword} ")) {
                    // `<keyword> <arguments>` was typed in the search box: keep
                    // the query (and original casing) so the arguments reach the
                    // plugin through `ctx.query()` (e.g. `json {"a":1}` or
                    // `timestamp md5 hello`).
                } else {
                    // Enter on the extension result typed as `json` / fuzzy text.
                    self.query = format!("{keyword} ");
                }
                self.cursor = 0;
                self.recompute();
                self.show_plugin = true;
                self.need_focus = false;
                self.plugin_error = None;
                self.plugin_error_keyword = None;
            }
            Action::OpenSettings => {
                self.pending_open_settings = true;
            }
            Action::Hide => {
                self.end_plugin();
                self.show_plugin = false;
                self.clear_query_and_home();
                self.hidden = true;
                self.reset_session = false;
                ui.hide_window();
            }
            action => {
                let status = format!("正在启动 {}", item.title);
                self.launch_action_async(Some(item.id.clone()), status, move || {
                    kite_core::launch::execute(&action).map_err(|error| format!("启动失败：{error}"))
                });
            }
        }
    }

    /// Run a launching job on a background thread so slow shell calls never
    /// block the UI thread. The launcher stays visible with an animated
    /// "正在启动 …" indicator; on success it hides, on failure the error is shown.
    pub fn launch_action_async(
        &mut self,
        usage_id: Option<String>,
        status: String,
        job: impl FnOnce() -> Result<(), String> + Send + 'static,
    ) {
        if self.launching.is_some() {
            return;
        }
        self.launching = Some(status);
        self.notice = None;
        let tx = self.tx.clone();
        let waker = self.waker.clone();
        thread::spawn(move || {
            let result = job();
            let _ = tx.send(AppMsg::LaunchDone { usage_id, result });
            if let Some(waker) = waker {
                waker.wake();
            }
        });
    }

    pub fn run_context_action(&mut self, kind: ContextAction) {
        let Some(menu) = self.context_menu.take() else {
            return;
        };
        let Some(item) = self.results.get(menu.index).cloned() else {
            return;
        };
        if matches!(kind, ContextAction::ToggleFavorite) {
            self.toggle_favorite(&item);
            return;
        }
        if matches!(kind, ContextAction::FavoriteUp | ContextAction::FavoriteDown) {
            if let Some(pos) = self.settings.favorites.iter().position(|id| id == &item.id) {
                let target = if kind == ContextAction::FavoriteUp {
                    pos.saturating_sub(1)
                } else {
                    (pos + 1).min(self.settings.favorites.len().saturating_sub(1))
                };
                self.move_favorite(pos, target);
            }
            return;
        }
        let action = item.action.clone();
        match kind {
            ContextAction::ToggleFavorite | ContextAction::FavoriteUp | ContextAction::FavoriteDown => unreachable!(),
            ContextAction::Reveal => {
                let status = format!("正在打开 {} 的位置", item.title);
                self.launch_action_async(None, status, move || {
                    kite_core::launch::reveal_in_explorer(&action)
                });
            }
            ContextAction::RunAsAdmin => {
                let usage_id = item.id.clone();
                let status = format!("正在以管理员身份启动 {}", item.title);
                self.launch_action_async(Some(usage_id), status, move || {
                    kite_core::launch::run_as_admin(&action)
                });
            }
        }
    }

    /// Add or remove `item` from the persisted favorites list.
    pub fn toggle_favorite(&mut self, item: &SearchItem) {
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
        if self.query.trim().is_empty() {
            self.reload_home();
        }
    }

    /// Reorder favorites after a drag or context-menu move on the home grid.
    /// Both indices address `settings.favorites`; the moved item keeps the cursor.
    pub fn move_favorite(&mut self, from: usize, to: usize) {
        let len = self.settings.favorites.len();
        if from >= len || to >= len || from == to {
            return;
        }
        let id = self.settings.favorites.remove(from);
        self.settings.favorites.insert(to, id);
        self.settings.save();
        if self.query.trim().is_empty() {
            self.reload_home();
            let moved = self.settings.favorites[to].clone();
            if let Some(index) = self.results.iter().position(|item| item.id == moved) {
                self.cursor = index;
            }
            self.notice = Some("已调整收藏顺序".to_string());
        }
    }

    // -----------------------------------------------------------------------
    // Settings actions
    // -----------------------------------------------------------------------

    pub fn open_settings(&mut self, app: &mut AppControl<'_>) {
        self.context_menu = None;
        if self.settings_open {
            app.focus_window(settings_window());
            return;
        }
        self.end_plugin();
        self.show_plugin = false;
        if let Some(detached) = self.detached.take() {
            self.detached_seen_open = false;
            app.close_window(detached_window(detached.ext_index));
        }
        self.query.clear();
        self.cursor = 0;
        self.recompute();
        self.settings_open = true;
        self.settings_seen_open = false;
        self.settings_pinned = false;
        self.settings_tab = SettingsTab::General;
        // Test / screenshot hook: open the settings window directly on a tab.
        if let Ok(tab) = std::env::var("KITE_TEST_SETTINGS_TAB") {
            self.settings_tab = match tab.trim().to_ascii_lowercase().as_str() {
                "installed" | "extensions" => SettingsTab::Extensions,
                "market" => SettingsTab::Market,
                _ => SettingsTab::General,
            };
        }
        self.settings_scroll_top = true;
        if !self.market.loaded && !self.market.loading {
            self.refresh_market();
        }
        self.ensure_market_versions();
        // A standalone window that stays open when another application is
        // focused, so files can be dragged in from Explorer.
        app.open_window(settings_window(), self.settings_window_options());
        app.focus_window(settings_window());
        if !self.hidden {
            self.hidden = true;
            self.reset_state_keep_session();
            app.hide_window(Window::MAIN);
        }
    }

    pub fn close_settings(&mut self, app: &mut AppControl<'_>) {
        if !self.settings_open {
            return;
        }
        self.cancel_hotkey_record();
        self.settings_open = false;
        self.settings_seen_open = false;
        self.settings_pinned = false;
        self.notice = None;
        app.close_window(settings_window());
        self.refresh_installed_apps();
    }

    pub fn toggle_settings_pin(&mut self, ui: &mut cpui::Ui<'_>) {
        self.settings_pinned = !self.settings_pinned;
        ui.set_always_on_top(self.settings_pinned);
    }

    pub fn toggle_autostart(&mut self) {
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

    pub fn set_appearance(&mut self, pref: ThemePref, ui: &mut cpui::Ui<'_>) {
        if self.settings.appearance == pref {
            return;
        }
        self.settings.appearance = pref;
        self.settings.save();
        ui.set_appearance(pref.to_appearance());
    }

    /// Enter hotkey recording mode: temporarily release the global hotkey so
    /// the combination currently in use can be captured without toggling the
    /// window, then swallow every keystroke until a combination or Esc arrives.
    pub fn begin_hotkey_record(&mut self) {
        if self.hotkey_recording {
            return;
        }
        self.hotkey_recording = true;
        self.hotkey_before_record = Some(self.settings.hotkey.clone());
        hotkey::unregister();
        self.notice = Some("请按下新的快捷键，按 Esc 取消".to_string());
    }

    /// Restore the global hotkey that was active before recording started.
    pub fn restore_hotkey_after_record(&mut self) -> Option<String> {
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
    pub fn cancel_hotkey_record(&mut self) {
        if !self.hotkey_recording {
            return;
        }
        self.hotkey_recording = false;
        self.restore_hotkey_after_record();
    }

    pub fn abort_hotkey_record(&mut self) {
        if !self.hotkey_recording {
            return;
        }
        self.cancel_hotkey_record();
        self.notice = Some("已取消修改快捷键".to_string());
    }

    /// Process a hotkey captured from CPUI's input (`ui.input().shortcuts`).
    pub fn on_hotkey_record_shortcut(&mut self, shortcut: &cpui::Shortcut, win: bool) {
        if !self.hotkey_recording {
            return;
        }
        use cpui::{Key, KeyCode};
        let no_modifier = !shortcut.mods.ctrl && !shortcut.mods.alt && !shortcut.mods.shift && !win;
        if shortcut.key == KeyCode::Named(Key::Escape) && no_modifier {
            self.abort_hotkey_record();
            return;
        }
        let Some(spec) = Hotkey::from_shortcut(shortcut, win) else {
            self.notice = Some("不支持的按键，请使用字母、数字、功能键或方向键等".to_string());
            return;
        };
        if !spec.has_modifier() {
            self.notice = Some("快捷键需包含 Ctrl、Alt、Shift 或 Win 中的至少一个修饰键".to_string());
            return;
        }
        self.hotkey_recording = false;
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
    }

    // -----------------------------------------------------------------------
    // Update check (设置 → 常规 → 关于与更新)
    // -----------------------------------------------------------------------

    pub fn apply_update_check(&mut self, result: Result<update::CheckOutcome, String>) {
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
    }

    /// Manual "检查更新" button in the settings page.
    pub fn check_for_updates(&mut self) {
        if self.update.checking || self.update.downloading || self.update.installing {
            return;
        }
        self.update.checking = true;
        self.update.error = None;
        self.spawn_job(|| AppMsg::UpdateChecked(update::check()));
    }

    /// Download the setup of the available release, start it and quit so Inno
    /// Setup can replace the running executable.
    pub fn install_update(&mut self) {
        let Some(info) = self.update.available.clone() else {
            return;
        };
        if self.update.downloading || self.update.installing {
            return;
        }
        self.update.downloading = true;
        self.update.error = None;
        let tx = self.tx.clone();
        let waker = self.waker.clone();
        thread::spawn(move || {
            let result = update::download_setup(&info).and_then(|path| update::run_installer(&path));
            let _ = tx.send(AppMsg::UpdateInstalled(result));
            if let Some(waker) = waker {
                waker.wake();
            }
        });
    }

    // -----------------------------------------------------------------------
    // Detached extension window (Ctrl+D)
    // -----------------------------------------------------------------------

    pub fn detach_extension(&mut self, app: &mut AppControl<'_>) {
        if self.settings_open || self.detached.is_some() {
            return;
        }
        let Some(idx) = self.active_plugin else {
            return;
        };
        let Some(info) = self.plugins.plugin(idx).cloned() else {
            return;
        };
        let rest = self
            .split_plugin_query()
            .map(|(_, rest)| rest)
            .unwrap_or_default();
        self.detached = Some(DetachedState {
            ext_index: idx,
            keyword: info.keyword.clone(),
            query: rest,
        });
        // `app.windows()` only lists windows CPUI has actually applied; the
        // cleanup in `update` waits until this new window has been seen open.
        self.detached_seen_open = false;
        app.open_window(detached_window(idx), self.detached_window_options(&info.name));
        app.focus_window(detached_window(idx));
        // Hide the main panel but keep the plugin instance alive for the
        // detached window.
        self.query.clear();
        self.cursor = 0;
        self.recompute();
        self.hidden = true;
        self.ever_focused = false;
        self.context_menu = None;
        app.hide_window(Window::MAIN);
    }

    // -----------------------------------------------------------------------
    // Message handling / session transitions
    // -----------------------------------------------------------------------

    /// Clear the query and return to the home grid (keeping the active tab).
    pub fn clear_query(&mut self) {
        self.query.clear();
        self.cursor = 0;
        self.context_menu = None;
        self.plugin_error = None;
        self.plugin_error_keyword = None;
        self.home_limit = HOME_PAGE_SIZE;
        self.recompute();
    }

    pub(crate) fn reset_state_keep_session(&mut self) {
        self.end_plugin();
        self.show_plugin = false;
        self.query.clear();
        self.cursor = 0;
        self.home_limit = HOME_PAGE_SIZE;
        self.context_menu = None;
        self.favorite_drag = None;
        self.restart_hint = false;
        self.recompute();
    }

    pub fn hide_main(&mut self, app: &mut AppControl<'_>) {
        if self.hidden {
            return;
        }
        if self.launching.is_none() {
            // While a launch is in flight keep the query/results: a failure
            // must be able to restore the same view with the error in place.
            self.reset_state_keep_session();
        }
        self.ever_focused = false;
        self.need_focus = false;
        self.hidden = true;
        self.notice = None;
        self.plugin_error = None;
        self.plugin_error_keyword = None;
        app.hide_window(Window::MAIN);
    }

    pub fn show_main(&mut self, app: &mut AppControl<'_>) {
        if let Some(detached) = self.detached.take() {
            self.end_plugin();
            self.show_plugin = false;
            self.detached_seen_open = false;
            app.close_window(detached_window(detached.ext_index));
        }
        self.hidden = false;
        // Mid-launch summon: keep the query/results so the panel does not
        // flash the home grid while "正在启动 …" is still on screen.
        self.reset_session = self.launching.is_none();
        self.need_focus = true;
        self.need_reposition = true;
        self.ever_focused = false;
        app.show_window(Window::MAIN);
        app.focus_window(Window::MAIN);
        self.refresh_installed_apps();
    }

    pub fn handle_msg(&mut self, app: &mut AppControl<'_>, msg: AppMsg) {
        match msg {
            AppMsg::Toggle => {
                if app.is_window_visible(Window::MAIN) {
                    self.hide_main(app);
                } else {
                    if self.settings_open {
                        self.cancel_hotkey_record();
                        self.settings_open = false;
                        self.settings_seen_open = false;
                        app.close_window(settings_window());
                    }
                    self.show_main(app);
                }
            }
            AppMsg::Tray(command) => match command {
                TrayCommand::Show => self.show_main(app),
                TrayCommand::Settings => {
                    self.open_settings(app);
                }
                TrayCommand::Quit => app.quit(),
            },
            AppMsg::HotkeyError(message) => {
                self.hotkey_error = Some(message.clone());
                self.notice = Some(message);
                self.show_main(app);
            }
            AppMsg::Scan(scan) => match scan {
                AppScan::Shortcuts(items) => {
                    self.app_shortcuts = items;
                    self.apply_app_list();
                }
                AppScan::StartApps(apps) => {
                    self.uwp_apps = apps;
                    self.apply_app_list();
                }
                AppScan::Finished => {
                    self.apps_refresh_in_flight = false;
                    if std::mem::take(&mut self.apps_refresh_pending) {
                        self.refresh_installed_apps();
                    }
                }
            },
            AppMsg::UpdateChecked(result) => self.apply_update_check(result),
            AppMsg::UpdateInstalled(result) => match result {
                Ok(()) => {
                    self.update.downloading = false;
                    self.update.installing = true;
                    self.notice = Some("安装程序已启动，Kite 即将重启…".to_string());
                    // Give the installer a moment before releasing the executable.
                    self.spawn_job(|| {
                        thread::sleep(Duration::from_millis(900));
                        AppMsg::Quit
                    });
                }
                Err(error) => {
                    self.update.downloading = false;
                    self.update.error = Some(error);
                }
            },
            AppMsg::LocalInstallDone(results) => {
                let total = results.len();
                let mut installed = 0usize;
                let mut errors: Vec<String> = Vec::new();
                for (path, result) in results {
                    match result {
                        Ok(outcome) => {
                            self.finish_install(outcome);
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
                        self.notice = Some(format!("安装失败：{joined}"));
                    } else if let Some(notice) = self.notice.clone() {
                        self.notice = Some(format!("{notice}（{joined}）"));
                    }
                }
            }
            AppMsg::RepoInstallDone(result) => {
                self.market.busy_repo = None;
                match result {
                    Ok(outcome) => self.finish_install(outcome),
                    Err(error) => self.notice = Some(format!("安装失败：{error}")),
                }
            }
            AppMsg::MarketPage {
                generation,
                page,
                result,
            } => {
                if self.market_generation.load(Ordering::SeqCst) != generation {
                    return;
                }
                if page <= 1 {
                    self.market.loading = false;
                    match result {
                        Ok(page) => {
                            self.market.repos = page.repos;
                            self.market.total_count = page.total_count;
                            self.market.page = 1;
                            self.market.has_more = page.has_more;
                            self.market.loaded = true;
                            self.adopt_market_sources();
                            self.ensure_market_versions();
                        }
                        Err(error) => {
                            self.market.error = Some(error);
                        }
                    }
                } else {
                    self.market.loading_more = false;
                    match result {
                        Ok(page_result) => {
                            for repo in page_result.repos {
                                let duplicate = self
                                    .market
                                    .repos
                                    .iter()
                                    .any(|existing| existing.full_name.eq_ignore_ascii_case(&repo.full_name));
                                if !duplicate {
                                    self.market.repos.push(repo);
                                }
                            }
                            self.market.page = page;
                            self.market.total_count = page_result.total_count;
                            self.market.has_more = page_result.has_more;
                            self.adopt_market_sources();
                            self.ensure_market_versions();
                        }
                        Err(error) => {
                            self.market.error = Some(error);
                        }
                    }
                }
            }
            AppMsg::MarketVersion { repo, result } => {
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
                self.market.versions.insert(repo, state);
            }
            AppMsg::LaunchDone { usage_id, result } => {
                self.launching = None;
                match result {
                    Ok(()) => {
                        if let Some(id) = usage_id {
                            self.usage.record(&id);
                        }
                        if !self.hidden && app.is_window_visible(Window::MAIN) {
                            self.hide_main(app);
                        }
                    }
                    Err(error) => {
                        if self.hidden && !self.settings_open {
                            // Restore the panel without resetting the session:
                            // keep showing the query/results the launch started
                            // from, with the error notice in place (show_main
                            // would clear the query and land on the home grid).
                            self.hidden = false;
                            self.ever_focused = false;
                            self.need_focus = true;
                            app.show_window(Window::MAIN);
                            app.focus_window(Window::MAIN);
                        }
                        self.notice = Some(error);
                    }
                }
            }
            AppMsg::Quit => app.quit(),
        }
    }

    /// Set from `activate_item(Action::OpenSettings)` and consumed after the frame.
    pub fn take_pending_open_settings(&mut self) -> bool {
        std::mem::take(&mut self.pending_open_settings)
    }
}

impl App for LauncherApp {
    fn update(&mut self, app: &mut AppControl<'_>) {
        let waker = app.waker();
        self.ensure_listeners(waker);
        if !self.window_opened {
            self.window_opened = true;
            app.open_window(Window::MAIN, self.main_window_options(self.start_visible));
            if self.start_visible {
                self.need_focus = true;
            }
        }
        if self.quit_requested {
            app.quit();
            return;
        }
        if std::mem::take(&mut self.want_open_settings) {
            self.open_settings(app);
        }
        if std::mem::take(&mut self.want_detach) {
            self.detach_extension(app);
        }
        if let Some(rx) = self.rx.take() {
            while let Ok(msg) = rx.try_recv() {
                self.handle_msg(app, msg);
            }
            self.rx = Some(rx);
        }
        // A window closed by the user (Alt+F4 / close button). `open_window` is
        // queued: `app.windows()` may not list a just-opened window yet, so a
        // window only counts as closed after it has been seen open at least once.
        if self.settings_open {
            if app.windows().contains(&settings_window()) {
                self.settings_seen_open = true;
            } else if self.settings_seen_open {
                self.cancel_hotkey_record();
                self.settings_open = false;
                self.settings_pinned = false;
                self.settings_seen_open = false;
                self.refresh_installed_apps();
            }
        } else {
            self.settings_seen_open = false;
        }
        if let Some(detached) = self.detached.clone() {
            if app.windows().contains(&detached_window(detached.ext_index)) {
                self.detached_seen_open = true;
            } else if self.detached_seen_open {
                self.detached = None;
                self.detached_seen_open = false;
                self.end_plugin();
                self.show_plugin = false;
            }
        } else {
            self.detached_seen_open = false;
        }
    }

    fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
        if self.waker.is_none() {
            let waker = ui.waker();
            self.ensure_listeners(waker);
        }
        let window = self.preview_window.unwrap_or_else(|| ui.window());
        if window == settings_window() {
            crate::ui_settings::settings_ui(self, ui);
        } else if self
            .detached
            .as_ref()
            .is_some_and(|d| detached_window(d.ext_index) == window)
        {
            crate::ui_settings::detached_ui(self, ui);
        } else {
            crate::ui::main_ui(self, ui);
        }
        if self.take_pending_open_settings() {
            // `open_settings` needs `AppControl`, which is only available in
            // `update`; record the request and apply it on the next tick.
            self.want_open_settings = true;
            self.wake();
        }
    }

    fn close_requested(&mut self, window: Window) -> bool {
        if window == settings_window() {
            self.cancel_hotkey_record();
            self.settings_open = false;
            self.settings_seen_open = false;
            self.settings_pinned = false;
            // Same as `close_settings`: a settings footer notice (e.g.
            // 「已卸载 …」) must not survive as a stuck main-window toast.
            self.notice = None;
            self.notice_seen = None;
            self.refresh_installed_apps();
            return true;
        }
        if let Some(detached) = self.detached.clone() {
            if window == detached_window(detached.ext_index) {
                self.detached = None;
                self.detached_seen_open = false;
                self.end_plugin();
                self.show_plugin = false;
                return true;
            }
        }
        // Closing the main window quits Kite (tray menu "退出" also works).
        self.quit_requested = true;
        self.wake();
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn category_tabs_cycle_both_ways() {
        assert_eq!(CategoryTab::All.next(), CategoryTab::App);
        assert_eq!(CategoryTab::Extension.next(), CategoryTab::All);
        assert_eq!(CategoryTab::All.previous(), CategoryTab::Extension);
        for tab in CategoryTab::ALL {
            assert_eq!(tab.next().previous(), tab);
        }
    }

    #[test]
    fn category_filters_cover_each_group() {
        assert!(CategoryTab::All.matches(Category::Calculator));
        assert!(!CategoryTab::App.matches(Category::Setting));
        assert!(CategoryTab::App.matches(Category::App));
        assert!(CategoryTab::Tool.matches(Category::Tool));
        assert!(CategoryTab::Tool.matches(Category::Command));
        assert!(!CategoryTab::Tool.matches(Category::Calculator));
        assert!(CategoryTab::Setting.matches(Category::Setting));
        assert!(CategoryTab::Extension.matches(Category::Extension));
        assert!(!CategoryTab::Extension.matches(Category::App));
    }

    #[test]
    fn plugin_prefix_requires_whitespace() {
        assert_eq!(plugin_rest("hello world", "hello"), Some("world"));
        assert_eq!(plugin_rest("HELLO   x y", "hello"), Some("x y"));
        assert_eq!(plugin_rest("hello\u{3000}世界", "hello"), Some("世界"));
        assert_eq!(plugin_rest("hello", "hello"), None);
        assert_eq!(plugin_rest("helloworld", "hello"), None);
        assert_eq!(plugin_rest("say hello world", "hello"), None);
    }

    #[test]
    fn star_counts_are_compact() {
        assert_eq!(stars_label(0), "0");
        assert_eq!(stars_label(999), "999");
        assert_eq!(stars_label(1200), "1.2k");
        assert_eq!(stars_label(12345), "12.3k");
    }

    #[test]
    fn favorites_only_for_persistable_items() {
        let calc = SearchItem::new(
            "calc:inline",
            "= 3",
            "1+2",
            Category::Calculator,
            "=",
            0,
            Action::CopyText("3".into()),
            &[],
            &[],
        );
        assert!(!can_favorite_item(&calc));
        assert!(!supports_context_menu(&calc));
        let app = SearchItem::new(
            "app:1",
            "Demo",
            "应用",
            Category::App,
            "",
            0,
            Action::LaunchShortcut("demo.lnk".into()),
            &[],
            &[],
        );
        assert!(can_favorite_item(&app));
        assert!(supports_context_menu(&app));
    }
}
