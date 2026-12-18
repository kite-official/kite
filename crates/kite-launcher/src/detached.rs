//! A detached extension view hosted in its own top-level window.
//!
//! Opened from the launcher with ``Ctrl + D`` while an extension is active.
//! The window has its own custom title bar with pin (always-on-top),
//! minimize and close buttons and can be moved / resized independently.

use crate::actions;
use crate::hitkit;
use crate::input_element::ExtensionMouseElement;
use crate::launcher::icon_tile;
use crate::plugins::ExtensionMouseFn;
use crate::theme;
use kite_sdk::gpui::{
    AnyWindowHandle, App, ClickEvent, Context, Entity, FocusHandle, Focusable, FontWeight,
    IntoElement, Render, SharedString, Window, WindowControlArea, div, prelude::*, px, rgb, svg,
};
use kite_sdk::HostView;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone)]
pub struct DetachedMeta {
    pub name: String,
    pub icon: String,
    pub accent: u32,
    pub keyword: String,
}

pub struct DetachedExtension {
    view: Entity<HostView>,
    meta: DetachedMeta,
    /// Optional `kite_extension_mouse_v1` entry point of the hosted extension.
    mouse: Option<ExtensionMouseFn>,
    pinned: bool,
    focus_handle: FocusHandle,
    _window_slot: Rc<RefCell<Option<AnyWindowHandle>>>,
    bootstrapped: bool,
    refocus_requested: bool,
}

impl DetachedExtension {
    pub fn new(
        cx: &mut App,
        view: Entity<HostView>,
        meta: DetachedMeta,
        window_slot: Rc<RefCell<Option<AnyWindowHandle>>>,
        mouse: Option<ExtensionMouseFn>,
    ) -> Self {
        let focus_handle = cx.focus_handle();

        // The extension's own close() now closes this window instead of
        // returning to the launcher search.
        let slot_for_close = window_slot.clone();
        view.update(cx, |host, _cx| {
            host.set_on_close(move |cx: &mut App| {
                if let Some(handle) = slot_for_close
                    .borrow()
                    .clone()
                    .and_then(|handle| handle.downcast::<DetachedExtension>())
                {
                    let _ = handle.update(cx, |_this, window, _cx| {
                        window.remove_window();
                    });
                }
            });
        });

        Self {
            view,
            meta,
            mouse,
            pinned: false,
            focus_handle,
            _window_slot: window_slot,
            bootstrapped: false,
            refocus_requested: true,
        }
    }

    fn on_dismiss(&mut self, _: &actions::Dismiss, window: &mut Window, _cx: &mut Context<Self>) {
        window.remove_window();
    }

    fn toggle_pin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pinned = !self.pinned;
        hitkit::set_topmost(window, self.pinned);
        cx.notify();
    }

    fn render_top_bar(&mut self, cx: &mut Context<Self>) -> kite_sdk::gpui::AnyElement {
        let name = self.meta.name.clone();
        let keyword = self.meta.keyword.clone();
        let icon = self.meta.icon.clone();
        let accent = self.meta.accent;
        let pinned = self.pinned;

        let pin_button = div()
            .id("detached-pin")
            .occlude()
            .size(px(28.))
            .rounded(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .border_1()
            .when(pinned, |el| {
                el.bg(theme::tint(accent, 0x2E))
                    .border_color(theme::tint(accent, 0x60))
            })
            .when(!pinned, |el| {
                el.border_color(theme::transparent_border())
                    .hover(|style| style.bg(theme::white(0x12)))
            })
            .active(|style| style.opacity(0.7))
            .on_click(cx.listener(|this: &mut DetachedExtension, _: &ClickEvent, window, cx| {
                this.toggle_pin(window, cx);
            }))
            .child(
                svg()
                    .path("icons/pin.svg")
                    .size(px(14.))
                    .text_color(if pinned { rgb(accent) } else { theme::text_muted() }),
            );

        div()
            .relative()
            .h(px(44.))
            .w_full()
            .flex_none()
            .px(px(16.))
            .flex()
            .items_center()
            .gap(px(9.))
            .child(
                // The whole top bar is a native caption drag region; the
                // buttons below call `.occlude()` so only the icon, title,
                // keyword chip and empty space move the window.
                div()
                    .id("detached-drag")
                    .window_control_area(WindowControlArea::Drag)
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .right(px(0.))
                    .bottom(px(0.)),
            )
            .child(icon_tile(&icon, accent, 24., 6., 12.))
            .child(
                div()
                    .text_size(px(13.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::text())
                    .child(name),
            )
            .child(kbd_chip(keyword))
            .when(pinned, |el| {
                el.child(
                    div()
                        .h(px(20.))
                        .px(px(7.))
                        .rounded(px(6.))
                        .bg(theme::tint(accent, 0x22))
                        .flex()
                        .items_center()
                        .text_size(px(10.))
                        .text_color(rgb(accent))
                        .child("已顶置"),
                )
            })
            .child(div().flex_1().min_w(px(24.)))
            .child(pin_button)
            .child(
                div()
                    .id("detached-min")
                    .occlude()
                    .size(px(28.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|style| style.bg(theme::white(0x12)))
                    .active(|style| style.opacity(0.7))
                    .on_click(cx.listener(|_this: &mut DetachedExtension, _: &ClickEvent, window, _cx| {
                        window.minimize_window();
                    }))
                    .child(svg().path("icons/minimize.svg").size(px(13.)).text_color(theme::text_muted())),
            )
            .child(
                div()
                    .id("detached-close")
                    .occlude()
                    .size(px(28.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|style| style.bg(theme::tint(theme::DANGER, 0x30)))
                    .active(|style| style.opacity(0.7))
                    .on_click(cx.listener(|_this: &mut DetachedExtension, _: &ClickEvent, window, _cx| {
                        window.remove_window();
                    }))
                    .child(svg().path("icons/close.svg").size(px(12.)).text_color(theme::text_muted())),
            )
            .into_any_element()
    }
}

fn kbd_chip(label: impl Into<SharedString>) -> impl IntoElement {
    div()
        .h(px(20.))
        .px(px(6.))
        .rounded(px(4.))
        .bg(theme::white(0x0A))
        .border_1()
        .border_color(theme::white(0x12))
        .flex()
        .items_center()
        .justify_center()
        .font_family("Segoe UI")
        .text_size(px(10.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme::text_muted())
        .child(label.into())
}

impl Focusable for DetachedExtension {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for DetachedExtension {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.bootstrapped {
            self.bootstrapped = true;
            hitkit::prepare_window(window, true);
        }
        if self.refocus_requested {
            self.refocus_requested = false;
            let focus = self.focus_handle.clone();
            window.defer(cx, move |window, cx| {
                window.focus(&focus, cx);
            });
        }

        let top = self.render_top_bar(cx);
        let view = self.view.clone();
        let focus_handle = self.focus_handle.clone();
        let mouse = self.mouse;

        div()
            .id("detached-root")
            .size_full()
            .flex()
            .flex_col()
            .font_family("Microsoft YaHei UI")
            .text_size(px(14.))
            .text_color(theme::text())
            .track_focus(&focus_handle)
            .on_action(cx.listener(Self::on_dismiss))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .w_full()
                    .min_h(px(0.))
                    .rounded(px(12.))
                    .overflow_hidden()
                    .bg(theme::card_background())
                    .border_1()
                    .border_color(theme::white(0x18))
                    .child(top)
                    .child(
                        div()
                            .flex_1()
                            .min_h(px(0.))
                            .w_full()
                            .px(px(14.))
                            .pb(px(14.))
                            .flex()
                            .flex_col()
                            .when_some(mouse, |el, mouse| {
                                el.child(ExtensionMouseElement { mouse })
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_h(px(0.))
                                    .w_full()
                                    .rounded(px(6.))
                                    .overflow_hidden()
                                    .border_1()
                                    .border_color(theme::white(0x0C))
                                    .bg(theme::panel_background())
                                    .child(view),
                            ),
                    ),
            )
    }
}
