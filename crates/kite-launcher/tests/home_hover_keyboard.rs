//! Offscreen regression test: hovering an item with the mouse must not stop
//! arrow keys from moving the focus/selection.
//!
//! Regression for v0.4.2: every frame the hovered cell/row forced `cursor`
//! back to itself, so pressing Down/Up/Left/Right while the pointer rested on
//! the UI snapped the selection to the hovered item again (old GPUI `on_hover`
//! fired only when the pointer entered/left an item).

use cpui::{Context, Key, Offscreen};
use kite_core::search::{Action, Category, SearchItem};
use kite_launcher::launcher::{CategoryTab, LauncherApp};
use kite_launcher::settings::ThemePref;
use kite_launcher::theme;

const TOTAL: usize = 18;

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
    let root = std::env::temp_dir().join(format!("kite-hover-key-test-{}", std::process::id()));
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

fn fav_center(app: &LauncherApp, pos: usize) -> (f32, f32) {
    let r = app
        .fav_rects
        .iter()
        .find(|(p, _)| *p == pos)
        .map(|(_, r)| *r)
        .unwrap_or_else(|| panic!("no fav rect for position {pos}: {:?}", app.fav_rects));
    center(r)
}

#[test]
fn arrow_keys_move_selection_while_mouse_hovers() {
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
    assert_eq!(app.grid_cols, 6, "780 px window gives a 6-column grid");
    assert_eq!(app.fav_rects.len(), 3);

    // Hover favourite cell #1 → hover selects it.
    let c1 = fav_center(&app, 1);
    let c2 = fav_center(&app, 2);
    ctx.input.pointer = Some(c1);
    for _ in 0..2 {
        ctx.frame(&mut target, &mut app);
    }
    assert_eq!(app.cursor, 1, "hovering a cell selects it once");
    assert_eq!(app.hover_pointer, Some(c1));

    // Press Down while the pointer still rests on cell #1. The old code
    // snapped the cursor back to the hovered cell on the next frame.
    ctx.input.push_key(Key::Down);
    ctx.frame(&mut target, &mut app);
    assert_eq!(app.cursor, 7, "Down moves from row 1 to row 2 (1 + 6 cols)");
    for _ in 0..3 {
        ctx.frame(&mut target, &mut app);
        assert_eq!(app.cursor, 7, "hover must not snap the cursor back to cell #1");
    }
    assert_eq!(app.hover_pointer, Some(c1), "the pointer position is remembered while it rests");

    // Right also works while the pointer remains over cell #1.
    ctx.input.push_key(Key::Right);
    ctx.frame(&mut target, &mut app);
    for _ in 0..2 {
        ctx.frame(&mut target, &mut app);
    }
    assert_eq!(app.cursor, 8, "Right moves 7 → 8 and hover does not revert it");

    // Moving the mouse to another item does move the selection again.
    ctx.input.pointer = Some(c2);
    for _ in 0..2 {
        ctx.frame(&mut target, &mut app);
    }
    assert_eq!(app.cursor, 2, "a moved pointer selects the new hovered item");
    assert_eq!(app.hover_pointer, Some(c2));

    // Moving the mouse off the grid clears the hover memory; keyboard keeps working.
    ctx.input.pointer = Some((400.0, 20.0));
    for _ in 0..2 {
        ctx.frame(&mut target, &mut app);
    }
    assert_eq!(app.hover_pointer, Some((400.0, 20.0)));
    ctx.input.push_key(Key::Left);
    ctx.frame(&mut target, &mut app);
    for _ in 0..2 {
        ctx.frame(&mut target, &mut app);
    }
    assert_eq!(app.cursor, 1, "Left moves 2 → 1 with the pointer outside the grid");

    // Results list: hover the first row, press Down; the selection must move
    // to the second row and stay there while the pointer is still over row 1.
    app.settings.favorites.clear();
    app.query = "测试工具".into();
    app.cursor = 0;
    app.recompute();
    ctx.input.pointer = Some((300.0, 122.0));
    for _ in 0..3 {
        ctx.frame(&mut target, &mut app);
    }
    assert_eq!(app.hover_pointer, Some((300.0, 122.0)), "pointer should be over the first result row");
    ctx.input.push_key(Key::Down);
    ctx.frame(&mut target, &mut app);
    for _ in 0..3 {
        ctx.frame(&mut target, &mut app);
        assert_eq!(app.cursor, 1, "Down in the result list must not snap back to the hovered row");
    }
}
