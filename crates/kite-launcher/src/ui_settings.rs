//! Immediate-mode UI for the standalone settings window (常规 / 扩展管理 /
//! 扩展商店) and the detached extension window (`Ctrl+D`).

use std::time::Duration;

use cpui::{Color, CursorIcon, IconName, Key, Style, ToastPosition, Ui};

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

fn card_style(t: &cpui::Theme) -> Style {
    Style::column()
        .w_fill()
        .p(12.0)
        .gap(8.0)
        .rounded(14.0)
        .bg(t.surface)
        .border(1.0, t.border)
}

fn card_heading(ui: &mut Ui<'_>, icon: IconName, title: &str, subtitle: &str) {
    let accent = ui.theme().accent;
    ui.row().w_fill().items_center().gap(10.0).children(|ui| {
        soft_badge(ui, icon, accent, 26.0);
        ui.column().w_fill().gap(1.0).children(|ui| {
            ui.text(title).text_size(13.5).font_semibold();
            ui.text(subtitle).text_size(11.5).muted();
        });
    });
}

fn icon_button(ui: &mut Ui<'_>, icon: IconName, tip: &str) -> bool {
    let t = ui.theme();
    let (_, resp) = ui
        .container(
            Style::row()
                .size(28.0, 28.0)
                .items_center()
                .justify_center()
                .rounded(8.0),
        )
        .hover(move |s| s.bg(t.muted))
        .children_with_response(|ui| {
            ui.icon(icon).size(15.0).text_color(t.muted_foreground);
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
            .rounded(10.0)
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
        ui.container(Style::column().fill().p(10.0)).children(|ui| {
            ui.container(
                Style::column()
                    .fill()
                    .rounded(18.0)
                    .bg(t.background)
                    .border(1.0, t.border)
                    .shadow(26.0, 8.0, t.shadow)
                    .overflow_hidden(),
            )
            .children(|ui| {
                ui.container(
                    Style::row()
                        .w_fill()
                        .h(52.0)
                        .px(16.0)
                        .gap(10.0)
                        .items_center(),
                )
                .drag_window()
                .children(|ui| {
                    theme::brand_mark(ui, 26.0);
                    ui.column().gap(1.0).children(|ui| {
                        ui.text("Kite 设置").text_size(16.0).font_semibold();
                        ui.text("外观、扩展与关于").text_size(11.0).muted();
                    });
                    ui.spacer();
                    let accent = ui.theme().accent;
                    pill(ui, &format!("KITE {}", env!("CARGO_PKG_VERSION")), accent);
                    let pin_icon = if app.settings_pinned {
                        IconName::Pin
                    } else {
                        IconName::PinOff
                    };
                    if icon_button(ui, pin_icon, "置顶设置窗口") {
                        app.toggle_settings_pin(ui);
                    }
                    if icon_button(ui, IconName::Close, "关闭设置") {
                        ui.close_window();
                    }
                });

                ui.container(Style::row().w_fill().px(16.0).pb(8.0)).children(|ui| {
                    let mut tab = app.settings_tab;
                    ui.segmented(&mut tab).small().w_fill().children(|group| {
                        for item in SettingsTab::ALL {
                            let _ = group.item(item, item.label());
                        }
                    });
                    if tab != app.settings_tab {
                        switch_tab = Some(tab);
                    }
                });

                ui.container(Style::column().w_fill().h_fill().px(16.0)).children(|ui| {
                    ui.scroll().w_fill().h_fill().children(|ui| {
                        ui.column()
                            .w_fill()
                            .gap(10.0)
                            .pt(2.0)
                            .pb(12.0)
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
            });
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

    // ── Appearance ─────────────────────────────────────────────────────────
    ui.container(card_style(&t)).children(|ui| {
        card_heading(
            ui,
            IconName::Palette,
            "外观",
            "选择 Kite 的配色方案，修改后立即生效并保存",
        );
        let mut pref = app.settings.appearance;
        ui.segmented(&mut pref).small().w_fill().children(|group| {
            for p in [ThemePref::System, ThemePref::Light, ThemePref::Dark] {
                let _ = group.item(p, p.label());
            }
        });
        if pref != app.settings.appearance {
            app.set_appearance(pref, ui);
        }
    });

    // ── Global hotkey ──────────────────────────────────────────────────────
    ui.container(card_style(&t)).children(|ui| {
        card_heading(
            ui,
            IconName::Keyboard,
            "全局快捷键",
            "按下组合键即可随时唤起或隐藏 Kite；录制时按 Esc 取消",
        );
        ui.row().w_fill().items_center().gap(6.0).children(|ui| {
            let parts = Hotkey::parse(&app.settings.hotkey)
                .map(|h| h.display_parts())
                .unwrap_or_default();
            for (i, part) in parts.iter().enumerate() {
                if i > 0 {
                    ui.text("+").text_size(10.0).muted();
                }
                keycap(ui, part);
            }
            ui.spacer();
            if app.hotkey_recording {
                pill(ui, "正在录制…", Color::hex(theme::WARN));
                if ui.button("取消 (Esc)").small().ghost().clicked() {
                    app.abort_hotkey_record();
                }
            } else if ui
                .button("录制新热键")
                .small()
                .outline()
                .icon(IconName::Keyboard)
                .clicked()
            {
                app.begin_hotkey_record();
            }
        });
        if let Some(error) = &app.hotkey_error {
            error_row(ui, &format!("热键注册失败：{error}"));
        }
    });

    // ── Autostart ──────────────────────────────────────────────────────────
    ui.container(card_style(&t)).children(|ui| {
        ui.row().w_fill().items_center().gap(10.0).children(|ui| {
            let accent = ui.theme().accent;
            soft_badge(ui, IconName::Zap, accent, 26.0);
            ui.column().w_fill().gap(1.0).children(|ui| {
                ui.text("开机自启").text_size(13.5).font_semibold();
                ui.text("登录 Windows 后以 --hidden 静默启动，驻留托盘")
                    .text_size(11.5)
                    .muted();
            });
            let mut on = app.settings.autostart;
            if ui.switch(&mut on, "").changed() {
                app.toggle_autostart();
            }
        });
    });

    // ── About & update ─────────────────────────────────────────────────────
    ui.container(card_style(&t)).children(|ui| {
        card_heading(ui, IconName::Info, "关于与更新", "纯 CPU 软件渲染 · 无 WebView · 无 GPU 依赖");
        ui.text(format!(
            "Kite {} · CPUI {} · 扩展协议 ABI v1",
            env!("CARGO_PKG_VERSION"),
            kite_sdk::CPUI_VERSION
        ))
        .text_size(12.0)
        .font_medium();
        let pages = kite_core::settings_data::settings_pages().len();
        ui.text(format!(
            "已索引 {} 个应用 · {} 个设置页 · {} 个扩展",
            app.app_count,
            pages,
            app.plugins.len()
        ))
        .text_size(11.5)
        .muted();
        ui.row().w_fill().items_center().gap(8.0).children(|ui| {
            if app.update.checking {
                ui.text("正在检查更新…").text_size(12.0).muted();
            } else if let Some(info) = app.update.available.clone() {
                ui.icon(IconName::Sparkle)
                    .size(13.0)
                    .text_color(t.accent);
                ui.text(format!(
                    "发现新版本 {}（当前 {}）",
                    info.version,
                    env!("CARGO_PKG_VERSION")
                ))
                .text_size(12.0)
                .font_medium();
            } else if let Some(error) = &app.update.error {
                ui.text(format!("检查更新失败：{error}"))
                    .text_size(11.5)
                    .text_color(t.danger);
            } else if app.update.checked {
                ui.icon(IconName::Success)
                    .size(13.0)
                    .text_color(t.success);
                ui.text("已是最新版本").text_size(12.0).muted();
            }
            ui.spacer();
            if app.update.available.is_some() {
                if app.update.downloading || app.update.installing {
                    ui.text("正在下载安装程序…").text_size(11.5).muted();
                } else if ui.button("下载并安装").small().primary().clicked() {
                    app.install_update();
                }
            }
            let busy = app.update.checking || app.update.downloading || app.update.installing;
            if ui
                .button("检查更新")
                .small()
                .outline()
                .disabled(busy)
                .clicked()
            {
                app.check_for_updates();
            }
        });
    });

    // ── Footer actions ─────────────────────────────────────────────────────
    ui.row().w_fill().items_center().gap(8.0).children(|ui| {
        let muted = ui.theme().muted_foreground;
        ui.icon(IconName::Folder).size(13.0).text_color(muted);
        ui.text(format!("数据目录：{}", kite_core::usage::config_dir().display()))
            .text_size(11.0)
            .muted()
            .truncate()
            .w_fill();
        if app.restart_hint {
            if ui
                .button("重启 Kite")
                .small()
                .primary()
                .icon(IconName::Refresh)
                .clicked()
            {
                match crate::relaunch() {
                    Ok(()) => ui.quit(),
                    Err(error) => app.notice = Some(format!("重启失败：{error}")),
                }
            }
        }
        if ui
            .button("退出 Kite")
            .small()
            .danger()
            .icon(IconName::Power)
            .clicked()
        {
            ui.quit();
        }
    });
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
            .rounded(10.0)
            .bg(t.surface)
            .border(1.0, t.border),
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
                .rounded(12.0)
                .bg(t.surface)
                .border(1.0, t.border),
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
    ui.text("提示：扩展运行在 Lumen ABI v1（CPUI 0.4.2）上；旧版 GPUI 协议扩展无法加载，会在上方给出明确的升级提示。")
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
            .rounded(10.0)
            .bg(t.surface)
            .border(1.0, t.border),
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
                .rounded(10.0)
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
                .rounded(12.0)
                .bg(t.surface)
                .border(1.0, t.border),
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
        ui.container(Style::column().fill().p(8.0)).children(|ui| {
            ui.container(
                Style::column()
                    .fill()
                    .rounded(16.0)
                    .bg(t.background)
                    .border(1.0, t.border)
                    .shadow(24.0, 8.0, t.shadow)
                    .overflow_hidden(),
            )
            .children(|ui| {
                // Custom title bar: drag to move, pin (always on top),
                // minimize and close. The taskbar shows this window.
                ui.container(
                    Style::row()
                        .w_fill()
                        .h(46.0)
                        .px(14.0)
                        .gap(8.0)
                        .items_center(),
                )
                .drag_window()
                .children(|ui| {
                    theme::brand_mark(ui, 22.0);
                    ui.text(&name).text_size(14.0).font_semibold();
                    keycap(ui, &keyword);
                    ui.spacer();
                    let pin_icon = if app.detached_pinned {
                        IconName::Pin
                    } else {
                        IconName::PinOff
                    };
                    if icon_button(ui, pin_icon, "窗口置顶") {
                        app.detached_pinned = !app.detached_pinned;
                        ui.set_always_on_top(app.detached_pinned);
                    }
                    if icon_button(ui, IconName::Minus, "最小化") {
                        ui.minimize_window();
                    }
                    if icon_button(ui, IconName::Close, "关闭（销毁扩展）") {
                        ui.close_window();
                    }
                });

                ui.container(
                    Style::row()
                        .w_fill()
                        .h(40.0)
                        .px(16.0)
                        .gap(8.0)
                        .items_center(),
                )
                .children(|ui| {
                    ui.icon(IconName::Search)
                        .size(14.0)
                        .text_color(t.muted_foreground);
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
                        .px(14.0)
                        .pb(12.0),
                )
                .children(|ui| {
                    ui.container(
                        Style::column()
                            .w_fill()
                            .h_fill()
                            .p(12.0)
                            .rounded(12.0)
                            .bg(t.surface)
                            .border(1.0, t.border)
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
        });
        ui::status_overlay(app, ui, &t);
    });

    if query_changed {
        if let Some(state) = app.detached.as_mut() {
            state.query = query;
        }
    }
}
