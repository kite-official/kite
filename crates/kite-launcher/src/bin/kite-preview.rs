//! Offscreen preview renderer: draws Kite's real UI into memory with CPUI's
//! software renderer and writes a 24-bit BMP. It opens no window and registers
//! no hooks, so it can run without disturbing an active desktop session.
//!
//! Usage: kite-preview <out.bmp> [--query <text>] [--settings]
//!          [--settings-tab general|installed|market] [--tab all|apps|tools|settings|ext]
//!          [--light] [--selected N] [--scale F] [--frames N] [--ext-keyword <kw>]
//!          [--demo-market | --demo-market-empty]   (seed marketplace rows for docs/tests)

use std::fs::File;
use std::io::{BufWriter, Write};
use std::process::ExitCode;

use cpui::{Context, Offscreen};
use kite_launcher::launcher::{CategoryTab, LauncherApp, SettingsTab, VersionState};
use kite_launcher::market::Repo;
use kite_launcher::settings::ThemePref;
use kite_launcher::theme;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out: Option<String> = None;
    let mut query = String::new();
    let mut settings = false;
    let mut settings_tab: Option<SettingsTab> = None;
    let mut tab: Option<CategoryTab> = None;
    let mut light = false;
    let mut selected = 0usize;
    let mut scale = 1.0f32;
    let mut frames = 3usize;
    let mut ext_keyword: Option<String> = None;
    let mut demo_market = false;
    let mut demo_market_empty = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--query" | "-q" => {
                i += 1;
                query = args.get(i).cloned().unwrap_or_default();
            }
            "--settings" => settings = true,
            "--settings-tab" => {
                i += 1;
                settings = true;
                settings_tab = match args.get(i).map(String::as_str) {
                    Some("extensions") | Some("installed") | Some("ext") => {
                        Some(SettingsTab::Extensions)
                    }
                    Some("market") | Some("store") => Some(SettingsTab::Market),
                    _ => Some(SettingsTab::General),
                };
            }
            "--tab" => {
                i += 1;
                tab = match args.get(i).map(String::as_str) {
                    Some("apps") | Some("app") => Some(CategoryTab::App),
                    Some("tools") | Some("tool") => Some(CategoryTab::Tool),
                    Some("settings") | Some("setting") => Some(CategoryTab::Setting),
                    Some("ext") | Some("extensions") => Some(CategoryTab::Extension),
                    _ => Some(CategoryTab::All),
                };
            }
            "--light" => light = true,
            "--selected" => {
                i += 1;
                selected = args.get(i).and_then(|v| v.parse().ok()).unwrap_or(0);
            }
            "--scale" => {
                i += 1;
                scale = args
                    .get(i)
                    .and_then(|v| v.parse::<f32>().ok())
                    .unwrap_or(1.0)
                    .clamp(0.5, 3.0);
            }
            "--frames" => {
                i += 1;
                frames = args.get(i).and_then(|v| v.parse().ok()).unwrap_or(3).clamp(1, 20);
            }
            "--ext-keyword" => {
                i += 1;
                ext_keyword = args.get(i).cloned();
            }
            "--demo-market" => demo_market = true,
            "--demo-market-empty" => demo_market_empty = true,
            other if out.is_none() => out = Some(other.to_string()),
            _ => {}
        }
        i += 1;
    }

    let Some(out) = out else {
        eprintln!(
            "usage: kite-preview <out.bmp> [--query <text>] [--settings] [--settings-tab general|installed|market] [--tab all|apps|tools|settings|ext] [--light] [--selected N] [--scale F] [--frames N] [--ext-keyword <kw>]"
        );
        return ExitCode::from(2);
    };

    let choice = if light {
        ThemePref::Light
    } else {
        ThemePref::Dark
    };
    let (light_theme, dark_theme) = theme::themes();
    let ctx_theme = if light { light_theme } else { dark_theme };

    let mut app = LauncherApp::preview(choice, &query, settings, selected);
    if let Some(tab) = tab {
        app.set_tab(tab);
    }
    if let Some(tab) = settings_tab {
        app.settings_tab = tab;
        app.settings_open = true;
        app.set_preview_window(kite_launcher::launcher::settings_window());
    }
    if demo_market || demo_market_empty {
        settings = true;
        app.settings_open = true;
        app.settings_tab = SettingsTab::Market;
        app.set_preview_window(kite_launcher::launcher::settings_window());
        app.market.loaded = true;
        app.market.loading = false;
        app.market.loading_more = false;
        app.market.error = None;
        app.market.sort = kite_launcher::market::MarketSort::Stars;
        app.market.has_more = false;
        app.market.total_count = 0;
        app.market.repos.clear();
        app.market.versions.clear();
        if demo_market_empty {
            app.market.query = "zzzzzzz".into();
        } else {
            let rows = [
                ("kite-official/kite-ext-focus", "0.2.1", "Kite 的番茄钟扩展：专注 / 短休息 / 长休息，环形进度、复制进度与完成提示"),
                ("kite-official/kite-ext-monitor", "0.2.1", "Kite 的系统监控扩展：CPU、内存、磁盘、网络速率与占用最高的进程"),
                ("kite-official/kite-ext-codehelper", "0.2.1", "Kite 的编码小助手扩展：时间戳、哈希、Base64、URL、Unicode、进制转换"),
                ("kite-official/kite-ext-json", "0.2.2", "Kite 的 JSON 编辑器扩展：格式化、压缩、排序、转义与路径过滤"),
                ("kite-official/kite-ext-color", "0.2.2", "Kite 的色彩编码转换与查看器示例扩展，同时是创建新 Kite 扩展的模板仓库。"),
            ];
            for (full_name, version, description) in rows {
                app.market.repos.push(Repo {
                    full_name: full_name.to_string(),
                    name: full_name.rsplit('/').next().unwrap_or(full_name).to_string(),
                    description: Some(description.to_string()),
                    stargazers_count: 0,
                });
                app.market
                    .versions
                    .insert(full_name.to_string(), VersionState::Ready(version.to_string()));
            }
            app.market.total_count = app.market.repos.len() as u64;
        }
    }
    if let Some(keyword) = &ext_keyword {
        if kite_launcher::launcher::plugin_rest(&query, keyword).is_some() {
            app.preview_set_query(&query);
        } else {
            app.preview_enter_plugin(keyword);
        }
    }
    if selected > 0 && selected < app.results.len() {
        app.cursor = selected;
    }

    let width = if settings {
        kite_launcher::launcher::SETTINGS_W
    } else {
        kite_launcher::launcher::WIN_W
    };
    let height = if settings {
        kite_launcher::launcher::SETTINGS_H
    } else if ext_keyword.is_some() {
        kite_launcher::launcher::WIN_H_EXT
    } else {
        kite_launcher::launcher::WIN_H_COMPACT
    };

    let mut target = match Offscreen::new(width, height, scale) {
        Ok(t) => t,
        Err(err) => {
            eprintln!("offscreen target failed: {err}");
            return ExitCode::FAILURE;
        }
    };
    let mut ctx = Context::new(ctx_theme);
    for _ in 0..frames {
        ctx.frame(&mut target, &mut app);
    }

    let snapshot = target.snapshot();
    if let Err(err) = write_bmp(&out, snapshot.width, snapshot.height, &snapshot.pixels) {
        eprintln!("failed to write {out}: {err}");
        return ExitCode::FAILURE;
    }

    println!("wrote {out} ({}x{})", snapshot.width, snapshot.height);
    println!("{}", kite_launcher::version_line());
    let (active, error) = app.preview_plugin_state();
    if let Some(name) = active {
        println!("plugin: {name}");
    }
    if let Some(err) = error {
        println!("plugin error: {err}");
    }
    let results = app.preview_results();
    println!("results: {}", results.len());
    for (rank, (id, title, group)) in results.iter().take(10).enumerate() {
        println!("  {}. [{}] {} — {}", rank + 1, group, title, id);
    }
    ExitCode::SUCCESS
}

/// Writes a 24-bit bottom-up BMP from `0xAARRGGBB` pixels.
fn write_bmp(path: &str, width: u32, height: u32, pixels: &[u32]) -> std::io::Result<()> {
    let row_bytes = (width * 3 + 3) & !3;
    let pixel_bytes = row_bytes * height;
    let file_size = 54 + pixel_bytes;
    let mut w = BufWriter::new(File::create(path)?);

    w.write_all(b"BM")?;
    w.write_all(&(file_size as u32).to_le_bytes())?;
    w.write_all(&0u32.to_le_bytes())?;
    w.write_all(&54u32.to_le_bytes())?;

    let info_size = 40u32;
    w.write_all(&info_size.to_le_bytes())?;
    w.write_all(&(width as i32).to_le_bytes())?;
    w.write_all(&(height as i32).to_le_bytes())?;
    w.write_all(&1u16.to_le_bytes())?;
    w.write_all(&24u16.to_le_bytes())?;
    w.write_all(&0u32.to_le_bytes())?;
    w.write_all(&pixel_bytes.to_le_bytes())?;
    w.write_all(&2835i32.to_le_bytes())?;
    w.write_all(&2835i32.to_le_bytes())?;
    w.write_all(&0u32.to_le_bytes())?;
    w.write_all(&0u32.to_le_bytes())?;

    let mut row = vec![0u8; row_bytes as usize];
    for y in (0..height).rev() {
        row.iter_mut().for_each(|b| *b = 0);
        let line = &pixels[(y * width) as usize..((y + 1) * width) as usize];
        for (x, &px) in line.iter().enumerate() {
            row[x * 3] = (px & 0xff) as u8;
            row[x * 3 + 1] = ((px >> 8) & 0xff) as u8;
            row[x * 3 + 2] = ((px >> 16) & 0xff) as u8;
        }
        w.write_all(&row)?;
    }
    w.flush()
}
