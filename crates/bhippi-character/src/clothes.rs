//! Clothes cut from the data's tight suit and skirt: each a closed shell of
//! its own with a hem, off the skin all over.

use std::collections::HashMap;

use bhippi_formats::glb::GlbAsset;

use crate::data::Quad;
use crate::hair::Head;
use crate::math::*;
use crate::rig::Hold;
use crate::surface::{Surface, normals};

pub(crate) struct Cut {
    pub name: &'static str,
    pub about: &'static str,
    group: &'static str,
    /// How far inside its edges a place lies, below 0 outside (dm, the
    /// data's body).
    inside: fn(V3) -> f32,
    /// Off the skin, in metres.
    loose: f32,
    thick: f32,
    /// How much looser it hangs lower down, in metres.
    hang: f32,
    /// Rounds of evening out: folds of the body stop showing.
    even: usize,
    /// How deep its folds are, 1 as in a cotton shirt.
    folds: f32,
    pub twill: bool,
    pub leather: bool,
    pub color: &'static str,
}

impl Cut {
    fn top(&self) -> bool {
        matches!(self.name, "tank-top" | "t-shirt" | "long-sleeve")
    }
}

fn least(all: [f32; 3]) -> f32 {
    all[0].min(all[1]).min(all[2])
}

/// Outside a round neckline, this much wider than a crew neck.
fn neck(p: V3, wider: f32) -> f32 {
    if p[1] < 4.5 { 9.0 } else { (p[0] * p[0] + p[2] * p[2]).sqrt() - 0.8 - wider }
}

/// How far along the arm from the middle of the body, for a cut across it.
fn along_arm(p: V3) -> f32 {
    p[0].abs() * 0.77 - p[1] * 0.64
}

/// Above a sleeve's end; the rest of the body has none.
fn sleeve(p: V3, end: f32) -> f32 {
    if p[0].abs() > if p[1] > 2.6 { 1.4 } else { 2.3 } { end - along_arm(p) } else { 9.0 }
}

const PLAIN: Cut = Cut {
    name: "",
    about: "",
    group: "helper-tights",
    inside: |_| -1.0,
    loose: 0.012,
    thick: 0.0022,
    hang: 0.0,
    even: 12,
    folds: 1.0,
    twill: false,
    leather: false,
    color: "#d9d9d6",
};

pub(crate) const CUTS: [Cut; 9] = [
    Cut {
        name: "underwear",
        about: "briefs",
        inside: |p| least([p[1] + 0.75, 0.55 - p[1], 1.6 - p[0].abs()]),
        folds: 0.0,
        loose: 0.002,
        thick: 0.0012,
        even: 1,
        color: "#3a3d42",
        ..PLAIN
    },
    Cut {
        name: "tank-top",
        about: "no sleeves",
        // Narrow at the shoulders, whole below the armpits.
        inside: |p| {
            let wide = mix(2.3, 1.2, smooth(3.8, 4.5, p[1]));
            least([p[1] + 0.1, neck(p, 0.22), wide - p[0].abs()])
        },
        folds: 0.6,
        loose: 0.005,
        ..PLAIN
    },
    Cut {
        name: "t-shirt",
        about: "short sleeves",
        inside: |p| least([p[1] + 0.1, neck(p, 0.0), sleeve(p, -0.35)]),
        loose: 0.009,
        ..PLAIN
    },
    Cut {
        name: "long-sleeve",
        about: "sleeves to the wrist",
        inside: |p| least([p[1] + 0.1, neck(p, 0.0), 9.0]),
        loose: 0.009,
        color: "#5b6b7c",
        ..PLAIN
    },
    Cut {
        name: "leggings",
        about: "tight, waist to ankle",
        inside: |p| least([p[1] + 7.6, 0.6 - p[1], 2.7 - p[0].abs()]),
        folds: 0.0,
        loose: 0.0025,
        thick: 0.0014,
        even: 1,
        color: "#2a2c33",
        ..PLAIN
    },
    Cut {
        name: "trousers",
        about: "jeans, waist to ankle",
        inside: |p| least([p[1] + 7.75, 0.55 - p[1], 2.7 - p[0].abs()]),
        loose: 0.007,
        thick: 0.0024,
        hang: 0.022,
        even: 14,
        twill: true,
        color: "#3b4657",
        ..PLAIN
    },
    Cut {
        name: "shorts",
        about: "waist to above the knee",
        inside: |p| least([p[1] + 3.6, 0.55 - p[1], 2.7 - p[0].abs()]),
        loose: 0.008,
        hang: 0.03,
        even: 14,
        twill: true,
        color: "#6b6350",
        ..PLAIN
    },
    Cut {
        name: "skirt",
        about: "waist to the knee",
        group: "helper-skirt",
        inside: |p| p[1] + 4.2,
        loose: 0.006,
        even: 2,
        color: "#7a3344",
        ..PLAIN
    },
    Cut {
        name: "shoes",
        about: "low shoes with a flat sole",
        inside: |p| -7.45 - p[1],
        folds: 0.0,
        loose: 0.007,
        thick: 0.003,
        even: 12,
        leather: true,
        color: "#2b2622",
        ..PLAIN
    },
];

/// The part of the data a garment is cut from, with points of its own.
struct Cloth {
    /// The data's points each lies between.
    on: Vec<[(u16, f32); 4]>,
    /// As the data has them (dm), and on this person (metres).
    base: Vec<V3>,
    at: Vec<V3>,
    uvs: Vec<[f32; 2]>,
    quads: Vec<Quad>,
}

/// Half of each mix, the lightest left out past four.
fn between(a: [(u16, f32); 4], b: [(u16, f32); 4]) -> [(u16, f32); 4] {
    let mut all: Vec<(u16, f32)> = a.into_iter().chain(b).map(|(p, w)| (p, w * 0.5)).collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    [all[0], all[1], all[2], all[3]]
}

impl Cloth {
    fn new(head: &Head, from: &[Quad]) -> Self {
        let mut own = Self { on: vec![], base: vec![], at: vec![], uvs: vec![], quads: vec![] };
        let (mut points, mut uvs) = (HashMap::new(), HashMap::new());
        for q in from {
            own.quads.push(q.map(|(p, uv)| {
                let p = *points.entry(p).or_insert_with(|| {
                    own.on.push([(p, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)]);
                    own.base.push(head.base[usize::from(p)]);
                    own.at.push(head.points[usize::from(p)]);
                    own.at.len() as u16 - 1
                });
                let uv = *uvs.entry(uv).or_insert_with(|| {
                    own.uvs.push(head.human.uvs[usize::from(uv)]);
                    own.uvs.len() as u16 - 1
                });
                (p, uv)
            }));
        }
        own
    }

    /// Four faces for each, so that hems and folds are smooth.
    fn finer(&mut self) {
        let (mut points, mut uvs) = (HashMap::new(), HashMap::new());
        let mut out = Vec::with_capacity(self.quads.len() * 4);
        for q in std::mem::take(&mut self.quads) {
            let half = |own: &mut Self, a: (u16, u16), b: (u16, u16)| {
                let p = *points.entry((a.0.min(b.0), a.0.max(b.0))).or_insert_with(|| {
                    let (i, j) = (usize::from(a.0), usize::from(b.0));
                    own.on.push(between(own.on[i], own.on[j]));
                    own.base.push(lerp(own.base[i], own.base[j], 0.5));
                    own.at.push(lerp(own.at[i], own.at[j], 0.5));
                    own.at.len() as u16 - 1
                });
                let uv = *uvs.entry((a.1.min(b.1), a.1.max(b.1))).or_insert_with(|| {
                    let (i, j) = (own.uvs[usize::from(a.1)], own.uvs[usize::from(b.1)]);
                    own.uvs.push([(i[0] + j[0]) * 0.5, (i[1] + j[1]) * 0.5]);
                    own.uvs.len() as u16 - 1
                });
                (p, uv)
            };
            let mut half = half;
            let e: [(u16, u16); 4] = std::array::from_fn(|i| half(self, q[i], q[(i + 1) % 4]));
            let middle = half(self, e[0], e[2]);
            for i in 0..4 {
                out.push([q[i], e[i], middle, e[(i + 3) % 4]]);
            }
        }
        self.quads = out;
    }
}

/// Who sits next to whom, and where the edges are.
struct Kin {
    near: Vec<Vec<usize>>,
    /// Neighbours along the edge; none for what is not on it.
    rim: Vec<Vec<usize>>,
    edges: HashMap<(usize, usize), usize>,
    ids: Vec<usize>,
}

impl Kin {
    fn new(count: usize, quads: &[Quad]) -> Self {
        let (mut near, mut rim) = (vec![Vec::new(); count], vec![Vec::new(); count]);
        let mut edges = HashMap::new();
        for q in quads {
            for i in 0..4 {
                let (a, b) = (usize::from(q[i].0), usize::from(q[(i + 1) % 4].0));
                if a != b {
                    near[a].push(b);
                    near[b].push(a);
                    *edges.entry((a.min(b), a.max(b))).or_insert(0) += 1;
                }
            }
        }
        for ((a, b), _) in edges.iter().filter(|(_, n)| **n == 1) {
            rim[*a].push(*b);
            rim[*b].push(*a);
        }
        let ids = (0..count).filter(|i| !near[*i].is_empty()).collect();
        Self { near, rim, edges, ids }
    }

    /// Moves each halfway to the middle of its neighbours; a hem is evened
    /// along itself only.
    fn even(&self, at: &mut [V3], hem_only: bool) {
        let old = at.to_vec();
        for &i in &self.ids {
            let hem = !self.rim[i].is_empty();
            if hem_only && !hem {
                continue;
            }
            let kin = if hem { &self.rim[i] } else { &self.near[i] };
            let sum = kin.iter().fold([0.0; 3], |s, n| add(s, old[*n]));
            at[i] = lerp(old[i], mul(sum, 1.0 / kin.len().max(1) as f32), 0.5);
        }
    }
}

/// How far cloth stands off in folds (metres), at a place on the data's body.
fn folds(cut: &Cut, p: V3) -> f32 {
    let x = p[0].abs();
    let q = add(p, [p[0].signum() * 7.0, 0.0, 0.0]);
    let warp = (noise(mul(q, 1.1)) - 0.5) * 5.0;
    let patch = smooth(0.3, 0.65, noise(add(mul(q, 0.9), [19.0; 3])));
    let ridge = |v: f32| (0.5 + 0.5 * v.sin()).powi(3) * 2.3;
    let hump = |v: f32, at: f32, wide: f32| smooth(wide, 0.0, (v - at).abs());
    // Pulled lines that run out from a point.
    let star = |a: f32, b: f32, many: f32, far: f32| {
        let d = (a * a + b * b).sqrt();
        ridge(b.atan2(a) * many + warp * 0.8) * smooth(far, far * 0.25, d) * smooth(0.1, 0.45, d)
    };
    let round = p[0].atan2(p[2]);
    let deep = if cut.top() {
        let body = smooth(1.75, 1.45, x).max(smooth(3.0, 2.6, p[1]));
        let hang = ridge(round * 6.0 + warp) * smooth(3.4, 0.3, p[1]) * 0.0045;
        let waist = ridge(p[1] * 8.0 + x * 2.0 + warp * 1.5) * hump(p[1], 1.3, 1.1) * patch * 0.004;
        let pull = star(x - 1.45, p[1] - 4.1, 6.0, 1.7) * 0.005;
        let s = along_arm(p) + 1.9;
        let bend = 0.35 + 0.65 * hump(s, 2.7, 1.1);
        let arm = ridge(s * 7.5 + warp * 1.6) * bend * mix(0.4, 1.0, patch) * 0.0045;
        (hang + waist) * body + pull + arm * (1.0 - body)
    } else if cut.name == "skirt" {
        ridge(round * 7.0 + warp * 0.7) * smooth(0.0, -3.8, p[1]) * 0.009
    } else {
        let hips = star(x, p[1] + 0.75, 5.0, 1.8) * smooth(-0.3, -0.7, p[1]) * 0.004;
        let knee = ridge(p[1] * 8.5 + x * 2.0 + warp * 1.6) * hump(p[1], -3.9, 1.2) * 0.0045;
        let ankle = ridge(p[1] * 11.0 + warp * 1.8) * hump(p[1], -7.3, 1.1) * 0.006;
        let leg = ridge(round * 5.0 + p[1] * 0.8 + warp) * smooth(-0.9, -2.2, p[1]) * 0.0025;
        hips + (knee + ankle) * mix(0.45, 1.0, patch) + leg
    };
    deep * cut.folds
}

/// Moves a point of an edge to where the cut runs exactly.
fn to_the_cut(cut: &Cut, base: &mut V3) -> V3 {
    let from = *base;
    for _ in 0..3 {
        let f = (cut.inside)(*base);
        if f.abs() > 0.3 {
            // An edge of the data's own, such as a wrist.
            return [0.0; 3];
        }
        let slope: V3 = std::array::from_fn(|k| {
            let mut p = *base;
            p[k] += 0.01;
            ((cut.inside)(p) - f) / 0.01
        });
        *base = sub(*base, mul(slope, f / dot(slope, slope).max(0.05)));
    }
    sub(*base, from)
}

/// Cuts one garment for this person.
pub(crate) fn sew(head: &Head, cut: &Cut) -> (GlbAsset, Hold) {
    let mut hold = Vec::new();
    let size = head.size;
    let mut cloth = Cloth::new(head, head.human.quads(cut.group));
    cloth.finer();
    let within = |cloth: &Cloth, q: &Quad, more: f32| {
        let sum = q.iter().fold([0.0; 3], |s, (p, _)| add(s, cloth.base[usize::from(*p)]));
        (cut.inside)(mul(sum, 0.25)) > -more
    };
    let mut quads = std::mem::take(&mut cloth.quads);
    quads.retain(|q| within(&cloth, q, if cut.leather { 0.0 } else { 0.35 }));
    cloth.quads = quads;
    if cloth.quads.is_empty() {
        return (GlbAsset { name: cut.name.into(), ..GlbAsset::default() }, Hold::Skin(hold));
    }
    let body = Surface::new(head.points, head.normals, head.used, 0.03 * size);
    let off = |base: V3| {
        // Tops hang over whatever is worn below.
        let over = if cut.top() { 0.006 * smooth(1.2, 0.5, base[1]) } else { 0.0 };
        (cut.loose + cut.hang * smooth(-1.0, -6.0, base[1]) + over) * size
    };
    let mut kin = Kin::new(cloth.at.len(), &cloth.quads);
    for round in 0..=cut.even {
        if round > 0 {
            kin.even(&mut cloth.at, false);
        }
        for &i in &kin.ids {
            cloth.at[i] = body.outside(cloth.at[i], off(cloth.base[i])).0;
        }
    }
    if cut.leather {
        // A flat sole, a little wider than the foot.
        for &i in &kin.ids {
            if cloth.at[i][1] < 0.016 * size {
                cloth.at[i][1] = 0.0;
            }
        }
    } else {
        // Finer still, for folds and for edges cut exactly.
        cloth.finer();
        let mut quads = std::mem::take(&mut cloth.quads);
        quads.retain(|q| within(&cloth, q, 0.0));
        cloth.quads = quads;
        kin = Kin::new(cloth.at.len(), &cloth.quads);
        for &i in kin.ids.iter().filter(|i| !kin.rim[**i].is_empty()) {
            let moved = to_the_cut(cut, &mut cloth.base[i]);
            cloth.at[i] = add(cloth.at[i], mul(moved, 0.1 * size));
        }
        for _ in 0..2 {
            kin.even(&mut cloth.at, false);
        }
        for _ in 0..4 {
            kin.even(&mut cloth.at, true);
        }
        let ways = normals(&cloth.at, &cloth.quads);
        for &i in &kin.ids {
            // A hem is sewn double, so it stands out a little.
            let hem = if kin.rim[i].is_empty() { 0.0 } else { 0.0012 * cut.folds };
            let out = folds(cut, cloth.base[i]) + hem;
            let at = add(cloth.at[i], mul(ways[i], out * size));
            cloth.at[i] = body.outside(at, off(cloth.base[i]) * 0.8).0;
        }
    }
    let Cloth { on, at, uvs, quads, .. } = cloth;
    let edges = kin.edges;
    let mut out = GlbAsset { name: cut.name.into(), ..GlbAsset::default() };
    let ways = normals(&at, &quads);
    let mut first = HashMap::new();
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for uv in quads.iter().flatten().map(|(_, uv)| uvs[usize::from(*uv)]) {
        for k in 0..2 {
            (lo[k], hi[k]) = (lo[k].min(uv[k]), hi[k].max(uv[k]));
        }
    }
    let mut corner = |out: &mut GlbAsset, (p, uv): (u16, u16), inner: bool| {
        *first.entry((p, uv, inner)).or_insert_with(|| {
            let i = usize::from(p);
            let deep = if inner { cut.thick * size } else { 0.0 };
            out.positions.push(sub(at[i], mul(ways[i], deep)));
            hold.push(on[i]);
            out.normals.push(if inner { mul(ways[i], -1.0) } else { ways[i] });
            // The whole body's suit is about two metres of cloth.
            let uv = uvs[usize::from(uv)];
            out.uvs.push(if cut.leather {
                // The sole wears the picture's lower half.
                [uv[0], if at[i][1] < 0.012 * size { 0.8 } else { 0.25 }]
            } else {
                uv.map(|v| v * 36.0)
            });
            out.positions.len() as u32 - 1
        })
    };
    for q in &quads {
        let o = q.map(|c| corner(&mut out, c, false));
        let i = q.map(|c| corner(&mut out, c, true));
        out.indices.extend([o[0], o[1], o[2], o[0], o[2], o[3]]);
        out.indices.extend([i[2], i[1], i[0], i[3], i[2], i[0]]);
        for k in 0..4 {
            let (a, b) = (usize::from(q[k].0), usize::from(q[(k + 1) % 4].0));
            if edges.get(&(a.min(b), a.max(b))) == Some(&1) {
                let n = (k + 1) % 4;
                out.indices.extend([o[k], i[k], i[n], o[k], i[n], o[n]]);
            }
        }
    }
    (out, Hold::Skin(hold))
}
