//! Keyboard actions understood by the launcher.

use kite_sdk::gpui::actions;

actions!(
    kite,
    [
        Up,
        Down,
        Activate,
        Dismiss,
        FilterNext,
        FilterPrev,
        Backspace,
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        Paste,
        Cut,
        Copy,
        Detach,
    ]
);
