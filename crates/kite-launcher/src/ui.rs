//! Immediate-mode UI of the main Kite panel: search header, category tabs,
//! home grid (favorites, drag reorder, automatic infinite scroll), result list,
//! inline calculator, plugin view region, context menu, launch indicator and
//! drop overlay.
//!
//! The layout and visual tokens intentionally follow the pre-migration GPUI
//! Kite: full-window 155° navy gradient card, a rounded search field with
//! `Alt Space` keycaps and the settings gear, fixed 112 px grid cells, 54 px
//! result rows and bottom-right toast pills. The only intentional additions are
//! the category filter chips (Tab / Shift+Tab) required by the CPUI migration.

use std::time::{Duration, Instant};

use cpui::{
    Bitmap, Color, CursorIcon, GradientShape, IconName, Key, Rect, Response, Shortcut, Sizing,
    Style, ToastPosition, Ui,
};

use crate::assets;
use crate::hotkey::Hotkey;
use crate::launcher::{
    can_favorite_item, supports_context_menu, CategoryTab, ContextAction, ContextMenuState,
    FavoriteDrag, LauncherApp, HOME_PAGE_SIZE,
};
use crate::theme;

/// Grid cell width (logical px), same as the old GPUI Kite grid.
pub(crate) const GRID_CELL_W: f32 = 112.0;
/// Gap between grid cells.
const GRID_GAP: f32 = 8.0;

pub struct HeaderOutcome {
    pub changed: bool,
    pub clear_clicked: bool,
    pub input: Option<Response>,
}

// ---------------------------------------------------------------------------
// Shared presentational helpers (old Kite visual vocabulary)
// ---------------------------------------------------------------------------

/// Keyboard-key hint chip: 20 px high, 4 px radius, white(0x0A) fill.
pub(crate) fn keycap(ui: &mut Ui<'_>, label: &str) {
    let t = ui.theme();
    ui.container(
        Style::row()
            .items_center()
            .justify_center()
            .h(20.0)
            .px(6.0)
            .rounded(4.0)
            .bg(theme::overlay(&t, 0x0A))
            .border(1.0, theme::overlay(&t, 0x12)),
    )
    .children(|ui| {
        ui.text(label).text_size(10.0).font_medium().muted();
    });
}

pub(crate) fn soft_badge(ui: &mut Ui<'_>, icon: IconName, tint: Color, size: f32) {
    ui.container(
        Style::row()
            .size(size, size)
            .items_center()
            .justify_center()
            .rounded(size * 0.24)
            .bg(tint.alpha(0.16)),
    )
    .children(|ui| {
        ui.icon(icon).size(size * 0.52).text_color(tint);
    });
}

/// Tinted glass icon tile (old `icon_tile`): translucent accent fill, accent
/// border, icon/glyph in the accent colour.
pub(crate) fn icon_tile(ui: &mut Ui<'_>, icon: &str, accent: u32, size: f32) {
    let tint = Color::hex(accent);
    let bg = theme::tint(accent, 0x26);
    let border = theme::tint(accent, 0x40);
    let radius = (size * 0.205).clamp(4.0, 10.0);
    let is_asset = icon.trim().starts_with("icons/");
    let vector = assets::icon(icon);
    let glyph: String = icon.chars().next().map(|c| c.to_string()).unwrap_or_default();
    ui.container(
        Style::row()
            .size(size, size)
            .items_center()
            .justify_center()
            .rounded(radius)
            .bg(bg)
            .border(1.0, border),
    )
    .children(|ui| {
        if is_asset {
            ui.icon(vector).size(size * 0.56).text_color(tint);
        } else if glyph.is_empty() {
            ui.icon(IconName::Plug).size(size * 0.52).text_color(tint);
        } else {
            ui.text(glyph)
                .text_size(size * 0.41)
                .font_semibold()
                .text_color(tint);
        }
    });
}

/// Old Kite empty state: 52 px rounded icon box over a title and dim hint.
pub(crate) fn empty_state(ui: &mut Ui<'_>, icon: IconName, title: &str, hint: &str) {
    let t = ui.theme();
    ui.container(
        Style::column()
            .w_fill()
            .h_fill()
            .items_center()
            .justify_center()
            .gap(8.0),
    )
    .children(|ui| {
        ui.container(
            Style::row()
                .size(52.0, 52.0)
                .items_center()
                .justify_center()
                .rounded(13.0)
                .bg(theme::overlay(&t, 0x06))
                .border(1.0, theme::overlay(&t, 0x0C)),
        )
        .children(|ui| {
            ui.icon(icon).size(24.0).text_color(theme::dim(&t));
        });
        ui.text(title).text_size(14.0).font_semibold();
        ui.text(hint).text_size(12.0).text_color(theme::dim(&t));
    });
}

/// The settings gear inside the search box (old 24 px, radius 6).
fn settings_icon_button(ui: &mut Ui<'_>, app: &mut LauncherApp) {
    let t = ui.theme();
    let (_, resp) = ui
        .container(
            Style::row()
                .size(24.0, 24.0)
                .items_center()
                .justify_center()
                .rounded(6.0),
        )
        .hover(move |s| s.bg(theme::overlay(&t, 0x12)))
        .children_with_response(|ui| {
            ui.icon(IconName::Settings)
                .size(14.0)
                .text_color(t.muted_foreground);
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    ui.tooltip(&resp, "设置");
    if resp.clicked() {
        app.pending_open_settings = true;
    }
}

// ---------------------------------------------------------------------------
// Header / tabs
// ---------------------------------------------------------------------------

fn hotkey_parts(app: &LauncherApp) -> Vec<String> {
    Hotkey::parse(&app.settings.hotkey)
        .map(|h| h.display_parts())
        .unwrap_or_default()
}

/// Old Kite search bar: 46 px rounded-8 field with search icon, 19 px input,
/// clear button, `Alt Space` keycaps and the settings gear.
fn header(app: &mut LauncherApp, ui: &mut Ui<'_>) -> HeaderOutcome {
    let mut out = HeaderOutcome {
        changed: false,
        clear_clicked: false,
        input: None,
    };
    let plugin_active = app.show_plugin && app.has_plugin_prefix();
    let query_empty = app.query.is_empty();
    let placeholder = if plugin_active {
        "继续输入…"
    } else {
        "搜索应用、设置，或输入关键字…"
    };
    let t = ui.theme();
    let parts = hotkey_parts(app);

    ui.container(
        Style::column()
            .w_fill()
            .pt(12.0)
            .px(12.0)
            .pb(8.0),
    )
    .children(|ui| {
        ui.container(
            Style::row()
                .w_fill()
                .h(46.0)
                .px(12.0)
                .gap(10.0)
                .items_center()
                .rounded(8.0)
                .bg(theme::overlay(&t, 0x08))
                .border(1.0, theme::overlay(&t, 0x10)),
        )
        .children(|ui| {
            ui.icon(IconName::Search)
                .size(17.0)
                .text_color(theme::dim(&t));
            ui.container(Style::row().w_fill().items_center()).children(|ui| {
                let big = ui.theme().with_font_size(19.0);
                ui.with_theme(big, |ui| {
                    let input = ui
                        .text_input(&mut app.query)
                        .placeholder(placeholder)
                        .unframed()
                        .autofocus()
                        .w_fill();
                    let response = input.response();
                    out.changed = response.changed();
                    out.input = Some(response);
                });
            });
            if !query_empty {
                let (_, clear) = ui
                    .container(
                        Style::row()
                            .size(22.0, 22.0)
                            .items_center()
                            .justify_center()
                            .rounded(6.0)
                            .bg(theme::overlay(&t, 0x0A)),
                    )
                    .hover(move |s| s.bg(theme::overlay(&t, 0x1A)))
                    .children_with_response(|ui| {
                        ui.icon(IconName::Close)
                            .size(10.0)
                            .text_color(t.muted_foreground);
                    });
                if clear.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                ui.tooltip(&clear, "清空");
                if clear.clicked() {
                    out.clear_clicked = true;
                }
            }
            ui.container(Style::row().gap(4.0).items_center()).children(|ui| {
                for part in &parts {
                    keycap(ui, part);
                }
            });
            settings_icon_button(ui, app);
        });
    });
    out
}

/// Category filter chips (new feature) styled like the old settings tab chips:
/// 28 px high, radius 7, accent tinted fill + accent border when active.
fn tabs_row(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    let t = ui.theme();
    let mut clicked: Option<CategoryTab> = None;
    ui.container(
        Style::row()
            .w_fill()
            .px(12.0)
            .pb(8.0)
            .gap(6.0)
            .items_center(),
    )
    .children(|ui| {
        for tab in CategoryTab::ALL {
            let selected = app.tab == tab;
            let bg = if selected {
                theme::tint(theme::ACCENT, 0x26)
            } else {
                theme::overlay(&t, 0x06)
            };
            let border = if selected {
                theme::tint(theme::ACCENT, 0x50)
            } else {
                theme::overlay(&t, 0x0E)
            };
            let fg = if selected {
                t.accent
            } else {
                t.muted_foreground
            };
            let hover_t = t;
            let (_, resp) = ui
                .container(
                    Style::row()
                        .h(28.0)
                        .px(12.0)
                        .items_center()
                        .rounded(7.0)
                        .border(1.0, border)
                        .bg(bg),
                )
                .hover(move |s| s.bg(theme::overlay(&hover_t, 0x14)))
                .children_with_response(|ui| {
                    ui.text(tab.label())
                        .text_size(12.5)
                        .font_semibold()
                        .text_color(fg);
                });
            if resp.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            if resp.clicked() {
                clicked = Some(tab);
            }
        }
    });
    if let Some(tab) = clicked {
        app.set_tab(tab);
    }
}

// ---------------------------------------------------------------------------
// Main entry
// ---------------------------------------------------------------------------

pub(crate) fn main_ui(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    ui.set_toast_position(ToastPosition::BottomCenter);
    ui.set_toast_insets(cpui::Edges::xy(0.0, 34.0));

    if app.reset_session {
        app.reset_session = false;
        app.end_plugin();
        app.show_plugin = false;
        app.plugin_error = None;
        app.plugin_error_keyword = None;
        app.query.clear();
        app.cursor = 0;
        app.context_menu = None;
        app.favorite_drag = None;
        app.restart_hint = false;
        app.home_limit = HOME_PAGE_SIZE;
        app.recompute();
        app.need_focus = true;
    }

    // Drag & drop of local extension archives / DLLs (native CPUI support).
    let dropped = ui.dropped_files().to_vec();
    if !dropped.is_empty() {
        app.install_local_paths(dropped);
    }

    // Center the panel on the monitor under the cursor whenever it is summoned.
    if app.need_reposition && app.preview_window.is_none() {
        app.need_reposition = false;
        reposition_on_cursor_monitor(ui);
    }

    // Hide automatically when focus moves to another window.
    let focused = ui.window_focused();
    if focused {
        app.ever_focused = true;
    } else if app.ever_focused && app.preview_window.is_none() {
        app.ever_focused = false;
        app.need_focus = false;
        app.hidden = true;
        if app.launching.is_some() {
            // A launch is in flight: hide the panel but keep the query and
            // results. If the job fails we restore this same view with the
            // error in place; re-summoning mid-launch also keeps the results
            // instead of flashing the home grid + "正在启动 …".
            ui.hide_window();
            return;
        }
        app.reset_state_keep_session();
        app.notice = None;
        app.plugin_error = None;
        app.plugin_error_keyword = None;
        ui.hide_window();
        return;
    }

    // ---- Favorite drag state machine (home grid) -------------------------
    if let Some(drag) = app.favorite_drag.clone() {
        let pointer = ui.pointer();
        let down = ui.input().down;
        if drag.active {
            if !down {
                if let Some(p) = pointer {
                    if let Some((to, _)) = app
                        .fav_rects
                        .iter()
                        .find(|(_, rect)| rect.contains(p.0, p.1))
                    {
                        let to = *to;
                        app.move_favorite(drag.from, to);
                    }
                }
                app.favorite_drag = None;
            }
        } else if down {
            if let Some(p) = pointer {
                if (p.0 - drag.start.0).abs() + (p.1 - drag.start.1).abs() > 6.0 {
                    if let Some(state) = app.favorite_drag.as_mut() {
                        state.active = true;
                    }
                }
            }
        } else {
            app.favorite_drag = None;
        }
    }

    // ---- Keyboard ----------------------------------------------------------
    let esc_pressed = ui.take_key(Key::Escape);
    let plugin_prefix = app.show_plugin && app.has_plugin_prefix();
    if plugin_prefix {
        if esc_pressed {
            app.close_plugin_to_search(true);
        } else if app.active_plugin.is_some() && ui.shortcut_pressed(Shortcut::new('d').ctrl()) {
            app.want_detach = true;
            app.wake();
        }
    } else if esc_pressed {
        if app.context_menu.take().is_some() {
            // Menu dismissed.
        } else if app.launching.is_some() {
            // Do not clear the query to the home grid while a launch is in
            // flight: keep the results (and the launching indicator) visible.
        } else if !app.query.is_empty() {
            app.clear_query();
            app.need_focus = true;
        } else {
            app.reset_state_keep_session();
            app.ever_focused = false;
            app.need_focus = false;
            app.hidden = true;
            app.notice = None;
            ui.hide_window();
            return;
        }
    }

    if !plugin_prefix {
        let shift = ui.input().shift;
        if ui.take_key(Key::Tab) {
            app.cycle_tab(shift);
        }
        let up = ui.take_key(Key::Up);
        let down = ui.take_key(Key::Down);
        let enter = ui.take_key(Key::Enter);
        let left = ui.take_key(Key::Left);
        let right = ui.take_key(Key::Right);
        if app.context_menu.is_some() {
            if up || down || enter {
                app.context_menu = None;
            }
        } else {
            let total = app.results.len();
            let home = app.is_home_mode();
            if total > 0 {
                if home {
                    let cols = app.grid_cols.max(1);
                    let mut moved = false;
                    if down {
                        let next = app.cursor + cols;
                        app.cursor = if next < total { next } else { 0 };
                        moved = true;
                    } else if up {
                        app.cursor = if app.cursor >= cols {
                            app.cursor - cols
                        } else {
                            total - 1
                        };
                        moved = true;
                    } else if left && app.cursor > 0 {
                        app.cursor -= 1;
                        moved = true;
                    } else if right && app.cursor + 1 < total {
                        app.cursor += 1;
                        moved = true;
                    }
                    if moved {
                        // 只请求把选中格滚入视野；触底自动加载下一页由
                        // home_body 的滚动指标（剩余 ≤140 px）统一处理。
                        app.scroll_to_cursor = true;
                    }
                } else if down {
                    app.cursor = (app.cursor + 1) % total;
                    app.scroll_to_cursor = true;
                } else if up {
                    app.cursor = if app.cursor == 0 { total - 1 } else { app.cursor - 1 };
                    app.scroll_to_cursor = true;
                }
                if enter {
                    app.activate_index(ui, app.cursor);
                }
            }
        }
    }

    // ---- Layout ------------------------------------------------------------
    let t = ui.theme();
    ui.stack().fill().children(|ui| {
        // 旧版整窗卡片：155° 深海军蓝渐变 + 1 px 白 0x16 描边，圆角 12。
        ui.container(Style::column().absolute().inset(0.0)).children(|ui| {
            let stops = theme::card_stops(&t);
            ui.canvas(Sizing::FILL, Sizing::FILL).paint(move |p| {
                let (w, h) = p.size();
                p.fill_gradient(
                    Rect::new(0.0, 0.0, w, h),
                    12.0,
                    GradientShape::Linear(theme::card_angle()),
                    &stops,
                );
            });
        });
        ui.container(
            Style::column()
                .fill()
                .rounded(12.0)
                .border(1.0, theme::overlay(&t, 0x16))
                .overflow_hidden(),
        )
        .children(|ui| {
            let plugin_view = if app.show_plugin {
                app.split_plugin_query()
            } else {
                None
            };
            if let Some((idx, rest)) = plugin_view {
                let keyword = app
                    .plugins
                    .plugin(idx)
                    .map(|p| p.keyword.clone())
                    .unwrap_or_default();
                let name = app
                    .plugins
                    .plugin(idx)
                    .map(|p| p.name.clone())
                    .unwrap_or_default();
                plugin_header(app, ui, &name, &keyword);
                let ok = app.plugin_error.is_none()
                    && app.ensure_active_plugin(idx)
                    && plugin_page(app, ui, &keyword, &rest);
                if !ok {
                    plugin_error_page(app, ui);
                }
            } else {
                let outcome = header(app, ui);
                if outcome.clear_clicked {
                    // Keep the current results while a launch is in flight.
                    if app.launching.is_none() {
                        app.close_plugin_to_search(true);
                        app.clear_query();
                        app.need_focus = true;
                    }
                } else if outcome.changed {
                    app.cursor = 0;
                    app.context_menu = None;
                    app.plugin_error = None;
                    app.plugin_error_keyword = None;
                    app.recompute();
                }
                if app.need_focus {
                    if let Some(input) = &outcome.input {
                        ui.focus(input);
                        app.need_focus = false;
                    }
                }
                if app.show_plugin
                    || app.active_plugin.is_some()
                    || app.plugin_error.is_some()
                {
                    app.end_plugin();
                    app.show_plugin = false;
                    app.plugin_error = None;
                    app.plugin_error_keyword = None;
                }
                tabs_row(app, ui);
                if app.query.trim().is_empty() {
                    home_body(app, ui);
                } else {
                    results_body(app, ui);
                }
            }
        });

        // ---- Overlays -------------------------------------------------------
        if app.context_menu.is_some() {
            context_menu(app, ui, &t);
        }
        if app.favorite_drag.as_ref().is_some_and(|d| d.active) {
            drag_preview(app, ui, &t);
        }
        status_overlay(app, ui, &t);
        if ui.files_hovering() {
            drop_overlay(ui, &t);
        }
        // Old `hitkit.rs` treated the top 12 px of the borderless main window
        // as a native caption drag strip (`MAIN_TOP_DRAG_STRIP = 12`). The
        // header starts with `pt(12)`, so this overlay only covers the empty
        // margin above the search bar and does not steal clicks from it.
        ui.container(
            Style::row()
                .absolute()
                .left(0.0)
                .right(0.0)
                .top(0.0)
                .h(12.0),
        )
        .drag_window();
    });
}

/// Error page shown when a plugin fails to create/render (panic isolation).
pub(crate) fn plugin_error_page(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    let t = ui.theme();
    let message = app
        .plugin_error
        .clone()
        .unwrap_or_else(|| "扩展发生未知错误".into());
    ui.container(
        Style::column()
            .w_fill()
            .h_fill()
            .items_center()
            .justify_center()
            .gap(8.0)
            .p(18.0),
    )
    .children(|ui| {
        ui.container(
            Style::row()
                .size(52.0, 52.0)
                .items_center()
                .justify_center()
                .rounded(13.0)
                .bg(theme::tint(theme::DANGER, 0x1F))
                .border(1.0, theme::tint(theme::DANGER, 0x40)),
        )
        .children(|ui| {
            ui.icon(IconName::Warning)
                .size(24.0)
                .text_color(Color::hex(theme::DANGER));
        });
        ui.text("扩展暂时不可用").text_size(14.0).font_semibold();
        ui.text(message)
            .text_size(12.0)
            .text_color(theme::dim(&t))
            .text_align(cpui::Align::Center);
        ui.text("按 Esc 返回搜索，或删除扩展目录下对应的 DLL 后重启 Kite")
            .text_size(12.0)
            .text_color(theme::dim(&t));
    });
}

/// Old Kite extension header: plugin tab chip + Esc hint + settings gear.
fn plugin_header(app: &mut LauncherApp, ui: &mut Ui<'_>, name: &str, keyword: &str) {
    let t = ui.theme();
    let mut close_clicked = false;
    ui.container(
        Style::row()
            .w_fill()
            .pt(12.0)
            .px(12.0)
            .pb(8.0)
            .gap(8.0)
            .items_center(),
    )
    .children(|ui| {
        ui.container(
            Style::row()
                .h(38.0)
                .min_w(0.0)
                .pl(8.0)
                .pr(6.0)
                .gap(8.0)
                .items_center()
                .rounded(10.0)
                .bg(theme::overlay(&t, 0x0A))
                .border(1.0, theme::overlay(&t, 0x14)),
        )
        .children(|ui| {
            icon_tile(ui, "", theme::ACCENT, 22.0);
            ui.text(name).text_size(13.5).font_semibold();
            ui.text(keyword)
                .text_size(11.5)
                .text_color(theme::dim(&t));
            let (_, close) = ui
                .container(
                    Style::row()
                        .size(22.0, 22.0)
                        .items_center()
                        .justify_center()
                        .rounded(6.0),
                )
                .hover(move |s| s.bg(theme::overlay(&t, 0x18)))
                .children_with_response(|ui| {
                    ui.icon(IconName::Close)
                        .size(10.0)
                        .text_color(t.muted_foreground);
                });
            if close.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            if close.clicked() {
                close_clicked = true;
            }
        });
        ui.spacer();
        keycap(ui, "Esc");
        ui.text("返回搜索")
            .text_size(11.0)
            .text_color(theme::dim(&t));
        settings_icon_button(ui, app);
    });
    if close_clicked {
        app.close_plugin_to_search(true);
    }
}

/// Extension view region. Old Kite had no visible host query row here: the
/// plugin header replaces the search bar and all typing goes straight to the
/// plugin's own widgets (e.g. the JSON code editor). Arguments such as
/// `json {"a":1}` or `timestamp md5 hello` are typed in the search box and
/// passed to `ctx.query()` when Enter opens the plugin view.
fn plugin_page(app: &mut LauncherApp, ui: &mut Ui<'_>, keyword: &str, rest: &str) -> bool {
    let t = ui.theme();
    let mut ok = true;
    ui.container(
        Style::column()
            .w_fill()
            .h_fill()
            .px(12.0)
            .pb(10.0),
    )
    .children(|ui| {
        ui.container(
            Style::column()
                .w_fill()
                .h_fill()
                .p(12.0)
                .rounded(8.0)
                .bg(theme::panel_fill(&t))
                .border(1.0, theme::overlay(&t, 0x0C))
                .overflow_hidden(),
        )
        .children(|ui| {
            if app.show_plugin && app.has_plugin_prefix() {
                ok = app.render_plugin_frame(ui, keyword, rest);
            }
        });
    });
    ok
}

// ---------------------------------------------------------------------------
// Home grid
// ---------------------------------------------------------------------------

fn home_empty_state(app: &LauncherApp, ui: &mut Ui<'_>) {
    if app.tab == CategoryTab::All {
        empty_state(
            ui,
            IconName::Modules,
            "主界面还是空的",
            "在搜索结果中右键收藏，或使用过的应用和工具，都会出现在这里",
        );
    } else {
        let label = app.tab.label();
        empty_state(
            ui,
            IconName::Modules,
            &format!("「{label}」分类下没有内容"),
            "按 Tab 切换到其它分类，或输入关键词直接搜索",
        );
    }
}

fn home_body(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    // Old Kite grid geometry: cols = floor((width - 24 + gap) / (cell + gap)).
    let width = ui.window_size().0;
    let cols = (((width - 24.0 + GRID_GAP) / (GRID_CELL_W + GRID_GAP)).floor() as usize).max(1);
    app.grid_cols = cols;
    app.fav_rects.clear();
    // Only a pointer that actually moved may move the selection. Keyboard
    // scrolling slides different tiles under a stationary pointer; that must
    // not pull the selection back to the tile under the cursor.
    let pointer_now = ui.pointer();
    let hover_pointer_moved = pointer_now != app.hover_pointer;
    app.hover_pointer = pointer_now;
    let rows: Vec<(kite_core::search::SearchItem, Option<Bitmap>)> = app
        .results
        .iter()
        .map(|item| (item.clone(), app.app_icons.get(item).cloned()))
        .collect();
    let total = app.home_total;
    let shown = app.results.len();
    let favorites = app.settings.favorites.clone();
    let mut rects: Vec<(usize, Rect)> = Vec::new();
    let mut activated: Option<usize> = None;
    let mut secondary: Option<(usize, (f32, f32))> = None;
    let mut pressed: Option<(usize, (f32, f32))> = None;
    let mut hovered_index: Option<usize> = None;
    let mut load_more = false;
    let cursor = app.cursor;
    let scroll_to_cursor = app.scroll_to_cursor;

    if rows.is_empty() {
        if app.favorite_drag.is_none() {
            home_empty_state(app, ui);
        }
        app.scroll_to_cursor = false;
        app.home_scroll = None;
        app.fav_rects = rects;
        return;
    }

    let scroll = ui.scroll().w_fill().h_fill().children_with_response(|ui| {
        ui.container(
            Style::column()
                .w_fill()
                .px(12.0)
                .pb(10.0)
                .gap(GRID_GAP),
        )
        .children(|ui| {
            ui.grid_cols(cols as u32)
                .w_fill()
                .gap(GRID_GAP)
                .children(|ui| {
                    for (index, (item, bitmap)) in rows.iter().enumerate() {
                        let selected = index == cursor;
                        let t = ui.theme();
                        let fav_pos = favorites.iter().position(|id| id == &item.id);
                        let base = Style::column()
                            .w_fill()
                            .pt(10.0)
                            .pb(9.0)
                            .px(4.0)
                            .gap(7.0)
                            .items_center()
                            .rounded(10.0)
                            .bg(if selected {
                                theme::selected_bg(&t)
                            } else {
                                t.background.alpha(0.0)
                            })
                            .border(
                                1.0,
                                if selected {
                                    theme::selected_border(&t)
                                } else {
                                    t.background.alpha(0.0)
                                },
                            );
                        let hover_t = t;
                        let (_, resp) = ui
                            .container(base)
                            .hover(move |s| {
                                if selected {
                                    s.bg(theme::selected_bg(&hover_t))
                                        .border(1.0, theme::selected_border(&hover_t))
                                } else {
                                    s.bg(theme::overlay(&hover_t, 0x07))
                                }
                            })
                            .children_with_response(|ui| {
                                if let Some(bitmap) = bitmap {
                                    // 旧版首页应用图标 44 px，圆角 9。
                                    ui.container(
                                        Style::row()
                                            .size(44.0, 44.0)
                                            .items_center()
                                            .justify_center()
                                            .rounded(9.0)
                                            .overflow_hidden(),
                                    )
                                    .children(|ui| {
                                        ui.image(bitmap).size(44.0, 44.0);
                                    });
                                } else {
                                    icon_tile(ui, &item.icon, item.accent, 44.0);
                                }
                                ui.text(&item.title)
                                    .text_size(12.0)
                                    .font_medium()
                                    .truncate()
                                    .w_fill()
                                    .text_align(cpui::Align::Center);
                            });
                        if resp.hovered() && app.favorite_drag.is_none() {
                            hovered_index = Some(index);
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if index == cursor && scroll_to_cursor {
                            ui.scroll_into_view(&resp);
                        }
                        if let Some(pos) = fav_pos {
                            rects.push((pos, resp.rect()));
                        }
                        if resp.clicked() {
                            activated = Some(index);
                        }
                        if resp.secondary_clicked() && supports_context_menu(item) {
                            secondary = Some((index, ui.pointer().unwrap_or(rect_center(resp.rect()))));
                        }
                        if resp.pressed() {
                            if let Some(pos) = fav_pos {
                                pressed =
                                    Some((pos, ui.pointer().unwrap_or(rect_center(resp.rect()))));
                            }
                        }
                    }
                });
            if shown < total {
                let t = ui.theme();
                let remaining = total - shown;
                let (_, more) = ui
                    .container(
                        Style::row()
                            .w_fill()
                            .h(32.0)
                            .items_center()
                            .justify_center()
                            .gap(6.0)
                            .rounded(8.0)
                            .bg(theme::overlay(&t, 0x05))
                            .border(1.0, theme::overlay(&t, 0x0C)),
                    )
                    .hover(move |s| s.bg(theme::overlay(&t, 0x0D)))
                    .children_with_response(|ui| {
                        ui.icon(IconName::ChevronDown)
                            .size(13.0)
                            .text_color(t.accent);
                        ui.text(format!("加载更多 · 还有 {remaining} 项"))
                            .text_size(11.5)
                            .font_medium()
                            .text_color(t.accent);
                    });
                if more.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if more.clicked() {
                    load_more = true;
                }
            }
        });
    });
    let (_, area) = scroll;

    // 选中项跟随键盘滚动到可见区域（修复首页网格按下键不滚动）。
    app.scroll_to_cursor = false;

    // 旧版无限滚动：距底部 ≤ 140 px 时自动加载下一页。
    let metrics = ui.scroll_metrics(&area);
    app.home_scroll = metrics.map(|m| (m.offset, m.max_offset()));
    if shown < total {
        if let Some(metrics) = metrics {
            let max_offset = metrics.max_offset();
            let remaining_px = max_offset - metrics.offset;
            let mark = (metrics.offset, max_offset);
            if max_offset > 0.0 && remaining_px <= 140.0 && app.home_autoload_mark != Some(mark) {
                load_more = true;
                app.home_autoload_mark = Some(mark);
            }
        }
    } else {
        app.home_autoload_mark = None;
    }

    app.fav_rects = rects;
    // Hover selects an item only when the pointer actually moved. If the
    // pointer rests over a tile, arrow keys (and keyboard/auto scrolling) must
    // be able to move the selection away without hover snapping it back.
    if let Some(index) = hovered_index {
        if hover_pointer_moved && app.cursor != index {
            app.cursor = index;
        }
    }
    if let Some(index) = activated {
        app.activate_index(ui, index);
    }
    if let Some((index, pos)) = secondary {
        app.cursor = index;
        app.context_menu = Some(ContextMenuState {
            index,
            position: align_menu(pos),
        });
    }
    // Start a favorite drag only from a fresh press. `Response::pressed()`
    // stays true every frame while the button is held inside the same tile, so
    // overwriting the state here used to reset `start` (and `active`) each
    // frame — the drag never crossed the 6 px threshold and dropping on
    // another tile did nothing (v0.4.1 bug report: favorite drag reorder
    // stopped working).
    if let Some((from, start)) = pressed {
        if app.favorite_drag.is_none() {
            // `from` is the favorite index; find its item by id to get title/icon.
            let id = favorites.get(from).cloned();
            let item = id
                .and_then(|id| rows.iter().find(|(item, _)| item.id == id))
                .map(|(item, _)| item.clone());
            if let Some(item) = item {
                app.favorite_drag = Some(FavoriteDrag {
                    from,
                    start,
                    active: false,
                    title: item.title.clone(),
                    accent: item.accent,
                    icon: item.icon.clone(),
                });
            }
        }
    }
    if load_more {
        app.load_more_home();
    }
}

fn rect_center(rect: Rect) -> (f32, f32) {
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

fn align_menu(pos: (f32, f32)) -> (f32, f32) {
    (pos.0.max(8.0), pos.1.max(8.0))
}

// ---------------------------------------------------------------------------
// Results list
// ---------------------------------------------------------------------------

fn results_body(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    let total = app.results.len();
    let pointer_now = ui.pointer();
    let hover_pointer_moved = pointer_now != app.hover_pointer;
    app.hover_pointer = pointer_now;
    let rows: Vec<(kite_core::search::SearchItem, Option<Bitmap>)> = app
        .results
        .iter()
        .map(|item| (item.clone(), app.app_icons.get(item).cloned()))
        .collect();
    let selected = app.cursor.min(total.saturating_sub(1));
    let scroll_to_cursor = app.scroll_to_cursor;
    let favorites = app.settings.favorites.clone();
    let mut activated: Option<usize> = None;
    let mut secondary: Option<(usize, (f32, f32))> = None;
    let mut hovered_index: Option<usize> = None;
    let mut scrolled = false;

    if rows.is_empty() {
        let query = app.query.trim().to_string();
        empty_state(
            ui,
            IconName::Search,
            &format!("没有找到「{query}」"),
            "试试应用名、拼音首字母，或输入 关键字 + 空格 打开扩展",
        );
        app.scroll_to_cursor = false;
        return;
    }

    ui.scroll().w_fill().h_fill().children(|ui| {
        ui.column()
            .w_fill()
            .gap(2.0)
            .px(10.0)
            .pb(10.0)
            .children(|ui| {
                for (index, (item, bitmap)) in rows.iter().enumerate() {
                    let is_selected = index == selected;
                    let is_fav = favorites.iter().any(|id| id == &item.id);
                    let row = result_row(ui, item, bitmap.as_ref(), is_selected, is_fav);
                    if index == selected && scroll_to_cursor && !scrolled {
                        ui.scroll_into_view(&row.1);
                        scrolled = true;
                    }
                    let resp = &row.1;
                    if resp.hovered() {
                        hovered_index = Some(index);
                    }
                    if resp.clicked() && app.active_plugin.is_none() {
                        activated = Some(index);
                    }
                    if resp.secondary_clicked() && supports_context_menu(item) {
                        secondary = Some((index, ui.pointer().unwrap_or(rect_center(row.1.rect()))));
                    }
                }
            });
    });
    app.scroll_to_cursor = false;
    if let Some(index) = hovered_index {
        ui.set_cursor(CursorIcon::Pointer);
        // Same as the home grid: only pointer movement moves the selection,
        // so keyboard navigation works while the pointer rests on a result row.
        if hover_pointer_moved && app.cursor != index {
            app.cursor = index;
        }
    }
    if let Some(index) = activated {
        app.activate_index(ui, index);
    }
    if let Some((index, pos)) = secondary {
        app.cursor = index;
        app.context_menu = Some(ContextMenuState {
            index,
            position: pos,
        });
    }
}

/// Draws one result row (54 px high, radius 8) and returns its response.
fn result_row(
    ui: &mut Ui<'_>,
    item: &kite_core::search::SearchItem,
    bitmap: Option<&Bitmap>,
    selected: bool,
    favorite: bool,
) -> ((), Response) {
    let t = ui.theme();
    let accent = Color::hex(item.accent);
    let is_calc = item.category == kite_core::search::Category::Calculator;
    let chip_bg = if is_calc {
        theme::tint(item.accent, 0x22)
    } else {
        theme::overlay(&t, 0x07)
    };
    let chip_fg = if is_calc { accent } else { theme::dim(&t) };
    let base = Style::row()
        .w_fill()
        .h(54.0)
        .px(10.0)
        .gap(12.0)
        .items_center()
        .rounded(8.0)
        .bg(if selected {
            theme::selected_bg(&t)
        } else {
            t.background.alpha(0.0)
        })
        .border(
            1.0,
            if selected {
                theme::selected_border(&t)
            } else {
                t.background.alpha(0.0)
            },
        );
    let hover_t = t;
    let selected_for_paint = selected;
    let accent_for_paint = accent;
    let (_, resp) = ui
        .container(base)
        .hover(move |s| {
            if selected_for_paint {
                s.bg(theme::selected_bg(&hover_t))
                    .border(1.0, theme::selected_border(&hover_t))
            } else {
                s.bg(theme::overlay(&hover_t, 0x07))
            }
        })
        .children_with_response(|ui| {
            if selected {
                ui.container(
                    Style::row()
                        .absolute()
                        .left(0.0)
                        .top(16.0)
                        .size(3.0, 22.0)
                        .rounded(1.5)
                        .bg(accent_for_paint),
                )
                .children(|_| {});
            }
            if let Some(bitmap) = bitmap {
                // 旧版真实图标：36 px，圆角 6。
                ui.container(
                    Style::row()
                        .size(36.0, 36.0)
                        .items_center()
                        .justify_center()
                        .rounded(6.0)
                        .overflow_hidden(),
                )
                .children(|ui| {
                    ui.image(bitmap).size(36.0, 36.0);
                });
            } else {
                icon_tile(ui, &item.icon, item.accent, 36.0);
            }
            ui.column().w_fill().gap(2.0).children(|ui| {
                ui.text(&item.title)
                    .text_size(14.5)
                    .font_semibold()
                    .truncate()
                    .w_fill();
                ui.text(&item.subtitle)
                    .text_size(11.5)
                    .muted()
                    .truncate()
                    .w_fill();
            });
            if favorite {
                ui.icon(IconName::Star)
                    .size(12.0)
                    .text_color(Color::hex(theme::WARN));
            }
            ui.container(
                Style::row()
                    .h(20.0)
                    .px(8.0)
                    .items_center()
                    .rounded(4.0)
                    .bg(chip_bg),
            )
            .children(|ui| {
                ui.text(item.category.label())
                    .text_size(10.5)
                    .font_medium()
                    .text_color(chip_fg);
            });
            if selected {
                ui.icon(IconName::ReturnKey)
                    .size(15.0)
                    .text_color(t.accent);
            } else {
                // 旧版未选中行右侧留白占位（无箭头）。
                ui.container(Style::row().size(15.0, 15.0)).children(|_| {});
            }
        });
    ((), resp)
}

// ---------------------------------------------------------------------------
// Context menu / overlays
// ---------------------------------------------------------------------------

fn context_menu(app: &mut LauncherApp, ui: &mut Ui<'_>, t: &cpui::Theme) {
    let Some(menu) = app.context_menu else {
        return;
    };
    let Some(item) = app.results.get(menu.index).cloned() else {
        app.context_menu = None;
        return;
    };
    let mut kinds: Vec<(ContextAction, &'static str, IconName)> = Vec::new();
    if can_favorite_item(&item) {
        let favorite = app.settings.favorites.iter().any(|id| id == &item.id);
        if favorite {
            kinds.push((ContextAction::ToggleFavorite, "取消收藏", IconName::Star));
        } else {
            kinds.push((ContextAction::ToggleFavorite, "收藏", IconName::Star));
        }
    }
    // Includes classic desktop apps reported by `Get-StartApps` with a full
    // executable path as their AppID (e.g. Geek Uninstaller); packaged AUMIDs
    // keep only the favourite / positional entries.
    if kite_core::launch::supports_file_actions(&item.action) {
        kinds.push((ContextAction::Reveal, "打开文件位置", IconName::FolderOpen));
        kinds.push((ContextAction::RunAsAdmin, "以管理员身份运行", IconName::Shield));
    }
    if app.is_home_mode() && app.settings.favorites.iter().any(|id| id == &item.id) {
        kinds.push((ContextAction::FavoriteUp, "收藏上移", IconName::ArrowUp));
        kinds.push((ContextAction::FavoriteDown, "收藏下移", IconName::ArrowDown));
    }
    if kinds.is_empty() {
        app.context_menu = None;
        return;
    }

    // Clicking anywhere outside dismisses the menu (full-size transparent layer).
    let (_, backdrop) = ui
        .container(Style::column().absolute().inset(0.0))
        .children_with_response(|_| {});
    if backdrop.clicked() || backdrop.secondary_clicked() {
        app.context_menu = None;
    }
    if app.context_menu.is_none() {
        return;
    }

    let (win_w, win_h) = ui.window_size();
    let menu_w = 206.0_f32;
    let menu_h = 12.0 + kinds.len() as f32 * 34.0;
    let x = menu.position.0.min((win_w - menu_w - 8.0).max(8.0)).max(8.0);
    let y = menu.position.1.min((win_h - menu_h - 8.0).max(8.0)).max(8.0);
    let mut chosen: Option<ContextAction> = None;
    let bg = theme::toast_bg(t);
    ui.container(
        Style::column()
            .absolute()
            .left(x)
            .top(y)
            .w(menu_w)
            .p(6.0)
            .gap(2.0)
            .rounded(8.0)
            .bg(bg)
            .border(1.0, theme::overlay(t, 0x1C))
            .shadow(16.0, 6.0, t.shadow),
    )
    .children(|ui| {
        ui.container(Style::row().px(8.0).pt(2.0).pb(3.0)).children(|ui| {
            ui.text(&item.title)
                .text_size(11.0)
                .font_semibold()
                .text_color(theme::dim(t))
                .truncate()
                .w_fill();
        });
        for (kind, label, icon) in &kinds {
            let (_, resp) = ui
                .container(
                    Style::row()
                        .w_fill()
                        .h(30.0)
                        .px(8.0)
                        .gap(8.0)
                        .items_center()
                        .rounded(5.0),
                )
                .hover(move |s| s.bg(theme::overlay(t, 0x12)))
                .children_with_response(|ui| {
                    ui.icon(*icon).size(14.0).text_color(t.muted_foreground);
                    ui.text(*label).text_size(12.0);
                });
            if resp.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            if resp.clicked() {
                chosen = Some(*kind);
            }
        }
    });
    if let Some(kind) = chosen {
        app.run_context_action(kind);
    }
}

fn drag_preview(app: &mut LauncherApp, ui: &mut Ui<'_>, t: &cpui::Theme) {
    let Some(drag) = app.favorite_drag.clone() else {
        return;
    };
    let pointer = ui.pointer().unwrap_or((100.0, 100.0));
    ui.container(
        Style::row()
            .absolute()
            .left(pointer.0 + 12.0)
            .top(pointer.1 + 8.0)
            .h(34.0)
            .px(10.0)
            .gap(8.0)
            .items_center()
            .rounded(8.0)
            .bg(theme::toast_bg(t))
            .border(1.0, theme::overlay(t, 0x22))
            .shadow(12.0, 5.0, t.shadow),
    )
    .children(|ui| {
        icon_tile(ui, &drag.icon, drag.accent, 22.0);
        ui.text(&drag.title).text_size(12.0).font_medium();
    });
}

/// How long the main-window `app.notice` toast stays on screen. Matches
/// CPUI's built-in `ui.toast` default (4 s); old GPUI kept `notice` until the
/// next action/hide, which left messages such as 「已卸载 …」 stuck forever.
const NOTICE_TTL: Duration = Duration::from_secs(4);

pub(crate) fn status_overlay(app: &mut LauncherApp, ui: &mut Ui<'_>, t: &cpui::Theme) {
    // Forget the timer whenever the notice was cleared, so a later identical
    // message starts with a full TTL instead of inheriting an old timestamp.
    if app.notice.is_none() {
        app.notice_seen = None;
    }
    if let Some(status) = app.launching.clone() {
        ui.request_repaint_after(Duration::from_millis(33));
        let phase = (ui.elapsed().as_millis() % 900) as f32 / 900.0;
        let accent = t.accent;
        let bg = theme::toast_bg(t);
        // 旧版启动中提示：右下角 28 px 胶囊 + 3 个脉动圆点（5 px）。
        ui.container(
            Style::row()
                .absolute()
                .bottom(10.0)
                .right(12.0)
                .h(28.0)
                .px(10.0)
                .gap(8.0)
                .items_center()
                .rounded(6.0)
                .bg(bg)
                .border(1.0, theme::overlay(t, 0x1C)),
        )
        .children(|ui| {
            ui.canvas(19.0, 10.0).paint(move |p| {
                for i in 0..3 {
                    let ph = (phase + i as f32 / 3.0) % 1.0;
                    let wave = 0.5 - 0.5 * (ph * std::f32::consts::TAU).cos();
                    p.rounded(
                        Rect::new(i as f32 * 7.0, 2.5, 5.0, 5.0),
                        2.5,
                        accent.alpha(0.25 + 0.75 * wave),
                    );
                }
            });
            ui.text(&status).text_size(11.5).text_color(t.foreground);
        });
        return;
    }
    if let Some(notice) = app.notice.clone() {
        let now = Instant::now();
        let started = match &app.notice_seen {
            Some((text, at)) if text == &notice => *at,
            _ => {
                app.notice_seen = Some((notice.clone(), now));
                now
            }
        };
        let elapsed = now.saturating_duration_since(started);
        if elapsed >= NOTICE_TTL {
            app.notice = None;
            app.notice_seen = None;
        } else {
            ui.request_repaint_after(NOTICE_TTL - elapsed);
        }
    }
    let (text, is_error) = if let Some(notice) = &app.notice {
        let is_error = notice.contains("失败")
            || notice.contains("无法")
            || notice.contains("错误")
            || notice.contains("取消")
            || notice.contains("不支持");
        (notice.clone(), is_error)
    } else if !app.extension_errors.is_empty() {
        (
            format!("{} 个扩展加载失败，可在设置中查看", app.extension_errors.len()),
            true,
        )
    } else if let Some(error) = &app.hotkey_error {
        (error.clone(), true)
    } else {
        return;
    };
    let color = if is_error {
        Color::hex(theme::WARN)
    } else {
        Color::hex(theme::SUCCESS)
    };
    let bg = theme::toast_bg(t);
    ui.container(
        Style::row()
            .absolute()
            .bottom(10.0)
            .right(12.0)
            .h(28.0)
            .px(10.0)
            .gap(6.0)
            .items_center()
            .rounded(6.0)
            .bg(bg)
            .border(1.0, theme::overlay(t, 0x1C)),
    )
    .children(|ui| {
        ui.canvas(5.0, 5.0).paint(move |p| {
            p.rounded(Rect::new(0.0, 0.0, 5.0, 5.0), 2.5, color);
        });
        ui.text(&text).text_size(11.5).text_color(color);
    });
}

pub(crate) fn drop_overlay(ui: &mut Ui<'_>, t: &cpui::Theme) {
    let bg = t.accent.alpha(0.14);
    let border = t.accent.alpha(0.63);
    let card_bg = theme::toast_bg(t);
    let fg = t.foreground;
    let muted = t.muted_foreground;
    ui.container(
        Style::column()
            .absolute()
            .inset(0.0)
            .items_center()
            .justify_center()
            .rounded(12.0)
            .bg(bg)
            .border(1.0, border),
    )
    .children(|ui| {
        ui.container(
            Style::column()
                .items_center()
                .gap(8.0)
                .px(28.0)
                .py(20.0)
                .rounded(14.0)
                .bg(card_bg)
                .border(1.0, theme::overlay(t, 0x22)),
        )
        .children(|ui| {
            ui.container(
                Style::row()
                    .size(44.0, 44.0)
                    .items_center()
                    .justify_center()
                    .rounded(12.0)
                    .bg(theme::tint(theme::ACCENT, 0x2A)),
            )
            .children(|ui| {
                ui.icon(IconName::Archive)
                    .size(22.0)
                    .text_color(t.accent);
            });
            ui.text("松开以安装扩展")
                .text_size(14.0)
                .font_semibold()
                .text_color(fg);
            ui.text("支持 .zip 安装包或 .dll 扩展文件")
                .text_size(11.5)
                .text_color(muted);
        });
    });
}

// ---------------------------------------------------------------------------
// Geometry helpers
// ---------------------------------------------------------------------------

fn reposition_on_cursor_monitor(ui: &mut Ui<'_>) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
        let mut pt = POINT { x: 0, y: 0 };
        let ok = unsafe { GetCursorPos(&mut pt) } != 0;
        let (w, h) = ui.window_size();
        let monitors = ui.monitors().to_vec();
        let scale: f32 = monitors.first().map(|m| m.scale).unwrap_or(1.0).max(0.1);
        // `GetCursorPos` returns physical pixels while CPUI monitor geometry is
        // logical: convert with the primary monitor's scale (best effort).
        let logical = (pt.x as f32 / scale, pt.y as f32 / scale);
        let target = monitors
            .iter()
            .find(|m| ok && m.bounds.contains(logical.0, logical.1))
            .or_else(|| monitors.iter().find(|m| m.primary))
            .or_else(|| monitors.first())
            .cloned();
        if let Some(monitor) = target {
            let area = monitor.work_area;
            let x = area.x + (area.w - w) / 2.0;
            let y = area.y + ((area.h - h) / 2.0).max(20.0);
            ui.set_window_position(x, y);
        }
    }
}
