//! `cargo xtask icon`: renders the Bhippi mark (SVG) at the sizes Windows
//! uses and writes them as one `.ico` (PNG-compressed images, which Windows
//! Vista and later read at every size). The `.ico` is checked in; the app
//! and the installer embed it as their exe icon (`build.rs`), and GPUI uses
//! that resource for the window and taskbar.

use std::path::{Path, PathBuf};

use resvg::{tiny_skia, usvg};

/// The sizes in the icon, smallest first.
pub const SIZES: [u32; 6] = [16, 24, 32, 48, 64, 256];

pub fn svg_path(root: &Path) -> PathBuf {
    root.join("crates/bhippi-ui/assets/brand/bhippi-mark.svg")
}

pub fn ico_path(root: &Path) -> PathBuf {
    root.join("crates/bhippi-ui/assets/brand/bhippi.ico")
}

/// Renders the SVG square at `size` pixels and encodes it as PNG.
pub fn render_png(svg: &[u8], size: u32) -> Result<Vec<u8>, String> {
    let tree = usvg::Tree::from_data(svg, &usvg::Options::default()).map_err(|e| e.to_string())?;
    let mut pixmap = tiny_skia::Pixmap::new(size, size).ok_or("bad size")?;
    let view = tree.size();
    let scale = size as f32 / view.width().max(view.height());
    let transform = tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    pixmap.encode_png().map_err(|e| e.to_string())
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

/// Renders every size and writes the `.ico`.
pub fn make(root: &Path) -> Result<PathBuf, String> {
    let svg =
        std::fs::read(svg_path(root)).map_err(|e| format!("{}: {e}", svg_path(root).display()))?;
    let images = SIZES
        .iter()
        .map(|size| render_png(&svg, *size).map(|png| (*size, png)))
        .collect::<Result<Vec<_>, _>>()?;
    let path = ico_path(root);
    std::fs::write(&path, ico_bytes(&images)).map_err(|e| e.to_string())?;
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
    fn the_mark_renders_at_every_size() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
        let svg = std::fs::read(svg_path(&root)).unwrap();
        for size in SIZES {
            let png = render_png(&svg, size).unwrap();
            assert_eq!(&png[1..4], b"PNG");
            // Width and height from the IHDR chunk.
            let width = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
            assert_eq!(width, size);
        }
    }

    #[test]
    fn the_checked_in_icon_has_every_size() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
        let ico = std::fs::read(ico_path(&root)).expect("run `cargo xtask icon`");
        assert_eq!(u16_at(&ico, 4) as usize, SIZES.len());
        for (ix, size) in SIZES.iter().enumerate() {
            let stored = u32::from(ico[6 + 16 * ix]);
            assert_eq!(if stored == 0 { 256 } else { stored }, *size);
        }
    }
}
