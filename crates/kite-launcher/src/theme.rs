//! Kite's visual design tokens: a dark, cool-toned surface with a
//! periwinkle → cyan accent gradient.
#![allow(dead_code)]

use kite_sdk::gpui::{Background, Hsla, Rgba, hsla, linear_color_stop, linear_gradient, rgb, rgba};

pub const ACCENT: u32 = 0x7C9CFF;
pub const ACCENT_VIOLET: u32 = 0xA78BFA;
pub const ACCENT_CYAN: u32 = 0x22D3EE;
pub const SUCCESS: u32 = 0x34D399;
pub const WARN: u32 = 0xFBBF24;
pub const DANGER: u32 = 0xFB7185;
pub const VIOLET: u32 = 0xA78BFA;

pub fn text() -> Rgba {
    rgb(0xF3F5FB)
}
pub fn text_muted() -> Rgba {
    rgb(0x929BB2)
}
pub fn text_dim() -> Rgba {
    rgb(0x626B82)
}
pub fn accent() -> Rgba {
    rgb(ACCENT)
}
pub fn accent_cyan() -> Rgba {
    rgb(ACCENT_CYAN)
}
pub fn white(alpha: u8) -> Rgba {
    rgba((0xFFFFFF << 8) | alpha as u32)
}
pub fn black(alpha: u8) -> Rgba {
    rgba(alpha as u32)
}
pub fn tint(hex: u32, alpha: u8) -> Rgba {
    rgba((hex << 8) | alpha as u32)
}

/// Card background: deep navy fading to near-black, slightly angled.
pub fn card_background() -> Background {
    linear_gradient(
        155.,
        linear_color_stop(rgb(0x1B2135), 0.0),
        linear_color_stop(rgb(0x0B0E17), 1.0),
    )
}

/// Accent gradient used for logos and primary actions.
pub fn accent_gradient() -> Background {
    linear_gradient(
        125.,
        linear_color_stop(rgb(0x8B7CFF), 0.0),
        linear_color_stop(rgb(0x22D3EE), 1.0),
    )
}

/// Soft top hairline that catches the eye without being loud.
pub fn hairline_gradient() -> Background {
    linear_gradient(
        90.,
        linear_color_stop(rgba(0x8B7CFF66), 0.0),
        linear_color_stop(rgba(0x22D3EE00), 1.0),
    )
}

/// Background of the selected result row.
pub fn selected_row_gradient() -> Background {
    linear_gradient(
        95.,
        linear_color_stop(rgba(0x2C3450FF), 0.0),
        linear_color_stop(rgba(0x1D2335FF), 1.0),
    )
}

pub fn panel_background() -> Background {
    linear_gradient(
        160.,
        linear_color_stop(rgb(0x121725), 0.0),
        linear_color_stop(rgb(0x0A0D15), 1.0),
    )
}

/// Shadow stack for the floating launcher card.
pub fn card_shadows() -> Vec<kite_sdk::gpui::BoxShadow> {
    use kite_sdk::gpui::{BoxShadow, px};
    vec![
        BoxShadow::new(px(0.), px(16.), hsla(0., 0., 0., 0.55)).blur_radius(px(38.)),
        BoxShadow::new(px(0.), px(3.), hsla(0., 0., 0., 0.38)).blur_radius(px(10.)),
    ]
}

pub fn transparent_border() -> Hsla {
    hsla(0., 0., 0., 0.)
}
