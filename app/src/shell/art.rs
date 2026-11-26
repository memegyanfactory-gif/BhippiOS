//! The app's own artwork, served through GPUI's asset source. All of it is
//! rendered in 3D (Blender, `tools/icon/bhippi_icon.py`) and scaled by
//! `cargo xtask icon` to 2× the size it is shown at, so it stays sharp:
//!
//! - `os/brand/app-icon-64.png`, `app-icon-128.png`: the app icon (the
//!   64 px one is served for anything that asks for it; Settings › About
//!   shows the 128 px one)
//! - `os/brand/mark-3d-48.png`: the Bhippi mark without its tile (the
//!   sidebar's logo row and rail, the Orchestrator's pill and panel);
//!   `mark-3d-light-48.png` is the same for the light theme (a dark letter)
//! - `os/brand/mark-3d-128.png`, `mark-3d-light-128.png`: the mark on the
//!   first-run welcome screen
//! - `os/brand/empty-*.png`: empty-state art (no projects, no chat open,
//!   nothing in Mission Control)
//!
//! The flat `bhippi-mark.svg` stays in `assets/brand/` for anywhere a
//! single-colour glyph is needed. Everything else goes to
//! [`bhippi_ui::icons::Assets`].

use std::borrow::Cow;

use gpui::{AssetSource, ImageSource, Resource, Result, SharedString};

macro_rules! brand {
    ($name:literal) => {
        (
            concat!("os/brand/", $name),
            include_bytes!(concat!("../../../crates/bhippi-ui/assets/brand/app/", $name))
                as &[u8],
        )
    };
}

const APP_ICON: (&str, &[u8]) = brand!("app-icon-64.png");
const APP_ICON_LARGE: (&str, &[u8]) = brand!("app-icon-128.png");
const MARK: (&str, &[u8]) = brand!("mark-3d-48.png");
const MARK_LIGHT: (&str, &[u8]) = brand!("mark-3d-light-48.png");
const MARK_LARGE: (&str, &[u8]) = brand!("mark-3d-128.png");
const MARK_LARGE_LIGHT: (&str, &[u8]) = brand!("mark-3d-light-128.png");
const EMPTY_FOLDER: (&str, &[u8]) = brand!("empty-folder-96.png");
const EMPTY_CHAT: (&str, &[u8]) = brand!("empty-chat-192.png");
const EMPTY_GRID: (&str, &[u8]) = brand!("empty-grid-128.png");

const ALL: [(&str, &[u8]); 9] = [
    APP_ICON,
    APP_ICON_LARGE,
    MARK,
    MARK_LIGHT,
    MARK_LARGE,
    MARK_LARGE_LIGHT,
    EMPTY_FOLDER,
    EMPTY_CHAT,
    EMPTY_GRID,
];

fn source((path, _): (&'static str, &[u8])) -> ImageSource {
    ImageSource::Resource(Resource::Embedded(path.into()))
}

/// The app icon for spots up to 64 px.
pub fn app_icon_large() -> ImageSource {
    source(APP_ICON_LARGE)
}

/// The Bhippi mark (Branch B, no tile), up to 24 px, light: for the
/// Orchestrator's pill, which is dark in both themes.
pub fn mark() -> ImageSource {
    source(MARK)
}

/// The mark up to 24 px in `theme`'s version (a dark letter on light).
pub fn mark_for(theme: &bhippi_ui::theme::Theme) -> ImageSource {
    source(if theme.is_dark() { MARK } else { MARK_LIGHT })
}

/// The mark up to 64 px (the welcome screen), in `theme`'s version.
pub fn mark_large_for(theme: &bhippi_ui::theme::Theme) -> ImageSource {
    source(if theme.is_dark() { MARK_LARGE } else { MARK_LARGE_LIGHT })
}

/// "No projects yet": an open folder (48 px).
pub fn empty_folder() -> ImageSource {
    source(EMPTY_FOLDER)
}

/// No chat open: a speech bubble (96 px).
pub fn empty_chat() -> ImageSource {
    source(EMPTY_CHAT)
}

/// Mission Control with nothing in it: four tiles at rest (64 px).
pub fn empty_grid() -> ImageSource {
    source(EMPTY_GRID)
}

/// The app's asset source: Bhippi's artwork plus its UI icons.
pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path.starts_with("os/") {
            return Ok(ALL
                .iter()
                .find(|(p, _)| *p == path)
                .map(|(_, bytes)| Cow::Borrowed(*bytes)));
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
    fn serves_the_artwork_and_passes_the_rest_on() {
        for (path, _) in ALL {
            let bytes = AppAssets.load(path).unwrap().unwrap();
            assert_eq!(&bytes[1..4], b"PNG", "{path}");
        }
        assert!(AppAssets.load("os/dock/home.svg").unwrap().is_none());
        assert!(AppAssets.load("icons/plus.svg").unwrap().is_some());
    }
}
