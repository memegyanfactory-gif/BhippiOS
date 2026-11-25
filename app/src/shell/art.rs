//! The app's own artwork, served through GPUI's asset source so SVGs go
//! through its file loader (correct colours, rendered at 2× for sharpness):
//!
//! - `os/brand/bhippi-mark.svg`: the Bhippi mark (the Orchestrator's pill and panel)
//!
//! Everything else goes to [`bhippi_ui::icons::Assets`].

use std::borrow::Cow;

use gpui::{AssetSource, ImageSource, Resource, Result, SharedString};

const MARK_PATH: &str = "os/brand/bhippi-mark.svg";
const MARK: &[u8] = include_bytes!("../../../crates/bhippi-ui/assets/brand/bhippi-mark.svg");

pub fn mark() -> ImageSource {
    ImageSource::Resource(Resource::Embedded(MARK_PATH.into()))
}

/// The app's asset source: the Bhippi mark plus Bhippi's UI icons.
pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path.starts_with("os/") {
            return Ok((path == MARK_PATH).then_some(Cow::Borrowed(MARK)));
        }
        bhippi_ui::icons::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        bhippi_ui::icons::Assets.list(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serves_the_mark_and_passes_the_rest_on() {
        assert!(AppAssets.load(MARK_PATH).unwrap().unwrap().starts_with(b"<svg"));
        assert!(AppAssets.load("os/dock/home.svg").unwrap().is_none());
        assert!(AppAssets.load("icons/plus.svg").unwrap().is_some());
    }
}
