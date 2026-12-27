//! Every picture as a file of its own, for other programs.

use std::path::Path;

use bhippi_geom::CommandError;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ExtendedColorType, ImageEncoder};

use crate::draw::Sheet;
use crate::reader::trouble;

/// Quickly rather than small: there are thousands of them.
pub fn packed(sheet: &Sheet) -> Result<Vec<u8>, CommandError> {
    let [w, h] = sheet.size;
    let rgb: Vec<u8> =
        sheet.bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
    let mut to = Vec::with_capacity(rgb.len() / 2);
    PngEncoder::new_with_quality(&mut to, CompressionType::Fast, FilterType::Adaptive)
        .write_image(&rgb, w, h, ExtendedColorType::Rgb8)
        .map_err(|e| {
            let message = format!("A picture could not be packed: {e}.");
            trouble("not_saved", Path::new("PNG"), message, "")
        })?;
    Ok(to)
}

/// `0001.png`: so many digits that they lie in their order everywhere.
pub fn name(n: u32, all: u32) -> String {
    let digits = (all.max(1).ilog10() as usize + 1).max(4);
    format!("{:0digits$}.png", n + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_comes_back_from_its_file() {
        let mut s = Sheet::raw([6, 5], false);
        (0..)
            .zip(s.bgra.iter_mut())
            .for_each(|(i, b): (usize, _)| *b = if i % 4 == 3 { 255 } else { i as u8 });
        let back = image::load_from_memory(&packed(&s).unwrap()).unwrap().to_rgb8();
        assert_eq!(back.dimensions(), (6, 5));
        assert_eq!(back.get_pixel(1, 1).0, [30, 29, 28]);
        assert_eq!((name(0, 1_080), name(12_344, 20_000)), ("0001.png".into(), "12345.png".into()));
    }
}
