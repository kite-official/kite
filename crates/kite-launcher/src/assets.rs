//! Mapping from Kite's bundled SVG icon names (`assets/icons/*.svg`) to CPUI's
//! built-in vector icon set (see `cpui::IconName`).
//!
//! CPUI draws icons from its own vector set, so the SVG files are no longer
//! embedded into the executable: every entry in `kite-core/settings_data`
//! references an `icons/<name>.svg` path that is translated to the closest
//! `IconName` here. Unknown names fall back to a neutral sparkle glyph.

use cpui::IconName;

/// Resolve an icon reference (`icons/display.svg`, `display`, …) to a CPUI icon.
pub fn icon(name: &str) -> IconName {
    let stem = name
        .trim()
        .rsplit('/')
        .next()
        .unwrap_or(name)
        .trim_end_matches(".svg")
        .to_ascii_lowercase();
    match stem.as_str() {
        "accessibility" => IconName::User,
        "activity" => IconName::History,
        "apps" => IconName::Modules,
        "archive" => IconName::Archive,
        "battery" => IconName::Battery,
        "bell" => IconName::Bell,
        "bluetooth" => IconName::Bluetooth,
        "brush" => IconName::Brush,
        "cable" => IconName::Link,
        "calendar" => IconName::Calendar,
        "camera" => IconName::Camera,
        "cast" => IconName::Monitor,
        "chart" => IconName::Details,
        "clipboard" => IconName::Clipboard,
        "clock" => IconName::Clock,
        "close" => IconName::Close,
        "code" => IconName::Code,
        "contrast" => IconName::Contrast,
        "cpu" => IconName::Cpu,
        "crop" => IconName::Crop,
        "database" => IconName::Database,
        "display" => IconName::Monitor,
        "enter" => IconName::ReturnKey,
        "file-text" => IconName::FileText,
        "folder" => IconName::Folder,
        "gamepad" => IconName::PlaySquare,
        "globe" => IconName::Globe,
        "hotspot" => IconName::Wifi,
        "image" => IconName::Image,
        "info" => IconName::Info,
        "key" => IconName::Key,
        "keyboard" => IconName::Keyboard,
        "kite" => IconName::Zap,
        "layers" => IconName::Layers,
        "link" => IconName::Link,
        "list" => IconName::List,
        "location" => IconName::MapPin,
        "lock" => IconName::Lock,
        "mic" => IconName::Mic,
        "minimize" => IconName::Minus,
        "monitor" => IconName::Monitor,
        "moon" => IconName::Moon,
        "mouse" => IconName::Mouse,
        "palette" => IconName::Palette,
        "pin" => IconName::Pin,
        "plane" => IconName::Send,
        "power" => IconName::Power,
        "printer" => IconName::Printer,
        "proxy" => IconName::Server,
        "remote" => IconName::Laptop,
        "rotate" => IconName::RotateCcw,
        "search" => IconName::Search,
        "settings" => IconName::Settings,
        "shield" => IconName::Shield,
        "sliders" => IconName::Wrench,
        "sound" => IconName::VolumeHigh,
        "speech" => IconName::MessageSquare,
        "star" => IconName::Star,
        "storage" => IconName::HardDrive,
        "sun" => IconName::Sun,
        "taskbar" => IconName::PanelBottom,
        "terminal" => IconName::Terminal,
        "text" => IconName::Type,
        "timer" => IconName::Timer,
        "trash" => IconName::Trash,
        "update" => IconName::Refresh,
        "user" => IconName::User,
        "wifi" => IconName::Wifi,
        "wrench" => IconName::Wrench,
        "zoom" => IconName::ZoomIn,
        _ => IconName::Sparkle,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_asset_paths_and_plain_names() {
        assert_eq!(icon("icons/settings.svg"), IconName::Settings);
        assert_eq!(icon("display"), IconName::Monitor);
        assert_eq!(icon("icons/unknown.svg"), IconName::Sparkle);
    }
}
