//! The lightest version: the plant as two crossed quads with its own picture,
//! drawn here from its light version, for a forest on the far side of a
//! valley. Five seasons lie in the picture one below the other.

use bhippi_formats::glb_scene::{
    Scene, SceneMaterial, SceneMesh, SceneNode, ScenePlant, SceneTexture,
};

use crate::Plant;
use crate::math::*;
use crate::mesh::{Mesh, Sway};
use crate::pic::{Picture, rows};
use crate::spec::{P2, Spec};

/// Dots to each side of one picture of the plant, and how many are taken for
/// one.
const CELL: usize = 224;
const FINE: usize = 3;
/// Share of a cell that the plant fills.
const FILL: f64 = 0.94;
const SEASONS: usize = 5;

struct Skin {
    w: usize,
    h: usize,
    px: Vec<[f32; 4]>,
}

fn skins(scene: &Scene) -> Result<Vec<Option<Skin>>, String> {
    let linear = |c: u8| {
        let c = f32::from(c) / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let one = |m: &SceneMaterial| -> Result<Option<Skin>, String> {
        let Some(t) = m.base_color_texture else { return Ok(None) };
        let all = image::load_from_memory(&scene.textures[t].bytes).map_err(|e| e.to_string())?;
        let all = all.to_rgba8();
        let px = all
            .pixels()
            .map(|p| [linear(p[0]), linear(p[1]), linear(p[2]), f32::from(p[3]) / 255.0])
            .collect();
        Ok(Some(Skin { w: all.width() as usize, h: all.height() as usize, px }))
    };
    scene.materials.iter().map(one).collect()
}

#[derive(Clone, Copy)]
struct Dot {
    z: f32,
    c: [f32; 3],
    n: [f32; 3],
}

/// What one sees of it from one side in one season.
fn seen(plant: &Plant, skins: &[Option<Skin>], season: usize, side: usize, half: P2) -> Vec<Dot> {
    let n = CELL * FINE;
    let mut dots = vec![Dot { z: f32::MIN, c: [0.0; 3], n: [0.0; 3] }; n * n];
    // Right, up and towards the one who looks.
    let turned = |p: [f32; 3]| if side == 0 { p } else { [-p[2], p[1], p[0]] };
    for mesh in plant.scene.nodes.iter().flat_map(|n| &n.meshes) {
        let m = &plant.scene.materials[mesh.material];
        let own = m.plant.as_ref();
        let green = own.is_some_and(|p| p.kind != "wood");
        let evergreen = own.is_some_and(|p| p.seasons < 2 && p.gone[4] < 0.5);
        if season == SEASONS - 1 && green && !evergreen {
            continue;
        }
        let shift = match own {
            Some(p) if green && p.seasons > 1 => {
                (season.min(3) as f32 - p.season as f32) / p.seasons as f32
            }
            _ => 0.0,
        };
        let gone = own.filter(|_| green).map_or(0.0, |p| p.gone[season]);
        for t in mesh.indices.as_chunks::<3>().0 {
            let t = [t[0] as usize, t[1] as usize, t[2] as usize];
            if gone > 0.0 && mesh.uvs2.get(t[0]).is_some_and(|w| w[1].fract() < gone) {
                continue;
            }
            let p = t.map(|i| turned(mesh.positions[i]));
            let at = p.map(|p| {
                [
                    (0.5 + f64::from(p[0]) / half[0] * 0.5 * FILL) * n as f64,
                    (1.0 - (0.5 * (1.0 - FILL) + f64::from(p[1]) / half[1] * FILL)) * n as f64,
                ]
            });
            let [a, b, c] = at;
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
            if area.abs() < 1e-9 {
                continue;
            }
            let lo = [0, 1].map(|k| a[k].min(b[k]).min(c[k]).floor().max(0.0) as usize);
            let hi = [0, 1].map(|k| a[k].max(b[k]).max(c[k]).ceil().min(n as f64 - 1.0) as usize);
            for y in lo[1]..=hi[1].max(lo[1]).min(n - 1) {
                for x in lo[0]..=hi[0].max(lo[0]).min(n - 1) {
                    let q = [x as f64 + 0.5, y as f64 + 0.5];
                    let u = ((q[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (q[1] - a[1])) / area;
                    let v = ((b[0] - a[0]) * (q[1] - a[1]) - (q[0] - a[0]) * (b[1] - a[1])) / area;
                    let w = [1.0 - u - v, u, v].map(|w| w as f32);
                    if w.iter().any(|w| *w < 0.0) {
                        continue;
                    }
                    let of = |f: &dyn Fn(usize) -> f32| (0..3).map(|k| f(k) * w[k]).sum::<f32>();
                    let z = of(&|k| p[k][2]);
                    let dot = &mut dots[y * n + x];
                    if z <= dot.z {
                        continue;
                    }
                    let mut c = [m.base_color[0], m.base_color[1], m.base_color[2]];
                    if let (Some(s), false) = (&skins[mesh.material], mesh.uvs.is_empty()) {
                        let u = of(&|k| mesh.uvs[t[k]][0]).rem_euclid(1.0);
                        let v = (of(&|k| mesh.uvs[t[k]][1]) + shift).rem_euclid(1.0);
                        let i = ((v * s.h as f32) as usize).min(s.h - 1) * s.w
                            + ((u * s.w as f32) as usize).min(s.w - 1);
                        let px = s.px[i];
                        if m.cutoff > 0.0 && px[3] < m.cutoff {
                            continue;
                        }
                        (0..3).for_each(|k| c[k] *= px[k]);
                    }
                    let mut way = [0, 1, 2].map(|j| of(&|k| turned(mesh.normals[t[k]])[j]));
                    if way[2] < 0.0 {
                        way[2] *= -0.5;
                    }
                    *dot = Dot { z, c, n: way };
                }
            }
        }
    }
    dots
}

/// How much leaf there is in each part of its space, to know how much light
/// comes in.
struct Air {
    half: P2,
    leaf: Vec<f32>,
}

/// Parts along each side.
const PARTS: usize = 22;

impl Air {
    fn part(&self, p: [f64; 3]) -> Option<usize> {
        let n = PARTS as f64;
        let i = [p[0] / self.half[0], p[1] / self.half[1] * 2.0 - 1.0, p[2] / self.half[0]]
            .map(|x| (x * 0.5 + 0.5) * n);
        i.iter()
            .all(|x| (0.0..n).contains(x))
            .then(|| (i[1] as usize * PARTS + i[2] as usize) * PARTS + i[0] as usize)
    }

    /// Of the light's own frame: x right, y up, z to the one who looks.
    fn new(plant: &Plant, side: usize, half: P2) -> Air {
        let mut air = Air { half, leaf: vec![0.0; PARTS * PARTS * PARTS] };
        let room = half[0] * 2.0 * half[0] * 2.0 * half[1] / (PARTS * PARTS * PARTS) as f64;
        for mesh in plant.scene.nodes.iter().flat_map(|n| &n.meshes) {
            // Of a picture with holes about half is there.
            let share = if plant.scene.materials[mesh.material].cutoff > 0.0 { 0.45 } else { 1.0 };
            for t in mesh.indices.as_chunks::<3>().0 {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| {
                    let p = mesh.positions[i as usize].map(f64::from);
                    if side == 0 { v(p[0], p[1], p[2]) } else { v(-p[2], p[1], p[0]) }
                });
                let area = (b - a).cross(c - a).len() * 0.5 * share;
                let mid = (a + b + c) * (1.0 / 3.0);
                if let Some(i) = air.part([mid.x, mid.y, mid.z]) {
                    air.leaf[i] += (area / room) as f32;
                }
            }
        }
        air
    }

    /// The share of the sun that comes to a place.
    fn light(&self, p: [f64; 3]) -> f32 {
        let step = self.half[0].min(self.half[1]) / 9.0;
        let sum: f64 = (0..16)
            .map_while(|k| {
                let d = (k as f64 + 0.6) * step;
                self.part([p[0] + 0.30 * d, p[1] + 0.84 * d, p[2] + 0.45 * d])
            })
            .map(|i| f64::from(self.leaf[i]) * step)
            .sum();
        (-0.62 * sum).exp() as f32
    }
}

/// Two crossed quads, seen from both sides, out of a light version.
pub fn make(s: &Spec, far: &Plant) -> Result<Plant, String> {
    let skins = skins(&far.scene)?;
    let points = || far.scene.nodes.iter().flat_map(|n| &n.meshes).flat_map(|m| &m.positions);
    let half = [
        points().fold(0.02f64, |a, p| a.max(f64::from(p[0].abs().max(p[2].abs())))),
        points().fold(0.02f64, |a, p| a.max(f64::from(p[1]))),
    ];
    let n = CELL * FINE;
    let all: Vec<Vec<Dot>> =
        (0..SEASONS * 2).map(|k| seen(far, &skins, k / 2, k % 2, half)).collect();
    let (w, h) = (CELL * 2, CELL * SEASONS);
    let air = [0, 1].map(|side| Air::new(far, side, half));
    let at = |px: usize, py: usize| -> ([f32; 3], f32, V) {
        let dots = &all[py / CELL * 2 + px / CELL];
        let (mut c, mut way, mut there) = ([0.0f32; 3], V::default(), 0.0f32);
        for j in 0..FINE {
            for i in 0..FINE {
                let dot = &dots[((py % CELL) * FINE + j) * n + (px % CELL) * FINE + i];
                if dot.z == f32::MIN {
                    continue;
                }
                there += 1.0;
                let place = |k: usize, i: usize| ((k % CELL) * FINE + i) as f64 / n as f64;
                let x = (place(px, i) - 0.5) * 2.0 / FILL * half[0];
                let y = (1.0 - place(py, j) - 0.5 * (1.0 - FILL)) / FILL * half[1];
                let k = 0.11 + 0.71 * air[px / CELL].light([x, y, f64::from(dot.z)]);
                (0..3).for_each(|i| c[i] += dot.c[i] * k);
                way += v(f64::from(dot.n[0]), f64::from(dot.n[1]), f64::from(dot.n[2]));
            }
        }
        if there == 0.0 {
            return ([-1.0; 3], 0.0, v(0.0, 0.0, 1.0));
        }
        (c.map(|c| c / there), there / (FINE * FINE) as f32, (way + v(0.0, 0.0, 1e-6)).unit())
    };
    let (mut color, mut relief) = (Picture::new(w, h), Picture::new(w, h));
    let mut alpha = vec![0.0f32; w * h];
    rows(&mut color.px, w, |y, row| row.iter_mut().enumerate().for_each(|(x, o)| *o = at(x, y).0));
    rows(&mut alpha, w, |y, row| row.iter_mut().enumerate().for_each(|(x, o)| *o = at(x, y).1));
    rows(&mut relief.px, w, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let n = at(x, y).2;
            *o = [n.x, n.y, n.z].map(|c| (c * 0.5 + 0.5) as f32);
        }
    });
    for season in 0..SEASONS {
        // Holes take the colour of what is round them, for when it is small.
        let own = season * CELL * w..(season + 1) * CELL * w;
        let (mut sum, mut many) = ([0.0f32; 3], 0.0f32);
        for i in own.clone().filter(|i| alpha[*i] > 0.0) {
            (0..3).for_each(|c| sum[c] += color.px[i][c] * alpha[i]);
            many += alpha[i];
        }
        let mean = sum.map(|c| c / many.max(1e-6));
        for px in color.px[own].iter_mut().filter(|px| px[0] < 0.0) {
            *px = mean;
        }
    }
    let made = match s.season.as_str() {
        "spring" => 0,
        "autumn" => 2,
        "winter" => 4,
        _ => 1,
    };
    let mut mesh = Mesh::default();
    for (side, back) in [(0, false), (0, true), (1, false), (1, true)] {
        let (right, front) = if side == 0 {
            (v(1.0, 0.0, 0.0), v(0.0, 0.0, 1.0))
        } else {
            (v(0.0, 0.0, -1.0), v(1.0, 0.0, 0.0))
        };
        let base = mesh.p.len() as u32;
        for t in [0.0, 1.0] {
            for k in [-1.0, 1.0] {
                let up = (t - 0.5 * (1.0 - FILL)) * half[1] / FILL;
                let p = right * (k * half[0] / FILL) + Y * up;
                let uv =
                    [(side as f64 + 0.5 + k * 0.5) / 2.0, (made as f64 + 1.0 - t) / SEASONS as f64];
                let sway = Sway { bough: 0.25 * t, limb: side as f64 * 0.3, leaf: 0.0, own: 0.99 };
                // Lit from above like a crown, whichever way one looks.
                let out = if back { front * -1.0 } else { front };
                mesh.point(p, (out * 0.45 + Y).unit(), uv, sway);
            }
        }
        let q = [base, base + 1, base + 3, base + 2];
        mesh.q.push(if back { [q[3], q[2], q[1], q[0]] } else { q });
    }
    let through =
        far.scene.materials.iter().filter_map(|m| m.plant.as_ref()).find(|p| p.kind != "wood");
    let mut scene = Scene { name: s.name.clone(), ..Scene::default() };
    let png = |name: &str, bytes: Vec<u8>, mime| SceneTexture { name: name.into(), bytes, mime };
    scene.textures.push(png("plant", color.png(&alpha, true)?, "image/png"));
    scene.textures.push(png("plant_relief", relief.jpeg(false, 86)?, "image/jpeg"));
    scene.materials.push(SceneMaterial {
        name: "plant card".into(),
        base_color: [1.0; 4],
        base_color_texture: Some(0),
        normal_texture: Some(1),
        roughness: 1.0,
        cutoff: 0.4,
        plant: Some(ScenePlant {
            kind: "leaf",
            through: through.map_or([0.0; 3], |p| p.through.map(|x| x * 0.5)),
            under: [1.0; 3],
            seasons: SEASONS as u32,
            season: made,
            gone: [0.0; 5],
            wind: s.wind as f32,
        }),
        ..SceneMaterial::default()
    });
    let mesh: SceneMesh = mesh.scene("plant", 0);
    let size = [half[0] * 2.0, half[1], half[0] * 2.0].map(|x| x as f32);
    scene.nodes.push(SceneNode {
        name: s.name.clone(),
        meshes: vec![mesh],
        ..SceneNode::default()
    });
    Ok(Plant { scene, quads: 4, points: 16, leaves: 0, parts: [0, 0, 0, 4], size })
}
