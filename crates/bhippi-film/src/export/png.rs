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
    let rgb = rgb(sheet);
    let mut to = Vec::with_capacity(rgb.len() / 2);
    PngEncoder::new_with_quality(&mut to, CompressionType::Fast, FilterType::Adaptive)
        .write_image(&rgb, w, h, ExtendedColorType::Rgb8)
        .map_err(|e| unpacked(&e.to_string()))?;
    Ok(to)
}

/// Its pixels as other programs take them.
pub fn rgb(sheet: &Sheet) -> Vec<u8> {
    let mut to = vec![0; sheet.bgra.len() / 4 * 3];
    for (to, p) in to.as_chunks_mut::<3>().0.iter_mut().zip(sheet.bgra.as_chunks::<4>().0) {
        *to = [p[2], p[1], p[0]];
    }
    to
}

pub fn unpacked(why: &str) -> CommandError {
    let message = format!("A picture could not be packed: {why}.");
    trouble("not_saved", Path::new("pictures"), message, "")
}

/// `0001.png`: so many digits that they lie in their order everywhere.
pub fn name(n: u32, all: u32, end: &str) -> String {
    let digits = (all.max(1).ilog10() as usize + 1).max(4);
    format!("{:0digits$}.{end}", n + 1)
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
        assert_eq!(name(0, 1_080, "png"), "0001.png");
        assert_eq!(name(12_344, 20_000, "jpg"), "12345.jpg");
    }
}
