//! The pieces that are neither skin, hair nor cloth: eyes, teeth, tongue.

use std::f32::consts::{PI, TAU};

use bhippi_formats::glb::GlbAsset;

use crate::data::Quad;
use crate::hair::Head;
use crate::math::*;
use crate::rig::Hold;
use crate::skin::IRIS;
use crate::surface::{from_front, normals};

/// The box round a part of the data, on this person.
fn bounds(head: &Head, group: &str) -> (V3, V3) {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for (p, _) in head.human.quads(group).iter().flatten() {
        let p = head.points[usize::from(*p)];
        for k in 0..3 {
            (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k]));
        }
    }
    (lo, hi)
}

/// Where the eyeballs are, right first: middle and radius.
pub(crate) fn eye_balls(head: &Head) -> [(V3, f32); 2] {
    ["helper-r-eye", "helper-l-eye"].map(|group| {
        let (lo, hi) = bounds(head, group);
        (lerp(lo, hi, 0.5), (hi[0] - lo[0] + hi[1] - lo[1]) * 0.25)
    })
}

/// Two eyeballs with a clear bulge over the iris, looking straight on.
pub(crate) fn eyes(head: &Head, bones: [u16; 2]) -> (GlbAsset, Hold) {
    let mut hold = Vec::new();
    let mut out = GlbAsset { name: "eyes".into(), ..GlbAsset::default() };
    const ROUND: u32 = 40;
    const RINGS: u32 = 28;
    for (n, (middle, r)) in eye_balls(head).into_iter().enumerate() {
        let first = out.positions.len() as u32;
        for ring in 0..=RINGS {
            // Closer together over the iris.
            let t = ring as f32 / RINGS as f32;
            let angle = PI * t * (0.55 + 0.45 * t);
            let degrees = angle.to_degrees();
            let bulge = 0.055 * (1.0 - (degrees / IRIS).powi(2)).max(0.0);
            for k in 0..=ROUND {
                let turn = k as f32 / ROUND as f32 * TAU;
                let way = [angle.sin() * turn.cos(), -angle.sin() * turn.sin(), angle.cos()];
                out.positions.push(add(middle, mul(way, r * (1.0 + bulge))));
                out.normals.push(way);
                let far = angle / PI * 0.496;
                out.uvs.push([(0.5 + far * turn.cos() + n as f32) * 0.5, 0.5 + far * turn.sin()]);
            }
        }
        for ring in 0..RINGS {
            for k in 0..ROUND {
                let a = first + ring * (ROUND + 1) + k;
                let b = a + ROUND + 1;
                if ring > 0 {
                    out.indices.extend([a, a + 1, b + 1]);
                }
                if ring + 1 < RINGS {
                    out.indices.extend([a, b + 1, b]);
                }
            }
        }
        hold.resize(out.positions.len(), bones[n]);
    }
    (out, Hold::Bones(hold))
}

/// The teeth of one half jaw from the middle out: how wide, how tall, how
/// thick, and how pointed.
const TEETH: [[f32; 4]; 7] = [
    [1.0, 1.0, 0.40, 0.0],
    [0.8, 0.92, 0.38, 0.1],
    [0.88, 1.02, 0.52, 0.75],
    [0.8, 0.86, 0.62, 0.3],
    [0.78, 0.82, 0.66, 0.2],
    [1.12, 0.78, 0.74, 0.0],
    [1.08, 0.74, 0.74, 0.0],
];

/// Both rows of teeth in their gums, each held by its jaw. In the picture U
/// runs from the front teeth back, the upper half is enamel from the gum
/// down to the edge, the lower half gum.
pub(crate) fn teeth(head: &Head, skull: u16, jaw: u16) -> (GlbAsset, Hold) {
    let mut out = GlbAsset { name: "teeth".into(), ..GlbAsset::default() };
    let mut hold = Vec::new();
    let seam = |i: &usize| {
        let p = head.human.points[*i];
        head.used[*i] && p[0].abs() < 0.03 && (6.59..6.62).contains(&p[1]) && p[2] > 1.5
    };
    let seam: Vec<f32> = (0..head.points.len()).filter(seam).map(|i| head.points[i][1]).collect();
    let lips = seam.iter().sum::<f32>() / seam.len().max(1) as f32;
    let whole: f32 = TEETH.iter().map(|t| t[0]).sum();
    for (group, up, bone) in [("helper-upper-teeth", 1.0, skull), ("helper-lower-teeth", -1.0, jaw)]
    {
        let (lo, hi) = bounds(head, group);
        let half = (hi[0] - lo[0]) * 0.5 * if up > 0.0 { 0.9 } else { 0.83 };
        let deep = (hi[2] - lo[2]) * 0.95;
        let front = hi[2] - deep * if up > 0.0 { 0.06 } else { 0.1 };
        let middle = (lo[0] + hi[0]) * 0.5;
        // A horseshoe: the place `t` along it, 0 at the front, 1 at the end.
        let arch = |t: f32| {
            let a = t * 1.42;
            [half * a.sin().max(0.0).powf(0.92), front - deep * (1.0 - a.cos())]
        };
        let tall = (hi[1] - lo[1]) * 0.5;
        // Shut lips meet over the upper row, which closes over the lower.
        let line = lips - 0.1 * head.size * if up > 0.0 { 0.024 } else { 0.012 };
        for side in [-1.0f32, 1.0] {
            let mut t = 0.0;
            for [w, high, thick, point] in TEETH {
                let share = w / whole;
                let [x, z] = arch(t + share * 0.5);
                let ([x0, z0], [x1, z1]) = (arch(t), arch(t + share));
                let along = t + share * 0.5;
                t += share;
                let way = unit([(x1 - x0) * side, 0.0, z1 - z0]);
                let high = tall * high * if up > 0.0 { 1.08 } else { 0.9 };
                let tooth = Tooth {
                    at: [middle + x * side, line, z],
                    way,
                    // Outwards, away from the tongue.
                    out: mul(cross(way, [0.0, 1.0, 0.0]), -side),
                    up,
                    wide: len([x1 - x0, 0.0, z1 - z0]) * 0.515,
                    high,
                    thick: thick * tall * 0.95,
                    point,
                    along,
                };
                tooth.add_to(&mut out);
            }
        }
        // The gum: one tube along the arch, reaching down between teeth.
        let first = out.positions.len() as u32;
        const LONG: u32 = 112;
        const ROUND: u32 = 12;
        for i in 0..=LONG {
            let t = i as f32 / LONG as f32 * 2.0 - 1.0;
            let [x, z] = arch(t.abs());
            let [bx, bz] = arch(t.abs() + 0.01);
            let way = unit([bx - x, 0.0, (bz - z) * t.signum()]);
            let side = cross(way, [0.0, 1.0, 0.0]);
            let end = if i == 0 || i == LONG { 0.02 } else { 1.0 };
            let (mut past, mut within) = (0.0, 0.5);
            for tooth in TEETH {
                let share = tooth[0] / whole;
                if t.abs() <= past + share {
                    within = (t.abs() - past) / share;
                    break;
                }
                past += share;
            }
            let between = (within * TAU).cos() * 0.5 + 0.5;
            let at = [middle + x * t.signum(), line + up * tall * 1.32, z];
            for k in 0..ROUND {
                let a = k as f32 / ROUND as f32 * TAU;
                let (c, s) = (a.cos(), a.sin());
                // Its rim runs in scallops, fuller over each root.
                let rim = if s * up < 0.0 { 0.42 + 0.2 * between } else { 0.6 };
                let full = 0.5 - 0.07 * between;
                let n = add(mul(side, c), [0.0, s, 0.0]);
                let off = add(mul(side, c * tall * full * end), [0.0, s * tall * rim * end, 0.0]);
                out.positions.push(add(at, off));
                out.normals.push(unit(n));
                // Not to the very edge, where the picture begins again.
                out.uvs.push([0.01 + 0.98 * t.abs(), 0.6 + 0.3 * k as f32 / ROUND as f32]);
            }
        }
        tube(&mut out, first, LONG, ROUND);
        hold.resize(out.positions.len(), bone);
    }
    (out, Hold::Bones(hold))
}

/// Puts the teeth as far back as the inside of the shut lips needs.
pub(crate) fn behind_the_lips(head: &Head, teeth: &mut GlbAsset) {
    let front: Vec<Quad> = head
        .quads()
        .iter()
        .filter(|q| {
            q.iter().all(|(p, _)| {
                let p = head.human.points[usize::from(*p)];
                p[0].abs() < 0.45 && (p[1] - 6.6).abs() < 0.4 && p[2] > 0.9
            })
        })
        .copied()
        .collect();
    let room = 0.0008 * head.size;
    let mut most = 0.0f32;
    for p in &teeth.positions {
        if let Some(on) = from_front(head.points, &front, p[0], p[1]) {
            let out = p[2] + room - on.of(head.points)[2];
            // More than that is a look into the mouth, not at the lips.
            if out < 0.0045 * head.size {
                most = most.max(out);
            }
        }
    }
    for p in &mut teeth.positions {
        p[2] -= most;
    }
}

struct Tooth {
    /// The middle of its biting edge.
    at: V3,
    way: V3,
    out: V3,
    /// 1: grows down from above; -1: up from below.
    up: f32,
    wide: f32,
    high: f32,
    thick: f32,
    point: f32,
    along: f32,
}

impl Tooth {
    fn add_to(&self, out: &mut GlbAsset) {
        const ROUND: u32 = 16;
        const RINGS: u32 = 14;
        let from = out.indices.len();
        let first = out.positions.len() as u32;
        let boxy = |x: f32, p: f32| x.signum() * x.abs().powf(p);
        for ring in 0..=RINGS {
            // 0 at the edge, 1 up in the gum; closer rings at the edge.
            let t = (ring as f32 / RINGS as f32).powf(2.2);
            let round = mix(0.72, 1.0, smooth(0.0, 0.05, t)) * smooth(1.0, 0.93, t).max(0.02);
            // Widest near the edge, a neck at the gum.
            let neck = mix(1.0, 0.74, smooth(0.25, 1.0, t));
            let point = mix(1.0 - self.point * 0.62, 1.0, smooth(0.0, 0.4, t));
            // Front teeth are blades: thin at the edge.
            let blade = if self.thick < self.wide * 1.1 { 0.42 } else { 0.88 };
            let deep = mix(blade, 1.0, smooth(0.0, 0.75, t));
            let bulge = (t * PI).sin() * 0.12;
            for k in 0..ROUND {
                let a = k as f32 / ROUND as f32 * TAU;
                let (c, s) = (boxy(a.cos(), 0.62), boxy(a.sin(), 0.75));
                let x = c * self.wide * neck * point * mix(0.9, 1.0, round) * round.max(0.05);
                let z = (s * deep * round.max(0.05) + bulge) * self.thick * 0.5;
                // Its corners are rounded off.
                let y = t * self.high * 1.35 + c.abs().powi(4) * self.high * 0.05 * (1.0 - t);
                let p = add(self.at, add(mul(self.way, x), mul(self.out, z)));
                out.positions.push(add(p, [0.0, y * self.up, 0.0]));
                let slope = if t < 0.06 { -1.2 } else { 0.0 };
                let n = add(mul(self.way, a.cos() * 0.7), mul(self.out, a.sin()));
                out.normals.push(unit(add(n, [0.0, slope * self.up, 0.0])));
                out.uvs.push([self.along, 0.49 - 0.47 * t]);
            }
        }
        tube(out, first, RINGS, ROUND);
        face_out(out, from);
    }
}

/// Joins rings of points into a closed tube, facing out.
fn tube(out: &mut GlbAsset, first: u32, long: u32, round: u32) {
    let id = |i: u32, k: u32| first + i * round + k % round;
    let from = out.indices.len();
    for i in 0..long {
        for k in 0..round {
            out.indices.extend([id(i, k), id(i, k + 1), id(i + 1, k + 1)]);
            out.indices.extend([id(i, k), id(i + 1, k + 1), id(i + 1, k)]);
        }
    }
    for k in 1..round - 1 {
        out.indices.extend([id(0, 0), id(0, k + 1), id(0, k)]);
        out.indices.extend([id(long, 0), id(long, k), id(long, k + 1)]);
    }
    face_out(out, from);
}

/// Turns the triangles from `from` on round when they face inwards.
fn face_out(out: &mut GlbAsset, from: usize) {
    let volume: f32 = out.indices[from..]
        .as_chunks::<3>()
        .0
        .iter()
        .map(|t| {
            let [a, b, c] = t
                .map(|i| sub(out.positions[i as usize], out.positions[out.indices[from] as usize]));
            dot(a, cross(b, c))
        })
        .sum();
    if volume < 0.0 {
        for t in out.indices[from..].as_chunks_mut::<3>().0 {
            t.swap(1, 2);
        }
    }
}

/// The tongue: the data's fills the mouth, this one lies within the lower
/// teeth.
pub(crate) fn tongue(head: &Head) -> (GlbAsset, Hold) {
    let (mut out, hold) = {
        let quads = head.human.quads("helper-tongue");
        plain(head, "tongue", quads, quads)
    };
    let (lo, hi) = bounds(head, "helper-tongue");
    let middle = (lo[0] + hi[0]) * 0.5;
    for p in &mut out.positions {
        // All of it at the tip, none at the root.
        let t = smooth(0.1, 0.6, (p[2] - lo[2]) / (hi[2] - lo[2]));
        p[0] = middle + (p[0] - middle) * mix(0.9, 0.72, t);
        p[1] = lo[1] + (p[1] - lo[1]) * mix(0.95, 0.7, t);
        p[2] = lo[2] + (p[2] - lo[2]) * 0.83;
    }
    (out, hold)
}

/// Part of the data as it is: the body, the tongue.
/// `of`: all the skin these are a part of, so that no seam is lit.
pub(crate) fn plain(head: &Head, name: &str, quads: &[Quad], of: &[Quad]) -> (GlbAsset, Hold) {
    let mut hold = Vec::new();
    let ways = normals(head.points, of);
    let mut out = GlbAsset { name: name.into(), ..GlbAsset::default() };
    let mut ids = std::collections::HashMap::new();
    for t in crate::surface::triangles(quads) {
        for (p, uv) in t {
            let id = *ids.entry((p, uv)).or_insert_with(|| {
                hold.push([(p, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)]);
                out.positions.push(head.points[usize::from(p)]);
                out.normals.push(ways[usize::from(p)]);
                out.uvs.push(head.human.uvs[usize::from(uv)]);
                out.positions.len() as u32 - 1
            });
            out.indices.push(id);
        }
    }
    (out, Hold::Skin(hold))
}
