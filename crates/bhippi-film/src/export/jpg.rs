//! Every picture as a JPEG of its own: small, for websites and albums.

use bhippi_geom::CommandError;
use image::ExtendedColorType;
use image::codecs::jpeg::JpegEncoder;

use super::Quality;
use super::png;
use crate::draw::Sheet;

/// How good they are, of 100.
pub fn good(quality: Quality) -> u8 {
    match quality {
        Quality::Small => 75,
        Quality::Good => 90,
        _ => 97,
    }
}

pub fn packed(sheet: &Sheet, good: u8) -> Result<Vec<u8>, CommandError> {
    let [w, h] = sheet.size;
    let rgb = png::rgb(sheet);
    let mut to = Vec::with_capacity(rgb.len() / 6);
    JpegEncoder::new_with_quality(&mut to, good)
        .encode(&rgb, w, h, ExtendedColorType::Rgb8)
        .map_err(|e| png::unpacked(&e.to_string()))?;
    Ok(to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_better_one_is_larger_and_closer() {
        let mut s = Sheet::raw([64, 48], false);
        for (i, p) in s.bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (i % 64, i / 64);
            *p = [(x * 4) as u8, (y * 5) as u8, ((x * y) % 256) as u8, 255];
        }
        let of = |q| {
            let file = packed(&s, good(q)).unwrap();
            let back = image::load_from_memory(&file).unwrap().to_rgb8();
            assert_eq!(back.dimensions(), (64, 48));
            let far: u64 = back
                .pixels()
                .zip(s.bgra.as_chunks::<4>().0)
                .map(|(a, b)| (0..3).map(|i| u64::from(a.0[i].abs_diff(b[2 - i]))).sum::<u64>())
                .sum();
            (file.len(), far)
        };
        let all = [Quality::Small, Quality::Good, Quality::Best].map(of);
        assert!(all[0].0 < all[1].0 && all[1].0 < all[2].0, "{all:?}");
        assert!(all[0].1 > all[1].1 && all[1].1 > all[2].1, "{all:?}");
    }
}
