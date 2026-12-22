//! Immediate-mode UI for the standalone settings window (常规 / 扩展管理 /
//! 扩展商店) and the detached extension window (`Ctrl+D`).

use cpui::{Color, CursorIcon, IconName, Key, Rect, Style, ToastPosition, Ui};

use crate::hotkey::Hotkey;
use crate::launcher::{DetachedState, LauncherApp, SettingsTab, WIN_H_EXT};
use crate::market::{self, MarketSort};
use crate::plugins::PluginInfo;
use crate::settings::ThemePref;
use crate::theme;
use crate::ui::{self, keycap, soft_badge};
use crate::update;

const _: f32 = WIN_H_EXT;

fn win_key_down() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_LWIN, VK_RWIN,
        };
        unsafe {
            ((GetAsyncKeyState(VK_LWIN as i32) as u16) & 0x8000 != 0)
                || ((GetAsyncKeyState(VK_RWIN as i32) as u16) & 0x8000 != 0)
        }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Old `section_title`: 11 px semibold dim caption.
fn section_title(ui: &mut Ui<'_>, title: &str) {
    let t = ui.theme();
    ui.container(Style::row().w_fill().pt(4.0).pb(1.0)).children(|ui| {
        ui.text(title)
            .text_size(11.0)
            .font_semibold()
            .text_color(theme::dim(&t));
    });
}

/// Old compact settings button: 28 px high, radius 6, 12 px medium text.
fn old_button(ui: &mut Ui<'_>, label: &str, primary: bool, disabled: bool) -> bool {
    let t = ui.theme();
    let bg = if primary {
        t.accent
    } else {
        theme::overlay(&t, 0x08)
    };
    let border = if primary {
        Color::hex(0).alpha(0.0)
    } else {
        theme::overlay(&t, 0x14)
    };
    let fg = if primary {
        Color::hex(0xFFFFFF)
    } else {
        t.foreground
    };
    let hover_t = t;
    let (_, resp) = ui
        .container(
            Style::row()
                .h(28.0)
                .px(12.0)
                .items_center()
                .justify_center()
                .rounded(6.0)
                .border(1.0, border)
                .bg(bg)
                .opacity(if disabled { 0.55 } else { 1.0 }),
        )
        .hover(move |s| {
            if primary {
                s.opacity(0.85)
            } else {
                s.bg(theme::overlay(&hover_t, 0x12))
            }
        })
        .children_with_response(|ui| {
            ui.text(label)
                .text_size(12.0)
                .font_medium()
                .text_color(fg);
        });
    if !disabled && resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    !disabled && resp.clicked()
}

/// Old 38×22 pill switch with a 16 px thumb.
fn old_switch(ui: &mut Ui<'_>, on: bool, accent: Color) {
    let t = ui.theme();
    ui.container(
        Style::row()
            .size(38.0, 22.0)
            .rounded(11.0)
            .bg(if on {
                accent
            } else {
                theme::overlay(&t, 0x16)
            }),
    )
    .children(|ui| {
        ui.container(
            Style::row()
                .absolute()
                .top(3.0)
                .left(if on { 19.0 } else { 3.0 })
                .size(16.0, 16.0)
                .rounded(8.0)
                .bg(Color::hex(0xFFFFFF)),
        )
        .children(|_| {});
    });
}

/// 28 px window-control button (pin / minimize / close) in the old style.
fn window_button(ui: &mut Ui<'_>, icon: IconName, tip: &str, active: bool, danger_hover: bool) -> bool {
    let t = ui.theme();
    let bg = if active {
        theme::tint(theme::ACCENT, 0x2E)
    } else {
        Color::hex(0).alpha(0.0)
    };
    let border = if active {
        theme::tint(theme::ACCENT, 0x60)
    } else {
        Color::hex(0).alpha(0.0)
    };
    let hover_t = t;
    let (_, resp) = ui
        .container(
            Style::row()
                .size(28.0, 28.0)
                .items_center()
                .justify_center()
                .rounded(6.0)
                .border(1.0, border)
                .bg(bg),
        )
        .hover(move |s| {
            s.bg(if danger_hover {
                theme::tint(theme::DANGER, 0x30)
            } else {
                theme::overlay(&hover_t, 0x12)
            })
        })
        .children_with_response(|ui| {
            ui.icon(icon).size(14.0).text_color(if active {
                t.accent
            } else {
                t.muted_foreground
            });
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    ui.tooltip(&resp, tip);
    resp.clicked()
}

// ---------------------------------------------------------------------------
// Settings window
// ---------------------------------------------------------------------------

pub(crate) fn settings_ui(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    ui.set_toast_position(ToastPosition::BottomCenter);
    ui.set_toast_insets(cpui::Edges::xy(0.0, 34.0));

    let dropped = ui.dropped_files().to_vec();
    if !dropped.is_empty() {
        app.install_local_paths(dropped);
    }

    if app.hotkey_recording {
        if let Some(first) = ui.input().shortcuts.first().copied() {
            let win = win_key_down();
            app.on_hotkey_record_shortcut(&first, win);
        }
    } else if ui.take_key(Key::Escape) {
        ui.close_window();
    }

    let t = ui.theme();
    let mut switch_tab: Option<SettingsTab> = None;
    let mut want_refresh = false;

    ui.stack().fill().children(|ui| {
        // 旧版设置页整窗卡片：155° 深海军蓝渐变 + 白 0x16 描边 + 圆角 12。
        ui.container(Style::column().absolute().inset(0.0)).children(|ui| {
            let stops = theme::card_stops(&t);
            ui.canvas(cpui::Sizing::FILL, cpui::Sizing::FILL).paint(move |p| {
                let (w, h) = p.size();
                p.fill_gradient(
                    cpui::Rect::new(0.0, 0.0, w, h),
                    12.0,
                    cpui::GradientShape::Linear(theme::card_angle()),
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
            // 旧版设置页头部：标题「设置」+ 标签 chips + 已顶置 + pin/min/close。
            ui.container(
                Style::row()
                    .w_fill()
                    .h(66.0)
                    .pt(12.0)
                    .px(24.0)
                    .pb(8.0)
                    .gap(10.0)
                    .items_center(),
            )
            .drag_window()
            .children(|ui| {
                ui.text("设置").text_size(16.0).font_semibold();
                ui.container(Style::row().items_center().gap(6.0)).children(|ui| {
                    for tab in SettingsTab::ALL {
                        let active = tab == app.settings_tab;
                        let label = match tab {
                            SettingsTab::General => "通用".to_string(),
                            SettingsTab::Extensions => {
                                format!("扩展管理 {}", app.plugins.len())
                            }
                            SettingsTab::Market => "扩展商店".to_string(),
                        };
                        let bg = if active {
                            theme::tint(theme::ACCENT, 0x26)
                        } else {
                            theme::overlay(&t, 0x06)
                        };
                        let border = if active {
                            theme::tint(theme::ACCENT, 0x50)
                        } else {
                            theme::overlay(&t, 0x0E)
                        };
                        let fg = if active {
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
                                ui.text(label)
                                    .text_size(12.5)
                                    .font_semibold()
                                    .text_color(fg);
                            });
                        if resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if resp.clicked() {
                            switch_tab = Some(tab);
                        }
                    }
                });
                ui.spacer();
                if app.settings_pinned {
                    ui.container(
                        Style::row()
                            .h(20.0)
                            .px(7.0)
                            .items_center()
                            .rounded(6.0)
                            .bg(theme::tint(theme::ACCENT, 0x22)),
                    )
                    .children(|ui| {
                        ui.text("已顶置").text_size(10.0).text_color(t.accent);
                    });
                }
                let pin_icon = if app.settings_pinned {
                    IconName::Pin
                } else {
                    IconName::PinOff
                };
                if window_button(ui, pin_icon, "置顶设置窗口", app.settings_pinned, false) {
                    app.toggle_settings_pin(ui);
                }
                if window_button(ui, IconName::Minus, "最小化", false, false) {
                    ui.minimize_window();
                }
                if window_button(ui, IconName::Close, "关闭设置", false, true) {
                    ui.close_window();
                }
            });

            // 内容滚动区：px 20 / pb 12 / gap 8，与旧版一致。
            ui.container(Style::column().w_fill().h_fill()).children(|ui| {
                let (_, scroll_resp) = ui.scroll().w_fill().h_fill().children_with_response(|ui| {
                    ui.column()
                        .w_fill()
                        .px(20.0)
                        .pb(12.0)
                        .gap(8.0)
                        .children(|ui| match app.settings_tab {
                            SettingsTab::General => general_tab(app, ui),
                            SettingsTab::Extensions => extensions_tab(app, ui),
                            SettingsTab::Market => {
                                if market_tab(app, ui) {
                                    want_refresh = true;
                                }
                            }
                        });
                });
                // Old settings scroll handle: reset to the top on tab switch,
                // sort/search changes; the store auto-loads the next page when
                // within 180 px of the bottom (with the "加载更多" button as
                // fallback), matching the GPUI implementation.
                if app.settings_scroll_top {
                    ui.set_scroll_offset(&scroll_resp, 0.0);
                } else if app.settings_tab == SettingsTab::Market {
                    if let Some(metrics) = ui.scroll_metrics(&scroll_resp) {
                        if market_should_autoload(
                            metrics.offset,
                            metrics.max_offset(),
                            app.market.loaded,
                            app.market.has_more,
                            app.market.loading,
                            app.market.loading_more,
                            app.market.error.is_some(),
                        ) {
                            app.load_more_market();
                        }
                    }
                }
            });

            // 旧版底部提示栏：Esc 提示 + 自动保存/通知 + 重启 Kite。
            settings_footer(app, ui);
        });

        // Old GPUI `render_toast` returned None while settings was open: the
        // notice is shown by `settings_footer` only, never as a second
        // bottom-right toast (which also kept stale 「已卸载 …」 messages alive).
        if ui.files_hovering() {
            ui::drop_overlay(ui, &t);
        }
        if app.hotkey_recording {
            recording_overlay(app, ui, &t);
        }
    });

    if let Some(tab) = switch_tab {
        app.settings_tab = tab;
        // Old `set_settings_tab` cleared the footer notice on every tab switch.
        app.notice = None;
        app.notice_seen = None;
        app.settings_scroll_top = true;
        if tab == SettingsTab::Market && !app.market.loaded && !app.market.loading {
            want_refresh = true;
        }
        app.ensure_market_versions();
    }
    if want_refresh {
        app.refresh_market();
    }
    app.settings_scroll_top = false;
}

/// Old Kite settings footer: Esc hint on the left, auto-save/notice status and
/// the always-present 重启 Kite button on the right.
fn settings_footer(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    let t = ui.theme();
    let mut relaunch = false;
    ui.container(
        Style::row()
            .w_fill()
            .h(36.0)
            .px(18.0)
            .items_center()
            .justify_between(),
    )
    .children(|ui| {
        ui.container(Style::row().items_center().gap(5.0)).children(|ui| {
            keycap(ui, "Esc");
            ui.text(if app.hotkey_recording {
                "取消录制"
            } else {
                "返回搜索"
            })
            .text_size(11.0)
            .text_color(theme::dim(&t));
        });
        ui.container(Style::row().items_center().gap(10.0)).children(|ui| {
            if let Some(notice) = &app.notice {
                let is_error = notice.contains("失败")
                    || notice.contains("无法")
                    || notice.contains("错误")
                    || notice.contains("取消")
                    || notice.contains("不支持");
                let color = if is_error {
                    Color::hex(theme::WARN)
                } else {
                    Color::hex(theme::SUCCESS)
                };
                ui.container(Style::row().gap(6.0).items_center()).children(|ui| {
                    ui.canvas(5.0, 5.0).paint(move |p| {
                        p.rounded(Rect::new(0.0, 0.0, 5.0, 5.0), 2.5, color);
                    });
                    ui.text(notice).text_size(11.5).text_color(color);
                });
            } else {
                ui.text("更改会自动保存")
                    .text_size(10.5)
                    .text_color(theme::overlay(&t, 0x26));
            }
            let hint = app.restart_hint;
            let text_color = if hint { t.accent } else { t.muted_foreground };
            let border = if hint {
                theme::tint(theme::ACCENT, 0x55)
            } else {
                theme::overlay(&t, 0x14)
            };
            let bg = if hint {
                theme::tint(theme::ACCENT, 0x22)
            } else {
                theme::overlay(&t, 0x07)
            };
            let hover_t = t;
            let (_, resp) = ui
                .container(
                    Style::row()
                        .h(24.0)
                        .px(8.0)
                        .gap(5.0)
                        .items_center()
                        .rounded(5.0)
                        .border(1.0, border)
                        .bg(bg),
                )
                .hover(move |s| s.bg(theme::overlay(&hover_t, 0x18)))
                .children_with_response(|ui| {
                    ui.icon(IconName::Refresh).size(11.0).text_color(text_color);
                    ui.text("重启 Kite").text_size(11.0).text_color(text_color);
                });
            if resp.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            if resp.clicked() {
                relaunch = true;
            }
        });
    });
    if relaunch {
        match crate::relaunch() {
            Ok(()) => ui.quit(),
            Err(error) => app.notice = Some(format!("重启失败：{error}")),
        }
    }
}

fn recording_overlay(app: &mut LauncherApp, ui: &mut Ui<'_>, t: &cpui::Theme) {
    let scrim = t.scrim;
    ui.container(
        Style::column()
            .absolute()
            .inset(0.0)
            .items_center()
            .justify_center()
            .bg(scrim)
            .rounded(18.0),
    )
    .children(|ui| {
        ui.container(
            Style::column()
                .items_center()
                .gap(8.0)
                .px(28.0)
                .py(20.0)
                .rounded(14.0)
                .bg(t.surface)
                .border(1.0, t.accent)
                .shadow(18.0, 6.0, t.shadow),
        )
        .children(|ui| {
            soft_badge(ui, IconName::Keyboard, t.accent, 38.0);
            ui.text("请按下新的快捷键").text_size(15.0).font_semibold();
            ui.text("需包含 Ctrl / Alt / Shift / Win 中的至少一个，按 Esc 取消")
                .text_size(11.5)
                .muted();
            let parts = Hotkey::parse(&app.settings.hotkey)
                .map(|h| h.display_parts())
                .unwrap_or_default();
            ui.row().gap(5.0).items_center().children(|ui| {
                ui.text("当前：").text_size(11.0).muted();
                for p in &parts {
                    keycap(ui, p);
                }
            });
            if ui.button("取消录制").small().ghost().clicked() {
                app.abort_hotkey_record();
            }
        });
    });
}

fn general_tab(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    let t = ui.theme();
    let accent = t.accent;

    section_title(ui, "通用");

    // ── 开机自动启动（旧版 58 px 行，整行可点击）──────────────────────────
    {
        let hover_t = t;
        let (_, row) = ui
            .container(
                Style::row()
                    .w_fill()
                    .h(58.0)
                    .px(12.0)
                    .gap(12.0)
                    .items_center()
                    .rounded(8.0)
                    .bg(theme::overlay(&t, 0x05))
                    .border(1.0, theme::overlay(&t, 0x0C)),
            )
            .hover(move |s| s.bg(theme::overlay(&hover_t, 0x09)))
            .children_with_response(|ui| {
                ui::icon_tile(ui, "icons/power.svg", theme::WARN, 34.0);
                ui.column().w_fill().gap(2.0).children(|ui| {
                    ui.text("开机自动启动").text_size(13.5).font_semibold();
                    ui.text("登录 Windows 后自动在托盘运行 Kite，不弹出窗口")
                        .text_size(11.5)
                        .muted();
                });
                old_switch(ui, app.settings.autostart, Color::hex(theme::WARN));
            });
        if row.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if row.clicked() {
            app.toggle_autostart();
        }
    }

    // ── 全局呼出热键（旧版 58 px 行：kbd chips + 修改/取消 + 已注册状态）──
    {
        let recording = app.hotkey_recording;
        ui.container(
            Style::row()
                .w_fill()
                .h(58.0)
                .px(12.0)
                .gap(12.0)
                .items_center()
                .rounded(8.0)
                .bg(theme::overlay(&t, 0x05))
                .border(1.0, theme::overlay(&t, 0x0C)),
        )
        .children(|ui| {
            ui::icon_tile(ui, "icons/keyboard.svg", theme::ACCENT_CYAN, 34.0);
            ui.column().w_fill().gap(2.0).children(|ui| {
                ui.text("全局呼出热键").text_size(13.5).font_semibold();
                ui.text(if recording {
                    "请按下新的快捷键（Esc 取消）"
                } else {
                    "在任意应用中呼出或隐藏 Kite"
                })
                .text_size(11.5)
                .muted();
            });
            if recording {
                ui.container(
                    Style::row()
                        .h(24.0)
                        .px(8.0)
                        .items_center()
                        .rounded(5.0)
                        .bg(theme::tint(theme::ACCENT, 0x22))
                        .border(1.0, theme::tint(theme::ACCENT, 0x55)),
                )
                .children(|ui| {
                    ui.text("请按下新快捷键…")
                        .text_size(11.0)
                        .text_color(Color::hex(theme::ACCENT_CYAN));
                });
                if old_button(ui, "取消", false, false) {
                    app.abort_hotkey_record();
                }
            } else {
                let parts = Hotkey::parse(&app.settings.hotkey)
                    .map(|h| h.display_parts())
                    .unwrap_or_default();
                ui.container(Style::row().gap(4.0).items_center()).children(|ui| {
                    for part in &parts {
                        keycap(ui, part);
                    }
                });
                if old_button(ui, "修改", false, false) {
                    app.begin_hotkey_record();
                }
            }
            if recording {
                ui.text("录制中…")
                    .text_size(11.0)
                    .text_color(Color::hex(theme::ACCENT_CYAN));
            } else if let Some(error) = &app.hotkey_error {
                ui.text(format!("注册失败：{error}"))
                    .text_size(11.0)
                    .text_color(Color::hex(theme::WARN));
            } else {
                ui.text("已注册")
                    .text_size(11.0)
                    .text_color(Color::hex(theme::SUCCESS));
            }
        });
        if let Some(error) = app.tray_error.clone() {
            ui.container(
                Style::row()
                    .w_fill()
                    .px(12.0)
                    .py(9.0)
                    .gap(8.0)
                    .items_center()
                    .rounded(8.0)
                    .bg(theme::tint(theme::WARN, 0x14))
                    .border(1.0, theme::tint(theme::WARN, 0x40)),
            )
            .children(|ui| {
                ui.text(format!("托盘图标不可用：{error}"))
                    .text_size(11.5)
                    .text_color(Color::hex(theme::WARN));
            });
        }
    }

    // ── 外观（新增深浅主题；沿用旧版设置标签 chips 的视觉）────────────────
    section_title(ui, "外观");
    {
        ui.container(
            Style::row()
                .w_fill()
                .h(58.0)
                .px(12.0)
                .gap(12.0)
                .items_center()
                .rounded(8.0)
                .bg(theme::overlay(&t, 0x05))
                .border(1.0, theme::overlay(&t, 0x0C)),
        )
        .children(|ui| {
            ui::icon_tile(ui, "icons/palette.svg", theme::ACCENT, 34.0);
            ui.column().w_fill().gap(2.0).children(|ui| {
                ui.text("外观").text_size(13.5).font_semibold();
                ui.text("选择 Kite 的配色方案，修改后立即生效并保存")
                    .text_size(11.5)
                    .muted();
            });
            let mut chosen: Option<ThemePref> = None;
            for pref in [ThemePref::System, ThemePref::Light, ThemePref::Dark] {
                let active = app.settings.appearance == pref;
                let bg = if active {
                    theme::tint(theme::ACCENT, 0x26)
                } else {
                    theme::overlay(&t, 0x06)
                };
                let border = if active {
                    theme::tint(theme::ACCENT, 0x50)
                } else {
                    theme::overlay(&t, 0x0E)
                };
                let fg = if active { t.accent } else { t.muted_foreground };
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
                        ui.text(pref.label())
                            .text_size(12.5)
                            .font_semibold()
                            .text_color(fg);
                    });
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() {
                    chosen = Some(pref);
                }
            }
            if let Some(pref) = chosen {
                app.set_appearance(pref, ui);
            }
        });
    }

    // ── 关于 & 更新（旧版 about_row：渐变 kite 图标 + 标题/版本/状态/说明 + 按钮）──
    section_title(ui, "关于");
    {
        let version = env!("CARGO_PKG_VERSION");
        let available = app.update.available.clone();
        let status_color = if app.update.installing {
            Color::hex(theme::ACCENT_CYAN)
        } else if available.is_some() {
            accent
        } else if app.update.error.is_some() {
            Color::hex(theme::WARN)
        } else if app.update.checked {
            Color::hex(theme::SUCCESS)
        } else {
            t.muted_foreground
        };
        let status_text = if app.update.installing {
            "安装程序已启动，Kite 即将重启…".to_string()
        } else if let Some(info) = &available {
            if app.update.downloading {
                format!(
                    "正在下载 {}（{:.1} MB）…",
                    info.asset_name,
                    info.asset_size as f64 / 1_048_576.0
                )
            } else {
                format!("发现新版本 {}（当前 v{version}）", info.tag)
            }
        } else if app.update.checking {
            "正在检查更新…".to_string()
        } else if let Some(error) = &app.update.error {
            format!("检查失败：{error}")
        } else if app.update.checked {
            "已是最新版本".to_string()
        } else {
            "启动时自动检查更新".to_string()
        };
        let pages = kite_core::settings_data::settings_pages().len();
        let mut do_check = false;
        let mut do_install = false;
        ui.container(
            Style::row()
                .w_fill()
                .p(12.0)
                .gap(12.0)
                .items_center()
                .rounded(8.0)
                .bg(theme::overlay(&t, 0x05))
                .border(1.0, theme::overlay(&t, 0x0C)),
        )
        .children(|ui| {
            theme::brand_mark(ui, 34.0);
            ui.column().w_fill().gap(2.0).children(|ui| {
                ui.container(Style::row().items_center().gap(8.0)).children(|ui| {
                    ui.text("Kite").text_size(13.5).font_semibold();
                    ui.text(format!(
                        "v{version} · CPUI {} · 扩展协议 ABI v1",
                        kite_sdk::CPUI_VERSION
                    ))
                    .text_size(11.0)
                    .text_color(theme::dim(&t));
                });
                ui.text(&status_text).text_size(11.5).text_color(status_color);
                ui.text(format!(
                    "Rust · CPUI · 纯 CPU 渲染，无 WebView · 已索引 {} 个应用 · {} 个设置页 · {} 个扩展",
                    app.app_count,
                    pages,
                    app.plugins.len()
                ))
                .text_size(11.5)
                .muted()
                .truncate()
                .w_fill();
                ui.text(format!(
                    "设置保存于 {}",
                    kite_core::usage::config_dir().join("settings.json").display()
                ))
                .text_size(11.0)
                .text_color(theme::dim(&t))
                .truncate()
                .w_fill();
            });
            match &available {
                Some(info) if !app.update.downloading && !app.update.installing => {
                    if old_button(ui, &format!("下载并安装 v{}", info.version), true, false) {
                        do_install = true;
                    }
                }
                Some(_) => {
                    old_button(
                        ui,
                        if app.update.downloading {
                            "下载中…"
                        } else {
                            "安装中…"
                        },
                        true,
                        true,
                    );
                }
                None => {
                    if old_button(
                        ui,
                        if app.update.checking {
                            "检查中…"
                        } else {
                            "检查更新"
                        },
                        false,
                        app.update.checking,
                    ) {
                        do_check = true;
                    }
                }
            }
        });
        if do_install {
            app.install_update();
        }
        if do_check {
            app.check_for_updates();
        }
    }
}

// ---------------------------------------------------------------------------
// Installed extensions (扩展管理)
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Old GPUI look for extension management / marketplace
// ---------------------------------------------------------------------------

/// Settings-tile icon declared by the plugin's `Plugin::ICON` metadata (the
/// `kite_plugin_metadata` export of kite-sdk 0.3+). The SDK recommends a CPUI
/// `IconName` variant name (`"Timer"`, `"Braces"`, `"Palette"`, …), matched
/// case-insensitively; legacy `icons/<name>.svg` asset paths are accepted too.
/// Unknown/empty values fall back to the generic plug icon.
fn extension_icon(plugin: &PluginInfo) -> IconName {
    let raw = plugin.icon.trim();
    if raw.is_empty() {
        return IconName::Plug;
    }
    if let Some(icon) = IconName::ALL
        .iter()
        .find(|icon| icon.name().eq_ignore_ascii_case(raw))
    {
        return *icon;
    }
    if raw.starts_with("icons/") || raw.ends_with(".svg") {
        let mapped = crate::assets::icon(raw);
        if mapped != IconName::Sparkle {
            return mapped;
        }
    }
    IconName::Plug
}

/// Tile/switch accent from the plugin metadata; `0` (older plugins) uses the
/// host's accent colour.
fn extension_accent(plugin: &PluginInfo) -> u32 {
    if plugin.accent == 0 {
        theme::ACCENT
    } else {
        plugin.accent
    }
}

/// Author shown in the old `vX · author` meta text. Plugins built with
/// kite-sdk 0.2/0.3 may leave `AUTHOR` empty: fall back to the DLL name.
fn extension_author(plugin: &PluginInfo) -> &str {
    let author = plugin.author.trim();
    if author.is_empty() {
        plugin.dll_name.as_str()
    } else {
        author
    }
}

/// Project homepage from the plugin metadata; only http(s) URLs become links.
fn extension_homepage(plugin: &PluginInfo) -> Option<&str> {
    let url = plugin.homepage.trim();
    if url.starts_with("https://") || url.starts_with("http://") {
        Some(url)
    } else {
        None
    }
}

fn installed_matches(plugin: &PluginInfo, needle: &str) -> bool {
    needle.is_empty()
        || plugin.name.to_lowercase().contains(needle)
        || plugin.keyword.contains(needle)
        || plugin.id.to_lowercase().contains(needle)
        || plugin.description.to_lowercase().contains(needle)
        || plugin.dll_name.to_lowercase().contains(needle)
        || plugin.author.to_lowercase().contains(needle)
        || plugin.homepage.to_lowercase().contains(needle)
}

/// Old 34 px tinted extension icon tile (8 px radius, 17 px glyph).
fn extension_tile(ui: &mut Ui<'_>, icon: IconName, accent: u32) {
    ui.container(
        Style::row()
            .size(34.0, 34.0)
            .items_center()
            .justify_center()
            .rounded(8.0)
            .bg(theme::tint(accent, 0x26))
            .border(1.0, theme::tint(accent, 0x40)),
    )
    .children(|ui| {
        ui.icon(icon).size(17.0).text_color(Color::hex(accent));
    });
}

/// Old shared search box: 34 px high, 8 px radius, white(0x08) fill,
/// white(0x10) border, magnifier + search input + clear cross.
fn old_search_box(ui: &mut Ui<'_>, value: &mut String, placeholder: &str) -> bool {
    let t = ui.theme();
    let mut changed = false;
    ui.container(
        Style::row()
            .w_fill()
            .h(34.0)
            .px(10.0)
            .gap(8.0)
            .items_center()
            .rounded(8.0)
            .bg(theme::overlay(&t, 0x08))
            .border(1.0, theme::overlay(&t, 0x10)),
    )
    .children(|ui| {
        ui.icon(IconName::Search)
            .size(14.0)
            .text_color(theme::dim(&t));
        let input = ui
            .text_input(value)
            .placeholder(placeholder)
            .unframed()
            .w_fill()
            .clearable();
        if input.response().changed() {
            changed = true;
        }
    });
    changed
}

/// Old 24 px tinted action chip (重启生效 / 更新到 vX).
fn tinted_action(ui: &mut Ui<'_>, icon: IconName, label: &str, tint: Color) -> bool {
    let bg = tint.alpha(0.13);
    let hover_bg = tint.alpha(0.20);
    let border = tint.alpha(0.33);
    let (_, resp) = ui
        .container(
            Style::row()
                .h(24.0)
                .px(8.0)
                .gap(5.0)
                .items_center()
                .rounded(5.0)
                .border(1.0, border)
                .bg(bg)
        )
        .hover(move |s| s.bg(hover_bg))
        .children_with_response(|ui| {
            ui.icon(icon).size(12.0).text_color(tint);
            ui.text(label).text_size(11.0).text_color(tint);
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

fn extensions_tab(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    let _ = old_search_box(
        ui,
        &mut app.installed_query,
        "搜索已安装的扩展（名称、关键字、作者）",
    );

    let t = ui.theme();
    let needle = app.installed_query.trim().to_lowercase();
    let query_text = app.installed_query.trim().to_string();
    let total = app.plugins.len();
    let infos: Vec<PluginInfo> = app
        .plugins
        .plugins()
        .filter(|p| installed_matches(p, &needle))
        .cloned()
        .collect();
    let matched = infos.len();
    let count_label = if needle.is_empty() {
        format!("已安装 {total} 个扩展")
    } else {
        format!("匹配 {matched} / {total} 个扩展")
    };

    // Old heading row: caption + drag-install hint on the left, count on the right.
    {
        let t = ui.theme();
        ui.container(
            Style::row()
                .w_fill()
                .items_center()
                .justify_between()
                .pt(2.0),
        )
        .children(|ui| {
            ui.container(Style::row().items_center().gap(8.0))
                .children(|ui| {
                    ui.text("扩展管理")
                        .text_size(11.0)
                        .font_semibold()
                        .text_color(theme::dim(&t));
                    ui.text("将扩展的 .zip 安装包或 .dll 文件拖入窗口即可安装")
                        .text_size(10.5)
                        .text_color(theme::dim(&t));
                });
            ui.text(&count_label)
                .text_size(10.5)
                .text_color(theme::dim(&t));
        });
    }

    let mut toggle: Option<String> = None;
    let mut uninstall: Option<String> = None;
    let mut update_repo: Option<String> = None;
    let mut open_homepage: Option<String> = None;
    let mut restart = false;

    for plugin in &infos {
        let t = ui.theme();
        let icon = extension_icon(plugin);
        let accent = extension_accent(plugin);
        let accent_color = Color::hex(accent);
        let source_repo = app.source_repo_for_file(&plugin.dll_name);
        let latest_version = source_repo
            .as_deref()
            .and_then(|repo| app.latest_version_for_repo(repo));
        let update_available = latest_version
            .as_deref()
            .is_some_and(|latest| update::is_newer(latest, &plugin.version));
        let pending_restart = app.file_pending_replace(&plugin.dll_name);
        let busy_update = source_repo
            .as_deref()
            .is_some_and(|repo| app.market.busy_repo.as_deref() == Some(repo));
        let source_label = extension_author(plugin);
        let homepage = extension_homepage(plugin);
        // Kite ships no bundled extensions, so every discovered extension is
        // user-installed; the old 「· 用户安装」 suffix was redundant (user
        // request, v0.4.6) and is no longer shown.
        let meta_text = format!("v{} · {source_label}", plugin.version);
        let description = if plugin.description.is_empty() {
            "（无描述）".to_string()
        } else {
            plugin.description.clone()
        };

        ui.container(
            Style::row()
                .w_fill()
                .px(12.0)
                .py(9.0)
                .gap(12.0)
                .items_center()
                .rounded(8.0)
                .bg(theme::overlay(&t, 0x05))
                .border(1.0, theme::overlay(&t, 0x0C))
                .opacity(if plugin.enabled { 1.0 } else { 0.6 }),
        )
        .children(|ui| {
            extension_tile(ui, icon, accent);
            ui.column().w_fill().gap(3.0).children(|ui| {
                // v0.4.6 follow-up: keyword keycap sits on the title/meta line
                // (per user's annotated screenshot) instead of a third line, so
                // each row is shorter and all six extensions fit on one page.
                ui.row().items_center().gap(8.0).children(|ui| {
                    ui.text(&plugin.name).text_size(13.5).font_semibold();
                    ui.text(&meta_text)
                        .text_size(10.5)
                        .text_color(theme::dim(&t));
                    keycap(ui, &plugin.keyword);
                    // Project homepage link from the SDK metadata (http/https
                    // only). Subtle icon chip with a tooltip showing the URL.
                    if let Some(homepage) = homepage {
                        let hover_t = t;
                        let (_, link) = ui
                            .container(
                                Style::row()
                                    .size(20.0, 20.0)
                                    .items_center()
                                    .justify_center()
                                    .rounded(5.0),
                            )
                            .hover(move |s| s.bg(theme::overlay(&hover_t, 0x14)))
                            .children_with_response(|ui| {
                                ui.icon(IconName::ExternalLink)
                                    .size(12.0)
                                    .text_color(theme::dim(&t));
                            });
                        ui.tooltip(&link, format!("项目主页：{homepage}"));
                        if link.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if link.clicked() {
                            open_homepage = Some(homepage.to_string());
                        }
                    }
                });
                ui.text(&description)
                    .text_size(11.5)
                    .muted()
                    .truncate()
                    .w_fill();
            });
            ui.row().items_center().gap(8.0).children(|ui| {
                // Old 38×22 toggle switch.
                let (_, sw) = ui
                    .container(Style::row())
                    .children_with_response(|ui| {
                        old_switch(ui, plugin.enabled, accent_color);
                    });
                if sw.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if sw.clicked() {
                    toggle = Some(plugin.id.clone());
                }

                if pending_restart {
                    if tinted_action(ui, IconName::Refresh, "重启生效", accent_color) {
                        restart = true;
                    }
                } else if update_available {
                    if busy_update {
                        ui.text("更新中…").text_size(10.5).muted();
                    } else if let (Some(latest), Some(repo)) =
                        (latest_version.as_deref(), source_repo.as_deref())
                    {
                        if tinted_action(
                            ui,
                            IconName::Refresh,
                            &format!("更新到 v{latest}"),
                            Color::hex(theme::WARN),
                        ) {
                            update_repo = Some(repo.to_string());
                        }
                    }
                }

                // Every extension is user-installed (no bundled presets), so
                // 卸载 is always available — no `user_installed` gating.
                let (_, resp) = ui
                    .container(
                        Style::row()
                            .h(24.0)
                            .px(8.0)
                            .gap(5.0)
                            .items_center()
                            .rounded(5.0)
                            .border(1.0, theme::overlay(&t, 0x14)),
                    )
                    .hover(move |s| s.bg(theme::tint(theme::DANGER, 0x22)))
                    .children_with_response(|ui| {
                        ui.icon(IconName::Trash)
                            .size(12.0)
                            .text_color(t.muted_foreground);
                        ui.text("卸载")
                            .text_size(11.0)
                            .text_color(t.muted_foreground);
                    });
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() {
                    uninstall = Some(plugin.id.clone());
                }
            });
        });
    }

    for error in app.extension_errors.clone() {
        warn_row(ui, &error);
    }
    if total == 0 && app.extension_errors.is_empty() {
        ui.text("未发现扩展。到「扩展商店」安装，或将扩展的 .zip / .dll 文件拖入窗口安装。")
            .text_size(11.5)
            .text_color(theme::dim(&t));
    } else if matched == 0 && !needle.is_empty() {
        ui.container(
            Style::row()
                .w_fill()
                .px(12.0)
                .py(14.0)
                .items_center()
                .rounded(8.0)
                .bg(theme::overlay(&ui.theme(), 0x04))
                .border(1.0, theme::overlay(&ui.theme(), 0x0A)),
        )
        .children(|ui| {
            ui.text(format!("没有找到与“{query_text}”匹配的已安装扩展"))
                .text_size(11.5)
                .muted();
        });
    }

    if let Some(id) = toggle {
        app.toggle_extension(&id);
    }
    if let Some(id) = uninstall {
        app.uninstall_extension(&id);
    }
    if let Some(repo) = update_repo {
        app.install_repo(repo);
    }
    if let Some(url) = open_homepage {
        if let Err(error) =
            kite_core::launch::execute(&kite_core::search::Action::OpenUri(url))
        {
            app.notice = Some(format!("无法打开项目主页：{error}"));
        }
    }
    if restart {
        match crate::relaunch() {
            Ok(()) => ui.quit(),
            Err(error) => app.notice = Some(format!("重启失败：{error}")),
        }
    }
}

/// Old amber warning card for load errors in the extension pages.
fn warn_row(ui: &mut Ui<'_>, message: &str) {
    ui.container(
        Style::row()
            .w_fill()
            .px(12.0)
            .py(9.0)
            .gap(8.0)
            .items_center()
            .rounded(8.0)
            .bg(theme::tint(theme::WARN, 0x14))
            .border(1.0, theme::tint(theme::WARN, 0x40)),
    )
    .children(|ui| {
        ui.text(message)
            .text_size(11.5)
            .text_color(Color::hex(theme::WARN))
            .w_fill();
    });
}

// ---------------------------------------------------------------------------
// Extension marketplace (扩展商店) — GPUI-era layout
// ---------------------------------------------------------------------------

/// Old GPUI marketplace infinite-scroll trigger: only when the list has more
/// pages, is idle and error-free, and the viewport is within 180 px of the
/// bottom of a scrollable list. The "加载更多" button stays as the fallback.
fn market_should_autoload(
    offset: f32,
    max_offset: f32,
    loaded: bool,
    has_more: bool,
    loading: bool,
    loading_more: bool,
    has_error: bool,
) -> bool {
    max_offset > 0.0
        && max_offset - offset <= 180.0
        && loaded
        && has_more
        && !loading
        && !loading_more
        && !has_error
}

/// Returns true when the user asked for an immediate refresh.
fn market_tab(app: &mut LauncherApp, ui: &mut Ui<'_>) -> bool {
    let t = ui.theme();
    let market_sort = app.market.sort;
    let market_loading = app.market.loading;
    let market_loaded = app.market.loaded;
    let market_repos = app.market.repos.clone();
    let market_total = app.market.total_count;
    let market_has_more = app.market.has_more;
    let market_query = app.market.query.clone();

    let loaded_label = if market_loaded && !market_repos.is_empty() {
        if market_has_more {
            format!("已加载 {} / 共 {} 个仓库", market_repos.len(), market_total)
        } else {
            format!("共 {} 个仓库", market_total)
        }
    } else {
        String::new()
    };

    let mut copy_prompt = false;
    let mut sort_clicked: Option<MarketSort> = None;
    let mut refresh_clicked = false;

    // Old heading row: caption + count on the left; copy-prompt, sort chips and
    // refresh on the right.
    ui.container(
        Style::row()
            .w_fill()
            .items_center()
            .justify_between()
            .pt(4.0),
    )
    .children(|ui| {
        ui.container(Style::row().items_center().gap(8.0).min_w(0.0))
            .children(|ui| {
                ui.text("扩展商店 · GitHub topic: kite-ext")
                    .text_size(11.0)
                    .font_semibold()
                    .text_color(theme::dim(&t));
                if !loaded_label.is_empty() {
                    ui.text(&loaded_label)
                        .text_size(10.5)
                        .text_color(theme::dim(&t));
                }
            });
        ui.container(Style::row().items_center().gap(6.0))
            .children(|ui| {
                // Persistent "copy dev prompt" entry (also repeated in the empty state).
                let bg = theme::tint(theme::ACCENT, 0x16);
                let hover_bg = theme::tint(theme::ACCENT, 0x2C);
                let (_, resp) = ui
                    .container(
                        Style::row()
                            .h(22.0)
                            .px(8.0)
                            .gap(5.0)
                            .items_center()
                            .rounded(5.0)
                            .border(1.0, theme::tint(theme::ACCENT, 0x40))
                            .bg(bg)
                    )
                    .hover(move |s| s.bg(hover_bg))
                    .children_with_response(|ui| {
                        ui.icon(IconName::Clipboard)
                            .size(11.0)
                            .text_color(t.accent);
                        ui.text("复制开发提示词")
                            .text_size(11.0)
                            .text_color(t.accent);
                    });
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() {
                    copy_prompt = true;
                }

                for (option, label) in [
                    (MarketSort::Stars, "Star 最多"),
                    (MarketSort::Updated, "最近更新"),
                ] {
                    let active = market_sort == option;
                    let bg = if active {
                        theme::tint(theme::ACCENT, 0x22)
                    } else {
                        theme::overlay(&t, 0x07)
                    };
                    let border = if active {
                        theme::tint(theme::ACCENT, 0x55)
                    } else {
                        theme::overlay(&t, 0x10)
                    };
                    let fg = if active {
                        t.accent
                    } else {
                        t.muted_foreground
                    };
                    let hover_bg = theme::overlay(&t, 0x14);
                    let (_, resp) = ui
                        .container(
                            Style::row()
                                .h(22.0)
                                .px(8.0)
                                .items_center()
                                .rounded(5.0)
                                .border(1.0, border)
                                .bg(bg)
                        )
                        .hover(move |s| s.bg(hover_bg))
                        .children_with_response(|ui| {
                            ui.text(label).text_size(11.0).text_color(fg);
                        });
                    if resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if resp.clicked() {
                        sort_clicked = Some(option);
                    }
                }

                let refresh_label = if market_loading { "搜索中…" } else { "刷新" };
                let refresh_hover = theme::overlay(&t, 0x14);
                let (_, resp) = ui
                    .container(
                        Style::row()
                            .h(22.0)
                            .px(8.0)
                            .gap(5.0)
                            .items_center()
                            .rounded(5.0)
                            .border(1.0, theme::overlay(&t, 0x12))
                            .bg(theme::overlay(&t, 0x07))
                    )
                    .hover(move |s| s.bg(refresh_hover))
                    .children_with_response(|ui| {
                        ui.icon(IconName::Refresh)
                            .size(11.0)
                            .text_color(t.muted_foreground);
                        ui.text(refresh_label)
                            .text_size(11.0)
                            .text_color(t.muted_foreground);
                    });
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() && !market_loading {
                    refresh_clicked = true;
                }
            });
    });

    if let Some(sort) = sort_clicked {
        app.set_market_sort(sort);
    }

    let query_changed = old_search_box(ui, &mut app.market.query, "搜索扩展（名称、描述、作者）");
    if query_changed {
        app.settings_scroll_top = true;
        app.start_market_search(420);
    }

    // Re-read state after a possible sort / search start above.
    let loading = app.market.loading;
    let loading_more = app.market.loading_more;
    let loaded = app.market.loaded;
    let error = app.market.error.clone();
    let repos = app.market.repos.clone();
    let has_more = app.market.has_more;
    let busy_repo = app.market.busy_repo.clone();
    let any_busy = busy_repo.is_some();

    let mut install_target: Option<String> = None;
    let mut load_more_clicked = false;
    let mut restart = false;

    if repos.is_empty() {
        if loading {
            ui.container(
                Style::row()
                    .w_fill()
                    .px(12.0)
                    .py(14.0)
                    .items_center()
                    .rounded(8.0)
                    .bg(theme::overlay(&t, 0x04))
                    .border(1.0, theme::overlay(&t, 0x0A)),
            )
            .children(|ui| {
                ui.text("正在从 GitHub 搜索 kite-ext 主题的扩展仓库…")
                    .text_size(11.5)
                    .muted();
            });
        } else if let Some(error) = &error {
            warn_row(ui, error);
        } else if loaded {
            let empty_text = if market_query.trim().is_empty() {
                "暂未找到包含 kite-ext 主题的仓库".to_string()
            } else {
                format!("没有找到与“{}”匹配的扩展仓库", market_query.trim())
            };
            let bg = theme::tint(theme::ACCENT, 0x16);
            let hover_bg = theme::tint(theme::ACCENT, 0x2A);
            ui.container(
                Style::column()
                    .w_fill()
                    .gap(8.0)
                    .items_start()
                    .px(12.0)
                    .py(14.0)
                    .rounded(8.0)
                    .bg(theme::overlay(&t, 0x04))
                    .border(1.0, theme::overlay(&t, 0x0A)),
            )
            .children(|ui| {
                ui.text(&empty_text).text_size(11.5).muted();
                let (_, resp) = ui
                    .container(
                        Style::row()
                            .h(24.0)
                            .px(10.0)
                            .gap(6.0)
                            .items_center()
                            .rounded(5.0)
                            .border(1.0, theme::tint(theme::ACCENT, 0x44))
                            .bg(bg)
                    )
                    .hover(move |s| s.bg(hover_bg))
                    .children_with_response(|ui| {
                        ui.icon(IconName::Clipboard)
                            .size(11.0)
                            .text_color(t.accent);
                        ui.text("没有找到想要的扩展？复制开发指引提示词，粘贴给任意 AI Agent 帮你开发扩展")
                            .text_size(11.5)
                            .text_color(t.accent);
                    });
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() {
                    copy_prompt = true;
                }
            });
        }
    }

    for repo in &repos {
        let t = ui.theme();
        let expected = market::expected_dll_name(repo);
        let installed_version = app.installed_version_for_file(&expected);
        let installed = installed_version.is_some();
        let latest_version = app.latest_version_for_repo(&repo.full_name);
        let update_available = match (&installed_version, &latest_version) {
            (Some(current), Some(latest)) => update::is_newer(latest, current),
            _ => false,
        };
        let pending_restart = installed && app.file_pending_replace(&expected);
        let busy = busy_repo.as_deref() == Some(repo.full_name.as_str());
        let description = repo
            .description
            .clone()
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| "（该仓库没有填写简介）".to_string());
        let (installed_label, installed_color) = if installed {
            if pending_restart {
                ("待重启生效".to_string(), t.accent)
            } else if update_available {
                let latest = latest_version.clone().unwrap_or_default();
                (format!("可更新 v{latest}"), Color::hex(theme::WARN))
            } else {
                ("已安装".to_string(), Color::hex(theme::SUCCESS))
            }
        } else {
            (String::new(), Color::hex(theme::SUCCESS))
        };

        ui.container(
            Style::row()
                .w_fill()
                .px(12.0)
                .py(10.0)
                .gap(12.0)
                .items_center()
                .rounded(8.0)
                .bg(theme::overlay(&t, 0x05))
                .border(1.0, theme::overlay(&t, 0x0C)),
        )
        .children(|ui| {
            // Old store rows used a globe tile (accent tint) as the repo icon.
            ui.container(
                Style::row()
                    .size(34.0, 34.0)
                    .items_center()
                    .justify_center()
                    .rounded(8.0)
                    .bg(theme::tint(theme::ACCENT, 0x22)),
            )
            .children(|ui| {
                ui.icon(IconName::Globe).size(17.0).text_color(t.accent);
            });

            ui.column().w_fill().gap(3.0).children(|ui| {
                ui.row().items_center().gap(8.0).children(|ui| {
                    ui.text(&repo.full_name)
                        .text_size(13.0)
                        .font_semibold()
                        .truncate();
                    if let Some(latest) = &latest_version {
                        ui.container(
                            Style::row()
                                .h(18.0)
                                .px(6.0)
                                .items_center()
                                .rounded(4.0)
                                .bg(theme::overlay(&t, 0x0A))
                                .border(1.0, theme::overlay(&t, 0x12)),
                        )
                        .children(|ui| {
                            ui.text(format!("v{latest}"))
                                .text_size(10.0)
                                .text_color(theme::dim(&t));
                        });
                    }
                    ui.text(format!("★ {}", repo.stargazers_count))
                        .text_size(10.5)
                        .text_color(Color::hex(theme::WARN));
                });
                ui.text(&description)
                    .text_size(11.5)
                    .muted()
                    .truncate()
                    .w_fill();
            });

            if installed {
                ui.text(&installed_label)
                    .text_size(10.5)
                    .text_color(installed_color);
            }

            if busy {
                let label = if installed { "更新中…" } else { "安装中…" };
                ui.container(
                    Style::row()
                        .h(26.0)
                        .px(10.0)
                        .items_center()
                        .rounded(6.0)
                        .bg(theme::overlay(&t, 0x08))
                        .border(1.0, theme::overlay(&t, 0x12)),
                )
                .children(|ui| {
                    ui.text(label).text_size(11.5).muted();
                });
            } else if pending_restart {
                let hover_bg = theme::tint(theme::ACCENT, 0x33);
                let (_, resp) = ui
                    .container(
                        Style::row()
                            .h(26.0)
                            .px(10.0)
                            .gap(5.0)
                            .items_center()
                            .rounded(6.0)
                            .border(1.0, theme::tint(theme::ACCENT, 0x55))
                            .bg(theme::tint(theme::ACCENT, 0x22))
                    )
                    .hover(move |s| s.bg(hover_bg))
                    .children_with_response(|ui| {
                        ui.icon(IconName::Refresh).size(12.0).text_color(t.accent);
                        ui.text("重启生效").text_size(11.5).text_color(t.accent);
                    });
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() {
                    restart = true;
                }
            } else {
                let label = if update_available {
                    "更新"
                } else if installed {
                    "重新安装"
                } else {
                    "安装"
                };
                let accent = update_available || !installed;
                let bg = if accent {
                    theme::tint(theme::ACCENT, 0x26)
                } else {
                    theme::overlay(&t, 0x08)
                };
                let border = if accent {
                    theme::tint(theme::ACCENT, 0x55)
                } else {
                    theme::overlay(&t, 0x14)
                };
                let fg = if accent {
                    t.accent
                } else {
                    t.muted_foreground
                };
                let hover_bg = theme::overlay(&t, 0x18);
                let (_, resp) = ui
                    .container(
                        Style::row()
                            .h(26.0)
                            .px(10.0)
                            .items_center()
                            .rounded(6.0)
                            .border(1.0, border)
                            .bg(bg)
                            .opacity(if any_busy { 0.5 } else { 1.0 })
                    )
                    .hover(move |s| s.bg(hover_bg))
                    .children_with_response(|ui| {
                        ui.text(label).text_size(11.5).text_color(fg);
                    });
                if resp.hovered() && !any_busy {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() && !any_busy {
                    install_target = Some(repo.full_name.clone());
                }
            }
        });
    }

    // Footer row under the list: loading / retry / load-more / all loaded.
    if !repos.is_empty() {
        if loading_more {
            ui.container(
                Style::row()
                    .w_fill()
                    .py(8.0)
                    .items_center()
                    .justify_center(),
            )
            .children(|ui| {
                ui.text("正在加载更多…").text_size(11.0).muted();
            });
        } else if let Some(error) = &error {
            let hover_t = t;
            ui.container(
                Style::row()
                    .w_fill()
                    .px(12.0)
                    .py(9.0)
                    .gap(8.0)
                    .items_center()
                    .justify_between()
                    .rounded(8.0)
                    .bg(theme::tint(theme::WARN, 0x14))
                    .border(1.0, theme::tint(theme::WARN, 0x40)),
            )
            .children(|ui| {
                    ui.text(error)
                        .text_size(11.5)
                        .text_color(Color::hex(theme::WARN))
                        .w_fill();
                    let (_, resp) = ui
                        .container(
                            Style::row()
                                .h(24.0)
                                .px(8.0)
                                .items_center()
                                .rounded(5.0)
                                .border(1.0, theme::overlay(&t, 0x14))
                        )
                        .hover(move |s| s.bg(theme::overlay(&hover_t, 0x14)))
                        .children_with_response(|ui| {
                            ui.text("重试").text_size(11.0).muted();
                        });
                    if resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if resp.clicked() {
                        load_more_clicked = true;
                    }
                });
        } else if has_more {
            ui.container(
                Style::row()
                    .w_fill()
                    .justify_center()
                    .py(4.0),
            )
            .children(|ui| {
                let hover_t = t;
                let (_, resp) = ui
                    .container(
                        Style::row()
                            .h(28.0)
                            .px(14.0)
                            .items_center()
                            .rounded(6.0)
                            .border(1.0, theme::overlay(&t, 0x12))
                            .bg(theme::overlay(&t, 0x07))
                    )
                    .hover(move |s| s.bg(theme::overlay(&hover_t, 0x16)))
                    .children_with_response(|ui| {
                        ui.text("加载更多").text_size(11.5).muted();
                    });
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() {
                    load_more_clicked = true;
                }
            });
        } else if loaded {
            ui.container(
                Style::row()
                    .w_fill()
                    .py(8.0)
                    .items_center()
                    .justify_center(),
            )
            .children(|ui| {
                ui.text("已加载全部结果")
                    .text_size(11.0)
                    .text_color(theme::dim(&t));
            });
        }
    }

    if let Some(repo) = install_target {
        app.install_repo(repo);
    }
    if load_more_clicked {
        app.load_more_market();
    }
    if restart {
        match crate::relaunch() {
            Ok(()) => ui.quit(),
            Err(error) => app.notice = Some(format!("重启失败：{error}")),
        }
    }
    if copy_prompt {
        ui.copy_text(crate::launcher::GUIDE_PROMPT.to_string());
        app.notice = Some(
            "已复制插件开发提示词，可粘贴给任意 AI Agent 并替换需求占位".to_string(),
        );
    }
    refresh_clicked
}

// ---------------------------------------------------------------------------
// Detached extension window (Ctrl+D)
// ---------------------------------------------------------------------------

pub(crate) fn detached_ui(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    let Some(detached) = app.detached.clone() else {
        ui.close_window();
        return;
    };
    let DetachedState {
        ext_index,
        keyword,
        query,
    } = detached.clone();
    let name = app
        .plugins
        .plugin(ext_index)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "Kite 扩展".to_string());
    if ui.take_key(Key::Escape) {
        ui.close_window();
        return;
    }
    let t = ui.theme();

    ui.stack().fill().children(|ui| {
        // 与主面板一致的旧版整窗渐变卡片（155°，圆角 12）。
        ui.container(Style::column().absolute().inset(0.0)).children(|ui| {
            let stops = theme::card_stops(&t);
            ui.canvas(cpui::Sizing::FILL, cpui::Sizing::FILL).paint(move |p| {
                let (w, h) = p.size();
                p.fill_gradient(
                    cpui::Rect::new(0.0, 0.0, w, h),
                    12.0,
                    cpui::GradientShape::Linear(theme::card_angle()),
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
            // Custom title bar: drag to move, pin (always on top), minimize
            // and close. The taskbar shows this window.
            ui.container(
                Style::row()
                    .w_fill()
                    .h(52.0)
                    .px(16.0)
                    .gap(8.0)
                    .items_center(),
            )
            .drag_window()
            .children(|ui| {
                theme::brand_mark(ui, 24.0);
                ui.text(&name).text_size(14.0).font_semibold();
                ui.text(&keyword)
                    .text_size(11.5)
                    .text_color(theme::dim(&t));
                ui.spacer();
                if app.detached_pinned {
                    ui.container(
                        Style::row()
                            .h(20.0)
                            .px(7.0)
                            .items_center()
                            .rounded(6.0)
                            .bg(theme::tint(theme::ACCENT, 0x22)),
                    )
                    .children(|ui| {
                        ui.text("已顶置").text_size(10.0).text_color(t.accent);
                    });
                }
                let pin_icon = if app.detached_pinned {
                    IconName::Pin
                } else {
                    IconName::PinOff
                };
                if window_button(ui, pin_icon, "窗口置顶", app.detached_pinned, false) {
                    app.detached_pinned = !app.detached_pinned;
                    ui.set_always_on_top(app.detached_pinned);
                }
                if window_button(ui, IconName::Minus, "最小化", false, false) {
                    ui.minimize_window();
                }
                if window_button(ui, IconName::Close, "关闭（销毁扩展）", false, true) {
                    ui.close_window();
                }
            });

            // 旧版分离窗口同样没有额外的宿主搜索框：标题栏下面是扩展自己的
            // 界面，键盘/IME/鼠标直接交给插件控件。分离时的查询参数保存在
            // `detached.query` 中并原样传给 `ctx.query()`。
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
                    ok = app.render_plugin_frame(ui, &keyword, &query);
                });
            });
            if !ok {
                ui::plugin_error_page(app, ui);
            }
        });
        ui::status_overlay(app, ui, &t);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn plugin(keyword: &str, dll_name: &str) -> PluginInfo {
        PluginInfo {
            id: format!("test.{keyword}"),
            name: format!("Test {keyword}"),
            keyword: keyword.to_string(),
            description: "desc".into(),
            version: "1.0.0".into(),
            dll_name: dll_name.to_string(),
            path: PathBuf::from(dll_name),
            author: String::new(),
            icon: String::new(),
            accent: 0,
            homepage: String::new(),
            enabled: true,
            user_installed: true,
        }
    }

    fn with_metadata(
        keyword: &str,
        author: &str,
        icon: &str,
        accent: u32,
        homepage: &str,
    ) -> PluginInfo {
        let mut info = plugin(keyword, "kite_ext_x.dll");
        info.author = author.to_string();
        info.icon = icon.to_string();
        info.accent = accent;
        info.homepage = homepage.to_string();
        info
    }

    #[test]
    fn extension_metadata_drives_icon_accent_author_and_homepage() {
        // CPUI IconName names (case-insensitive), legacy asset paths, and the
        // generic fallbacks for plugins without metadata.
        assert_eq!(extension_icon(&with_metadata("a", "", "Timer", 0, "")).name(), "Timer");
        assert_eq!(extension_icon(&with_metadata("a", "", "timer", 0, "")).name(), "Timer");
        assert_eq!(extension_icon(&with_metadata("a", "", "Braces", 0, "")).name(), "Braces");
        assert_eq!(extension_icon(&with_metadata("a", "", "icons/palette.svg", 0, "")).name(), "Palette");
        assert_eq!(extension_icon(&with_metadata("a", "", "clock.svg", 0, "")).name(), "Clock");
        assert_eq!(extension_icon(&plugin("custom", "mine.dll")).name(), "Plug");
        assert_eq!(extension_icon(&with_metadata("a", "", "NoSuchIcon", 0, "")).name(), "Plug");
        assert_eq!(extension_icon(&with_metadata("a", "", "icons/unknown.svg", 0, "")).name(), "Plug");

        assert_eq!(extension_accent(&plugin("custom", "mine.dll")), theme::ACCENT);
        assert_eq!(extension_accent(&with_metadata("a", "", "", 0x22D3EE, "")), 0x22D3EE);

        assert_eq!(extension_author(&with_metadata("a", " Kite ", "", 0, "")), "Kite");
        assert_eq!(extension_author(&plugin("custom", "mine.dll")), "mine.dll");

        assert_eq!(
            extension_homepage(&with_metadata("a", "", "", 0, "https://github.com/kite-official/kite-ext-x")),
            Some("https://github.com/kite-official/kite-ext-x")
        );
        assert_eq!(extension_homepage(&with_metadata("a", "", "", 0, "http://example.com")), Some("http://example.com"));
        assert_eq!(extension_homepage(&with_metadata("a", "", "", 0, "javascript:alert(1)")), None);
        assert_eq!(extension_homepage(&with_metadata("a", "", "", 0, "file:///C:/x")), None);
        assert_eq!(extension_homepage(&plugin("custom", "mine.dll")), None);
    }

    #[test]
    fn installed_search_matches_metadata_author_and_homepage() {
        let hosts = with_metadata(
            "hosts",
            "Kite",
            "FileConfig",
            0x34D399,
            "https://github.com/kite-official/kite-ext-hosts",
        );
        assert!(installed_matches(&hosts, "kite"));
        assert!(installed_matches(&hosts, "github.com/kite-official"));
        assert!(installed_matches(&hosts, "kite_ext_x.dll"));
        let hzero = with_metadata("hzero", "xausky", "Database", 0xFBBF24, "");
        assert!(installed_matches(&hzero, "xausky"));
        // Without metadata the DLL name is the visible author/fallback.
        let old = plugin("legacy", "legacy_old.dll");
        assert_eq!(extension_author(&old), "legacy_old.dll");
        assert!(installed_matches(&old, "legacy_old.dll"));
    }

    #[test]
    fn marketplace_autoload_matches_gpui_threshold() {
        // Near the bottom (<= 180 px) with more pages, idle and no error.
        assert!(market_should_autoload(100.0, 250.0, true, true, false, false, false));
        assert!(market_should_autoload(250.0, 250.0, true, true, false, false, false));
        assert!(market_should_autoload(70.0, 250.0, true, true, false, false, false));
        // Too far from the bottom (181 px).
        assert!(!market_should_autoload(69.0, 250.0, true, true, false, false, false));
        // A list that does not scroll must not trigger auto-loading.
        assert!(!market_should_autoload(0.0, 0.0, true, true, false, false, false));
        // Busy / error / no-more-pages / not-loaded guards.
        assert!(!market_should_autoload(100.0, 250.0, true, true, true, false, false));
        assert!(!market_should_autoload(100.0, 250.0, true, true, false, true, false));
        assert!(!market_should_autoload(100.0, 250.0, true, true, false, false, true));
        assert!(!market_should_autoload(100.0, 250.0, true, false, false, false, false));
        assert!(!market_should_autoload(100.0, 250.0, false, true, false, false, false));
    }
}
