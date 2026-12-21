//! Immediate-mode UI for the standalone settings window (常规 / 扩展管理 /
//! 扩展商店) and the detached extension window (`Ctrl+D`).

use std::time::Duration;

use cpui::{Color, CursorIcon, IconName, Key, Rect, Style, ToastPosition, Ui};

use crate::hotkey::Hotkey;
use crate::launcher::{
    stars_label, DetachedState, LauncherApp, SettingsTab, VersionState, WIN_H_EXT,
};
use crate::market::{self, MarketSort};
use crate::plugins::PluginInfo;
use crate::settings::ThemePref;
use crate::theme;
use crate::ui::{self, keycap, pill, soft_badge};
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

fn error_row(ui: &mut Ui<'_>, message: &str) {
    let danger = ui.theme().danger;
    ui.container(
        Style::row()
            .w_fill()
            .p(9.0)
            .gap(8.0)
            .items_center()
            .rounded(8.0)
            .bg(danger.alpha(0.10))
            .border(1.0, danger.alpha(0.30)),
    )
    .children(|ui| {
        ui.icon(IconName::Warning).size(15.0).text_color(danger);
        ui.text(message).text_size(11.5).text_color(danger).w_fill();
    });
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
                ui.scroll().w_fill().h_fill().children(|ui| {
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
            });

            // 旧版底部提示栏：Esc 提示 + 自动保存/通知 + 重启 Kite。
            settings_footer(app, ui);
        });

        ui::status_overlay(app, ui, &t);
        if ui.files_hovering() {
            ui::drop_overlay(ui, &t);
        }
        if app.hotkey_recording {
            recording_overlay(app, ui, &t);
        }
    });

    if let Some(tab) = switch_tab {
        app.settings_tab = tab;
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

fn extensions_tab(app: &mut LauncherApp, ui: &mut Ui<'_>) {
    let t = ui.theme();
    ui.container(
        Style::row()
            .w_fill()
            .h(36.0)
            .px(10.0)
            .gap(8.0)
            .items_center()
            .rounded(8.0)
            .bg(theme::overlay(&t, 0x05))
            .border(1.0, theme::overlay(&t, 0x0C)),
    )
    .children(|ui| {
        ui.icon(IconName::Search)
            .size(14.0)
            .text_color(t.muted_foreground);
        let input = ui
            .text_input(&mut app.installed_query)
            .placeholder("搜索已安装扩展（名称、关键字、DLL）…")
            .unframed()
            .w_fill();
        let _ = input.response();
    });

    ui.row().w_fill().items_center().gap(8.0).children(|ui| {
        ui.text(format!("已安装扩展 · {}", app.plugins.len()))
            .text_size(12.5)
            .font_semibold();
        ui.spacer();
        if ui
            .button("重新扫描")
            .small()
            .ghost()
            .icon(IconName::Refresh)
            .clicked()
        {
            app.reload_extensions();
            app.notice = Some("已重新扫描扩展目录".to_string());
        }
    });

    let needle = app.installed_query.trim().to_lowercase();
    let infos: Vec<PluginInfo> = app
        .plugins
        .plugins()
        .filter(|p| {
            needle.is_empty()
                || p.name.to_lowercase().contains(&needle)
                || p.keyword.contains(&needle)
                || p.id.contains(&needle)
                || p.description.to_lowercase().contains(&needle)
                || p.dll_name.to_lowercase().contains(&needle)
        })
        .cloned()
        .collect();
    let mut toggle: Option<String> = None;
    let mut uninstall: Option<String> = None;

    for plugin in &infos {
        let t = ui.theme();
        let desc: String = if plugin.description.is_empty() {
            "（无描述）".to_string()
        } else {
            plugin.description.clone()
        };
        ui.container(
            Style::row()
                .w_fill()
                .px(12.0)
                .py(10.0)
                .gap(10.0)
                .items_center()
                .rounded(8.0)
                .bg(theme::overlay(&t, 0x05))
                .border(1.0, theme::overlay(&t, 0x0C)),
        )
        .children(|ui| {
            ui::icon_tile(ui, "", 0x7C9CFF, 34.0);
            ui.column().w_fill().gap(2.0).children(|ui| {
                ui.row().gap(7.0).items_center().children(|ui| {
                    ui.text(&plugin.name).text_size(13.0).font_semibold();
                    keycap(ui, &format!("{} + 空格", plugin.keyword));
                    if plugin.enabled {
                        pill(ui, "已启用", Color::hex(theme::SUCCESS));
                    } else {
                        pill(ui, "已禁用", Color::hex(theme::WARN));
                    }
                    if plugin.user_installed {
                        let accent = ui.theme().accent;
                        pill(ui, "用户安装", accent);
                    }
                });
                ui.text(&desc)
                    .text_size(11.5)
                    .muted()
                    .truncate()
                    .w_fill();
                ui.text(format!("v{} · {}", plugin.version, plugin.dll_name))
                    .text_size(10.5)
                    .muted();
            });
            if ui
                .button(if plugin.enabled { "禁用" } else { "启用" })
                .small()
                .ghost()
                .clicked()
            {
                toggle = Some(plugin.id.clone());
            }
            if ui
                .button("卸载")
                .small()
                .danger()
                .icon(IconName::Trash)
                .clicked()
            {
                uninstall = Some(plugin.id.clone());
            }
        });
    }

    for error in app.extension_errors.clone() {
        error_row(ui, &error);
    }
    if app.plugins.len() == 0 && app.extension_errors.is_empty() {
        ui.text("没有发现扩展。把扩展 DLL 放进扩展目录，或把 .zip / .dll 直接拖进这个窗口安装。")
            .text_size(12.0)
            .muted();
    }
    ui.text("提示：扩展运行在 Kite 插件 ABI v1（CPUI 0.4.2）上；旧版 GPUI 协议扩展无法加载，会在上方给出明确的升级提示。")
        .text_size(11.0)
        .muted();

    if let Some(id) = toggle {
        app.toggle_extension(&id);
    }
    if let Some(id) = uninstall {
        app.uninstall_extension(&id);
    }
}

// ---------------------------------------------------------------------------
// Extension marketplace (扩展商店)
// ---------------------------------------------------------------------------

/// Returns true when the user asked for an immediate refresh.
fn market_tab(app: &mut LauncherApp, ui: &mut Ui<'_>) -> bool {
    let t = ui.theme();
    let mut query_changed = false;
    let mut refresh_clicked = false;

    ui.container(
        Style::row()
            .w_fill()
            .h(36.0)
            .px(10.0)
            .gap(8.0)
            .items_center()
            .rounded(8.0)
            .bg(theme::overlay(&t, 0x05))
            .border(1.0, theme::overlay(&t, 0x0C)),
    )
    .children(|ui| {
        ui.icon(IconName::Search)
            .size(14.0)
            .text_color(t.muted_foreground);
        let input = ui
            .text_input(&mut app.market.query)
            .placeholder("搜索扩展商店（GitHub topic:kite-ext）…")
            .unframed()
            .w_fill();
        let response = input.response();
        if response.changed() {
            query_changed = true;
        }
    });

    let mut sort = app.market.sort;
    ui.row().w_fill().items_center().gap(8.0).children(|ui| {
        ui.segmented(&mut sort).small().children(|group| {
            let _ = group.item(MarketSort::Stars, "Star 最多");
            let _ = group.item(MarketSort::Updated, "最近更新");
        });
        ui.spacer();
        if ui
            .button("刷新")
            .small()
            .ghost()
            .icon(IconName::Refresh)
            .disabled(app.market.loading)
            .clicked()
        {
            refresh_clicked = true;
        }
    });
    if sort != app.market.sort {
        app.set_market_sort(sort);
    }
    if query_changed {
        app.settings_scroll_top = true;
        app.start_market_search(420);
    }

    if app.market.loading && app.market.repos.is_empty() {
        ui.row().w_fill().items_center().gap(8.0).children(|ui| {
            ui.icon(IconName::Loader)
                .size(14.0)
                .text_color(t.accent);
            ui.text("正在加载扩展商店…").text_size(12.0).muted();
        });
    }
    if let Some(error) = app.market.error.clone() {
        let danger = t.danger;
        ui.container(
            Style::row()
                .w_fill()
                .p(10.0)
                .gap(8.0)
                .items_center()
                .rounded(8.0)
                .bg(danger.alpha(0.10))
                .border(1.0, danger.alpha(0.30)),
        )
        .children(|ui| {
            ui.icon(IconName::Warning).size(15.0).text_color(danger);
            ui.text(&error)
                .text_size(11.5)
                .text_color(danger)
                .w_fill();
            if ui.button("重试").small().outline().clicked() {
                refresh_clicked = true;
            }
        });
    }

    let repos = app.market.repos.clone();
    let mut install_target: Option<String> = None;
    for repo in &repos {
        let expected = market::expected_dll_name(repo);
        let installed_version = app.installed_version_for_file(&expected);
        let latest = app.latest_version_for_repo(&repo.full_name);
        let busy = app.market.busy_repo.as_deref() == Some(repo.full_name.as_str());
        let pending = app.file_pending_replace(&expected);
        let version_state = app.market.versions.get(&repo.full_name).cloned();
        let label = match (&latest, &installed_version) {
            (Some(latest), Some(installed)) if update::is_newer(latest, installed) => "更新",
            (_, Some(_)) => "重新安装",
            _ => "安装",
        };
        let t = ui.theme();
        ui.container(
            Style::row()
                .w_fill()
                .px(12.0)
                .py(10.0)
                .gap(10.0)
                .items_center()
                .rounded(8.0)
                .bg(theme::overlay(&t, 0x05))
                .border(1.0, theme::overlay(&t, 0x0C)),
        )
        .children(|ui| {
            ui.column().w_fill().gap(3.0).children(|ui| {
                ui.row().w_fill().gap(8.0).items_center().children(|ui| {
                    ui.text(&repo.full_name)
                        .text_size(13.0)
                        .font_semibold()
                        .truncate();
                    ui.icon(IconName::Star)
                        .size(12.0)
                        .text_color(Color::hex(theme::WARN));
                    ui.text(stars_label(repo.stargazers_count))
                        .text_size(11.0)
                        .muted();
                });
                if let Some(desc) = &repo.description {
                    ui.text(desc)
                        .text_size(11.5)
                        .muted()
                        .truncate()
                        .w_fill();
                }
                ui.row().w_fill().gap(6.0).items_center().children(|ui| {
                    if let Some(version) = &latest {
                        ui.text(format!("最新 v{version}")).text_size(10.5).muted();
                    } else if matches!(version_state, Some(VersionState::Loading)) {
                        ui.text("正在检查版本…").text_size(10.5).muted();
                    }
                    if let Some(installed) = &installed_version {
                        pill(ui, &format!("已安装 v{installed}"), Color::hex(theme::SUCCESS));
                    }
                    if pending {
                        pill(ui, "重启后生效", Color::hex(theme::WARN));
                    }
                });
            });
            if busy {
                ui.row().gap(6.0).items_center().children(|ui| {
                    ui.icon(IconName::Loader).size(13.0).text_color(t.accent);
                    ui.text("安装中…").text_size(11.5).muted();
                });
            } else if ui
                .button(label)
                .small()
                .primary()
                .icon(IconName::Download)
                .clicked()
            {
                install_target = Some(repo.full_name.clone());
            }
        });
    }
    if let Some(name) = install_target {
        app.install_repo(name);
    }

    if app.market.loaded && repos.is_empty() && app.market.error.is_none() {
        ui.text("没有找到匹配的扩展。换个关键词，或到 GitHub 用 topic:kite-ext 发布你的扩展。")
            .text_size(12.0)
            .muted();
    }
    if !app.market.loading && !app.market.loaded && app.market.error.is_none() && repos.is_empty() {
        ui.text("输入关键词搜索扩展商店，或点击「刷新」加载 GitHub kite-ext 主题仓库。")
            .text_size(12.0)
            .muted();
    }
    if app.market.loaded && !repos.is_empty() {
        ui.row().w_fill().items_center().gap(8.0).children(|ui| {
            ui.text(format!(
                "已显示 {} 个仓库 · GitHub 共 {} 个匹配",
                repos.len(),
                app.market.total_count
            ))
            .text_size(11.0)
            .muted();
            ui.spacer();
            if app.market.has_more {
                if app.market.loading_more {
                    ui.text("正在加载下一页…").text_size(11.5).muted();
                } else if ui.button("加载更多").small().outline().clicked() {
                    app.load_more_market();
                }
            }
        });
    }
    if app.market.loading_more {
        ui.request_repaint_after(Duration::from_millis(120));
    }
    ui.text("扩展商店通过 GitHub 的 kite-ext 主题发现扩展；安装前会校验扩展 ABI 与 CPUI 版本（需精确匹配 CPUI 0.4.2），旧版 GPUI 扩展会被拒绝并说明原因。")
        .text_size(11.0)
        .muted();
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
        query: _,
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
    let mut query = detached.query.clone();
    let mut query_changed = false;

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

            ui.container(
                Style::row()
                    .w_fill()
                    .h(38.0)
                    .px(16.0)
                    .gap(8.0)
                    .items_center(),
            )
            .children(|ui| {
                ui.icon(IconName::Search)
                    .size(14.0)
                    .text_color(theme::dim(&t));
                let input = ui
                    .text_input(&mut query)
                    .placeholder("输入参数（扩展查询）…")
                    .unframed()
                    .w_fill();
                let response = input.response();
                if response.changed() {
                    query_changed = true;
                }
            });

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

    if query_changed {
        if let Some(state) = app.detached.as_mut() {
            state.query = query;
        }
    }
}
