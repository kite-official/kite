//! Kite's visual tokens for CPUI: a cool periwinkle → cyan accent over a deep
//! navy surface (dark) and a soft paper surface (light).
//!
//! The palette field names follow `cpui::Theme`; the `*_color` helpers are the
//! semantic colours used by the launcher UI (selection, keycaps, calc accent …).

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
        background: Color::hex(0xF7F8FC),
        foreground: Color::hex(0x1B2030),
        surface: Color::hex(0xFFFFFF),
        muted: Color::hex(0xEDF0F8),
        muted_foreground: Color::hex(0x69748F),
        border: Color::hex(0xE0E5F0),
        border_strong: Color::hex(0xC6CEE0),
        secondary: Color::hex(0xEEF2FB),
        secondary_foreground: Color::hex(0x1B2030),
        shadow: Color::hex(0x1B2440).alpha(0.20),
        ..Theme::light()
            .with_accent(Color::hex(ACCENT_LIGHT))
            .with_font_size(13.5)
            .with_radius(10.0)
    };

    let dark = Theme {
        background: Color::hex(0x0E1320),
        foreground: Color::hex(0xF3F5FB),
        surface: Color::hex(0x151C2C),
        muted: Color::hex(0x1C2438),
        muted_foreground: Color::hex(0x929BB2),
        border: Color::hex(0x232D44),
        border_strong: Color::hex(0x34415F),
        secondary: Color::hex(0x1A2234),
        secondary_foreground: Color::hex(0xE8ECF7),
        shadow: Color::hex(0x000000).alpha(0.55),
        ..Theme::dark()
            .with_accent(Color::hex(ACCENT))
            .with_font_size(13.5)
            .with_radius(10.0)
    };

    (light, dark)
}

/// Background of the selected result row.
pub fn selected_bg(theme: &Theme) -> Color {
    theme.accent.alpha(if theme.is_dark() { 0.16 } else { 0.11 })
}

pub fn selected_border(theme: &Theme) -> Color {
    theme.accent.alpha(if theme.is_dark() { 0.50 } else { 0.38 })
}

/// Neutral chip / keycap background.
pub fn keycap_bg(theme: &Theme) -> Color {
    if theme.is_dark() {
        Color::hex(0x1D2639)
    } else {
        Color::hex(0xFFFFFF)
    }
}

/// Background of an icon tile / card.
pub fn tile_bg(theme: &Theme) -> Color {
    if theme.is_dark() {
        Color::hex(0x1A2236)
    } else {
        Color::hex(0xFFFFFF)
    }
}

/// Accent gradient used for logos and primary actions.
pub fn accent_stops() -> [ColorStop; 3] {
    [
        ColorStop::new(Color::hex(0x8B7CFF), 0.0),
        ColorStop::new(Color::hex(0x6E9BFF), 0.5),
        ColorStop::new(Color::hex(0x22D3EE), 1.0),
    ]
}

/// Card background: deep navy fading to near-black, slightly angled.
pub fn panel_fill(theme: &Theme) -> Color {
    theme.background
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
            GradientShape::Linear(135.0),
            &stops,
        );
        // Soft top gloss.
        let gloss = [
            ColorStop::new(Color::hex(0xFFFFFF).alpha(0.34), 0.0),
            ColorStop::new(Color::hex(0xFFFFFF).alpha(0.0), 1.0),
        ];
        p.fill_gradient(
            Rect::new(w * 0.12, h * 0.08, w * 0.76, h * 0.38),
            [radius * 0.7, radius * 0.7, radius * 0.4, radius * 0.4],
            GradientShape::Linear(180.0),
            &gloss,
        );
        let icon = w * 0.54;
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
        assert!(selected_border(&dark).a > selected_border(&dark).a.min(0.0));
    }
}
