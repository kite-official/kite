//! A minimal single-line text element that renders the launcher's search
//! query (including IME composition underlines and selection) and registers
//! the entity as GPUI's text input handler.
//!
//! Adapted from GPUI's official `input.rs` example, trimmed down for a
//! single-line search field at the root of the launcher view.

use crate::launcher::{Launcher, SettingsField};
use crate::plugins::ExtensionMouseFn;
use crate::theme;
use kite_sdk::gpui::{
    App, Bounds, CursorStyle, DispatchPhase, Element, ElementId, ElementInputHandler, Entity,
    GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, Hsla, LayoutId, Modifiers,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, NavigationDirection, PaintQuad,
    Pixels, ScrollDelta, ScrollEvent, ShapedLine, Style, TextRun, UnderlineStyle, Window, fill,
    point, px, relative, rgba, size,
};
use kite_sdk::{
    MODIFIER_ALT, MODIFIER_CONTROL, MODIFIER_FUNCTION, MODIFIER_PLATFORM, MODIFIER_SHIFT,
    MOUSE_BUTTON_BACK, MOUSE_BUTTON_FORWARD, MOUSE_BUTTON_LEFT, MOUSE_BUTTON_MIDDLE,
    MOUSE_BUTTON_RIGHT, MOUSE_DOWN, MOUSE_FLAG_FIRST_MOUSE, MOUSE_FLAG_PRESSED,
    MOUSE_FLAG_SCROLL_LINES, MOUSE_MOVE, MOUSE_SCROLL, MOUSE_UP, MouseEventPayload,
};
use std::sync::atomic::{AtomicBool, Ordering};

pub struct InputElement {
    pub launcher: Entity<Launcher>,
}

// ---------------------------------------------------------------------------
// Extension input forwarding
// ---------------------------------------------------------------------------

/// Numeric tags shared with extension DLLs through `kite_extension_input_v1`.
/// Keep these in sync with the two extension crates (copy the constants).
pub const INPUT_TEXT: u32 = 0;
pub const INPUT_BACKSPACE: u32 = 1;
pub const INPUT_DELETE: u32 = 2;
pub const INPUT_LEFT: u32 = 3;
pub const INPUT_RIGHT: u32 = 4;
pub const INPUT_SELECT_LEFT: u32 = 5;
pub const INPUT_SELECT_RIGHT: u32 = 6;
pub const INPUT_UP: u32 = 7;
pub const INPUT_DOWN: u32 = 8;
pub const INPUT_HOME: u32 = 9;
pub const INPUT_END: u32 = 10;
pub const INPUT_SELECT_ALL: u32 = 11;
pub const INPUT_PASTE: u32 = 12;
pub const INPUT_COPY: u32 = 13;
pub const INPUT_CUT: u32 = 14;
pub const INPUT_ENTER: u32 = 15;

/// Invisible strip rendered above an active extension view. Its only job is to
/// keep the launcher registered as the window's text input handler (and keep
/// the launcher focus handle focused) so typed characters, IME commits and
/// key actions can be forwarded to the extension DLL. It also forwards mouse
/// events, which the DLL has to re-dispatch itself (see [`MouseEventPayload`]).
pub struct ExtensionInputElement {
    pub launcher: Entity<Launcher>,
}

/// True while an event forwarded by us is being re-dispatched inside the DLL,
/// so the listeners below do not forward it a second time.
static FORWARDING_MOUSE: AtomicBool = AtomicBool::new(false);

struct ForwardingGuard;

impl Drop for ForwardingGuard {
    fn drop(&mut self) {
        FORWARDING_MOUSE.store(false, Ordering::SeqCst);
    }
}

fn modifier_bits(modifiers: &Modifiers) -> u32 {
    let mut bits = 0;
    if modifiers.control {
        bits |= MODIFIER_CONTROL;
    }
    if modifiers.alt {
        bits |= MODIFIER_ALT;
    }
    if modifiers.shift {
        bits |= MODIFIER_SHIFT;
    }
    if modifiers.platform {
        bits |= MODIFIER_PLATFORM;
    }
    if modifiers.function {
        bits |= MODIFIER_FUNCTION;
    }
    bits
}

fn button_code(button: MouseButton) -> u32 {
    match button {
        MouseButton::Left => MOUSE_BUTTON_LEFT,
        MouseButton::Right => MOUSE_BUTTON_RIGHT,
        MouseButton::Middle => MOUSE_BUTTON_MIDDLE,
        MouseButton::Navigate(NavigationDirection::Back) => MOUSE_BUTTON_BACK,
        MouseButton::Navigate(NavigationDirection::Forward) => MOUSE_BUTTON_FORWARD,
    }
}

fn move_payload(event: &MouseMoveEvent) -> MouseEventPayload {
    MouseEventPayload {
        kind: MOUSE_MOVE,
        button: event.pressed_button.map(button_code).unwrap_or(0),
        modifiers: modifier_bits(&event.modifiers),
        click_count: 0,
        flags: if event.pressed_button.is_some() {
            MOUSE_FLAG_PRESSED
        } else {
            0
        },
        x: event.position.x.as_f32(),
        y: event.position.y.as_f32(),
        delta_x: 0.,
        delta_y: 0.,
    }
}

fn down_payload(event: &MouseDownEvent) -> MouseEventPayload {
    MouseEventPayload {
        kind: MOUSE_DOWN,
        button: button_code(event.button),
        modifiers: modifier_bits(&event.modifiers),
        click_count: event.click_count as u32,
        flags: if event.first_mouse {
            MOUSE_FLAG_FIRST_MOUSE
        } else {
            0
        },
        x: event.position.x.as_f32(),
        y: event.position.y.as_f32(),
        delta_x: 0.,
        delta_y: 0.,
    }
}

fn up_payload(event: &MouseUpEvent) -> MouseEventPayload {
    MouseEventPayload {
        kind: MOUSE_UP,
        button: button_code(event.button),
        modifiers: modifier_bits(&event.modifiers),
        click_count: event.click_count as u32,
        flags: 0,
        x: event.position.x.as_f32(),
        y: event.position.y.as_f32(),
        delta_x: 0.,
        delta_y: 0.,
    }
}

fn scroll_payload(event: &ScrollEvent) -> MouseEventPayload {
    let (delta_x, delta_y, flags) = match event.delta {
        ScrollDelta::Pixels(delta) => (delta.x.as_f32(), delta.y.as_f32(), 0),
        ScrollDelta::Lines(delta) => (delta.x, delta.y, MOUSE_FLAG_SCROLL_LINES),
    };
    MouseEventPayload {
        kind: MOUSE_SCROLL,
        button: 0,
        modifiers: modifier_bits(&event.modifiers),
        click_count: 0,
        flags,
        x: event.position.x.as_f32(),
        y: event.position.y.as_f32(),
        delta_x,
        delta_y,
    }
}

/// Queue a forwarded event. The dispatch has to happen *after* the launcher's
/// own dispatch finished: GPUI takes the frame's mouse listeners out of the
/// rendered frame while dispatching, so a nested dispatch would find none of
/// the listeners the extension registered.
fn forward_mouse(
    launcher: &Entity<Launcher>,
    payload: MouseEventPayload,
    window: &mut Window,
    cx: &mut App,
) {
    if FORWARDING_MOUSE.load(Ordering::SeqCst) {
        return;
    }
    let launcher = launcher.clone();
    window.defer(cx, move |window, cx| {
        let Some(mouse) = launcher.read(cx).extension_mouse_fn() else {
            return;
        };
        dispatch_forwarded_mouse(mouse, payload, window, cx);
    });
}

/// Re-dispatch a queued event inside the extension DLL. The guard stops the
/// re-dispatched event from being forwarded back into the DLL by our own
/// window-level listeners.
fn dispatch_forwarded_mouse(
    mouse: ExtensionMouseFn,
    payload: MouseEventPayload,
    window: &mut Window,
    cx: &mut App,
) {
    if FORWARDING_MOUSE.load(Ordering::SeqCst) {
        return;
    }
    FORWARDING_MOUSE.store(true, Ordering::SeqCst);
    let _guard = ForwardingGuard;
    // SAFETY: the symbol comes from the loaded extension DLL and takes the
    // window / app it is handed here.
    unsafe { mouse(&payload, window, cx) };
}

/// Queue a mouse event directly for an extension's exported mouse entry point.
/// Used by the detached window, which has no `Launcher` entity of its own.
pub fn forward_mouse_to(
    mouse: ExtensionMouseFn,
    payload: MouseEventPayload,
    window: &mut Window,
    cx: &mut App,
) {
    if FORWARDING_MOUSE.load(Ordering::SeqCst) {
        return;
    }
    window.defer(cx, move |window, cx| {
        dispatch_forwarded_mouse(mouse, payload, window, cx);
    });
}

/// Invisible zero-height element that forwards mouse events to an extension's
/// `kite_extension_mouse_v1` entry point. The detached extension window hosts
/// the extension's `HostView` without the launcher's `ExtensionInputElement`,
/// so without this element clicks inside the extension view would do nothing
/// (the launcher and the DLL link separate copies of gpui, so only events
/// re-dispatched inside the DLL reach the extension's listeners).
pub struct ExtensionMouseElement {
    pub mouse: ExtensionMouseFn,
}

impl Element for ExtensionMouseElement {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = px(0.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        _cx: &mut App,
    ) {
        let mouse = self.mouse;
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase.bubble() {
                forward_mouse_to(mouse, move_payload(event), window, cx);
            }
        });
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase.bubble() {
                forward_mouse_to(mouse, down_payload(event), window, cx);
            }
        });
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase.bubble() {
                forward_mouse_to(mouse, up_payload(event), window, cx);
            }
        });
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase.bubble() {
                forward_mouse_to(mouse, scroll_payload(event), window, cx);
            }
        });
    }
}

impl Element for ExtensionInputElement {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = px(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (focus_handle, launcher) = {
            let state = self.launcher.read(cx);
            (state.focus_handle.clone(), self.launcher.clone())
        };
        if !focus_handle.is_focused(window) {
            window.focus(&focus_handle, cx);
        }

        // Mouse events never reach the extension through the launcher's own
        // dispatch (see `MouseEventPayload`), so hand them over here.
        let for_move = launcher.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase.bubble() {
                forward_mouse(&for_move, move_payload(event), window, cx);
            }
        });
        let for_down = launcher.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase.bubble() {
                forward_mouse(&for_down, down_payload(event), window, cx);
            }
        });
        let for_up = launcher.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase.bubble() {
                forward_mouse(&for_up, up_payload(event), window, cx);
            }
        });
        let for_scroll = launcher.clone();
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase.bubble() {
                forward_mouse(&for_scroll, scroll_payload(event), window, cx);
            }
        });

        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, launcher),
            cx,
        );
    }
}

pub struct PrepaintState {
    pub hitbox: Hitbox,
    pub line: Option<ShapedLine>,
    pub cursor: Option<PaintQuad>,
    pub selection: Option<PaintQuad>,
}

impl Element for InputElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.launcher.read(cx);
        let content = input.content.clone();
        let selected_range = input.selected_range.clone();
        let cursor = input.cursor_offset();
        let style = window.text_style();

        let (display_text, text_color): (_, Hsla) = if content.is_empty() {
            (input.placeholder.clone(), theme::text_dim().into())
        } else {
            (content, style.color)
        };

        let run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color: text_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = if let Some(marked_range) = input.marked_range.as_ref() {
            vec![
                TextRun {
                    len: marked_range.start,
                    ..run.clone()
                },
                TextRun {
                    len: marked_range.end - marked_range.start,
                    underline: Some(UnderlineStyle {
                        color: Some(run.color),
                        thickness: px(1.5),
                        wavy: false,
                    }),
                    ..run.clone()
                },
                TextRun {
                    len: display_text.len() - marked_range.end,
                    ..run
                },
            ]
            .into_iter()
            .filter(|run| run.len > 0)
            .collect()
        } else {
            vec![run]
        };

        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(display_text, font_size, &runs, None);

        let cursor_pos = line.x_for_index(cursor);
        let (selection, cursor) = if selected_range.is_empty() {
            (
                None,
                Some(fill(
                    Bounds::new(
                        point(bounds.left() + cursor_pos, bounds.top()),
                        size(px(2.), bounds.bottom() - bounds.top()),
                    ),
                    theme::accent(),
                )),
            )
        } else {
            (
                Some(fill(
                    Bounds::from_corners(
                        point(bounds.left() + line.x_for_index(selected_range.start), bounds.top()),
                        point(bounds.left() + line.x_for_index(selected_range.end), bounds.bottom()),
                    ),
                    rgba(0x7C9CFF44),
                )),
                None,
            )
        };

        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        PrepaintState {
            hitbox,
            line: Some(line),
            cursor,
            selection,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.launcher.read(cx).focus_handle.clone();
        window.set_cursor_style(CursorStyle::IBeam, &prepaint.hitbox);

        // Mouse selection: drag inside the field to highlight, release to stop.
        let launcher = self.launcher.clone();
        let focus_for_down = focus_handle.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase.bubble() && bounds.contains(&event.position) {
                cx.stop_propagation();
                window.focus(&focus_for_down, cx);
                let _ = launcher.update(cx, |launcher, cx| launcher.begin_selection(event, window, cx));
            }
        });
        let launcher = self.launcher.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && event.pressed_button == Some(MouseButton::Left) {
                let _ = launcher.update(cx, |launcher, cx| launcher.update_selection(event, window, cx));
            }
        });
        let launcher = self.launcher.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                let _ = launcher.update(cx, |launcher, cx| launcher.end_selection(event, window, cx));
            }
        });

        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.launcher.clone()),
            cx,
        );

        if let Some(selection) = prepaint.selection.take() {
            window.paint_quad(selection);
        }
        let line = prepaint.line.take().unwrap();
        let _ = line.paint(
            bounds.origin,
            window.line_height(),
            kite_sdk::gpui::TextAlign::Left,
            None,
            window,
            cx,
        );

        if focus_handle.is_focused(window) {
            if let Some(cursor) = prepaint.cursor.take() {
                window.paint_quad(cursor);
            }
        }

        line_cursor_cache(self.launcher.clone(), line, bounds, window, cx);
    }
}

/// Store the shaped line and bounds back on the launcher so mouse hit-testing
/// and IME candidate-window positioning can map coordinates to text offsets.
fn line_cursor_cache(
    launcher: Entity<Launcher>,
    line: ShapedLine,
    bounds: Bounds<Pixels>,
    _window: &mut Window,
    cx: &mut App,
) {
    launcher.update(cx, |input, _cx| {
        input.last_layout = Some(line);
        input.last_bounds = Some(bounds);
    });
}

// ---------------------------------------------------------------------------
// Settings search fields (settings → 扩展管理 / 扩展商店)
// ---------------------------------------------------------------------------

/// Single-line text field for the settings search boxes. Registers the
/// launcher as the window's text input handler while rendered so keystrokes
/// and IME commits are routed to the field's query.
pub struct SettingsSearchElement {
    pub launcher: Entity<Launcher>,
    pub field: SettingsField,
    pub placeholder: &'static str,
}

pub struct SettingsSearchPrepaint {
    pub hitbox: Hitbox,
    pub line: Option<ShapedLine>,
    pub cursor: Option<PaintQuad>,
}

impl Element for SettingsSearchElement {
    type RequestLayoutState = ();
    type PrepaintState = SettingsSearchPrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = px(18.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.launcher.read(cx);
        let query = input.settings_query(self.field).to_string();
        let focused = input.settings_search_focused(self.field);
        let style = window.text_style();
        let font_size = px(12.5);
        let (display_text, color): (String, Hsla) = if query.is_empty() {
            (self.placeholder.to_string(), theme::text_dim().into())
        } else {
            (query.clone(), theme::text().into())
        };
        let run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window
            .text_system()
            .shape_line(display_text.into(), font_size, &[run], None);
        let cursor_x = line.x_for_index(query.len());
        let cursor = if focused {
            Some(fill(
                Bounds::new(
                    point(bounds.left() + cursor_x, bounds.top() + px(2.)),
                    size(px(1.5), px(14.)),
                ),
                theme::accent(),
            ))
        } else {
            None
        };
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        SettingsSearchPrepaint {
            hitbox,
            line: Some(line),
            cursor,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.launcher.read(cx).focus_handle.clone();
        window.set_cursor_style(CursorStyle::IBeam, &prepaint.hitbox);
        let launcher = self.launcher.clone();
        let field = self.field;
        let focus_for_down = focus_handle.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase.bubble() && bounds.contains(&event.position) {
                window.focus(&focus_for_down, cx);
                let _ = launcher.update(cx, |launcher, cx| {
                    launcher.focus_settings_search(field, cx);
                });
            }
        });
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.launcher.clone()),
            cx,
        );
        // Cache the field bounds so the IME candidate window can be placed
        // next to the query caret.
        self.launcher.update(cx, |input, _| {
            input.set_settings_search_bounds(field, bounds);
        });
        if let Some(cursor) = prepaint.cursor.take() {
            window.paint_quad(cursor);
        }
        let Some(line) = prepaint.line.take() else {
            return;
        };
        let _ = line.paint(
            bounds.origin,
            px(18.),
            kite_sdk::gpui::TextAlign::Left,
            None,
            window,
            cx,
        );
    }
}
