//! `cargo xtask icon`: builds the app's `.ico` and the in-app brand images
//! from the checked-in 3D renders in `crates/bhippi-ui/assets/brand/render/`
//! (made in Blender by `tools/icon/bhippi_icon.py`).
//!
//! - `bhippi.ico`: 16, 24, 32, 48, 64 and 256 px, PNG-compressed (Windows
//!   Vista and later read them at every size). 16 and 24 come from the
//!   simplified small render (a bigger planet, a thicker ring, no moon), the
//!   rest from the full render. The `.ico` is checked in; the app and the
//!   installer embed it as their exe icon (`build.rs`), and GPUI uses that
//!   resource for the window and taskbar.
//! - `app/*.png`: the icon, the 3D mark and the empty-state art at the sizes
//!   the app shows them (2× for sharpness), so GPUI never has to shrink a
//!   large image on screen.

use std::path::{Path, PathBuf};

use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat};

/// The sizes in the icon, smallest first.
pub const SIZES: [u32; 6] = [16, 24, 32, 48, 64, 256];

/// Sizes at or below this use the simplified small render.
const SMALL_MAX: u32 = 24;

/// In-app images: `(output name, source render, side in pixels)`.
pub const APP_IMAGES: [(&str, &str, u32); 9] = [
    // The sidebar's app menu button (26 px).
    ("app-icon-64.png", "bhippi-icon.png", 64),
    // Settings › About (64 px).
    ("app-icon-128.png", "bhippi-icon.png", 128),
    // The Orchestrator pill and header (16 px).
    ("mark-3d-48.png", "bhippi-mark-3d.png", 48),
    // The same in the light theme: a dark letter, the green ring deepened
    // (made from the 3D render by recolouring, not a new render).
    ("mark-3d-light-48.png", "bhippi-mark-3d-light.png", 48),
    // The first-run welcome screen (64 px), dark and light.
    ("mark-3d-128.png", "bhippi-mark-3d.png", 128),
    ("mark-3d-light-128.png", "bhippi-mark-3d-light.png", 128),
    // The sidebar's "No projects yet" card (48 px).
    ("empty-folder-96.png", "empty-folder.png", 96),
    // The welcome screen when no chat is open (96 px).
    ("empty-chat-192.png", "empty-chat.png", 192),
    // Mission Control with no chats (64 px).
    ("empty-grid-128.png", "empty-grid.png", 128),
];

fn brand(root: &Path) -> PathBuf {
    root.join("crates/bhippi-ui/assets/brand")
}

pub fn render_path(root: &Path, name: &str) -> PathBuf {
    brand(root).join("render").join(name)
}

pub fn ico_path(root: &Path) -> PathBuf {
    brand(root).join("bhippi.ico")
}

pub fn app_image_path(root: &Path, name: &str) -> PathBuf {
    brand(root).join("app").join(name)
}

fn open(path: &Path) -> Result<DynamicImage, String> {
    image::open(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// The render scaled to `size` square, as PNG bytes.
pub fn scaled_png(source: &DynamicImage, size: u32) -> Result<Vec<u8>, String> {
    let scaled = source.resize_exact(size, size, FilterType::Lanczos3).into_rgba8();
    let mut out = std::io::Cursor::new(Vec::new());
    scaled.write_to(&mut out, ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// An `.ico` file holding PNG images, each `(size, png bytes)`.
pub fn ico_bytes(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let count = images.len() as u16;
    let mut out = Vec::new();
    // ICONDIR: reserved, type 1 (icon), count.
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    let mut offset = 6 + 16 * u32::from(count);
    for (size, png) in images {
        // 256 is written as 0.
        let side = if *size >= 256 { 0u8 } else { *size as u8 };
        out.push(side);
        out.push(side);
        out.push(0); // no palette
        out.push(0); // reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // colour planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&(png.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += png.len() as u32;
    }
    for (_, png) in images {
        out.extend_from_slice(png);
    }
    out
}

/// The `.ico`'s images, each from the render that suits its size.
pub fn ico_images(root: &Path) -> Result<Vec<(u32, Vec<u8>)>, String> {
    let full = open(&render_path(root, "bhippi-icon.png"))?;
    let small = open(&render_path(root, "bhippi-icon-small.png"))?;
    SIZES
        .iter()
        .map(|&size| {
            let source = if size <= SMALL_MAX { &small } else { &full };
            scaled_png(source, size).map(|png| (size, png))
        })
        .collect()
}

/// Writes the `.ico` and the in-app images.
pub fn make(root: &Path) -> Result<PathBuf, String> {
    let path = ico_path(root);
    std::fs::write(&path, ico_bytes(&ico_images(root)?)).map_err(|e| e.to_string())?;
    let dir = brand(root).join("app");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    for (name, source, size) in APP_IMAGES {
        let png = scaled_png(&open(&render_path(root, source))?, size)?;
        std::fs::write(app_image_path(root, name), png).map_err(|e| e.to_string())?;
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u16_at(bytes: &[u8], at: usize) -> u16 {
        u16::from_le_bytes([bytes[at], bytes[at + 1]])
    }

    fn u32_at(bytes: &[u8], at: usize) -> u32 {
        u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
    }

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
    }

    fn png_width(png: &[u8]) -> u32 {
        // Width from the IHDR chunk.
        u32::from_be_bytes([png[16], png[17], png[18], png[19]])
    }

    #[test]
    fn ico_layout() {
        let ico = ico_bytes(&[(16, vec![1, 2, 3]), (256, vec![4, 5])]);
        assert_eq!(u16_at(&ico, 2), 1);
        assert_eq!(u16_at(&ico, 4), 2);
        assert_eq!(ico[6], 16);
        assert_eq!(ico[22], 0, "256 is stored as 0");
        assert_eq!(u32_at(&ico, 6 + 8), 3);
        assert_eq!(u32_at(&ico, 6 + 12), 38);
        assert_eq!(u32_at(&ico, 22 + 12), 41);
        assert_eq!(&ico[38..], &[1, 2, 3, 4, 5]);
    }

    #[test]
    fn the_renders_scale_to_every_size() {
        for (size, png) in ico_images(&root()).unwrap() {
            assert_eq!(&png[1..4], b"PNG");
            assert_eq!(png_width(&png), size);
        }
    }

    #[test]
    fn the_renders_are_square_with_a_transparent_corner() {
        for name in [
            "bhippi-icon.png",
            "bhippi-icon-small.png",
            "bhippi-mark-3d.png",
            "bhippi-mark-3d-light.png",
        ] {
            let image = open(&render_path(&root(), name)).unwrap().into_rgba8();
            assert_eq!(image.width(), image.height(), "{name}");
            assert_eq!(image.get_pixel(0, 0)[3], 0, "{name}: the background is transparent");
        }
    }

    #[test]
    fn the_checked_in_icon_has_every_size() {
        let ico = std::fs::read(ico_path(&root())).expect("run `cargo xtask icon`");
        assert_eq!(u16_at(&ico, 4) as usize, SIZES.len());
        for (ix, size) in SIZES.iter().enumerate() {
            let stored = u32::from(ico[6 + 16 * ix]);
            assert_eq!(if stored == 0 { 256 } else { stored }, *size);
        }
    }

    #[test]
    fn the_checked_in_app_images_have_their_sizes() {
        for (name, _, size) in APP_IMAGES {
            let png = std::fs::read(app_image_path(&root(), name)).expect("run `cargo xtask icon`");
            assert_eq!(png_width(&png), size, "{name}");
        }
    }
}
