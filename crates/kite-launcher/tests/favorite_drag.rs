//! Offscreen regression test for dragging favourite tiles to reorder them on
//! the home grid.
//!
//! Regression for v0.4.1: `home_body` re-created the drag state on every frame
//! while the pointer was held inside the pressed tile (CPUI's
//! `Response::pressed()` stays true for the whole press), resetting `start` and
//! `active` each frame — the drag never crossed its 6 px threshold and dropping
//! on another tile did nothing. The state must be created only on a fresh
//! press.

use cpui::{Context, Offscreen};
use kite_core::search::{Action, Category, SearchItem};
use kite_launcher::launcher::{CategoryTab, LauncherApp};
use kite_launcher::settings::ThemePref;
use kite_launcher::theme;

const TOTAL: usize = 6;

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
    let root = std::env::temp_dir().join(format!("kite-favorite-drag-test-{}", std::process::id()));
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

fn center(r: cpui::Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn rect_for(app: &LauncherApp, pos: usize) -> cpui::Rect {
    app.fav_rects
        .iter()
        .find(|(p, _)| *p == pos)
        .map(|(_, r)| *r)
        .unwrap_or_else(|| panic!("no fav rect for position {pos}: {:?}", app.fav_rects))
}

/// Drag favourite `from` onto the cell currently at favourite position `to`.
fn drag_favorite(
    app: &mut LauncherApp,
    target: &mut Offscreen,
    ctx: &mut Context,
    from: usize,
    to: usize,
) {
    let c0 = center(rect_for(app, from));
    let c1 = center(rect_for(app, to));

    // Press on the source tile.
    ctx.input.pointer = Some(c0);
    ctx.input.pressed = true;
    ctx.input.down = true;
    ctx.frame(target, app);
    let drag = app.favorite_drag.as_ref().expect("press starts a favorite drag");
    assert_eq!(drag.from, from);
    assert!(!drag.active);

    // Move while still inside the source tile: this used to reset the drag
    // state every frame (start kept following the pointer, so `active` stayed
    // false). It must become active after the 6 px threshold.
    for step in 1..=4 {
        ctx.input.pointer = Some((c0.0 + step as f32 * 8.0, c0.1));
        ctx.frame(target, app);
    }
    let drag = app.favorite_drag.as_ref().expect("drag persists inside the source tile");
    assert!(
        drag.active,
        "drag should be active after moving > 6 px inside the source tile"
    );
    assert_eq!(drag.from, from);
    assert_eq!(drag.start, c0, "drag start must not be overwritten by held presses");

    // Move over the target tile (no button event yet).
    ctx.input.pointer = Some(c1);
    ctx.frame(target, app);
    let drag = app.favorite_drag.as_ref().expect("drag persists over target");
    assert!(drag.active);
    assert_eq!(drag.from, from);

    // Release over the target: the favourite is moved.
    ctx.input.down = false;
    ctx.input.released = true;
    ctx.frame(target, app);
    assert!(app.favorite_drag.is_none(), "release ends the drag");
    assert_eq!(app.notice.as_deref(), Some("已调整收藏顺序"));
    // Let the home grid rebuild with the new favourite order.
    for _ in 0..2 {
        ctx.frame(target, app);
    }
}

#[test]
fn favorite_drag_reorders_favorites_on_drop() {
    isolated_env();
    let (_, dark) = theme::themes();
    let mut app = LauncherApp::preview(ThemePref::Dark, "", false, 0);
    app.all_items = synthetic_items(TOTAL);
    app.app_count = 0;
    app.settings.favorites = vec![
        "tool:test-000".into(),
        "tool:test-001".into(),
        "tool:test-002".into(),
    ];
    app.tab = CategoryTab::All;
    app.cursor = 0;
    app.reload_home();

    let mut target = Offscreen::new(780.0, 514.0, 1.0).expect("offscreen target");
    let mut ctx = Context::new(dark);
    for _ in 0..4 {
        ctx.frame(&mut target, &mut app);
    }
    assert_eq!(
        app.results[..3].iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
        ["tool:test-000", "tool:test-001", "tool:test-002"]
    );
    assert_eq!(app.fav_rects.len(), 3, "three favourite cells are tracked");

    // Drag the first favourite onto the second → swap.
    drag_favorite(&mut app, &mut target, &mut ctx, 0, 1);
    assert_eq!(
        app.settings.favorites,
        vec!["tool:test-001", "tool:test-000", "tool:test-002"]
    );
    assert_eq!(
        app.results[..3].iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
        ["tool:test-001", "tool:test-000", "tool:test-002"]
    );

    // Drag the first favourite down to the third position.
    drag_favorite(&mut app, &mut target, &mut ctx, 0, 2);
    assert_eq!(
        app.settings.favorites,
        vec!["tool:test-000", "tool:test-002", "tool:test-001"]
    );
}
