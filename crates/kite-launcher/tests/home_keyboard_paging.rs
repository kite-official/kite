//! Offscreen regression test: pressing Down through the bottom of a home-grid
//! page auto-loads the next page; with the mouse resting over a tile, the
//! keyboard selection must keep advancing and must not snap back to whichever
//! tile scrolls under the stationary pointer.
//!
//! Regression for v0.4.3: hover was re-applied whenever the hovered index
//! changed, so scrolling the grid under a stationary pointer moved the
//! selection away from the keyboard cursor (and at the page boundary looked
//! like the indicator resetting).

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

fn isolated_env() {
    let root = std::env::temp_dir().join(format!("kite-paging-key-test-{}", std::process::id()));
    let plugins = root.join("plugins");
    let _ = std::fs::create_dir_all(&plugins);
    let _ = std::fs::create_dir_all(root.join("data"));
    // SAFETY: this integration test binary runs a single test on one thread;
    // the variables are only read by `LauncherApp::preview`.
    unsafe {
        std::env::set_var("KITE_PLUGIN_DIR", &plugins);
        std::env::set_var("KITE_DATA_DIR", root.join("data"));
    }
}

#[test]
fn down_at_page_boundary_keeps_keyboard_cursor_with_mouse_resting() {
    isolated_env();
    let (_, dark) = theme::themes();
    let mut app = LauncherApp::preview(ThemePref::Dark, "", false, 0);
    app.all_items = synthetic_items(TOTAL);
    app.app_count = 0;
    app.settings.favorites.clear();
    app.tab = CategoryTab::All;
    app.cursor = 0;
    app.reload_home();

    let mut target = Offscreen::new(780.0, 514.0, 1.0).expect("offscreen target");
    let mut ctx = Context::new(dark);
    for _ in 0..4 {
        ctx.frame(&mut target, &mut app);
    }
    assert_eq!(app.results.len(), PAGE);
    assert_eq!(app.grid_cols, 6);

    // Rest the mouse over the tile in row 2, column 1 (index 6).
    let pointer = (100.0_f32, 260.0_f32);
    ctx.input.pointer = Some(pointer);
    ctx.frame(&mut target, &mut app);
    ctx.frame(&mut target, &mut app);
    assert_eq!(app.cursor, 6, "hovering selects the tile under the pointer");
    assert_eq!(app.hover_pointer, Some(pointer));

    // Press Down ten times. The grid scrolls, the first page runs out and the
    // next 48 items are auto-loaded. The cursor must advance by one row (6)
    // every time and never jump to a tile that scrolls under the mouse.
    let mut expected = 6usize;
    for step in 1..=10 {
        ctx.input.push_key(Key::Down);
        ctx.frame(&mut target, &mut app);
        ctx.frame(&mut target, &mut app);
        expected += 6;
        assert_eq!(
            app.cursor, expected,
            "Down #{step}: keyboard cursor must keep its own row (results={}, scroll={:?}, hover_pointer={:?})",
            app.results.len(), app.home_scroll, app.hover_pointer
        );
        assert_eq!(
            app.hover_pointer,
            Some(pointer),
            "the pointer did not move, so hover must not be re-applied"
        );
    }
    assert_eq!(
        app.results.len(),
        PAGE * 2,
        "the next page is auto-loaded once the bottom is reached"
    );
}
