//! The OS layer's artwork, served through GPUI's asset source so SVGs go
//! through its file loader (correct colours, rendered at 2× for sharpness):
//!
//! - `os/dock/<name>.svg`: the dock icons from `crates/bhippi-ui/assets/dock`
//! - `os/brand/bhippi-mark.svg`: the Bhippi mark
//! - `os/folder-<rrggbb>.svg`: a project folder tile in that colour
//! - `os/tile.svg`: the light tile a project's own icon sits on
//! - `os/dock/apps.svg`: the launcher's tile
//!
//! Everything else goes to [`bhippi_ui::icons::Assets`].

use std::borrow::Cow;

use gpui::{AssetSource, ImageSource, Resource, Result, SharedString};

use super::dock::{folder_tile_svg, launcher_tile_svg, plain_tile_svg};

const DOCK: [(&str, &[u8]); 7] = [
    ("home", include_bytes!("../../../crates/bhippi-ui/assets/dock/home.svg")),
    ("mission", include_bytes!("../../../crates/bhippi-ui/assets/dock/mission.svg")),
    ("chats", include_bytes!("../../../crates/bhippi-ui/assets/dock/chats.svg")),
    ("projects", include_bytes!("../../../crates/bhippi-ui/assets/dock/projects.svg")),
    ("terminal", include_bytes!("../../../crates/bhippi-ui/assets/dock/terminal.svg")),
    ("browser", include_bytes!("../../../crates/bhippi-ui/assets/dock/browser.svg")),
    ("settings", include_bytes!("../../../crates/bhippi-ui/assets/dock/settings.svg")),
];
const MARK: &[u8] = include_bytes!("../../../crates/bhippi-ui/assets/brand/bhippi-mark.svg");

/// An image from this asset source.
pub fn image(path: impl Into<SharedString>) -> ImageSource {
    ImageSource::Resource(Resource::Embedded(path.into()))
}

pub fn mark() -> ImageSource {
    image("os/brand/bhippi-mark.svg")
}

pub fn dock_icon(name: &str) -> ImageSource {
    image(format!("os/dock/{name}.svg"))
}

pub fn folder_tile(colour: u32) -> ImageSource {
    image(format!("os/folder-{colour:06x}.svg"))
}

pub fn plain_tile() -> ImageSource {
    image("os/tile.svg")
}

fn load_os(path: &str) -> Option<Cow<'static, [u8]>> {
    let name = path.strip_prefix("os/")?;
    if name == "brand/bhippi-mark.svg" {
        return Some(Cow::Borrowed(MARK));
    }
    if name == "dock/apps.svg" {
        return Some(Cow::Owned(launcher_tile_svg().into_bytes()));
    }
    if name == "tile.svg" {
        return Some(Cow::Owned(plain_tile_svg().into_bytes()));
    }
    if let Some(icon) = name.strip_prefix("dock/").and_then(|n| n.strip_suffix(".svg")) {
        return DOCK.iter().find(|(n, _)| *n == icon).map(|(_, bytes)| Cow::Borrowed(*bytes));
    }
    let hex = name.strip_prefix("folder-")?.strip_suffix(".svg")?;
    let colour = u32::from_str_radix(hex, 16).ok().filter(|_| hex.len() == 6)?;
    Some(Cow::Owned(folder_tile_svg(colour).into_bytes()))
}

/// The app's asset source: the OS artwork plus Bhippi's UI icons.
pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path.starts_with("os/") {
            return Ok(load_os(path));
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
    fn serves_the_os_art_and_passes_the_rest_on() {
        for (name, _) in DOCK {
            let bytes = AppAssets.load(&format!("os/dock/{name}.svg")).unwrap().unwrap();
            assert!(bytes.starts_with(b"<svg"), "{name}");
        }
        assert!(AppAssets.load("os/brand/bhippi-mark.svg").unwrap().is_some());
        assert!(AppAssets.load("os/tile.svg").unwrap().is_some());
        assert!(AppAssets.load("os/dock/apps.svg").unwrap().unwrap().starts_with(b"<svg"));
        assert!(AppAssets.load("os/folder-4f8ff0.svg").unwrap().is_some());
        assert!(AppAssets.load("os/folder-zz.svg").unwrap().is_none());
        assert!(AppAssets.load("os/dock/nope.svg").unwrap().is_none());
        assert!(AppAssets.load("icons/plus.svg").unwrap().is_some());
    }
}
