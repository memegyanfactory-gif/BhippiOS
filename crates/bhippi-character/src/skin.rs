//! The pictures a character wears: skin, eyes, hair, teeth and cloth, all
//! painted here from its settings.

use bhippi_formats::glb::GlbMaps;
use image::{Rgb, RgbImage, Rgba, RgbaImage};

use crate::data::Quad;
use crate::math::*;
use crate::surface::triangles;

/// Display (sRGB) colours, 0 to 1.
pub(crate) type Color = V3;

pub(crate) fn times(a: Color, b: Color) -> Color {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
}

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// One spot of a picture.
#[derive(Clone, Copy)]
pub(crate) struct Paint {
    pub color: Color,
    pub rough: f32,
    /// In metres: what the normal map is made from.
    pub height: f32,
    /// How much light reaches it, 0 to 1.
    pub open: f32,
}

/// Turns painted spots into a material's maps. `texel` is how wide one is in
/// metres; `wrap`: the picture repeats.
pub(crate) fn maps(
    side: [u32; 2],
    spots: &[Paint],
    texel: f32,
    wrap: bool,
) -> Result<GlbMaps, String> {
    cut_maps(side, spots, texel, wrap, None)
}

/// The same, with how solid each spot is: the rest is cut away.
pub(crate) fn cut_maps(
    side: [u32; 2],
    spots: &[Paint],
    texel: f32,
    wrap: bool,
    solid: Option<&[f32]>,
) -> Result<GlbMaps, String> {
    let [w, h] = side;
    let at = |x: i64, y: i64| {
        let fit = |v: i64, n: u32| {
            let n = i64::from(n);
            (if wrap { v.rem_euclid(n) } else { v.clamp(0, n - 1) }) as usize
        };
        &spots[fit(y, h) * w as usize + fit(x, w)]
    };
    let png = |img: image::DynamicImage| -> Result<Vec<u8>, String> {
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).map_err(|e| e.to_string())?;
        Ok(out.into_inner())
    };
    let color = RgbaImage::from_fn(w, h, |x, y| {
        let c = at(i64::from(x), i64::from(y)).color.map(byte);
        let there = solid.map_or(255, |s| byte(s[(y * w + x) as usize]));
        Rgba([c[0], c[1], c[2], there])
    });
    let orm = RgbImage::from_fn(w, h, |x, y| {
        let p = at(i64::from(x), i64::from(y));
        Rgb([byte(p.open), byte(p.rough), 0])
    });
    let normal = RgbImage::from_fn(w, h, |x, y| {
        let (x, y) = (i64::from(x), i64::from(y));
        let slope = |a: &Paint, b: &Paint| (a.height - b.height) / (2.0 * texel);
        // Green is up, the picture's rows run down.
        let n = unit([slope(at(x - 1, y), at(x + 1, y)), slope(at(x, y + 1), at(x, y - 1)), 1.0]);
        Rgb(n.map(|v| byte(v * 0.5 + 0.5)))
    });
    Ok(GlbMaps {
        base_color: png(color.into())?,
        orm: png(orm.into())?,
        normal: png(normal.into())?,
        emissive: None,
        transparent: false,
    })
}

/// Paints a mesh by its UVs: `paint` is told the corner values mixed for
/// each spot and its place in the map. The picture shows `frame` of the map
/// (left, top, right, bottom). Borders are spread outwards so that seams do not show.
pub(crate) fn by_uv<const N: usize>(
    side: u32,
    uvs: &[[f32; 2]],
    quads: &[Quad],
    values: &[[f32; N]],
    frame: [f32; 4],
    paint: impl Fn(&[f32; N], [f32; 2]) -> Paint + Sync,
) -> Vec<Paint> {
    let bands = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 4));
    let tall = (side as usize).div_ceil(bands);
    let wide = side as usize;
    let mut spots: Vec<Option<Paint>> = vec![None; wide * wide];
    std::thread::scope(|s| {
        for (band, rows) in spots.chunks_mut(tall * wide).enumerate() {
            let paint = &paint;
            s.spawn(move || {
                let first = band * tall;
                let last = first + rows.len() / wide;
                for t in triangles(quads) {
                    let [a, b, c] = t.map(|(_, uv)| {
                        let [u, v] = uvs[usize::from(uv)];
                        let [l, t, r, b] = frame;
                        [(u - l) / (r - l) * side as f32, (v - t) / (b - t) * side as f32]
                    });
                    let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
                    if area.abs() < 1e-9 {
                        continue;
                    }
                    let span = |k: usize| {
                        let lo = a[k].min(b[k]).min(c[k]).floor().max(0.0) as usize;
                        (lo, (a[k].max(b[k]).max(c[k]).ceil() as usize + 1).min(wide))
                    };
                    let ((x0, x1), (y0, y1)) = (span(0), span(1));
                    for y in y0.max(first)..y1.min(last) {
                        for x in x0..x1 {
                            let (px, py) = (x as f32 + 0.5 - a[0], y as f32 + 0.5 - a[1]);
                            let v = (px * (c[1] - a[1]) - (c[0] - a[0]) * py) / area;
                            let w = ((b[0] - a[0]) * py - px * (b[1] - a[1])) / area;
                            let u = 1.0 - v - w;
                            if u.min(v).min(w) < -0.02 {
                                continue;
                            }
                            let [p, q, r] = t.map(|(p, _)| &values[usize::from(p)]);
                            let mixed = std::array::from_fn(|k| p[k] * u + q[k] * v + r[k] * w);
                            let [l, t, r, b] = frame;
                            let uv = [
                                l + (x as f32 + 0.5) / side as f32 * (r - l),
                                t + (y as f32 + 0.5) / side as f32 * (b - t),
                            ];
                            rows[(y - first) * wide + x] = Some(paint(&mixed, uv));
                        }
                    }
                }
            });
        }
    });
    for _ in 0..(side / 128).max(4) {
        let old = spots.clone();
        for y in 0..wide {
            for x in 0..wide {
                if old[y * wide + x].is_some() {
                    continue;
                }
                let near = [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)];
                spots[y * wide + x] = near
                    .iter()
                    .filter(|(x, y)| *x < wide && *y < wide)
                    .find_map(|(x, y)| old[y * wide + x]);
            }
        }
    }
    let empty = Paint { color: [0.5; 3], rough: 0.6, height: 0.0, open: 1.0 };
    spots.into_iter().map(|s| s.unwrap_or(empty)).collect()
}

/// What a person's skin is painted from.
pub(crate) struct Skin {
    pub tone: Color,
    pub lips: Color,
    pub hair: Color,
    /// How strongly the scalp, the jaw and the brows are tinted by hair.
    pub scalp: f32,
    pub jaw: f32,
    pub brows: f32,
    pub freckles: f32,
    pub age: f32,
    pub creases: Creases,
    pub photo: crate::photo::Photo,
}

/// How strongly the face is folded by its expression, each 0 to 1.
#[derive(Clone, Copy, Default)]
pub(crate) struct Creases {
    pub smile: f32,
    pub raised: f32,
    /// Brows pulled together.
    pub drawn: f32,
    pub squint: f32,
}

/// Corner values of [`Skin::paint`]: the place on the data's body (dm), then
/// soft masks in the order below.
pub(crate) type Corner = [f32; 11];
pub(crate) const NOSE: usize = 3;
pub(crate) const EARS: usize = 4;
pub(crate) const CHEEKS: usize = 5;
pub(crate) const HANDS: usize = 6;
/// How deep in a fold, 0 to 1.
pub(crate) const FOLD: usize = 7;
/// Palms and soles.
pub(crate) const PALM: usize = 8;
/// Inside the mouth.
pub(crate) const MOUTH: usize = 9;
/// How much light gets there, 0 to 1.
pub(crate) const OPEN: usize = 10;

/// Thin lines where `v` passes a whole number, 0 to 1.
fn lines(v: f32) -> f32 {
    let far = (v - v.round()).abs();
    smooth(0.16, 0.0, far)
}

impl Skin {
    pub fn paint(&self, v: &Corner, uv: [f32; 2]) -> Paint {
        let p = [v[0], v[1], v[2]];
        let x = p[0].abs();
        let face = smooth(6.0, 6.4, p[1]) * smooth(0.5, 0.9, p[2]);
        let old = smooth(24.0, 85.0, self.age);
        let palm = v[PALM];
        let dark = 1.0 - (self.tone[0] * 0.3 + self.tone[1] * 0.6 + self.tone[2] * 0.1);

        // Blood, tan and depth each vary on their own.
        let red = rough(mul(p, 6.0)) - 0.5;
        let tan = rough(add(mul(p, 3.1), [31.0; 3])) - 0.5;
        let fine = rough(add(mul(p, 27.0), [11.0; 3])) - 0.5;
        let speck = noise(mul(p, 120.0)) - 0.5;
        let mut c = mul(self.tone, 1.0 + tan * 0.07 + fine * 0.07 + speck * 0.05);
        c = times(c, [1.0 + red * 0.03, 1.0 - red * 0.07, 1.0 - red * 0.06 - tan * 0.06]);

        // Blood shows where the skin is thin; less so in dark skin.
        let warm = times(self.tone, lerp([1.02, 0.74, 0.7], [1.03, 0.88, 0.85], dark));
        let eye = [x - 0.31, (p[1] - 7.285) * 1.2, (p[2] - 1.3) * 0.7];
        let lid = smooth(0.27, 0.15, len(eye)) * smooth(0.9, 1.05, p[2]);
        let under = {
            let d = [(x - 0.3) / 0.17, (p[1] - 7.13) / 0.06];
            smooth(1.2, 0.2, (d[0] * d[0] + d[1] * d[1]).sqrt()) * face
        };
        let blood = (v[NOSE] * 0.38 + v[EARS] * 0.42 + v[CHEEKS] * 0.42 + v[HANDS] * 0.18)
            * 0.45
            * (0.8 + red * 1.6 + fine * 0.7)
            + lid * 0.26;
        c = lerp(c, warm, blood.clamp(0.0, 0.7));
        c = lerp(c, times(self.tone, [0.86, 0.76, 0.82]), under * (0.12 + 0.2 * old));
        // Veins just under it, on arms, hands and temples.
        let bent = [noise(mul(p, 3.0)) * 2.2, p[1] * 1.6, p[2] * 1.6 + 5.0];
        let vein = smooth(0.035, 0.0, (noise(add(mul(p, 1.5), bent)) - 0.5).abs());
        let thin = smooth(1.9, 3.0, x) * 0.24 + v[HANDS] * 0.1;
        c = lerp(c, times(self.tone, [0.84, 0.95, 0.98]), vein * thin * (1.0 - dark));
        // Palms and soles keep pale and rosy whatever the tone.
        let pale = lerp(self.tone, [0.87, 0.66, 0.56], 0.22 + 0.45 * dark);
        c = lerp(c, mul(pale, 1.0 + red * 0.18 + fine * 0.08), palm * 0.85);

        // What a real skin has there: redness, veins, creases, a shadow.
        // Not the eyes, the hair and the lips of whoever was photographed.
        let socket = len([x - 0.31, (p[1] - 7.285) * 1.5, 0.0]);
        let shown = mix(1.0, smooth(0.09, 0.2, socket), face)
            * (1.0 - crate::hair::scalp(p) * smooth(6.5, 6.6, p[1]))
            * (1.0 - palm * 0.75)
            * (1.0 - v[MOUTH]);
        let real = self.photo.at(uv);
        let real = lerp([1.0; 3], real, shown * 0.92);
        c = times(c, real);
        let relief = (real[0] * 0.3 + real[1] * 0.6 + real[2] * 0.1 - 1.0).clamp(-0.3, 0.3);

        // Cells and pores, small enough for the face's own picture.
        let (cell, edge) = cells(mul(p, mix(60.0, 100.0, face)));
        let (pore, _) = cells(add(mul(p, mix(74.0, 62.0, face)), [3.0; 3]));
        // Fine lines cross at an angle; they part the skin into lozenges.
        let bend = noise(mul(p, 16.0)) * 0.05;
        let net = lines((p[0] + p[1] * 0.8 + bend) / 0.026)
            .max(lines((p[0] - p[1] * 0.7 + p[2] * 0.4 + bend) / 0.029))
            * (0.35 + 0.65 * noise(mul(p, 23.0)));
        let open = ((v[NOSE] + v[CHEEKS] * 0.7).min(1.0) * face + 0.12).min(1.0);
        let pore = smooth(0.34, 0.08, pore) * open;
        let creased = smooth(0.0, 0.22, edge);
        let c_pore = lerp([1.0; 3], [0.86, 0.76, 0.72], pore * mix(0.5, 1.0, open));
        c = mul(times(c, c_pore), mix(0.96, 1.012, creased) * (1.0 - net * 0.025));
        let mut height =
            creased * 0.00004 + fine * 0.00009 - pore * 0.00011 - cell * 0.00001 - net * 0.00003
                + relief * 0.0006;

        // Lines that come with age: brow, eye corners, under the eyes, neck.
        let sway = (noise(mul(p, 4.0)) - 0.5) * 0.09;
        let brow = lines((p[1] + sway) / 0.085)
            * smooth(7.62, 7.7, p[1])
            * smooth(7.98, 7.88, p[1])
            * smooth(0.6, 0.35, x)
            * face;
        let (dx, dy) = (x - 0.43, p[1] - 7.27);
        let far = (dx * dx + dy * dy).sqrt();
        let crow = lines(dy.atan2(dx) / 0.42 + sway * 2.0)
            * smooth(0.05, 0.09, far)
            * smooth(0.24, 0.13, far)
            * smooth(0.0, 0.04, dx)
            * face;
        let bag = lines((p[1] - 7.15 + (x - 0.3).powi(2) * -1.4) / 0.5 + 0.12) * under;
        let neck = lines((p[1] + sway) / 0.19 + 0.3)
            * smooth(5.7, 5.85, p[1])
            * smooth(6.3, 6.15, p[1])
            * 0.7;
        // From the wing of the nose round the corner of the mouth.
        let cheek = along(&[(6.45, 0.43), (6.62, 0.41), (6.78, 0.34), (6.95, 0.235)], p[1]);
        let laugh = smooth(0.032, 0.0, (x - cheek + sway * 0.2).abs())
            * smooth(6.5, 6.62, p[1])
            * smooth(6.99, 6.9, p[1])
            * face;
        // Two upright ones between the brows.
        let frown = smooth(0.024, 0.0, (x - 0.075 - (p[1] - 7.45) * 0.1 + sway * 0.15).abs())
            * smooth(7.32, 7.42, p[1])
            * smooth(7.72, 7.58, p[1])
            * face;
        let own = self.creases;
        let line = (brow * 0.6 + crow * 0.6 + bag * 0.5 + neck * 0.6) * (0.05 + old * 0.75)
            + brow * own.raised * 0.8
            + crow * (own.smile * 0.45 + own.squint * 0.5)
            + laugh * (0.05 + old * 0.6 + own.smile * 0.9)
            + frown * (old * 0.4 + own.drawn);
        height -= line * 0.0005;
        c = lerp(c, times(self.tone, [0.72, 0.55, 0.5]), (line * 0.42).min(0.6));

        // Freckles, moles, and the spots of age.
        let (dot, _) = cells(add(mul(p, 21.0), [17.0; 3]));
        let sun = (v[NOSE] + v[CHEEKS] * 1.2 + face * 0.35).min(1.0) + smooth(1.6, 2.4, x) * 0.4;
        let patch = smooth(0.35, 0.62, noise(mul(p, 9.0)));
        let freckle = smooth(0.3, 0.17, dot + speck * 0.12) * sun * patch * self.freckles;
        c = lerp(c, times(self.tone, [0.76, 0.58, 0.46]), freckle.min(1.0) * 0.75);
        let (mole, _) = cells(add(mul(p, 2.3), [41.0; 3]));
        c = lerp(c, times(self.tone, [0.42, 0.3, 0.26]), smooth(0.034, 0.02, mole) * 0.8);
        let (stain, _) = cells(add(mul(p, 7.0), [71.0; 3]));
        let stain = smooth(0.2, 0.08, stain + fine * 0.35)
            * smooth(0.45, 1.0, old)
            * smooth(0.4, 0.62, noise(add(mul(p, 3.3), [5.0; 3])));
        c = lerp(c, times(self.tone, [0.8, 0.66, 0.55]), stain * 0.4 * (1.0 - palm));

        // Folds: darker and redder, as light bleeds through skin.
        let fold = v[FOLD];
        c = times(c, lerp([1.0; 3], [0.72, 0.5, 0.45], fold * 0.75));

        // Where hardly any light gets, as in the nostrils, not even a lamp's.
        c = times(c, lerp([0.3, 0.14, 0.12], [1.0; 3], smooth(0.02, 0.34, v[OPEN]).max(v[MOUTH])));

        // Hair shows through: scalp, shaven jaw, under the brows.
        let grain = 0.86 + 0.4 * (noise(mul(p, 190.0)) - 0.25);
        let scalp = crate::hair::scalp(p) * smooth(6.5, 6.6, p[1]) * self.scalp;
        let jaw = crate::hair::jaw(p) * self.jaw;
        let brow = crate::hair::brow_shade(p) * self.brows;
        let shade = scalp.max(jaw).max(brow) * grain;
        // Roots under the skin take on its colour.
        let roots = lerp(self.hair, times(self.hair, self.tone), 0.75);
        c = lerp(c, lerp(roots, c, 0.15), shade.clamp(0.0, 0.95));

        // Lips last: a soft edge, fine creases up and down.
        let top = along(&[(0.0, 6.69), (0.07, 6.712), (0.16, 6.685), (0.27, 6.612)], x);
        let bottom = along(&[(0.0, 6.492), (0.1, 6.498), (0.18, 6.535), (0.27, 6.608)], x);
        let lips = smooth(top + 0.024, top - 0.022, p[1])
            * smooth(bottom - 0.03, bottom + 0.026, p[1])
            * smooth(0.29, 0.25, x)
            * smooth(0.9, 1.1, p[2]);
        let wave = noise([p[0] * 12.0, p[1] * 12.0, 1.0]) * 0.04;
        let crease = lines((p[0] + wave) / 0.021) * (0.5 + noise(mul(p, 30.0)) * 0.5);
        let lip = mul(self.lips, 1.0 + fine * 0.16 + red * 0.2 - crease * 0.13);
        c = lerp(c, lip, lips * 0.76);
        // Dark where they meet.
        let gap = smooth(0.016, 0.0, (p[1] - 6.61).abs()) * lips;
        c = lerp(c, times(self.lips, [0.5, 0.36, 0.36]), gap * 0.7);

        // Inside the mouth: wet and red, dark to the back.
        let inside = v[MOUTH];
        let depth = smooth(1.5, 0.9, p[2]);
        c = lerp(c, mul([0.55, 0.2, 0.19], 1.0 - depth * 0.75 + fine * 0.2), inside);

        let oil = smooth(0.5, 0.0, x) * smooth(6.9, 7.6, p[1]) * smooth(1.1, 1.5, p[2]);
        let dull = 0.64 - oil * 0.13 - lid * 0.05 + fine * 0.16 + pore * 0.1 + palm * 0.05;
        let rough = mix(mix(mix(dull, 0.44 + crease * 0.12, lips), 0.9, shade), 0.35, inside);
        let height = mix(height, -crease * 0.00013, lips);
        Paint {
            color: c,
            rough,
            height,
            // The mouth is measured shut, but seen when it opens.
            open: (1.0 - fold * 0.25)
                * mix(v[OPEN], 0.8, inside)
                * (1.0 - inside * mix(0.2, 0.95, depth)),
        }
    }
}

/// An eye seen from the front: the middle of the picture is the pupil, its
/// border the back of the ball. `open` is asked how much light gets past the
/// lids to a place, by the way it lies from the ball's middle.
pub(crate) fn eye_picture(
    side: u32,
    iris: Color,
    whites: Color,
    open: impl Fn(V3) -> f32,
) -> Vec<Paint> {
    const GRID: usize = 48;
    let grid: Vec<f32> = (0..(GRID + 1) * (GRID + 1))
        .map(|i| {
            let [u, v] =
                [i % (GRID + 1), i / (GRID + 1)].map(|k| k as f32 / GRID as f32 * 2.0 - 1.0);
            let angle = (u * u + v * v).sqrt().min(1.0) * std::f32::consts::PI;
            let turn = v.atan2(u);
            open([angle.sin() * turn.cos(), -angle.sin() * turn.sin(), angle.cos()])
        })
        .collect();
    let lit = |u: f32, v: f32| {
        let [x, y] = [u, v].map(|k| ((k + 1.0) * 0.5 * GRID as f32).min(GRID as f32 - 0.001));
        let at = |i: usize, j: usize| grid[(y as usize + j) * (GRID + 1) + x as usize + i];
        mix(mix(at(0, 0), at(1, 0), x.fract()), mix(at(0, 1), at(1, 1), x.fract()), y.fract())
    };
    let mut out = Vec::with_capacity((side * side) as usize);
    for y in 0..side {
        for x in 0..side {
            let (u, v) = (
                (x as f32 + 0.5) / side as f32 * 2.0 - 1.0,
                (y as f32 + 0.5) / side as f32 * 2.0 - 1.0,
            );
            let away = (u * u + v * v).sqrt();
            let angle = v.atan2(u);
            let degrees = away * 180.0;
            // Fine and coarse fibres, running out from the pupil.
            let ring = [angle.cos(), angle.sin()];
            let fibre = noise([ring[0] * 26.0, ring[1] * 26.0, degrees * 0.12]) * 0.6
                + noise([ring[0] * 60.0, ring[1] * 60.0, degrees * 0.2]) * 0.4;
            let t = ((degrees - IRIS * 0.32) / (IRIS * 0.68)).clamp(0.0, 1.0);
            let mut c = mul(iris, 0.45 + 0.95 * fibre);
            // Paler and warmer round the pupil, dark at the rim.
            let collar = smooth(0.42, 0.1, (t - 0.18).abs() + 0.12 * (fibre - 0.5));
            c = lerp(c, add(mul(iris, 1.12), [0.05, 0.035, 0.005]), collar * 0.45);
            // It lies in a bowl under the clear front: light from above falls
            // on its lower half, the upper is in shade.
            c = mul(c, mix(0.5, 1.15, smooth(-0.8, 0.9, v * 180.0 / IRIS)));
            c = mul(c, 1.0 - 0.8 * smooth(0.68, 1.0, t));
            c = mul(c, smooth(IRIS * 0.27, IRIS * 0.36, degrees).max(0.015));
            let vein = {
                let line = noise([u * 34.0 + noise([u * 9.0, v * 9.0, 1.0]) * 5.0, v * 13.0, 3.0]);
                smooth(0.05, 0.0, (line - 0.5).abs()) * smooth(36.0, 70.0, degrees)
            };
            let mut white = lerp(whites, [0.72, 0.36, 0.32], vein * 0.4);
            white =
                lerp(white, times(whites, [0.95, 0.72, 0.68]), smooth(40.0, 80.0, degrees) * 0.7);
            c = lerp(c, white, smooth(IRIS - 3.0, IRIS + 2.4, degrees));
            let open = lit(u, v);
            out.push(Paint {
                color: mul(c, mix(0.5, 1.0, smooth(0.0, 0.75, open))),
                rough: 0.09,
                height: 0.0,
                open: open * open,
            });
        }
    }
    out
}

/// Half the angle the coloured part takes, in degrees.
pub(crate) const IRIS: f32 = 29.0;

/// Fine strands side by side; each stripe is a lock of its own.
pub(crate) fn hair_picture(w: u32, h: u32, color: Color, grey: f32) -> Vec<Paint> {
    let mut out = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            let fine = noise([u * w as f32 * 0.42, v * 5.0, 0.0]);
            let thick = noise([u * w as f32 * 0.13, v * 3.0, 9.0]);
            let stripe = (u * crate::hair::STRIPES as f32).floor();
            let own = noise([stripe * 3.7 + 0.5, 0.5, 0.5]) - 0.5;
            let light = 0.72 + 0.34 * fine + 0.26 * (thick - 0.5) + own * 0.3;
            // Darker at the root, sun-paled at the tip.
            let light = light * (0.72 + 0.28 * smooth(0.0, 0.22, v)) * (1.0 + 0.16 * v);
            let mut c = mul(color, light);
            c = add(c, mul([0.05, 0.028, 0.012], (thick - 0.4) * light));
            let silver = smooth(1.0 - grey, 1.06 - grey, noise([u * w as f32 * 0.3, v * 0.7, 4.0]));
            if grey > 0.0 {
                c = lerp(c, mul([0.78, 0.77, 0.75], light), silver.max(grey * grey * 0.8));
            }
            out.push(Paint {
                color: c,
                rough: 0.72 + 0.16 * thick,
                height: (fine * 0.7 + thick) * 0.00012,
                // Little light gets down to the roots.
                open: mix(0.45, 1.0, smooth(0.0, 0.3, v)),
            });
        }
    }
    out
}

/// Strands to cut hair out by, and how solid each spot is. Each stripe is a
/// lock: strands that wander, part from each other and end where they like.
pub(crate) fn strands_picture(w: u32, h: u32, color: Color, grey: f32) -> (Vec<Paint>, Vec<f32>) {
    let stripes = crate::hair::STRIPES as usize;
    let wide = w as usize / stripes;
    let mut chance = Chance(0x57A4);
    let size = (w * h) as usize;
    let deep = mul(color, 0.6);
    let under = Paint { color: deep, rough: 0.8, height: 0.0, open: 0.5 };
    let (mut out, mut solid) = (vec![under; size], vec![0.0f32; size]);
    for stripe in 0..stripes {
        use crate::hair::{LOOSE, SINGLE, UNDER};
        let kind = stripe as u32;
        let under = UNDER.contains(&kind);
        // Under it is dark; on top there are three near tones.
        let own = if under { 0.6 } else { [0.93, 1.0, 1.08][stripe % 3] };
        if kind == SINGLE {
            for y in 0..h as usize {
                for px in 0..wide {
                    let i = y * w as usize + stripe * wide + px;
                    solid[i] = 1.0;
                    out[i] = Paint { color, rough: 0.5, height: 0.0, open: 0.9 };
                }
            }
            continue;
        }
        let strands: usize = if under {
            84
        } else if kind == LOOSE {
            20
        } else {
            58
        };
        for k in 0..strands {
            let at = (k as f32 + chance.next()) / strands as f32;
            // Fewer and finer towards the lock's edges.
            let edge = smooth(0.0, 0.3, at.min(1.0 - at));
            let end = mix(0.74, 1.04, chance.next().powf(0.6)) * mix(0.8, 1.0, edge);
            let start = -0.04 + 0.045 * chance.next();
            let thick = mix(0.7, 1.7, chance.next()) * wide as f32 / 215.0 * mix(0.8, 1.15, edge);
            let (sway, turn) = (chance.both() * 0.05, chance.next() * 6.3);
            let light = own * mix(0.84, 1.14, chance.next());
            let warm = chance.next();
            let silver = chance.next() < grey;
            let above = chance.next();
            for y in 0..h as usize {
                let v = (y as f32 + 0.5) / h as f32;
                if v < start || v > end {
                    continue;
                }
                let away = sway * smooth(0.1, 1.0, v) * (v * 5.0 + turn).sin();
                let x = (at * 0.92 + 0.04 + away) * wide as f32;
                // Never finer than the picture can show, or its end breaks into dots.
                let half = (thick * (1.0 - smooth(end - 0.2, end, v) * 0.45)).max(0.85);
                let from = (x - half - 1.0).floor().max(0.0) as usize;
                for px in from..((x + half + 2.0) as usize).min(wide) {
                    let off = (px as f32 + 0.5 - x) / half.max(0.35);
                    let much = smooth(1.5, 0.7, off.abs()) * (half / 0.5).min(1.0);
                    if much <= 0.0 {
                        continue;
                    }
                    let i = y * w as usize + stripe * wide + px;
                    solid[i] = solid[i].max(much);
                    let height = (above + (1.0 - off * off).max(0.0) * 0.8) * 0.00006;
                    if height < out[i].height {
                        continue;
                    }
                    // Darker at the root, sun-paled at the tip.
                    let light = light * mix(0.78, 1.0, smooth(0.0, 0.25, v)) * (1.0 + 0.2 * v);
                    let mut c = mul(color, light);
                    c = add(c, mul([0.05, 0.026, 0.01], warm * light));
                    if silver {
                        c = mul([0.76, 0.75, 0.73], light);
                    }
                    out[i] = Paint {
                        color: lerp(out[i].color, c, much),
                        rough: 0.44 + 0.14 * warm,
                        height,
                        open: mix(0.6, 1.0, smooth(0.0, 0.35, v)) * mix(0.8, 1.0, above),
                    };
                }
            }
        }
    }
    (out, solid)
}

/// Cloth of one colour: a weave that repeats, or a twill as in jeans.
pub(crate) fn cloth_picture(side: u32, color: Color, twill: bool) -> Vec<Paint> {
    let mut out = Vec::with_capacity((side * side) as usize);
    let turn = std::f32::consts::TAU / side as f32;
    for y in 0..side {
        for x in 0..side {
            let (a, b) = (x as f32 * turn, y as f32 * turn);
            // On a doughnut, so that it meets itself.
            let ring = [a.cos() * 3.0 + b.cos() * 1.7, a.sin() * 3.0 + 9.0, b.sin() * 3.0];
            let worn = rough(ring) - 0.5;
            let threads = if twill { 48.0 } else { 64.0 };
            let (s, t) = ((a * threads).sin(), (b * threads).sin());
            let weave = if twill { ((a + b) * threads).sin() } else { s * t };
            let fuzz = noise([x as f32 * 0.9, y as f32 * 0.9, 2.0]) - 0.5;
            let c = mul(color, 1.0 + worn * 0.14 + weave * 0.02 + fuzz * 0.09);
            out.push(Paint {
                color: c,
                rough: 0.88 + worn * 0.1,
                height: weave * 0.00005 + fuzz * 0.00004,
                open: 1.0,
            });
        }
    }
    out
}

/// Plain, with a little life in it: teeth, gums, tongue, leather, rubber.
pub(crate) fn plain_picture(side: u32, bands: &[(Color, f32)]) -> Vec<Paint> {
    let mut out = Vec::with_capacity((side * side) as usize);
    for y in 0..side {
        let (color, rough_) =
            bands[(y as usize * bands.len() / side as usize).min(bands.len() - 1)];
        for x in 0..side {
            let n = rough([x as f32 * 0.08, y as f32 * 0.08, 5.0]) - 0.5;
            out.push(Paint {
                color: mul(color, 1.0 + n * 0.1),
                rough: rough_ + n * 0.08,
                height: n * 0.0001,
                open: 1.0,
            });
        }
    }
    out
}

/// Teeth and gums: see `parts::teeth` for how the picture is laid out.
pub(crate) fn teeth_picture(side: u32, enamel: Color, gum: Color) -> Vec<Paint> {
    let mut out = Vec::with_capacity((side * side) as usize);
    for y in 0..side {
        for x in 0..side {
            let (u, v) = (x as f32 / side as f32, y as f32 / side as f32);
            let n = rough([u * 40.0, v * 24.0, 5.0]) - 0.5;
            // Less light gets to the back teeth.
            let light = mix(0.8, 0.2, smooth(0.1, 0.8, u));
            out.push(if v < 0.5 {
                // 1 at the edge, 0 at the root.
                let t = v / 0.49;
                let root = times(enamel, [0.97, 0.88, 0.72]);
                let mut c = lerp(root, enamel, smooth(0.25, 0.6, t));
                // The edge lets light through: cooler and greyer.
                c = lerp(c, times(enamel, [0.86, 0.91, 0.96]), smooth(0.84, 1.0, t) * 0.7);
                let ridge = noise([u * 300.0, t * 2.0, 3.0]) - 0.5;
                Paint {
                    color: mul(c, (1.0 + n * 0.06 + ridge * 0.03) * mix(0.72, 1.0, light)),
                    rough: 0.24 + n * 0.08,
                    height: ridge * 0.00001,
                    open: light * smooth(0.12, 0.45, t).max(0.35),
                }
            } else {
                let vein = noise([u * 60.0, v * 90.0, 8.0]) - 0.5;
                let c = times(gum, [1.0, 1.0 + n * 0.3 + vein * 0.14, 1.0 + n * 0.25]);
                Paint {
                    color: mul(c, mix(0.7, 1.0, light)),
                    rough: 0.38 + n * 0.12,
                    height: noise([u * 160.0, v * 120.0, 1.0]) * 0.00004,
                    open: light,
                }
            });
        }
    }
    out
}

/// A tongue: rosy, with fine bumps and a groove along the middle.
pub(crate) fn tongue_picture(side: u32) -> Vec<Paint> {
    let mut out = Vec::with_capacity((side * side) as usize);
    for y in 0..side {
        for x in 0..side {
            let p = [x as f32 * 128.0 / side as f32, y as f32 * 128.0 / side as f32, 2.0];
            let (bump, _) = cells(mul(p, 0.8));
            let n = rough(mul(p, 0.09)) - 0.5;
            let c = [0.6 + n * 0.1, 0.27 + n * 0.14, 0.26 + n * 0.12];
            out.push(Paint {
                color: mul(c, 1.08 - bump * 0.18),
                rough: 0.42 + bump * 0.14,
                height: (1.0 - bump) * 0.00012,
                open: 0.5,
            });
        }
    }
    out
}
