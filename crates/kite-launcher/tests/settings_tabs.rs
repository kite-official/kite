//! Offscreen regression tests for the GPUI-style extension management and
//! marketplace tabs (v0.4.6): old heading rows, search box with clear button,
//! copy-prompt entries, empty/loading/error states, and tab switching.
//!
//! These render the settings window offscreen (780 × 684, the GPUI size) and
//! drive pointer/keyboard input through CPUI's test input, so no real desktop
//! window, clipboard or network is touched.

use cpui::{Context, Offscreen};
use kite_launcher::launcher::{settings_window, LauncherApp, SettingsTab, VersionState};
use kite_launcher::market::{MarketSort, Repo};
use kite_launcher::settings::ThemePref;
use kite_launcher::theme;

fn isolated_env() {
    let root = std::env::temp_dir().join(format!("kite-settings-tabs-{}", std::process::id()));
    let plugins = root.join("plugins");
    let _ = std::fs::create_dir_all(&plugins);
    let _ = std::fs::create_dir_all(root.join("data"));
    // SAFETY: each integration test binary runs its single test on one thread;
    // the variables are only read when the preview app initialises.
    unsafe {
        std::env::set_var("KITE_PLUGIN_DIR", &plugins);
        std::env::set_var("KITE_DATA_DIR", root.join("data"));
        std::env::remove_var("KITE_TEST_SETTINGS_TAB");
    }
}

fn app_on(tab: SettingsTab) -> LauncherApp {
    let mut app = LauncherApp::preview(ThemePref::Dark, "", true, 0);
    app.settings_tab = tab;
    app.set_preview_window(settings_window());
    app
}

fn pump(ctx: &mut Context, target: &mut Offscreen, app: &mut LauncherApp, frames: usize) {
    for _ in 0..frames {
        ctx.frame(target, app);
    }
}

/// Press and release the primary button at logical window coordinates.
fn click(ctx: &mut Context, target: &mut Offscreen, app: &mut LauncherApp, x: f32, y: f32) {
    ctx.input.pointer = Some((x, y));
    ctx.input.pressed = true;
    ctx.frame(target, app);
    ctx.input.released = true;
    ctx.frame(target, app);
}

fn snapshot(target: &Offscreen) -> Vec<u32> {
    target.snapshot().pixels.to_vec()
}

fn diff(a: &[u32], b: &[u32]) -> usize {
    a.iter().zip(b.iter()).filter(|(x, y)| x != y).count()
}

fn seed_market(app: &mut LauncherApp, count: usize, has_more: bool) {
    app.market.loaded = true;
    app.market.loading = false;
    app.market.loading_more = false;
    app.market.error = None;
    app.market.sort = MarketSort::Stars;
    app.market.query.clear();
    app.market.page = 1;
    app.market.has_more = has_more;
    app.market.total_count = count as u64 + if has_more { 42 } else { 0 };
    app.market.repos.clear();
    app.market.versions.clear();
    for i in 0..count {
        let full_name = format!("kite-official/kite-ext-demo{i}");
        app.market.repos.push(Repo {
            full_name: full_name.clone(),
            name: format!("kite-ext-demo{i}"),
            description: Some(format!("演示扩展 {i}：用于离屏验证旧版商店布局")),
            stargazers_count: i as u64,
        });
        app.market
            .versions
            .insert(full_name, VersionState::Ready("0.2.1".to_string()));
    }
}

#[test]
fn extension_management_tab_restores_gpui_layout_search_and_clear() {
    isolated_env();
    let (_, dark) = theme::themes();
    let mut app = app_on(SettingsTab::Extensions);
    let mut target = Offscreen::new(780.0, 684.0, 1.0).expect("offscreen settings target");
    let mut ctx = Context::new(dark);
    pump(&mut ctx, &mut target, &mut app, 4);

    assert_eq!(app.plugins.len(), 0, "isolated plugin dir has no extensions");
    let initial = snapshot(&target);

    // Click inside the old 34 px search box, type a query and let the
    // no-match card render.
    click(&mut ctx, &mut target, &mut app, 300.0, 87.0);
    ctx.input.text.push_str("zzzz");
    pump(&mut ctx, &mut target, &mut app, 2);
    assert_eq!(app.installed_query, "zzzz", "search box accepts typing");
    let filtered = snapshot(&target);
    assert!(
        diff(&initial, &filtered) > 500,
        "typing filters the list and renders the no-match card"
    );

    // Click the clear cross at the right edge of the search box: the query is
    // cleared and the initial empty state comes back.
    click(&mut ctx, &mut target, &mut app, 736.0, 87.0);
    pump(&mut ctx, &mut target, &mut app, 2);
    assert!(
        app.installed_query.is_empty(),
        "the search box clear button clears the installed query"
    );
    let cleared = snapshot(&target);
    assert!(
        diff(&filtered, &cleared) > 500,
        "clearing the search restores the unfiltered page"
    );
}

#[test]
fn marketplace_tab_restores_gpui_header_copy_prompt_and_states() {
    isolated_env();
    let (_, dark) = theme::themes();
    let mut app = app_on(SettingsTab::General);
    seed_market(&mut app, 5, false);
    let mut target = Offscreen::new(780.0, 684.0, 1.0).expect("offscreen settings target");
    let mut ctx = Context::new(dark);
    pump(&mut ctx, &mut target, &mut app, 3);
    let general = snapshot(&target);

    // Old `set_settings_tab` cleared the footer notice on every tab switch.
    app.notice = Some("设置页旧提示".to_string());
    // Click the 扩展商店 tab (the header is the old 66 px header). A preloaded
    // market must not kick off a network search on tab switch.
    click(&mut ctx, &mut target, &mut app, 250.0, 37.0);
    pump(&mut ctx, &mut target, &mut app, 2);
    assert_eq!(app.settings_tab, SettingsTab::Market, "clicking 扩展商店 switches tab");
    assert!(
        app.notice.is_none(),
        "switching settings tabs clears the previous footer notice"
    );
    assert!(
        !app.market.loading && app.market.repos.len() == 5,
        "preloaded marketplace data is kept without starting a search"
    );
    let market = snapshot(&target);
    assert!(
        diff(&general, &market) > 1000,
        "marketplace tab renders the old heading + repo rows"
    );

    // The old header's persistent 「复制开发提示词」 entry copies GUIDE_PROMPT
    // and reports the old notice in the footer.
    app.notice = None;
    click(&mut ctx, &mut target, &mut app, 508.0, 80.0);
    pump(&mut ctx, &mut target, &mut app, 1);
    assert_eq!(
        app.notice.as_deref(),
        Some("已复制插件开发提示词，可粘贴给任意 AI Agent 并替换需求占位"),
        "header copy-prompt chip copies the guide prompt"
    );

    // Loaded + empty query → old empty card with the second copy-prompt entry.
    app.market.query = "zzzzzzz".to_string();
    app.market.repos.clear();
    app.market.total_count = 0;
    app.market.has_more = false;
    app.settings_scroll_top = true;
    pump(&mut ctx, &mut target, &mut app, 3);
    let empty = snapshot(&target);
    assert!(diff(&market, &empty) > 1000, "no-match state differs from the repo list");
    app.notice = None;
    click(&mut ctx, &mut target, &mut app, 250.0, 191.0);
    pump(&mut ctx, &mut target, &mut app, 1);
    assert_eq!(
        app.notice.as_deref(),
        Some("已复制插件开发提示词，可粘贴给任意 AI Agent 并替换需求占位"),
        "empty-state copy-prompt callout copies the guide prompt"
    );

    // Loading and error states are both rendered as old-style cards.
    app.market.loaded = false;
    app.market.loading = true;
    app.market.error = None;
    pump(&mut ctx, &mut target, &mut app, 2);
    let loading = snapshot(&target);
    assert!(diff(&empty, &loading) > 300, "loading card renders");
    app.market.loading = false;
    app.market.error = Some("GitHub 请求失败：网络不可用".to_string());
    pump(&mut ctx, &mut target, &mut app, 2);
    let error = snapshot(&target);
    assert!(diff(&loading, &error) > 300, "error card renders");
}

#[test]
fn marketplace_rows_keep_gpui_states_and_load_more_footer() {
    isolated_env();
    let (_, dark) = theme::themes();
    let mut app = app_on(SettingsTab::Market);
    seed_market(&mut app, 2, true);
    let mut target = Offscreen::new(780.0, 684.0, 1.0).expect("offscreen settings target");
    let mut ctx = Context::new(dark);
    pump(&mut ctx, &mut target, &mut app, 4);
    assert_eq!(app.market.repos.len(), 2);
    assert!(app.market.has_more);
    assert!(!app.market.loading_more, "a short list that fits must not auto-load");
    let loaded = snapshot(&target);

    // Search no-match while still having "has_more" is not the empty state; the
    // list footer with 「加载更多」 remains reachable (rendered in the same page).
    app.market.query = "focus".to_string();
    app.settings_scroll_top = true;
    pump(&mut ctx, &mut target, &mut app, 2);
    let after_query = snapshot(&target);
    assert!(
        diff(&loaded, &after_query) > 200,
        "searching updates the marketplace page (clear button / query state)"
    );
}
