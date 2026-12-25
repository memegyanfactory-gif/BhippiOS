//! Photographed skin: what a real face, hand or knee differs in from one
//! even colour. Any tone can be laid over it. Data: MakeHuman's CC0 skins,
//! packed by `tools/library/skins.py`.

use crate::math::smooth;
use image::RgbImage;

use crate::skin::Color;

/// The face with the ears in the body's UV map: left, top, right, bottom.
/// It gets a picture of its own.
pub(crate) const FACE: [f32; 4] = [0.76, 0.33, 1.0, 0.69];

pub(crate) fn on_the_face(uv: [f32; 2]) -> bool {
    uv[0] >= FACE[0] && uv[0] <= FACE[2] && uv[1] >= FACE[1] && uv[1] <= FACE[3]
}

struct Shot {
    mean: Color,
    face: RgbImage,
    body: RgbImage,
}

/// One person's skin, between the two photographed ages next to theirs.
pub(crate) struct Photo {
    shots: Vec<(f32, Shot)>,
}

fn shot(name: &str) -> Result<Shot, String> {
    let data: &[u8] = include_bytes!("../data/skins.bin");
    let bad = || "skins.bin is damaged".to_string();
    let mut at = 12;
    let mut take = |n: usize| {
        at += n;
        data.get(at - n..at).ok_or_else(bad)
    };
    let word = |b: &[u8]| u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    loop {
        let n = usize::from(take(1)?[0]);
        let here = take(n)? == name.as_bytes();
        let mean = take(12)?;
        let mean = std::array::from_fn(|k| f32::from_bits(word(&mean[k * 4..])));
        let n = word(take(4)?) as usize;
        let face = take(n)?;
        let n = word(take(4)?) as usize;
        let body = take(n)?;
        if here {
            let open =
                |b| image::load_from_memory(b).map(|i| i.into_rgb8()).map_err(|e| e.to_string());
            return Ok(Shot { mean, face: open(face)?, body: open(body)? });
        }
    }
}

fn spot(img: &RgbImage, u: f32, v: f32) -> Color {
    let (w, h) = img.dimensions();
    let x = (u * w as f32 - 0.5).clamp(0.0, w as f32 - 1.001);
    let y = (v * h as f32 - 0.5).clamp(0.0, h as f32 - 1.001);
    let (i, j) = (x as u32, y as u32);
    let (fx, fy) = (x.fract(), y.fract());
    let at = |a: u32, b: u32| img.get_pixel((i + a).min(w - 1), (j + b).min(h - 1)).0;
    let (a, b, c, d) = (at(0, 0), at(1, 0), at(0, 1), at(1, 1));
    std::array::from_fn(|k| {
        let [a, b, c, d] = [a[k], b[k], c[k], d[k]].map(f32::from);
        ((a * (1.0 - fx) + b * fx) * (1.0 - fy) + (c * (1.0 - fx) + d * fx) * fy) / 255.0
    })
}

impl Photo {
    /// `features`: how African, Asian and European the face is.
    pub fn of(female: bool, age: f32, features: [f32; 3], tone: Color) -> Result<Self, String> {
        let light = tone[0] * 0.3 + tone[1] * 0.6 + tone[2] * 0.1;
        let kind = match () {
            _ if light < 0.45 => "african",
            _ if features[1] > features[2] => "asian",
            _ => "caucasian",
        };
        let sex = if female { "female" } else { "male" };
        let old = smooth(50.0, 76.0, age);
        let middle = smooth(24.0, 46.0, age) * (1.0 - old);
        let parts = [("young", 1.0 - middle - old), ("middleage", middle), ("old", old)];
        let shots = parts.into_iter().filter(|p| p.1 > 0.02);
        let shots = shots.map(|(a, w)| Ok((w, shot(&format!("{a}_{kind}_{sex}"))?)));
        Ok(Self { shots: shots.collect::<Result<_, String>>()? })
    }

    /// How the skin at a place differs from its even colour: 1 is not at all.
    pub fn at(&self, uv: [f32; 2]) -> Color {
        let mut out = [0.0; 3];
        let mut all = 0.0;
        for (w, s) in &self.shots {
            let c = if on_the_face(uv) {
                let [l, t, r, b] = FACE;
                spot(&s.face, (uv[0] - l) / (r - l), (uv[1] - t) / (b - t))
            } else {
                spot(&s.body, uv[0], uv[1])
            };
            for k in 0..3 {
                out[k] += w * (c[k] / s.mean[k]).clamp(0.35, 1.8);
            }
            all += w;
        }
        out.map(|v| v / all.max(1e-6))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_skin_is_there_and_varies() {
        for female in [true, false] {
            for age in [20.0, 38.0, 60.0, 90.0] {
                for (features, tone) in
                    [([1.0, 1.0, 1.0], [0.8; 3]), ([0.0, 1.0, 0.0], [0.7; 3]), ([1.0; 3], [0.2; 3])]
                {
                    let photo = Photo::of(female, age, features, tone).unwrap();
                    // The forehead is near the even colour, the lips are not.
                    let brow = photo.at([0.825, 0.514]);
                    assert!(brow.iter().all(|v| (0.6..1.5).contains(v)), "{brow:?}");
                    let row: Vec<f32> =
                        (0..200).map(|i| photo.at([0.78 + i as f32 * 0.001, 0.5])[1]).collect();
                    let most = row.iter().fold(0.0f32, |a, b| a.max(*b));
                    let least = row.iter().fold(9.0f32, |a, b| a.min(*b));
                    assert!(most - least > 0.15, "{least} to {most}");
                }
            }
        }
    }
}
