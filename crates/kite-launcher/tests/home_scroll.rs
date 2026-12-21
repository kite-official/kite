//! Offscreen regression tests for the home-grid scrolling behaviour:
//!  * pressing Down follows the selection with automatic scrolling;
//!  * approaching the bottom loads the next page automatically (infinite scroll).
//!
//! Runs entirely through CPUI's `Offscreen` target with synthetic input — no
//! window is opened and no global input is generated.

use cpui::{Context, Key, Offscreen};
use kite_core::search::{Action, Category, SearchItem};
use kite_launcher::launcher::{CategoryTab, LauncherApp};
use kite_launcher::settings::ThemePref;
use kite_launcher::theme;

const TOTAL: usize = 130;
const PAGE: usize = 48;

fn synthetic_items(n: usize) -> Vec<SearchItem> {
    (0..n)
        .map(|i| {
            SearchItem::new(
                format!("tool:test-{i:03}"),
                format!("测试工具 {i:03}"),
                "系统工具 · test",
                Category::Tool,
                "icons/wrench.svg",
                0x64748B,
                Action::Spawn {
                    program: "cmd.exe".into(),
                    args: Vec::new(),
                },
                &[],
                &[],
            )
        })
        .collect()
}

/// Builds an isolated preview app whose home grid has only synthetic items.
fn app_with_grid() -> LauncherApp {
    let mut app = LauncherApp::preview(ThemePref::Dark, "", false, 0);
    app.all_items = synthetic_items(TOTAL);
    app.app_count = 0;
    app.settings.favorites.clear();
    app.tab = CategoryTab::All;
    app.cursor = 0;
    app.reload_home();
    app
}

fn isolated_env() {
    let root = std::env::temp_dir().join(format!("kite-home-scroll-test-{}", std::process::id()));
    let plugins = root.join("plugins");
    let _ = std::fs::create_dir_all(&plugins);
    let _ = std::fs::create_dir_all(root.join("data"));
    // SAFETY: this integration test binary runs a single test on one thread;
    // the variables are only read by LauncherApp::preview above.
    unsafe {
        std::env::set_var("KITE_PLUGIN_DIR", &plugins);
        std::env::set_var("KITE_DATA_DIR", root.join("data"));
    }
}

#[test]
fn home_grid_follows_keyboard_and_autoloads_more_pages() {
    isolated_env();
    let (light, dark) = theme::themes();
    let _ = light;

    // ── 1. Keyboard Down scrolls the selected cell into view ────────────────
    let mut app = app_with_grid();
    assert_eq!(app.results.len(), PAGE);
    assert_eq!(app.home_total, TOTAL);
    let mut target = Offscreen::new(780.0, 514.0, 1.0).expect("offscreen target");
    let mut ctx = Context::new(dark);
    for _ in 0..4 {
        ctx.frame(&mut target, &mut app);
    }
    let initial = app.home_scroll.expect("home scroll metrics after first frames");
    assert_eq!(app.cursor, 0);
    assert_eq!(initial.0, 0.0, "grid starts at the top");
    assert!(
        initial.1 > 0.0,
        "grid content must overflow the viewport so scrolling is possible: {initial:?}"
    );

    // 6 columns at 780 px: 7 presses move 0 → 6 → … → 42 (row 8, last row of
    // page 1). `scroll_into_view` follows the selection; once the bottom is in
    // view the home grid auto-loads the next page (48 → 96 items).
    for _ in 0..7 {
        ctx.input.push_key(Key::Down);
        ctx.frame(&mut target, &mut app);
    }
    assert_eq!(app.grid_cols, 6);
    assert_eq!(app.cursor, 42, "7 × Down from cursor 0 on a 6-column grid");
    let mut follows = false;
    for _ in 0..6 {
        ctx.frame(&mut target, &mut app);
        let offset = app.home_scroll.map(|m| m.0).unwrap_or(0.0);
        if offset > 0.0 && app.results.len() > PAGE {
            follows = true;
            break;
        }
    }
    let after_keys = app.home_scroll.expect("home scroll metrics");
    assert!(
        after_keys.0 > 0.0,
        "the scroll offset must follow the keyboard selection, got {after_keys:?}"
    );
    assert!(follows, "keyboard navigation to the last row reaches the bottom");
    assert_eq!(
        app.results.len(),
        PAGE * 2,
        "reaching the bottom of a page auto-loads exactly the next page"
    );

    // ── 2. Wheel scrolling near the bottom auto-loads the next page ─────────
    let mut app2 = app_with_grid();
    let mut target2 = Offscreen::new(780.0, 514.0, 1.0).expect("offscreen target");
    let mut ctx2 = Context::new(dark);
    for _ in 0..4 {
        ctx2.frame(&mut target2, &mut app2);
    }
    assert_eq!(app2.results.len(), PAGE);
    let before = app2.home_scroll.expect("home scroll metrics");
    assert_eq!(before.0, 0.0);
    let mut loaded = false;
    for _ in 0..20 {
        // The wheel scrolls the innermost scroll area under the pointer.
        ctx2.input.pointer = Some((390.0, 250.0));
        ctx2.input.scroll = 300.0; // positive = downwards, logical px
        ctx2.frame(&mut target2, &mut app2);
        if app2.results.len() > PAGE {
            loaded = true;
            break;
        }
    }
    assert!(loaded, "scrolling to the bottom must load the next page");
    assert_eq!(app2.results.len(), PAGE * 2);
    let scrolled = app2.home_scroll.expect("home scroll metrics");
    assert!(scrolled.0 > 0.0, "wheel input moved the scroll area: {scrolled:?}");
}
