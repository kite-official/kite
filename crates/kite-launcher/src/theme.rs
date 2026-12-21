//! Kite's visual tokens for CPUI, kept as close as possible to the GPUI-era
//! Kite design: a dark cool-toned navy surface with a periwinkle → cyan accent
//! gradient, plus a light variant for the new light/dark appearance setting.
//!
//! The `overlay` / `tint` helpers mirror the old `theme::white(alpha)` /
//! `theme::tint(hex, alpha)` vocabulary so layout code reads the same way.

use cpui::{Color, ColorStop, GradientShape, IconName, Rect, Theme, Ui};

/// Dark-theme accent (periwinkle).
pub const ACCENT: u32 = 0x7C9CFF;
pub const ACCENT_VIOLET: u32 = 0xA78BFA;
pub const ACCENT_CYAN: u32 = 0x22D3EE;
pub const SUCCESS: u32 = 0x34D399;
pub const WARN: u32 = 0xFBBF24;
pub const DANGER: u32 = 0xFB7185;
pub const VIOLET: u32 = 0xA78BFA;
/// Accent used by the light theme (a little deeper for contrast on paper).
pub const ACCENT_LIGHT: u32 = 0x4F6BED;

pub fn accent(theme: &Theme) -> Color {
    theme.accent
}

/// The light/dark theme pair handed to CPUI's `Options::themes`.
pub fn themes() -> (Theme, Theme) {
    let light = Theme {
        background: Color::hex(0xF4F6FB),
        foreground: Color::hex(0x1B2130),
        surface: Color::hex(0xFFFFFF),
        muted: Color::hex(0xEDF0F8),
        muted_foreground: Color::hex(0x69748F),
        border: Color::hex(0xDCE2EE),
        border_strong: Color::hex(0xC0C9DC),
        secondary: Color::hex(0xEEF2FB),
        secondary_foreground: Color::hex(0x1B2130),
        danger: Color::hex(0xE5484D),
        success: Color::hex(0x18A078),
        warning: Color::hex(0xD9820B),
        shadow: Color::hex(0x1B2440).alpha(0.18),
        ..Theme::light()
            .with_accent(Color::hex(ACCENT_LIGHT))
            .with_font_size(13.5)
            .with_radius(8.0)
    };

    let dark = Theme {
        // 旧版 Kite：深海军蓝表面（卡片使用 card_stops 的 155° 渐变）
        background: Color::hex(0x0B0E17),
        foreground: Color::hex(0xF3F5FB),
        surface: Color::hex(0x121827),
        muted: Color::hex(0x1A2133),
        muted_foreground: Color::hex(0x929BB2),
        border: Color::hex(0x232C42),
        border_strong: Color::hex(0x34405C),
        secondary: Color::hex(0x161D2D),
        secondary_foreground: Color::hex(0xE8ECF7),
        danger: Color::hex(DANGER),
        success: Color::hex(SUCCESS),
        warning: Color::hex(WARN),
        shadow: Color::hex(0x000000).alpha(0.55),
        ..Theme::dark()
            .with_accent(Color::hex(ACCENT))
            .with_font_size(13.5)
            .with_radius(8.0)
    };

    (light, dark)
}

/// Old `theme::white(alpha)` equivalent: a translucent white overlay on the
/// dark theme and a translucent ink overlay on the light theme.
pub fn overlay(theme: &Theme, alpha: u8) -> Color {
    if theme.is_dark() {
        Color::hex(0xFFFFFF).alpha(alpha as f32 / 255.0)
    } else {
        Color::hex(0x1B2440).alpha((alpha as f32 / 255.0) * 0.9)
    }
}

/// Old `theme::tint(hex, alpha)` equivalent (alpha is 0..=255).
pub fn tint(hex: u32, alpha: u8) -> Color {
    Color::hex(hex).alpha(alpha as f32 / 255.0)
}

/// Old `theme::text_dim()`: dimmer tertiary text (section captions, hints).
pub fn dim(theme: &Theme) -> Color {
    if theme.is_dark() {
        Color::hex(0x626B82)
    } else {
        Color::hex(0x8A93AA)
    }
}

/// Background of the selected result row / home cell.
pub fn selected_bg(theme: &Theme) -> Color {
    if theme.is_dark() {
        Color::hex(0x252D49)
    } else {
        theme.accent.alpha(0.12)
    }
}

/// Old `tint(ACCENT, 0x50)` border around the selected row / cell.
pub fn selected_border(theme: &Theme) -> Color {
    theme.accent.alpha(0x50 as f32 / 255.0)
}

/// Neutral chip / keycap background (old `white(0x0A)`).
pub fn keycap_bg(theme: &Theme) -> Color {
    overlay(theme, 0x0A)
}

/// Background of an icon tile / card.
pub fn tile_bg(theme: &Theme) -> Color {
    if theme.is_dark() {
        Color::hex(0x1A2236)
    } else {
        Color::hex(0xFFFFFF)
    }
}

/// Accent gradient used for logos and primary actions (旧版 8B7CFF → 22D3EE).
pub fn accent_stops() -> [ColorStop; 3] {
    [
        ColorStop::new(Color::hex(0x8B7CFF), 0.0),
        ColorStop::new(Color::hex(0x6E9BFF), 0.55),
        ColorStop::new(Color::hex(0x22D3EE), 1.0),
    ]
}

/// Old `theme::card_background()`: 155° linear gradient of the launcher card.
pub fn card_stops(theme: &Theme) -> [ColorStop; 2] {
    if theme.is_dark() {
        [
            ColorStop::new(Color::hex(0x1B2135), 0.0),
            ColorStop::new(Color::hex(0x0B0E17), 1.0),
        ]
    } else {
        [
            ColorStop::new(Color::hex(0xFFFFFF), 0.0),
            ColorStop::new(Color::hex(0xEDF1FA), 1.0),
        ]
    }
}

pub fn card_angle() -> f32 {
    155.0
}

/// Old `theme::panel_background()`: the plugin view / panel backdrop.
pub fn panel_stops(theme: &Theme) -> [ColorStop; 2] {
    if theme.is_dark() {
        [
            ColorStop::new(Color::hex(0x121725), 0.0),
            ColorStop::new(Color::hex(0x0A0D15), 1.0),
        ]
    } else {
        [
            ColorStop::new(Color::hex(0xFFFFFF), 0.0),
            ColorStop::new(Color::hex(0xF2F5FC), 1.0),
        ]
    }
}

pub fn panel_angle() -> f32 {
    160.0
}

/// A flat approximation of `panel_stops` for containers that need one colour.
pub fn panel_fill(theme: &Theme) -> Color {
    if theme.is_dark() {
        Color::hex(0x0D111C)
    } else {
        Color::hex(0xFFFFFF)
    }
}

/// Toast / floating pill background (old `rgb(0x151B2B)`).
pub fn toast_bg(theme: &Theme) -> Color {
    if theme.is_dark() {
        Color::hex(0x151B2B)
    } else {
        Color::hex(0xFFFFFF)
    }
}

/// Kite's brand mark: a rounded gradient tile with a white bolt, drawn on the CPU.
pub fn brand_mark(ui: &mut Ui<'_>, size: f32) {
    ui.canvas(size, size).paint(move |p| {
        let (w, h) = p.size();
        let radius = w * 0.30;
        let stops = accent_stops();
        p.fill_gradient(
            Rect::new(0.0, 0.0, w, h),
            radius,
            GradientShape::Linear(125.0),
            &stops,
        );
        let icon = w * 0.56;
        p.icon(
            IconName::Zap,
            Rect::new((w - icon) / 2.0, (h - icon) / 2.0, icon, icon),
            Color::hex(0xFFFFFF),
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn themes_have_contrasting_palettes() {
        let (light, dark) = themes();
        assert!(!light.is_dark());
        assert!(dark.is_dark());
        assert_ne!(light.background, dark.background);
        assert!(dark.background == Color::hex(0x0B0E17));
        assert!(selected_border(&dark).a > 0.2);
    }

    #[test]
    fn overlay_and_tint_have_expected_alpha() {
        let (light, dark) = themes();
        assert!((overlay(&dark, 0x08).a - 8.0 / 255.0).abs() < 0.01);
        assert!((tint(ACCENT, 0x26).a - 0x26 as f32 / 255.0).abs() < 0.01);
        // Light overlays are ink-tinted, dark overlays are white-tinted.
        assert_ne!(overlay(&light, 0x10), overlay(&dark, 0x10));
        // The old Kite card gradient starts at 0x1B2135 in the dark theme.
        assert_eq!(card_stops(&dark)[0].color, Color::hex(0x1B2135));
    }
}
