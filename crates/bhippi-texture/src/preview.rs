//! A small CPU picture of a textured mesh: one orbit camera, three lights
//! and a soft sky, standard metallic-roughness shading with the normal map.
//! For tests and for showing an agent what a material does; the engine draws
//! the real thing.

use bhippi_geom::Mesh;

use crate::image::{Image, raster_triangle};
use crate::layers::{Channel, TextureSet};
use crate::math::{V3, add, cross, dot, len, lerp3, normalize, scale, sub};
use crate::surface::surface;
use crate::uv::UvMap;

#[derive(Debug, Clone)]
pub struct PreviewOptions {
    pub size: u32,
    /// Degrees round the up axis, and above the horizon.
    pub yaw: f32,
    pub pitch: f32,
    /// Must match the bake's `smooth_angle_low`.
    pub smooth_angle: f32,
    /// How far the eye is, in radii of the mesh; far away (60) draws it flat,
    /// as reference sheets are.
    pub distance: f32,
    /// Background colour (display-encoded).
    pub background: V3,
}

impl Default for PreviewOptions {
    fn default() -> Self {
        Self {
            size: 256,
            yaw: 35.0,
            pitch: 25.0,
            smooth_angle: 40.0,
            distance: 4.0,
            background: [0.16; 3],
        }
    }
}

/// sRGB display value to linear light.
pub fn to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}
/// Linear light to an sRGB display value.
pub fn to_display(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

/// Light leaving a surface towards `v` (linear).
pub(crate) fn shade(n: V3, v: V3, base: V3, rough: f32, metal: f32, ao: f32) -> V3 {
    let a = (rough * rough).max(0.002);
    let f0 = base.map(|c| 0.04 + (c - 0.04) * metal);
    let nv = dot(n, v).max(1e-3);
    let mut out = [0.0; 3];
    let lights = [
        (normalize([0.5, 0.8, 0.7]), 2.6),
        (normalize([-0.8, 0.3, 0.4]), 0.9),
        (normalize([0.1, 0.4, -1.0]), 1.2),
    ];
    for (l, power) in lights {
        let nl = dot(n, l);
        if nl <= 0.0 {
            continue;
        }
        let h = normalize(add(l, v));
        let (nh, vh) = (dot(n, h).max(0.0), dot(v, h).max(0.0));
        let q = nh * nh * (a * a - 1.0) + 1.0;
        let d = a * a / (std::f32::consts::PI * q * q);
        let g = 0.5
            / (nl * (nv * nv * (1.0 - a * a) + a * a).sqrt()
                + nv * (nl * nl * (1.0 - a * a) + a * a).sqrt());
        for k in 0..3 {
            let f = f0[k] + (1.0 - f0[k]) * (1.0 - vh).powi(5);
            let diffuse = (1.0 - f) * (1.0 - metal) * base[k] / std::f32::consts::PI;
            out[k] += (diffuse + d * g * f) * nl * power;
        }
    }
    // Sky: brighter above; what a metal mirrors, softened by roughness.
    let sky = |d: V3| 0.35 + 0.45 * crate::math::smoothstep(-0.2 - rough, 0.2 + rough, d[1]);
    let mirror = sub(scale(n, 2.0 * dot(n, v)), v);
    for k in 0..3 {
        let f = f0[k] + ((1.0 - rough).max(f0[k]) - f0[k]) * (1.0 - nv).powi(5);
        out[k] += ao * (base[k] * (1.0 - metal) * sky(n) * 0.8 + f * sky(mirror));
    }
    out
}

/// Draws the mesh with the material, framed to fit. Three channels,
/// display-encoded.
pub fn preview(mesh: &Mesh, uv: &UvMap, set: &TextureSet, options: &PreviewOptions) -> Image {
    preview_faces(mesh, uv, set, options).0
}

/// No face is drawn at this pixel (see [`preview_faces`]).
pub const NO_FACE: u32 = u32::MAX;

/// [`preview`], and the id of the face seen at each of its pixels, row by
/// row: for picking faces and for drawing their edges in an editor.
pub fn preview_faces(
    mesh: &Mesh,
    uv: &UvMap,
    set: &TextureSet,
    options: &PreviewOptions,
) -> (Image, Vec<u32>) {
    const AA: u32 = 2;
    let side = options.size.max(1) * AA;
    let tris = surface(mesh, Some(uv), options.smooth_angle);
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in tris.iter().flat_map(|t| t.pos) {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let centre = scale(add(lo, hi), 0.5);
    let radius = (len(sub(hi, lo)) * 0.5).max(1e-6);
    let (yaw, pitch) = (options.yaw.to_radians(), options.pitch.to_radians());
    let back = [yaw.sin() * pitch.cos(), pitch.sin(), yaw.cos() * pitch.cos()];
    let right = normalize(cross([0.0, 1.0, 0.0], back));
    let up = cross(back, right);
    let away = options.distance.max(1.5);
    let eye = add(centre, scale(back, away * radius));
    let zoom = 0.5 * (away * away - 1.0).sqrt() * 0.92;

    let mut lit = Image::filled(side, side, &options.background.map(to_linear));
    let mut depth = vec![f32::MAX; (side * side) as usize];
    let mut seen = vec![NO_FACE; (side * side) as usize];
    for t in &tris {
        // Distance in front of the eye, and the place on the screen.
        let view = t.pos.map(|p| {
            let d = scale(sub(p, eye), 1.0 / radius);
            let z = -dot(d, back);
            ([0.5 + zoom * dot(d, right) / z, 0.5 - zoom * dot(d, up) / z], z)
        });
        let face = cross(sub(t.pos[1], t.pos[0]), sub(t.pos[2], t.pos[0]));
        if dot(face, sub(eye, t.pos[0])) <= 0.0 {
            continue;
        }
        raster_triangle(view.map(|v| v.0), side, side, |x, y, w| {
            let i = (y * side + x) as usize;
            let near = [0, 1, 2].map(|k| w[k] / view[k].1);
            let z = 1.0 / (near[0] + near[1] + near[2]);
            if z >= depth[i] {
                return;
            }
            depth[i] = z;
            seen[i] = t.face.0;
            let w = near.map(|v| v * z);
            let uv = [0, 1].map(|c| (0..3).map(|k| t.uv[k][c] * w[k]).sum::<f32>());
            let get = |c: Channel| set.get(c).sample(uv);
            let n = normalize(lerp3(t.normal[0], t.normal[1], t.normal[2], w));
            let xyz = |k: usize| [t.tangent[k][0], t.tangent[k][1], t.tangent[k][2]];
            let tan = lerp3(xyz(0), xyz(1), xyz(2), w);
            let tan = normalize(sub(tan, scale(n, dot(n, tan))));
            let bit = scale(cross(n, tan), t.tangent[0][3]);
            let m = get(Channel::Normal);
            let m = [m[0] * 2.0 - 1.0, m[1] * 2.0 - 1.0, m[2] * 2.0 - 1.0];
            let n = normalize(add(add(scale(tan, m[0]), scale(bit, m[1])), scale(n, m[2])));
            let pos = lerp3(t.pos[0], t.pos[1], t.pos[2], w);
            let base = get(Channel::BaseColor);
            let glow = get(Channel::Emissive);
            let light = shade(
                n,
                normalize(sub(eye, pos)),
                [to_linear(base[0]), to_linear(base[1]), to_linear(base[2])],
                get(Channel::Roughness)[0],
                get(Channel::Metallic)[0],
                get(Channel::Ao)[0],
            );
            lit.set(x, y, &[0, 1, 2].map(|k| (light[k] + to_linear(glow[k])).min(1.0)));
        });
    }
    let mut out = Image::new(options.size.max(1), options.size.max(1), 3);
    let mut faces = Vec::with_capacity((out.width * out.height) as usize);
    for y in 0..out.height {
        for x in 0..out.width {
            let mut sum = [0.0; 3];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = lit.get(x * AA + dx, y * AA + dy);
                sum = add(sum, [p[0], p[1], p[2]]);
            }
            out.set(x, y, &sum.map(|c| to_display(c / (AA * AA) as f32)));
            faces.push(seen[(y * AA * side + x * AA) as usize]);
        }
    }
    (out, faces)
}
