//! The launcher view: search field, results, extension host area and all
//! keyboard / mouse interactions.

use crate::actions;
use crate::detached::{DetachedExtension, DetachedMeta};
use crate::hitkit;
use crate::icons::AppIcons;
use crate::input_element::InputElement;
use crate::plugins::{self, LoadedExtension};
use crate::settings::{self, AppSettings};
use crate::theme;
use crate::tray::{TrayCommand, TrayIcon};
use kite_core::indexer;
use kite_core::search::{Action, Category, SearchItem};
use kite_core::settings_data;
use kite_core::usage::UsageStore;
use kite_core::{rank, uwp};
use kite_sdk::gpui::{
    AnyWindowHandle, App, Bounds, ClickEvent, Context, Entity, EntityInputHandler, FocusHandle, Focusable,
    FontWeight, Image, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Point, Render, ScrollHandle, SharedString, ShapedLine, Subscription, Task, TitlebarOptions, UTF16Selection, Window, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, ClipboardItem, div, img, point,
    prelude::*, px, rgb, size, svg,
};
use kite_sdk::HostView;
use std::cell::RefCell;
use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

// Window geometry (logical pixels). The card fills the whole window: the
// window itself is transparent only outside the rounded corners, so there is
// no opaque padding ring around it.
pub const WIN_W: f32 = 780.;
pub const WIN_H_COMPACT: f32 = 514.;
pub const WIN_H_EXT: f32 = 684.;
const MAX_RESULTS: usize = 80;

// ---------------------------------------------------------------------------
// Settings toggles
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum ToggleKind {
    Autostart,
    CloseToTray,
}

// ---------------------------------------------------------------------------
// Filters
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    App,
    Tool,
    Setting,
    Extension,
}

impl Filter {
    const ALL: [Filter; 5] = [Filter::All, Filter::App, Filter::Tool, Filter::Setting, Filter::Extension];

    fn label(self) -> &'static str {
        match self {
            Filter::All => "全部",
            Filter::App => "应用",
            Filter::Tool => "工具",
            Filter::Setting => "设置",
            Filter::Extension => "扩展",
        }
    }

    fn matches(self, category: Category) -> bool {
        match self {
            Filter::All => true,
            Filter::App => category == Category::App,
            Filter::Tool => category == Category::Tool,
            Filter::Setting => category == Category::Setting,
            Filter::Extension => category == Category::Extension,
        }
    }

    fn next(self) -> Self {
        let index = Self::ALL.iter().position(|f| *f == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    fn prev(self) -> Self {
        let index = Self::ALL.iter().position(|f| *f == self).unwrap_or(0);
        Self::ALL[(index + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

// ---------------------------------------------------------------------------
// Active extension state
// ---------------------------------------------------------------------------

struct ActiveExtension {
    view: Entity<HostView>,
    name: String,
    icon: String,
    accent: u32,
    keyword: String,
    /// The keyword or alias the user actually typed (lower-case).
    trigger: String,
}

// ---------------------------------------------------------------------------
// Launcher entity
// ---------------------------------------------------------------------------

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

    // --- Search state ---
    all_items: Vec<SearchItem>,
    app_count: usize,
    results: Vec<SearchItem>,
    total_matches: usize,
    cursor: usize,
    filter: Filter,
    usage: UsageStore,
    query_ms: f32,
    scroll_handle: ScrollHandle,

    // --- Extensions & runtime ---
    extensions: Vec<LoadedExtension>,
    suppressed_trigger: Option<String>,
    hotkey_error: Option<String>,
    extension_errors: Vec<String>,
    hidden: bool,
    size_dirty: bool,
    refocus_requested: bool,
    bootstrapped: bool,
    start_hidden: bool,
    notice: Option<String>,

    // --- Icons, settings & tray ---
    app_icons: AppIcons,
    settings: AppSettings,
    settings_open: bool,
    settings_scroll: ScrollHandle,
    tray_error: Option<String>,
    _tray: Option<TrayIcon>,
    _window_slot: Rc<RefCell<Option<AnyWindowHandle>>>,
    _activation_sub: Option<Subscription>,
    _hotkey_task: Task<()>,
    _tray_task: Task<()>,
    _uwp_task: Option<Task<()>>,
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

        // 1. Extensions (native GPUI DLLs).
        let (extensions, extension_errors) = plugins::load_extensions();
        for error in &extension_errors {
            eprintln!("[kite] 扩展加载失败: {error}");
        }

        // 2. Start Menu shortcuts + cached Store/UWP apps.
        let mut apps = indexer::start_menu_shortcuts();
        if let Some(cached) = uwp::load_start_apps_cache() {
            indexer::merge_start_apps(&mut apps, &cached);
        }
        let app_count = apps.len();

        // 3. Assemble the search index: apps, extensions, tools, settings, commands.
        let mut all_items = apps;
        for (index, extension) in extensions.iter().enumerate() {
            all_items.extend(extension.search_items(index));
        }
        all_items.extend(settings_data::system_tools());
        all_items.extend(settings_data::settings_pages());
        all_items.extend(settings_data::builtin_commands());
        let item_count = all_items.len();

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

        // 5. Refresh the Store/UWP app cache in the background when stale.
        let uwp_task = if uwp::cache_is_stale(Duration::from_secs(24 * 3600)) {
            let refresh_rx = uwp::spawn_start_apps_refresh();
            let slot_for_uwp = window_slot.clone();
            Some(cx.spawn(async move |cx| {
                let Ok(apps) = refresh_rx.recv().await else {
                    return;
                };
                if apps.is_empty() {
                    return;
                }
                for _ in 0..30 {
                    let handle = slot_for_uwp
                        .borrow()
                        .clone()
                        .and_then(|handle| handle.downcast::<Launcher>());
                    if let Some(handle) = handle {
                        let apps = apps.clone();
                        if handle
                            .update(cx, |launcher, _window, cx| launcher.merge_uwp(apps, cx))
                            .is_ok()
                        {
                            break;
                        }
                    }
                    cx.background_executor().timer(Duration::from_millis(150)).await;
                }
            }))
        } else {
            None
        };

        let mut launcher = Self {
            active_extension: None,
            focus_handle,
            content: "".into(),
            placeholder: "搜索应用、设置，或输入关键字…".into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            is_selecting: false,
            last_layout: None,
            last_bounds: None,
            all_items,
            app_count,
            results: Vec::new(),
            total_matches: item_count,
            cursor: 0,
            filter: Filter::All,
            usage: UsageStore::load(),
            query_ms: 0.0,
            scroll_handle: ScrollHandle::new(),
            extensions,
            suppressed_trigger: None,
            hotkey_error,
            extension_errors,
            hidden: start_hidden,
            size_dirty: false,
            refocus_requested: false,
            bootstrapped: false,
            start_hidden,
            notice: None,
            app_icons: AppIcons::new(),
            settings: AppSettings::load(),
            settings_open: false,
            settings_scroll: ScrollHandle::new(),
            tray_error,
            _tray: tray_icon,
            _window_slot: window_slot,
            _activation_sub: None,
            _hotkey_task: hotkey_task,
            _tray_task: tray_task,
            _uwp_task: uwp_task,
        };
        launcher.recompute();
        launcher
    }

    // -----------------------------------------------------------------------
    // Index / search maintenance
    // -----------------------------------------------------------------------

    fn suggested_items(&self, filter: Filter) -> Vec<SearchItem> {
        if filter != Filter::All {
            return self
                .all_items
                .iter()
                .filter(|item| filter.matches(item.category))
                .take(10)
                .cloned()
                .collect();
        }
        let mut out = Vec::new();
        out.extend(self.all_items[..self.app_count].iter().take(5).cloned());
        out.extend(
            self.all_items
                .iter()
                .filter(|item| item.category == Category::Extension)
                .cloned(),
        );
        out.extend(
            self.all_items
                .iter()
                .filter(|item| item.category == Category::Tool)
                .take(3)
                .cloned(),
        );
        if out.len() < 9 {
            let missing = 9 - out.len();
            out.extend(
                self.all_items
                    .iter()
                    .filter(|item| item.category == Category::Setting)
                    .take(missing)
                    .cloned(),
            );
        }
        out
    }

    fn recompute(&mut self) {
        let started = Instant::now();
        let query = self.content.trim().to_string();
        let mut candidates: Vec<SearchItem> = Vec::new();
        let mut total_matches;

        if query.is_empty() {
            if self.usage.has_history() {
                candidates = rank(&self.all_items, "", &self.usage)
                    .into_iter()
                    .map(|index| &self.all_items[index])
                    .filter(|item| self.filter.matches(item.category))
                    .take(9)
                    .cloned()
                    .collect();
            } else {
                candidates = self.suggested_items(self.filter);
            }
            total_matches = self
                .all_items
                .iter()
                .filter(|item| self.filter.matches(item.category))
                .count();
        } else {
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
            total_matches = 0;
        }

        let mut filtered: Vec<SearchItem> = candidates
            .into_iter()
            .filter(|item| self.filter.matches(item.category))
            .collect();
        if !query.is_empty() {
            total_matches = filtered.len();
        }
        filtered.truncate(MAX_RESULTS);
        self.results = filtered;
        self.total_matches = total_matches;
        if self.cursor >= self.results.len() {
            self.cursor = self.results.len().saturating_sub(1);
        }
        self.query_ms = started.elapsed().as_secs_f32() * 1000.0;
        self.scroll_handle.scroll_to_item(0);
    }

    fn merge_uwp(&mut self, apps: Vec<uwp::StartApp>, cx: &mut Context<Self>) {
        let existing: HashSet<String> = self
            .all_items
            .iter()
            .map(|item| item.title.to_lowercase())
            .collect();
        let mut new_items: Vec<SearchItem> = indexer::start_apps_to_items(&apps)
            .into_iter()
            .filter(|item| !existing.contains(&item.title.to_lowercase()))
            .collect();
        if new_items.is_empty() {
            return;
        }
        new_items.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
        let added = new_items.len();
        self.all_items.splice(self.app_count..self.app_count, new_items);
        self.app_count += added;
        self.all_items[..self.app_count].sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
        self.recompute();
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

    fn set_filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        if self.active_extension.is_some() || self.filter == filter {
            return;
        }
        self.filter = filter;
        self.cursor = 0;
        self.recompute();
        cx.notify();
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
        let Some(view) = view else {
            self.notice = Some(format!("无法打开扩展：{extension_name}"));
            cx.notify();
            return;
        };

        self.usage.record(&item_id);
        self.active_extension = Some(ActiveExtension {
            view,
            name: extension_name,
            icon: command_icon,
            accent: command_accent,
            keyword: command_keyword,
            trigger,
        });
        self.suppressed_trigger = None;
        self.notice = None;
        self.size_dirty = true;
        cx.notify();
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
        self.filter = Filter::All;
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
        self.close_extension_state(false);
        self.content = "".into();
        self.selected_range = 0..0;
        self.selection_reversed = false;
        self.marked_range = None;
        self.is_selecting = false;
        self.last_layout = None;
        self.last_bounds = None;
        self.filter = Filter::All;
        self.suppressed_trigger = None;
        self.notice = None;
        self.settings_open = false;
        self.cursor = 0;
        window.notify_text_input_changed(&self.focus_handle);
    }

    fn hide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hidden {
            return;
        }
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
        self.refocus_requested = true;
        hitkit::show_window(window);
        window.activate_window();
        cx.notify();
    }

    fn on_hotkey(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hidden {
            self.show(window, cx);
        } else {
            self.hide(window, cx);
        }
    }

    fn on_tray_command(&mut self, command: TrayCommand, window: &mut Window, cx: &mut Context<Self>) {
        match command {
            TrayCommand::Show => self.show(window, cx),
            TrayCommand::Settings => {
                self.show(window, cx);
                self.open_settings(cx);
            }
            TrayCommand::Quit => cx.quit(),
        }
    }

    // -----------------------------------------------------------------------
    // Settings page
    // -----------------------------------------------------------------------

    fn open_settings(&mut self, cx: &mut Context<Self>) {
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
        self.size_dirty = true;
        cx.notify();
    }

    fn close_settings(&mut self, cx: &mut Context<Self>) {
        if !self.settings_open {
            return;
        }
        self.settings_open = false;
        self.notice = None;
        self.size_dirty = true;
        self.refocus_requested = true;
        self.cursor = 0;
        self.recompute();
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
            ToggleKind::CloseToTray => {
                self.settings.close_to_tray = !self.settings.close_to_tray;
                self.settings.save();
                self.notice = Some(if self.settings.close_to_tray {
                    "关闭按钮将隐藏到托盘".to_string()
                } else {
                    "关闭按钮将退出 Kite".to_string()
                });
            }
        }
        cx.notify();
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
            cx.new(move |cx| DetachedExtension::new(cx, view_for_new, meta_for_view, slot_for_view))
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

                let entered = self.content.trim().to_lowercase();
                let typed_trigger = terms.iter().find(|term| {
                    entered == **term
                        || entered
                            .strip_prefix(term.as_str())
                            .is_some_and(|rest| rest.starts_with(' '))
                });
                let (trigger, args) = if let Some(term) = typed_trigger {
                    let args = entered
                        .strip_prefix(term.as_str())
                        .map(|rest| rest.trim().to_string())
                        .unwrap_or_default();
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
                self.open_settings(cx);
            }
            Action::Hide => self.hide(window, cx),
            Action::Quit => {
                cx.quit();
            }
            action => match kite_core::launch::execute(&action) {
                Ok(()) => {
                    self.usage.record(&item.id);
                    self.hide(window, cx);
                }
                Err(error) => {
                    self.notice = Some(format!("启动失败：{error}"));
                    cx.notify();
                }
            },
        }
    }

    // -----------------------------------------------------------------------
    // Action handlers
    // -----------------------------------------------------------------------

    fn on_up(&mut self, _: &actions::Up, _window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
            return;
        }
        if self.active_extension.is_some() || self.results.is_empty() {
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
        if self.active_extension.is_some() || self.results.is_empty() {
            return;
        }
        self.cursor = (self.cursor + 1) % self.results.len();
        self.scroll_handle.scroll_to_item(self.cursor);
        cx.notify();
    }

    fn on_activate(&mut self, _: &actions::Activate, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open || self.active_extension.is_some() {
            return;
        }
        self.activate_index(self.cursor, window, cx);
    }

    fn on_dismiss(&mut self, _: &actions::Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
            self.close_settings(cx);
            return;
        }
        if self.close_extension_by_user(cx) {
            return;
        }
        self.hide(window, cx);
    }

    fn on_filter_next(&mut self, _: &actions::FilterNext, _window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open || self.active_extension.is_some() {
            return;
        }
        let next = self.filter.next();
        self.set_filter(next, cx);
    }

    fn on_filter_prev(&mut self, _: &actions::FilterPrev, _window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open || self.active_extension.is_some() {
            return;
        }
        let prev = self.filter.prev();
        self.set_filter(prev, cx);
    }

    fn on_backspace(&mut self, _: &actions::Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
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
        let offset = self.previous_boundary(self.cursor_offset());
        self.select_to(offset, window, cx);
    }

    fn on_select_right(&mut self, _: &actions::SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
            return;
        }
        let offset = self.next_boundary(self.cursor_offset());
        self.select_to(offset, window, cx);
    }

    fn on_select_all(&mut self, _: &actions::SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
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
        self.move_to(0, window, cx);
    }

    fn on_end(&mut self, _: &actions::End, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
            return;
        }
        let end = self.content.len();
        self.move_to(end, window, cx);
    }

    fn on_paste(&mut self, _: &actions::Paste, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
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

    fn render_top_bar(&mut self, cx: &mut Context<Self>) -> kite_sdk::gpui::AnyElement {
        let tagline = if self.settings_open {
            "设置".to_string()
        } else {
            match &self.active_extension {
                Some(active) => format!("扩展 · {}", active.name),
                None => "随手一唤，即刻抵达".to_string(),
            }
        };
        let settings_open = self.settings_open;
        let hotkey_warning = self.hotkey_error.clone().map(|error| {
            div()
                .h(px(22.))
                .px(px(8.))
                .mr(px(2.))
                .rounded(px(6.))
                .bg(theme::tint(theme::WARN, 0x1C))
                .border_1()
                .border_color(theme::tint(theme::WARN, 0x40))
                .flex()
                .items_center()
                .gap(px(5.))
                .text_size(px(10.5))
                .text_color(rgb(theme::WARN))
                .child(error)
                .into_any_element()
        });

        div()
            .h(px(42.))
            .w_full()
            .flex_none()
            .px(px(18.))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .id("brand-drag")
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_this: &mut Launcher, _: &MouseDownEvent, window, _cx| {
                            hitkit::start_drag(window);
                        }),
                    )
                    .child(
                        div()
                            .size(px(22.))
                            .rounded(px(7.))
                            .bg(theme::accent_gradient())
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(svg().path("icons/kite.svg").size(px(13.)).text_color(theme::white(0xF5))),
                    )
                    .child(
                        div()
                            .font_family("Segoe UI")
                            .text_size(px(15.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme::text())
                            .child("Kite"),
                    )
                    .child(div().w(px(1.)).h(px(11.)).bg(theme::white(0x1A)).mx(px(3.)))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(theme::text_dim())
                            .child(tagline),
                    ),
            )
            .child(
                div()
                    .id("title-drag")
                    .flex_1()
                    .h_full()
                    .min_w(px(16.))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_this: &mut Launcher, _: &MouseDownEvent, window, _cx| {
                            hitkit::start_drag(window);
                        }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .children(hotkey_warning)
                    .child(
                        div()
                            .id("win-settings")
                            .size(px(26.))
                            .rounded(px(8.))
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
                            .on_click(cx.listener(|this: &mut Launcher, _: &ClickEvent, _window, cx| {
                                if this.settings_open {
                                    this.close_settings(cx);
                                } else {
                                    this.open_settings(cx);
                                }
                            }))
                            .child(
                                svg()
                                    .path("icons/settings.svg")
                                    .size(px(14.))
                                    .text_color(if settings_open { theme::accent() } else { theme::text_muted() }),
                            ),
                    )
                    .child(
                        div()
                            .id("win-minimize")
                            .size(px(26.))
                            .rounded(px(8.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|style| style.bg(theme::white(0x12)))
                            .active(|style| style.opacity(0.7))
                            .on_click(cx.listener(|this: &mut Launcher, _: &ClickEvent, window, cx| {
                                this.hide(window, cx);
                            }))
                            .child(svg().path("icons/minimize.svg").size(px(13.)).text_color(theme::text_muted())),
                    )
                    .child(
                        div()
                            .id("win-close")
                            .size(px(26.))
                            .rounded(px(8.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|style| style.bg(theme::tint(theme::DANGER, 0x30)))
                            .active(|style| style.opacity(0.7))
                            .on_click(cx.listener(|this: &mut Launcher, _: &ClickEvent, window, cx| {
                                if this.settings.close_to_tray {
                                    this.hide(window, cx);
                                } else {
                                    cx.quit();
                                }
                            }))
                            .child(svg().path("icons/close.svg").size(px(12.)).text_color(theme::text_muted())),
                    ),
            )
            .into_any_element()
    }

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
            .rounded(px(12.))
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
            .child(icon_tile(icon, accent, 34., 10., 14.))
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
        let autostart = self.settings.autostart;
        let close_to_tray = self.settings.close_to_tray;
        let hotkey_error = self.hotkey_error.clone();
        let tray_error = self.tray_error.clone();
        let version = env!("CARGO_PKG_VERSION");
        let extension_count = self.extensions.len();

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
        let tray_row = self.setting_toggle_row(
            "setting-tray",
            "icons/minimize.svg",
            theme::ACCENT,
            "关闭时最小化到托盘",
            "点击关闭按钮仅隐藏窗口，托盘图标与 Alt + Space 热键继续工作",
            close_to_tray,
            ToggleKind::CloseToTray,
            cx,
        );

        let hotkey_status = match &hotkey_error {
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
        };
        let hotkey_row = div()
            .w_full()
            .h(px(54.))
            .flex_none()
            .rounded(px(12.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(12.))
            .bg(theme::white(0x05))
            .border_1()
            .border_color(theme::white(0x0C))
            .child(icon_tile("icons/keyboard.svg", theme::ACCENT_CYAN, 34., 10., 14.))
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
                            .child("在任意应用中呼出或隐藏 Kite"),
                    ),
            )
            .child(div().flex().items_center().gap(px(4.)).child(kbd("Alt")).child(kbd("Space")))
            .child(hotkey_status);

        let tray_warning = tray_error.map(|error| {
            div()
                .w_full()
                .flex_none()
                .rounded(px(12.))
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

        let mut extension_rows: Vec<kite_sdk::gpui::AnyElement> = Vec::new();
        for extension in &self.extensions {
            let descriptor = extension.descriptor;
            let name = descriptor.name().to_string();
            let version_text = descriptor.version().to_string();
            let author = descriptor.author().to_string();
            let description = descriptor.description().to_string();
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
            extension_rows.push(
                div()
                    .w_full()
                    .flex_none()
                    .rounded(px(12.))
                    .px(px(12.))
                    .py(px(10.))
                    .flex()
                    .items_start()
                    .gap(px(12.))
                    .bg(theme::white(0x05))
                    .border_1()
                    .border_color(theme::white(0x0C))
                    .child(icon_tile(&icon, accent, 34., 10., 14.))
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
                                            .child(format!("v{version_text} · {author}")),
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
                    .into_any_element(),
            );
        }
        for error in &self.extension_errors {
            extension_rows.push(
                div()
                    .w_full()
                    .flex_none()
                    .rounded(px(12.))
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
        if extension_count == 0 && extension_rows.is_empty() {
            extension_rows.push(
                div()
                    .text_size(px(11.5))
                    .text_color(theme::text_dim())
                    .child("未发现扩展。将扩展 DLL 放入程序目录的 extensions 文件夹即可加载。")
                    .into_any_element(),
            );
        }

        let about_row = div()
            .w_full()
            .flex_none()
            .rounded(px(12.))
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
                    .rounded(px(10.))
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
                                    .child(format!("v{version}")),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(theme::text_muted())
                            .child("Rust · GPUI · 原生渲染，无 WebView · 设置保存于 %APPDATA%\\Kite\\settings.json"),
                    ),
            );

        let content = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .w_full()
            .px(px(20.))
            .pb(px(12.))
            .child(section_title("常规"))
            .child(autostart_row)
            .child(tray_row)
            .child(hotkey_row)
            .children(tray_warning)
            .child(section_title(format!("扩展（{extension_count}）").as_str()))
            .children(extension_rows)
            .child(section_title("关于"))
            .child(about_row);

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

    fn render_settings_footer(&mut self, _cx: &mut Context<Self>) -> kite_sdk::gpui::AnyElement {
        let right = if let Some(notice) = &self.notice {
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
        div()
            .h(px(36.))
            .w_full()
            .flex_none()
            .px(px(18.))
            .flex()
            .items_center()
            .justify_between()
            .child(hint("Esc", "返回搜索"))
            .child(right)
            .into_any_element()
    }

    fn render_search(&mut self, cx: &mut Context<Self>) -> kite_sdk::gpui::AnyElement {
        let clear_button = if self.content.is_empty() {
            div().size(px(0.)).into_any_element()
        } else {
            div()
                .id("search-clear")
                .size(px(24.))
                .rounded(px(8.))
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
                .child(svg().path("icons/close.svg").size(px(11.)).text_color(theme::text_muted()))
                .into_any_element()
        };

        let element = InputElement { launcher: cx.entity() };

        div()
            .px(px(18.))
            .pb(px(10.))
            .w_full()
            .flex_none()
            .child(
                div()
                    .h(px(48.))
                    .w_full()
                    .rounded(px(14.))
                    .bg(theme::white(0x08))
                    .border_1()
                    .border_color(theme::white(0x10))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(14.))
                    .child(svg().path("icons/search.svg").size(px(19.)).text_color(theme::text_dim()))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .text_size(px(20.))
                            .line_height(px(30.))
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
                    ),
            )
            .into_any_element()
    }

    fn render_filters(&mut self, cx: &mut Context<Self>) -> kite_sdk::gpui::AnyElement {
        if let Some(active) = &self.active_extension {
            let icon = active.icon.clone();
            let accent = active.accent;
            let name = active.name.clone();
            let keyword = active.keyword.clone();
            return div()
                .h(px(34.))
                .w_full()
                .flex_none()
                .px(px(20.))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(icon_tile(&icon, accent, 22., 7., 11.5))
                        .child(
                            div()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::text())
                                .child(name),
                        )
                        .child(kbd(keyword))
                        .child(div().text_size(px(11.)).text_color(theme::text_dim()).child("自定义扩展界面")),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .child(div().size(px(5.)).rounded_full().bg(rgb(theme::SUCCESS)))
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(theme::text_dim())
                                .child("Rust + GPUI DLL"),
                        ),
                )
                .into_any_element();
        }

        let mut chips = div().flex().items_center().gap(px(4.));
        for filter in Filter::ALL {
            let active = filter == self.filter;
            chips = chips.child(
                div()
                    .id(SharedString::from(format!("filter-{}", filter.label())))
                    .h(px(24.))
                    .px(px(10.))
                    .rounded(px(7.))
                    .flex()
                    .items_center()
                    .text_size(px(12.))
                    .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .cursor_pointer()
                    .border_1()
                    .when(active, |el| {
                        el.bg(theme::tint(theme::ACCENT, 0x26))
                            .border_color(theme::tint(theme::ACCENT, 0x48))
                            .text_color(theme::accent())
                    })
                    .when(!active, |el| {
                        el.border_color(theme::transparent_border())
                            .text_color(theme::text_muted())
                            .hover(|style| style.bg(theme::white(0x08)).text_color(theme::text()))
                    })
                    .on_click(cx.listener(move |this: &mut Launcher, _: &ClickEvent, _window, cx| {
                        this.set_filter(filter, cx);
                    }))
                    .child(filter.label()),
            );
        }

        let meta = if self.content.trim().is_empty() {
            format!("共 {} 个项目 · {} 个扩展", self.all_items.len(), self.extensions.len())
        } else if self.total_matches > self.results.len() {
            format!(
                "前 {} 项 / 共 {} 项 · {:.1} ms",
                self.results.len(),
                self.total_matches,
                self.query_ms
            )
        } else {
            format!("{} 个结果 · {:.1} ms", self.total_matches, self.query_ms)
        };

        div()
            .h(px(34.))
            .w_full()
            .flex_none()
            .px(px(20.))
            .flex()
            .items_center()
            .justify_between()
            .child(chips)
            .child(div().text_size(px(11.)).text_color(theme::text_dim()).child(meta))
            .into_any_element()
    }

    fn render_body(&mut self, cx: &mut Context<Self>) -> kite_sdk::gpui::AnyElement {
        if let Some(active) = &self.active_extension {
            let view = active.view.clone();
            return div()
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .px(px(18.))
                .pb(px(10.))
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex_1()
                        .min_h(px(0.))
                        .w_full()
                        .rounded(px(14.))
                        .overflow_hidden()
                        .border_1()
                        .border_color(theme::white(0x0C))
                        .bg(theme::panel_background())
                        .child(view),
                )
                .into_any_element();
        }

        if self.results.is_empty() {
            let query = self.content.trim().to_string();
            let (title, hint) = if query.is_empty() {
                ("这里空空如也".to_string(), "切换分类，或输入其它关键字试试")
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
                        .size(px(46.))
                        .rounded(px(14.))
                        .bg(theme::white(0x06))
                        .border_1()
                        .border_color(theme::white(0x0C))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(svg().path("icons/search.svg").size(px(20.)).text_color(theme::text_dim())),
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
                .rounded(px(6.))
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
                .rounded(px(11.))
                .px(px(11.))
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
                    if this.active_extension.is_none() {
                        this.activate_index(index, window, cx);
                    }
                }))
                .child(match app_icon_images.get(index).and_then(|image| image.clone()) {
                    Some(image) => img(image)
                        .size(px(36.))
                        .flex_none()
                        .rounded(px(10.))
                        .into_any_element(),
                    None => icon_tile(&icon, accent, 36., 10., 15.),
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
            .px(px(12.))
            .pb(px(8.))
            .children(rows)
            .into_any_element()
    }

    fn render_footer(&mut self, _cx: &mut Context<Self>) -> kite_sdk::gpui::AnyElement {
        let extension_active = self.active_extension.is_some();
        let hints = if extension_active {
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(hint("Esc", "返回搜索"))
                .child(hint("Ctrl+D", "分离为独立窗口"))
                .child(hint("Backspace", "删除关键字"))
        } else {
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(hint("↑↓", "选择"))
                .child(hint("↵", "打开"))
                .child(hint("Tab", "切换分类"))
                .child(hint("Esc", "隐藏"))
        };

        let right = if let Some(notice) = &self.notice {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(div().size(px(5.)).rounded_full().bg(rgb(theme::SUCCESS)))
                .child(div().text_size(px(11.5)).text_color(rgb(theme::SUCCESS)).child(notice.clone()))
                .into_any_element()
        } else if !self.extension_errors.is_empty() {
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .child(div().size(px(5.)).rounded_full().bg(rgb(theme::WARN)))
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(theme::WARN))
                        .child(format!("{} 个扩展加载失败", self.extension_errors.len())),
                )
                .into_any_element()
        } else {
            div()
                .text_size(px(10.5))
                .text_color(theme::white(0x26))
                .child("Rust · GPUI · 原生渲染，无 WebView")
                .into_any_element()
        };

        div()
            .h(px(36.))
            .w_full()
            .flex_none()
            .px(px(18.))
            .flex()
            .items_center()
            .justify_between()
            .child(hints)
            .child(right)
            .into_any_element()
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

        let top = self.render_top_bar(cx);

        let card = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .w_full()
            .min_h(px(0.))
            .rounded(px(22.))
            .overflow_hidden()
            .bg(theme::card_background())
            .border_1()
            .border_color(theme::white(0x16))
            .child(
                div()
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .right(px(0.))
                    .h(px(1.))
                    .bg(theme::hairline_gradient()),
            )
            .child(top);

        if self.settings_open {
            let body = self.render_settings(cx);
            let footer = self.render_settings_footer(cx);
            return card.child(body).child(footer).into_any_element();
        }

        let search = self.render_search(cx);
        let filters = self.render_filters(cx);
        let body = self.render_body(cx);
        let footer = self.render_footer(cx);
        card.child(search).child(filters).child(body).child(footer).into_any_element()
    }
}

// ---------------------------------------------------------------------------
// EntityInputHandler — bridges GPUI/Windows IME to the launcher query
// ---------------------------------------------------------------------------

impl EntityInputHandler for Launcher {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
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
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(&self, _window: &mut Window, _cx: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open {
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
        if self.settings_open {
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
        if self.settings_open {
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
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<kite_sdk::gpui::Pixels>> {
        let last_layout = self.last_layout.as_ref()?;
        if last_layout.text != self.content {
            return None;
        }
        let range = self.range_from_utf16(&range_utf16);
        Some(Bounds::from_corners(
            point(bounds.left() + last_layout.x_for_index(range.start), bounds.top()),
            point(bounds.left() + last_layout.x_for_index(range.end), bounds.bottom()),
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
        let line_point = self.last_bounds?.localize(&point)?;
        let last_layout = self.last_layout.as_ref()?;
        if last_layout.text != self.content {
            return None;
        }
        let utf8_index = last_layout.closest_index_for_x(line_point.x);
        Some(self.offset_to_utf16(utf8_index))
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
            }
            let subscription = cx.observe_window_activation(window, |this, window, cx| {
                // Clicking outside the launcher dismisses it, just like a
                // native spotlight panel. Plugin views run in the same window,
                // so this never interferes with extension interaction.
                if !window.is_window_active() && !this.hidden {
                    this.hide(window, cx);
                }
            });
            self._activation_sub = Some(subscription);
            self.refocus_requested = true;
        }

        let card = self.render_card(window, cx);
        let focus_handle = self.focus_handle.clone();

        div()
            .id("kite-root")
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
            .on_action(cx.listener(Self::on_filter_next))
            .on_action(cx.listener(Self::on_filter_prev))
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
    }
}

// ---------------------------------------------------------------------------
// Small presentational helpers
// ---------------------------------------------------------------------------

/// A keyboard-key hint chip used for shortcuts and in the footer.
fn kbd(label: impl Into<SharedString>) -> impl IntoElement {
    div()
        .h(px(20.))
        .px(px(6.))
        .rounded(px(5.))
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
