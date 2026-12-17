//! Embedded SVG icons exposed to GPUI through an `AssetSource`.
//!
//! Embedding the icons keeps Kite a single self-contained executable with no
//! resource folder to ship or locate at runtime.

use kite_sdk::gpui::{AssetSource, Result, SharedString};
use std::borrow::Cow;

pub struct Assets;

macro_rules! icon {
    ($name:literal) => {
        Some(Cow::Borrowed(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/icons/",
            $name
        )) as &'static [u8]))
    };
}

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(match path {
            "icons/accessibility.svg" => icon!("accessibility.svg"),
            "icons/activity.svg" => icon!("activity.svg"),
            "icons/apps.svg" => icon!("apps.svg"),
            "icons/archive.svg" => icon!("archive.svg"),
            "icons/battery.svg" => icon!("battery.svg"),
            "icons/bell.svg" => icon!("bell.svg"),
            "icons/bluetooth.svg" => icon!("bluetooth.svg"),
            "icons/brush.svg" => icon!("brush.svg"),
            "icons/cable.svg" => icon!("cable.svg"),
            "icons/calendar.svg" => icon!("calendar.svg"),
            "icons/camera.svg" => icon!("camera.svg"),
            "icons/cast.svg" => icon!("cast.svg"),
            "icons/chart.svg" => icon!("chart.svg"),
            "icons/clipboard.svg" => icon!("clipboard.svg"),
            "icons/clock.svg" => icon!("clock.svg"),
            "icons/close.svg" => icon!("close.svg"),
            "icons/code.svg" => icon!("code.svg"),
            "icons/contrast.svg" => icon!("contrast.svg"),
            "icons/cpu.svg" => icon!("cpu.svg"),
            "icons/crop.svg" => icon!("crop.svg"),
            "icons/database.svg" => icon!("database.svg"),
            "icons/display.svg" => icon!("display.svg"),
            "icons/enter.svg" => icon!("enter.svg"),
            "icons/file-text.svg" => icon!("file-text.svg"),
            "icons/folder.svg" => icon!("folder.svg"),
            "icons/gamepad.svg" => icon!("gamepad.svg"),
            "icons/globe.svg" => icon!("globe.svg"),
            "icons/hotspot.svg" => icon!("hotspot.svg"),
            "icons/image.svg" => icon!("image.svg"),
            "icons/info.svg" => icon!("info.svg"),
            "icons/key.svg" => icon!("key.svg"),
            "icons/keyboard.svg" => icon!("keyboard.svg"),
            "icons/kite.svg" => icon!("kite.svg"),
            "icons/layers.svg" => icon!("layers.svg"),
            "icons/link.svg" => icon!("link.svg"),
            "icons/list.svg" => icon!("list.svg"),
            "icons/location.svg" => icon!("location.svg"),
            "icons/lock.svg" => icon!("lock.svg"),
            "icons/mic.svg" => icon!("mic.svg"),
            "icons/minimize.svg" => icon!("minimize.svg"),
            "icons/monitor.svg" => icon!("monitor.svg"),
            "icons/moon.svg" => icon!("moon.svg"),
            "icons/mouse.svg" => icon!("mouse.svg"),
            "icons/palette.svg" => icon!("palette.svg"),
            "icons/pin.svg" => icon!("pin.svg"),
            "icons/plane.svg" => icon!("plane.svg"),
            "icons/power.svg" => icon!("power.svg"),
            "icons/printer.svg" => icon!("printer.svg"),
            "icons/proxy.svg" => icon!("proxy.svg"),
            "icons/remote.svg" => icon!("remote.svg"),
            "icons/rotate.svg" => icon!("rotate.svg"),
            "icons/search.svg" => icon!("search.svg"),
            "icons/settings.svg" => icon!("settings.svg"),
            "icons/shield.svg" => icon!("shield.svg"),
            "icons/sliders.svg" => icon!("sliders.svg"),
            "icons/sound.svg" => icon!("sound.svg"),
            "icons/speech.svg" => icon!("speech.svg"),
            "icons/star.svg" => icon!("star.svg"),
            "icons/storage.svg" => icon!("storage.svg"),
            "icons/sun.svg" => icon!("sun.svg"),
            "icons/taskbar.svg" => icon!("taskbar.svg"),
            "icons/terminal.svg" => icon!("terminal.svg"),
            "icons/text.svg" => icon!("text.svg"),
            "icons/timer.svg" => icon!("timer.svg"),
            "icons/trash.svg" => icon!("trash.svg"),
            "icons/update.svg" => icon!("update.svg"),
            "icons/user.svg" => icon!("user.svg"),
            "icons/wifi.svg" => icon!("wifi.svg"),
            "icons/wrench.svg" => icon!("wrench.svg"),
            "icons/zoom.svg" => icon!("zoom.svg"),
            _ => None,
        })
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}
