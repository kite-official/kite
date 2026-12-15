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
            "icons/search.svg" => icon!("search.svg"),
            "icons/close.svg" => icon!("close.svg"),
            "icons/minimize.svg" => icon!("minimize.svg"),
            "icons/enter.svg" => icon!("enter.svg"),
            "icons/kite.svg" => icon!("kite.svg"),
            _ => None,
        })
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}
