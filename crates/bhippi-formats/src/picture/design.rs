//! Design files: SVG rendered with `resvg` (at the size it is shown, so it
//! stays sharp), and Photoshop's PSD with the `psd` crate (the flattened
//! composite, and each layer on its own).

use super::{Info, PictureError, Surface, damaged, unsupported};

fn svg_tree(b: &[u8]) -> Result<resvg::usvg::Tree, PictureError> {
    let mut options = resvg::usvg::Options::default();
    // Text needs fonts: the system's.
    options.fontdb_mut().load_system_fonts();
    resvg::usvg::Tree::from_data(b, &options)
        .map_err(|e| damaged(format!("the SVG is not valid ({e})")))
}

pub(super) fn svg_info(b: &[u8]) -> Result<Info, PictureError> {
    // The size alone needs no fonts.
    let tree = resvg::usvg::Tree::from_data(b, &resvg::usvg::Options::default())
        .map_err(|e| damaged(format!("the SVG is not valid ({e})")))?;
    let size = tree.size();
    let mut info = Info::still("SVG", size.width().ceil() as u32, size.height().ceil() as u32);
    info.codec = Some("Vector".into());
    info.bit_depth = "Vector (drawn at the size shown)".into();
    info.has_alpha = true;
    Ok(info)
}

pub(super) fn svg_decode(b: &[u8], max_side: u32) -> Result<Surface, PictureError> {
    let tree = svg_tree(b)?;
    let size = tree.size();
    let (w, h) = (size.width().max(1.0), size.height().max(1.0));
    // Drawn as big as it is shown (at least its own size), at most 8192.
    let target = max_side.clamp(1, 8192) as f32;
    let scale = (target / w.max(h)).max(1.0).min(8192.0 / w.max(h));
    let pw = ((w * scale).round() as u32).max(1);
    let ph = ((h * scale).round() as u32).max(1);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(pw, ph)
        .ok_or_else(|| damaged("the SVG's size is not valid"))?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    // tiny-skia keeps premultiplied alpha; ours is straight.
    let mut rgba = pixmap.take();
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = px[3];
        if a != 0 && a != 255 {
            for c in &mut px[..3] {
                *c = ((u16::from(*c) * 255 + u16::from(a) / 2) / u16::from(a)).min(255) as u8;
            }
        }
    }
    Ok(Surface::rgba8(pw, ph, rgba))
}

fn psd_open(b: &[u8]) -> Result<psd::Psd, PictureError> {
    psd::Psd::from_bytes(b).map_err(|e| {
        let text = e.to_string();
        if text.contains("not supported") || text.contains("unsupported") {
            unsupported(format!("this PSD ({text})"))
        } else {
            damaged(text)
        }
    })
}

pub(super) fn psd_info(b: &[u8]) -> Result<Info, PictureError> {
    let psd = psd_open(b)?;
    let mut info = Info::still("Photoshop (PSD)", psd.width(), psd.height());
    info.bit_depth = format!("{}-bit", psd.depth() as u8);
    info.colour_space = match psd.color_mode() {
        psd::ColorMode::Rgb => "RGB".into(),
        psd::ColorMode::Cmyk => "CMYK (shown as sRGB)".into(),
        psd::ColorMode::Grayscale => "Grey".into(),
        other => format!("{other:?}"),
    };
    info.has_alpha = true;
    info.part_label = "Layer".into();
    let layers = psd.layers();
    if !layers.is_empty() {
        info.parts = std::iter::once("Composite (all layers)".to_string())
            .chain(layers.iter().map(|l| {
                let name = if l.name().is_empty() { "Unnamed layer" } else { l.name() };
                if l.visible() { name.to_string() } else { format!("{name} (hidden)") }
            }))
            .collect();
    }
    info.notes.push(format!("{} layers", layers.len()));
    Ok(info)
}

pub(super) fn psd_decode(b: &[u8], part: u32) -> Result<Surface, PictureError> {
    let psd = psd_open(b)?;
    let (w, h) = (psd.width(), psd.height());
    let rgba = match part {
        0 => psd.rgba(),
        n => psd
            .layers()
            .get(n as usize - 1)
            .ok_or_else(|| damaged("that layer is not in the file"))?
            .rgba(),
    };
    if rgba.len() < (w * h * 4) as usize {
        return Err(damaged("the PSD pixels are cut short"));
    }
    Ok(Surface::rgba8(w, h, rgba))
}
