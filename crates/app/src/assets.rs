use std::borrow::Cow;

use gpui::{AssetSource, SharedString};

include!(concat!(env!("OUT_DIR"), "/icons.rs"));

pub const LOGO: &str = include_str!("../../../assets/icon.svg");

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if path == "logo.svg" {
            return Ok(Some(Cow::Borrowed(LOGO.as_bytes())));
        }
        Ok(ICONS
            .iter()
            .find(|(n, _)| *n == path)
            .map(|(_, d)| Cow::Borrowed(*d)))
    }

    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(ICONS.iter().map(|(n, _)| (*n).into()).collect())
    }
}
