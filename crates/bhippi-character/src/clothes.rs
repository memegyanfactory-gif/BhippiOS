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
    /// Keeps a face by its middle (dm, the data's body).
    keep: fn(V3) -> bool,
    /// Off the skin, in metres.
    loose: f32,
    thick: f32,
    /// How much looser it hangs lower down, in metres.
    hang: f32,
    /// Rounds of evening out: folds of the body stop showing.
    even: usize,
    pub twill: bool,
    pub leather: bool,
    pub color: &'static str,
}

impl Cut {
    fn top(&self) -> bool {
        matches!(self.name, "tank-top" | "t-shirt" | "long-sleeve")
    }
}

const PLAIN: Cut = Cut {
    name: "",
    about: "",
    group: "helper-tights",
    keep: |_| false,
    loose: 0.012,
    thick: 0.0022,
    hang: 0.0,
    even: 12,
    twill: false,
    leather: false,
    color: "#d9d9d6",
};

pub(crate) const CUTS: [Cut; 9] = [
    Cut {
        name: "underwear",
        about: "briefs",
        keep: |p| (-0.75..0.55).contains(&p[1]) && p[0].abs() < 1.6,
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
        keep: |p| {
            let wide = if p[1] < 4.1 { 2.1 } else { 1.25 };
            (-0.1..5.75).contains(&p[1]) && p[0].abs() < wide
        },
        loose: 0.005,
        ..PLAIN
    },
    Cut {
        name: "t-shirt",
        about: "short sleeves",
        keep: |p| p[1] > -0.1 && p[0].abs() < 2.35 && p[1] < 5.85,
        ..PLAIN
    },
    Cut {
        name: "long-sleeve",
        about: "sleeves to the wrist",
        keep: |p| p[1] > -0.1 && p[1] < 5.85 && !(p[0].abs() > 1.6 && p[1] < 0.0),
        color: "#5b6b7c",
        ..PLAIN
    },
    Cut {
        name: "leggings",
        about: "tight, waist to ankle",
        keep: |p| (-7.6..0.6).contains(&p[1]) && p[0].abs() < 2.7,
        loose: 0.0025,
        thick: 0.0014,
        even: 1,
        color: "#2a2c33",
        ..PLAIN
    },
    Cut {
        name: "trousers",
        about: "jeans, waist to ankle",
        keep: |p| (-7.75..0.55).contains(&p[1]) && p[0].abs() < 2.7,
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
        keep: |p| (-3.6..0.55).contains(&p[1]) && p[0].abs() < 2.7,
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
        keep: |p| p[1] > -4.2,
        loose: 0.006,
        even: 2,
        color: "#7a3344",
        ..PLAIN
    },
    Cut {
        name: "shoes",
        about: "low shoes with a flat sole",
        keep: |p| p[1] < -7.45,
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

/// Cuts one garment for this person.
pub(crate) fn sew(head: &Head, cut: &Cut) -> (GlbAsset, Hold) {
    let mut hold = Vec::new();
    let size = head.size;
    let mut cloth = Cloth::new(head, head.human.quads(cut.group));
    cloth.finer();
    cloth.quads.retain(|q| {
        let sum = q.iter().fold([0.0; 3], |s, (p, _)| add(s, cloth.base[usize::from(*p)]));
        (cut.keep)(mul(sum, 0.25))
    });
    let Cloth { base, on, mut at, uvs, quads } = cloth;
    let mut out = GlbAsset { name: cut.name.into(), ..GlbAsset::default() };
    if quads.is_empty() {
        return (out, Hold::Skin(hold));
    }
    let body = Surface::new(head.points, head.normals, head.used, 0.03 * size);
    // Who sits next to whom.
    let mut near: Vec<Vec<usize>> = vec![Vec::new(); at.len()];
    let mut edges = HashMap::new();
    for q in &quads {
        for i in 0..4 {
            let (a, b) = (usize::from(q[i].0), usize::from(q[(i + 1) % 4].0));
            if a != b {
                near[a].push(b);
                near[b].push(a);
                *edges.entry((a.min(b), a.max(b))).or_insert(0) += 1;
            }
        }
    }
    let mut hem = vec![false; at.len()];
    let mut rim: Vec<Vec<usize>> = vec![Vec::new(); at.len()];
    for ((a, b), n) in &edges {
        if *n == 1 {
            (hem[*a], hem[*b]) = (true, true);
            rim[*a].push(*b);
            rim[*b].push(*a);
        }
    }
    let ids: Vec<usize> = (0..at.len()).filter(|i| !near[*i].is_empty()).collect();
    for round in 0..=cut.even {
        if round > 0 {
            let old = at.clone();
            for &i in &ids {
                // A hem is evened along itself only.
                let kin = if hem[i] { &rim[i] } else { &near[i] };
                let sum = kin.iter().fold([0.0; 3], |s, n| add(s, old[*n]));
                at[i] = lerp(old[i], mul(sum, 1.0 / kin.len().max(1) as f32), 0.5);
            }
        }
        for &i in &ids {
            // Tops hang over whatever is worn below.
            let over = if cut.top() { 0.006 * smooth(1.2, 0.5, base[i][1]) } else { 0.0 };
            let hang = cut.hang * smooth(-1.0, -6.0, base[i][1]) + over;
            at[i] = body.outside(at[i], (cut.loose + hang) * size).0;
        }
    }
    if cut.leather {
        // A flat sole, a little wider than the foot.
        for &i in &ids {
            if at[i][1] < 0.016 * size {
                at[i][1] = 0.0;
            }
        }
    }
    // Last a hem is evened alone, so that no corner of a face sticks out.
    for _ in 0..if cut.leather { 0 } else { 6 } {
        let old = at.clone();
        for &i in ids.iter().filter(|i| hem[**i]) {
            let kin: Vec<_> = rim[i].iter().map(|n| old[*n]).collect();
            let sum = kin.iter().fold([0.0; 3], |s, n| add(s, *n));
            at[i] = lerp(old[i], mul(sum, 1.0 / kin.len().max(1) as f32), 0.5);
        }
    }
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
