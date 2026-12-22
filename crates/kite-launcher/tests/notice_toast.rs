//! Offscreen regression tests for the main-window bottom-right `app.notice`
//! toast (v0.4.6): it must auto-dismiss after 4 s (like CPUI's `ui.toast` and
//! the old GPUI behaviour users expect), yet stay visible while fresh and
//! restart its timer for a repeated identical message.

use cpui::{Context, Offscreen};
use kite_launcher::launcher::{LauncherApp, WIN_H_COMPACT, WIN_W};
use kite_launcher::settings::ThemePref;
use kite_launcher::theme;
use std::time::{Duration, Instant};

fn isolated_env() {
    let root = std::env::temp_dir().join(format!("kite-notice-test-{}", std::process::id()));
    let plugins = root.join("plugins");
    let _ = std::fs::create_dir_all(&plugins);
    let _ = std::fs::create_dir_all(root.join("data"));
    // SAFETY: single test on one thread in this integration test binary.
    unsafe {
        std::env::set_var("KITE_PLUGIN_DIR", &plugins);
        std::env::set_var("KITE_DATA_DIR", root.join("data"));
    }
}

#[test]
fn main_notice_toast_auto_dismisses_but_stays_while_fresh() {
    isolated_env();
    let (_, dark) = theme::themes();
    let mut app = LauncherApp::preview(ThemePref::Dark, "", false, 0);
    let mut target = Offscreen::new(WIN_W, WIN_H_COMPACT, 1.0).expect("offscreen main target");
    let mut ctx = Context::new(dark);

    // A fresh notice is shown and its timer starts on the first frame.
    app.notice = Some("已卸载 Hosts 切换".to_string());
    ctx.frame(&mut target, &mut app);
    assert_eq!(
        app.notice.as_deref(),
        Some("已卸载 Hosts 切换"),
        "a fresh notice stays visible"
    );
    assert!(app.notice_seen.is_some(), "the toast timer starts when first shown");
    let first_seen = app.notice_seen.clone().unwrap();

    // Re-rendering while the same notice is still fresh neither hides it nor
    // restarts its timer.
    ctx.frame(&mut target, &mut app);
    assert_eq!(app.notice.as_deref(), Some("已卸载 Hosts 切换"));
    assert_eq!(app.notice_seen.as_ref().map(|(_, at)| *at), Some(first_seen.1));

    // Pretend the toast has been visible for > 4 s: the next frame clears it
    // (and the tracker), so it no longer sticks to the bottom-right corner.
    app.notice_seen = Some((
        "已卸载 Hosts 切换".to_string(),
        Instant::now() - Duration::from_secs(5),
    ));
    ctx.frame(&mut target, &mut app);
    assert!(app.notice.is_none(), "the main toast disappears after its TTL");
    assert!(app.notice_seen.is_none(), "the toast timer is reset with the notice");

    // Setting the same text again starts a fresh timer instead of clearing it
    // immediately from a stale timestamp.
    app.notice = Some("已卸载 Hosts 切换".to_string());
    ctx.frame(&mut target, &mut app);
    assert_eq!(app.notice.as_deref(), Some("已卸载 Hosts 切换"));
    assert!(app.notice_seen.is_some());

    // Clearing the notice (e.g. hide / reset) also clears the timer.
    app.notice = None;
    ctx.frame(&mut target, &mut app);
    assert!(app.notice_seen.is_none());
}
