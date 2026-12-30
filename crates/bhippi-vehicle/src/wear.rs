//! What use leaves on a vehicle: a film of dirt, grime in its corners,
//! streaks below everything water runs off, chipped edges, rust, faded tops,
//! soot, oil and tyre marks. It goes into the vehicle's own pictures for
//! colour, roughness and metal, so every program shows it. The live wear of a
//! game goes on top.

use std::collections::HashMap;

use crate::bake::{self, Hits};
use crate::math::*;
use crate::mats::{self, Mat};
use crate::mesh::Geo;
use crate::road::Road;
use crate::spec::{Mark, Spec};
use crate::tree::Tree;

type C = [f64; 3];

const DUST: C = [0.235, 0.196, 0.145];
const GRIME: C = [0.021, 0.0175, 0.0135];
const RUN: C = [0.052, 0.044, 0.034];
const SOOT: C = [0.0105, 0.0100, 0.0100];
const RUBBER: C = [0.0165, 0.0160, 0.0160];
const OIL: C = [0.0110, 0.0085, 0.0060];
const RUST: [C; 3] = [[0.040, 0.0150, 0.0080], [0.150, 0.0500, 0.0155], [0.330, 0.1230, 0.0340]];
const STAIN: C = [0.198, 0.0850, 0.0265];
const ALGAE: [C; 2] = [[0.0230, 0.0310, 0.0110], [0.070, 0.080, 0.036]];
const SALT: C = [0.55, 0.56, 0.54];

/// How a place looks.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Skin {
    pub color: C,
    pub rough: f64,
    pub metal: f64,
    /// How much of the lacquer is left.
    pub coat: f64,
}

impl Skin {
    /// Something that covers `k` of it.
    fn under(&mut self, k: f64, color: C, rough: f64, metal: f64) {
        let k = k.clamp(0.0, 1.0);
        self.color = mix3(self.color, color, k);
        self.rough = mix(self.rough, rough, k);
        self.metal = mix(self.metal, metal, k);
        self.coat *= 1.0 - k;
    }
}

fn mix3(a: C, b: C, t: f64) -> C {
    [0, 1, 2].map(|i| mix(a[i], b[i], t))
}

/// What is known of a place on the vehicle.
pub(crate) struct Spot {
    pub p: V,
    pub n: V,
    /// How much of the sky it sees, how much it stands out, how much the
    /// wheels throw at it: the guide map's three values.
    pub light: f64,
    pub edge: f64,
    pub mud: f64,
    /// How open it is close round it.
    pub near: f64,
    /// How far back along the way water runs something stands out; less than
    /// nothing: nothing near.
    pub below: f64,
    /// A house: whether what stands out there ends close by, how deep it is,
    /// and which colour the water has that runs off it.
    pub end: f64,
    pub deep: f64,
    pub bleed: u8,
    /// Metres to the nearest sharp edge of its sheet.
    pub rim: f64,
    pub m: Mat,
    /// A number of its own for each sheet, 0 to 1.
    pub sheet: f64,
    /// It turns: `p` is seen from its middle, the axle along x.
    pub wheel: bool,
}

/// Dark smoke from an outlet.
struct Smoke {
    at: V,
    dir: V,
    r: f64,
    long: f64,
}

/// One tyre's way over a deck, or a round place.
struct Trace {
    a: [f64; 2],
    b: [f64; 2],
    w: f64,
    k: f64,
    bend: f64,
    seed: f64,
    y: [f64; 2],
    /// 0 rubber, 1 oil, 2 burnt, 3 rust, 4 worn by feet.
    kind: u8,
}

/// A smear along a side: something soft was touched.
struct Rub {
    at: V,
    long: f64,
    tall: f64,
    k: f64,
    /// Along z, or along x.
    side: bool,
}

/// A road and the materials that wear as it does; whether each is paint.
pub(crate) type Paved = (std::sync::Arc<Road>, Vec<(Mat, bool)>);

/// How worn a vehicle is, and where.
pub(crate) struct Ways {
    pub none: bool,
    film: f64,
    grime: f64,
    streaks: f64,
    rust: f64,
    chips: f64,
    fade: f64,
    scuffs: f64,
    soot: f64,
    primer: C,
    bare: (C, f64, f64),
    dirt: C,
    /// How large its details are: a car is 1, a battleship about 7.
    pub unit: f64,
    /// Metres across one pixel.
    px: f64,
    /// The way water or air runs over it, and two ways square to that.
    pub flow: V,
    side: [V; 2],
    water: Option<f64>,
    band: f64,
    plates: bool,
    /// What never rusts.
    alloy: Vec<Mat>,
    road: bool,
    smokes: Vec<Smoke>,
    traces: Vec<Trace>,
    cells: HashMap<[i32; 2], Vec<u32>>,
    rubs: Vec<Rub>,
    house: Option<House>,
    /// A road's own wear, and which materials are asphalt (`true`: paint).
    pub asphalt: Option<Paved>,
}

/// What the weather does to a building, each 0 to 1.
struct House {
    tone: f64,
    damp: f64,
    moss: f64,
    salt: f64,
    cracks: f64,
    patches: f64,
    brittle: Vec<Mat>,
    /// Cloth and leaves: no rain runs down them.
    spare: Vec<Mat>,
    /// Grown stone and earth: nobody built or mended it.
    grown: Vec<Mat>,
    /// 1 rust, 2 copper, 3 lead.
    bleeds: Vec<(Mat, u8)>,
    foot: f64,
    /// Its own chance.
    seed: f64,
}

const CELL: f64 = 4.0;

/// Film, grime, streaks, rust, chips, fading, scuffs, soot: how much of each
/// a vehicle of this sort has after some years.
fn usual(category: &str) -> [f64; 8] {
    match category {
        "sports" => [0.24, 0.30, 0.02, 0.0, 0.08, 0.10, 0.16, 0.40],
        "offroad" => [0.52, 0.54, 0.20, 0.04, 0.24, 0.25, 0.42, 0.50],
        "trucks" => [0.62, 0.68, 0.52, 0.22, 0.36, 0.40, 0.55, 0.65],
        "bikes" => [0.26, 0.42, 0.04, 0.04, 0.14, 0.15, 0.28, 0.50],
        "army" => [0.56, 0.70, 0.46, 0.16, 0.48, 0.45, 0.56, 0.70],
        "planes" => [0.12, 0.46, 0.40, 0.0, 0.20, 0.30, 0.26, 0.60],
        "jets" => [0.12, 0.50, 0.46, 0.0, 0.20, 0.36, 0.30, 0.70],
        "helicopters" => [0.18, 0.50, 0.46, 0.0, 0.24, 0.36, 0.32, 0.70],
        "space" => [0.15, 0.55, 0.42, 0.0, 0.34, 0.36, 0.46, 0.80],
        "flying" => [0.16, 0.38, 0.16, 0.0, 0.12, 0.18, 0.20, 0.45],
        "boats" => [0.05, 0.40, 0.36, 0.06, 0.12, 0.26, 0.26, 0.45],
        "ships" => [0.05, 0.55, 0.78, 0.52, 0.34, 0.46, 0.36, 0.65],
        "machines" => [0.66, 0.72, 0.52, 0.30, 0.60, 0.40, 0.72, 0.70],
        _ => [0.30, 0.35, 0.05, 0.0, 0.08, 0.15, 0.16, 0.40],
    }
}

impl Ways {
    pub fn new(spec: &Spec, long: f64, px: f64, smokes: &[(V, V, f64)]) -> Result<Ways, String> {
        let w = &spec.wear;
        let k = w.level.unwrap_or(1.0).clamp(0.0, 1.5);
        // A house that is looked after, unless its settings say more.
        let u = if w.house {
            [0.12, 0.35, 0.42, 0.12, 0.15, 0.22, 0.10, 0.30]
        } else {
            usual(&spec.category)
        };
        let own = [&w.film, &w.grime, &w.streaks, &w.rust, &w.chips, &w.fade, &w.scuffs, &w.soot];
        let [film, grime, streaks, rust, chips, fade, scuffs, soot] =
            [0, 1, 2, 3, 4, 5, 6, 7].map(|i| {
                // Dust can lie thicker than on any road: up to 2.
                let most = if i == 0 { 2.0 } else { 1.0 };
                (own[i].unwrap_or(u[i]) * k).clamp(0.0, most)
            });
        let air = !spec.upright
            && matches!(spec.category.as_str(), "planes" | "jets" | "helicopters" | "space");
        let (primer, bare) = match spec.category.as_str() {
            "planes" | "jets" | "helicopters" | "space" | "flying" => {
                ([0.27, 0.30, 0.065], ([0.80, 0.81, 0.82], 0.36, 1.0))
            }
            "cars" | "sports" | "bikes" => ([0.27, 0.27, 0.275], ([0.42, 0.41, 0.40], 0.46, 1.0)),
            "boats" => ([0.45, 0.45, 0.43], ([0.52, 0.52, 0.50], 0.70, 0.0)),
            _ => ([0.150, 0.0430, 0.0270], ([0.40, 0.39, 0.38], 0.48, 1.0)),
        };
        let color = |s: &str, or: C| -> Result<C, String> {
            if s.is_empty() {
                return Ok(or);
            }
            Ok(mats::hex(s)
                .ok_or_else(|| format!("wear: {s} is not a colour like #aabbcc"))?
                .map(f64::from))
        };
        let unit = (long / 5.0).max(0.2).sqrt().clamp(0.45, 9.0);
        // Water runs down, the wind along an aircraft.
        let flow = if air { v(0.0, -0.22, -1.0).unit() } else { -Y };
        let one = if air { X } else { X.cross(flow).unit() };
        let mut out = Ways {
            none: film + grime + streaks + rust + chips + fade + scuffs + soot <= 0.0
                && w.marks.is_empty(),
            film,
            grime,
            streaks,
            rust,
            chips,
            fade,
            scuffs,
            soot,
            primer: color(&w.primer, primer)?,
            bare,
            dirt: color(&w.dirt, DUST)?,
            unit,
            px,
            flow,
            side: [flow.cross(one).unit(), one],
            water: spec
                .water
                .or_else(|| matches!(spec.category.as_str(), "boats" | "ships").then_some(0.0)),
            band: 0.10 * unit.powf(1.2),
            plates: spec.category == "ships" && long > 40.0,
            alloy: (w.alloy.iter())
                .map(|s| Mat::of(s).ok_or_else(|| format!("wear: there is no material {s}")))
                .collect::<Result<_, _>>()?,
            road: !spec.axles.is_empty(),
            smokes: Vec::new(),
            traces: Vec::new(),
            cells: HashMap::new(),
            rubs: Vec::new(),
            house: None,
            asphalt: None,
        };
        if w.house {
            let one = |x: Option<f64>, or: f64| (x.unwrap_or(or) * k).clamp(0.0, 1.0);
            let mat =
                |s: &String| Mat::of(s).ok_or_else(|| format!("wear: there is no material {s}"));
            out.house = Some(House {
                tone: one(w.tone, 0.55),
                damp: one(w.damp, 0.40),
                moss: one(w.moss, 0.25),
                salt: one(w.salt, 0.20),
                cracks: one(w.cracks, 0.12),
                patches: one(w.patches, 0.20),
                brittle: w.brittle.iter().map(mat).collect::<Result<_, _>>()?,
                spare: w.spare.iter().map(mat).collect::<Result<_, _>>()?,
                grown: (spec.skin.iter())
                    .filter(|(_, s)| crate::skins::grown(s.split(':').next().unwrap_or("")))
                    .filter_map(|(m, _)| Mat::of(m))
                    .collect(),
                bleeds: (w.bleeds.iter())
                    .map(|(m, what)| {
                        let kind = match what.as_str() {
                            "rust" => 1,
                            "copper" => 2,
                            "lead" => 3,
                            o => {
                                return Err(format!(
                                    "wear: {o} colours no water; rust, copper and lead do"
                                ));
                            }
                        };
                        Ok((mat(m)?, kind))
                    })
                    .collect::<Result<_, String>>()?,
                foot: w.foot,
                seed: (w.seed * 7.31).rem_euclid(97.0),
            });
            out.none = false;
        }
        for (at, dir, r) in smokes {
            out.smokes.push(Smoke { at: *at, dir: dir.unit(), r: *r, long: r * 9.0 });
        }
        for s in &w.smoke {
            let (at, dir) = (v(s[0], s[1], s[2]), v(s[3], s[4], s[5]));
            out.smokes.push(Smoke { at, dir: dir.unit(), r: s[6], long: s[7] });
        }
        let mut dice = Chance(977 + (w.seed * 1000.0) as u64);
        for m in &w.marks {
            out.mark(m, &mut dice)?;
        }
        for (i, t) in out.traces.iter().enumerate() {
            let more = t.w + t.bend.abs() + 0.3;
            let cell = |x: f64| (x / CELL).floor() as i32;
            for x in cell(t.a[0].min(t.b[0]) - more)..=cell(t.a[0].max(t.b[0]) + more) {
                for z in cell(t.a[1].min(t.b[1]) - more)..=cell(t.a[1].max(t.b[1]) + more) {
                    // Only cells near the line itself.
                    let mid = [(f64::from(x) + 0.5) * CELL, (f64::from(z) + 0.5) * CELL];
                    if across(mid, t.a, t.b).1.abs() < more + CELL * 0.75 {
                        out.cells.entry([x, z]).or_default().push(i as u32);
                    }
                }
            }
        }
        // A few smears at its corners, never the same on both sides.
        if out.road && scuffs > 0.0 && !air {
            let n = (scuffs * 9.0).round() as usize;
            for _ in 0..n {
                let s = if dice.next() < 0.5 { -1.0 } else { 1.0 };
                let end = if dice.next() < 0.5 { -1.0 } else { 1.0 };
                let side = dice.next() < 0.6;
                let l = long * 0.5;
                let z = end * l * mix(0.55, 0.96, dice.next());
                out.rubs.push(Rub {
                    at: v(s * mix(0.5, 0.95, dice.next()), mix(0.30, 0.72, dice.next()), z),
                    long: mix(0.10, 0.42, dice.next()) * unit,
                    tall: mix(0.012, 0.040, dice.next()) * unit,
                    k: mix(0.25, 0.8, dice.next()) * scuffs.sqrt(),
                    side,
                });
            }
        }
        Ok(out)
    }

    /// Makes the single traces of a mark.
    fn mark(&mut self, m: &Mark, dice: &mut Chance) -> Result<(), String> {
        let kind = match m.t.as_str() {
            "skid" => 0,
            "oil" => 1,
            "scorch" => 2,
            "rust" => 3,
            "walk" => 4,
            t => {
                return Err(format!(
                    "wear: there is no mark {t}; there are: skid, oil, scorch, rust, walk"
                ));
            }
        };
        let y = if m.y == [0.0; 2] { [-1e9, 1e9] } else { m.y };
        let n = m.n.max(1);
        let mut spread = |by: f64| (dice.next() + dice.next() + dice.next() - 1.5) / 1.5 * by;
        if m.p.len() < 2 {
            let at = m.p.first().copied().unwrap_or([m.at[0], m.at[2]]);
            for _ in 0..n {
                let (dx, dz) = (spread(m.spread), spread(m.spread));
                let r = m.r * (1.0 + spread(0.6));
                let p = [at[0] + dx, at[1] + dz];
                self.traces.push(Trace {
                    a: p,
                    b: p,
                    w: 2.0 * r,
                    k: m.k * (1.0 + spread(0.4)),
                    bend: 0.0,
                    seed: spread(400.0),
                    y,
                    kind,
                });
            }
            return Ok(());
        }
        for w in m.p.windows(2) {
            let (a, b) = (w[0], w[1]);
            let long = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt().max(1e-6);
            let along = [(b[0] - a[0]) / long, (b[1] - a[1]) / long];
            let left = [along[1], -along[0]];
            for _ in 0..n {
                // Where it touches, how far it goes, how it lies.
                let (from, to, off, turn) = if n > 1 {
                    let from = (spread(0.5) + 0.35).clamp(0.0, 0.85) * long;
                    let run = (0.12 + spread(0.5).abs() * 0.8) * long;
                    (from, (from + run).min(long), spread(m.spread), spread(m.spread * 0.35))
                } else {
                    (0.0, long, 0.0, 0.0)
                };
                let k = m.k * (0.55 + spread(0.9).abs());
                let bend = spread(m.bend);
                let half = m.track / 2.0;
                let wheels: &[f64] = if m.track > 0.0 { &[-1.0, 1.0] } else { &[0.0] };
                for s in wheels {
                    let at = |d: f64, more: f64| {
                        let o = off + more + s * half;
                        [a[0] + along[0] * d + left[0] * o, a[1] + along[1] * d + left[1] * o]
                    };
                    self.traces.push(Trace {
                        a: at(from, 0.0),
                        b: at(to, turn),
                        w: m.w,
                        k: k * (1.0 + spread(0.35)),
                        bend,
                        seed: spread(400.0),
                        y,
                        kind,
                    });
                }
            }
        }
        Ok(())
    }

    /// How far to look for something that streaks start at.
    pub fn run(&self) -> f64 {
        if self.house.is_some() { 2.4 } else { 0.36 * self.unit.powf(1.3) }
    }

    /// How far off the wall one looks up.
    fn step(&self) -> f64 {
        if self.house.is_some() { 0.016 } else { 0.0035 * self.unit.powf(1.2) }
    }

    /// Noise of `f` waves a metre, none finer than the picture can show.
    fn cloud(&self, p: V, f: f64, octaves: u32, seed: f64) -> f64 {
        let most = 0.7 / (f * self.px).max(1e-9);
        if most < 1.0 {
            return 0.5;
        }
        let o = octaves.min(1 + most.log2() as u32);
        clouds(p * f + v(seed, seed * 1.71, seed * 2.33), o, 0)
    }

    /// Noise drawn out along the way water runs.
    fn drawn(&self, s: &Spot, f: f64, along: f64, seed: f64) -> f64 {
        let f = f.min(0.6 / self.px.max(1e-9));
        let t = self.flow.cross(s.n);
        // Seen from one side or the other, hardly both: along the depth of a
        // rough face the noise would draw its heights like those on a map.
        let k = self.side.map(|u| t.dot(u).abs().powi(12) + 1e-9);
        let d = s.p.dot(self.flow) * along;
        let one = |h: f64, z: f64| clouds(v(h * f, d, z), 2, 0);
        (one(s.p.dot(self.side[0]), seed) * k[0] + one(s.p.dot(self.side[1]), seed + 9.7) * k[1])
            / (k[0] + k[1])
    }

    /// Round specks: which share of the cells has one.
    fn specks(&self, p: V, f: f64, share: f64, seed: f64) -> f64 {
        if share <= 0.0 || f * self.px > 0.6 {
            return 0.0;
        }
        let q = p * f + v(seed, seed * 0.7, seed * 1.9);
        let c = v(q.x.floor(), q.y.floor(), q.z.floor());
        let h = |k: f64| hash(c.x + k * 57.0, c.y, c.z);
        if h(1.0) > share {
            return 0.0;
        }
        let r = mix(0.10, 0.34, h(2.0) * h(3.0));
        let m = v(mix(r, 1.0 - r, h(4.0)), mix(r, 1.0 - r, h(5.0)), mix(r, 1.0 - r, h(6.0)));
        let d = (q - c - m).len();
        let soft = (f * self.px).max(0.05);
        1.0 - smooth(r - soft, r + soft * 0.3, d)
    }

    /// Fine scratches in all directions.
    fn lines(&self, s: &Spot, share: f64) -> f64 {
        let a = [s.n.x.abs(), s.n.y.abs(), s.n.z.abs()];
        let q = if a[1] >= a[0] && a[1] >= a[2] {
            [s.p.x, s.p.z]
        } else if a[0] >= a[2] {
            [s.p.z, s.p.y]
        } else {
            [s.p.x, s.p.y]
        };
        let mut most = 0.0f64;
        for (i, (turn, wide, long)) in
            [(0.23, 0.030, 0.26), (1.17, 0.052, 0.18), (2.51, 0.041, 0.34)].into_iter().enumerate()
        {
            let (sin, cos) = f64::sin_cos(turn);
            let (wide, long) = (wide * self.unit, long * self.unit);
            let (x, y) = (q[0] * cos + q[1] * sin, q[1] * cos - q[0] * sin);
            let row = (y / wide).floor();
            let shift = hash(row, i as f64, 3.0);
            let part = (x / long + shift).floor();
            let h = |k: f64| hash(row + k * 31.0, part, i as f64 + 11.0);
            if h(1.0) > share {
                continue;
            }
            let t = (x / long + shift - part - 0.5) / mix(0.18, 0.49, h(2.0));
            if t.abs() > 1.0 {
                continue;
            }
            let real = mix(0.0004, 0.0012, h(3.0)) * self.unit;
            let thick = real.max(self.px * 0.75);
            let mid = mix(0.2, 0.8, h(4.0)) + t * mix(-0.18, 0.18, h(5.0));
            let d = ((y / wide - row) - mid).abs() * wide;
            let on = (1.0 - smooth(thick * 0.4, thick, d)) * (1.0 - t.abs().powi(3));
            most = most.max(on * (real / thick).sqrt() * mix(0.5, 1.0, h(6.0)));
        }
        most
    }

    /// What weather leaves on grown stone: broad clouds, dark curtains where
    /// water comes down its steep sides, ochre where no rain reaches, dirt in
    /// its clefts and a damp foot. All its patterns are drawn in space, so
    /// that none follows the way a small face happens to look.
    fn grown(&self, h: &House, s: &Spot, was: Skin) -> Skin {
        let mut o = was;
        let (p, n) = (s.p, s.n);
        let q = p + v(h.seed, h.seed * 0.37, h.seed * 1.7);
        // Large on a cliff, small on a stone.
        let f = 1.0 / self.unit.clamp(0.45, 2.2);
        let (huge, big) = (self.cloud(q, 0.30 * f, 3, 3.0), self.cloud(q, 1.1 * f, 4, 13.0));
        let (mid, fine) = (self.cloud(q, 4.2 * f, 4, 31.0), self.cloud(q, 19.0, 3, 71.0));
        let (up, steep) = (smooth(0.25, 0.80, n.y), 1.0 - smooth(0.35, 0.80, n.y));
        let tone = 0.70 * (huge - 0.5) + 0.60 * (big - 0.5) + 0.40 * (mid - 0.5);
        o.color = o.color.map(|c| c * (1.0 + h.tone * tone).max(0.0));
        // Curtains, drawn out downwards.
        let down = |k: f64, long: f64, seed: f64| {
            let b = (self.cloud(q, 1.3 * f, 2, seed) - 0.5) * 0.5 / f;
            let p = v((q.x + b) * k * f, q.y * k * f / long, (q.z + b) * k * f);
            clouds(p + v(seed, seed * 1.7, seed * 0.3), 3, 0)
        };
        if self.streaks > 0.0 && steep > 0.0 {
            let k = 0.75 * smooth(0.50, 0.70, down(1.1, 9.0, 160.0))
                + 0.55 * smooth(0.52, 0.72, down(3.6, 13.0, 170.0));
            let k = k * steep * smooth(0.30, 0.62, huge) * (0.6 + 0.8 * mid);
            let g = (0.2126 * was.color[0] + 0.7152 * was.color[1] + 0.0722 * was.color[2]) * 0.34;
            let c = mix3([g * 0.98, g, g * 0.95], ALGAE[1], h.moss * 0.5);
            o.under((k * (0.35 + 0.9 * self.streaks)).min(0.85), c, 0.90, 0.0);
        }
        // Ochre in the dry.
        let dry = smooth(0.55, 0.25, s.light) * smooth(0.40, 0.62, big) * (1.0 - up);
        let c = [was.color[0] * 1.10, was.color[1] * 0.80, was.color[2] * 0.48];
        o.under(dry * h.tone * 0.55, c, 0.95, 0.0);
        let shut = 1.0 - s.near;
        let k = self.grime * smooth(0.18, 0.95, shut + 0.5 * (mid - 0.5) + 0.3 * (fine - 0.5));
        o.under(k * 0.60, RUN, 0.93, 0.0);
        // What looks up is bleached, and earth and dust stay on it.
        if up > 0.0 {
            let k = up * self.fade * 0.5;
            o.color = o.color.map(|c| mix(c, c * 1.18 + 0.012, k));
            let k = up * smooth(0.36, 0.66, 0.6 * mid + 0.4 * big);
            o.under(k * (0.10 + self.film * 1.2).min(0.7), self.dirt, 0.95, 0.0);
            let green = up * h.moss * smooth(0.44, 0.62, 0.5 * mid + 0.3 * fine + 0.2 * huge);
            o.under(green * 0.70, ALGAE[1], 0.96, 0.0);
        }
        let y = (p.y - h.foot) / (0.10 + 0.55 * big) * f;
        let wet = smooth(1.0, 0.15, y + 0.6 * (mid - 0.5)) * steep;
        o.under(wet * h.damp * 0.75, [0.050, 0.044, 0.032], 0.86, 0.0);
        o.color = o.color.map(|c| c.clamp(0.0, 1.0));
        o
    }

    /// What years of sun, rain and frost leave of a building's skin.
    fn weathered(&self, h: &House, s: &Spot, was: Skin) -> Skin {
        let mut o = was;
        let (p, n) = (s.p, s.n);
        let q = p + v(h.seed, h.seed * 0.37, h.seed * 1.7);
        let kind = mats::base(s.m).surface;
        let brittle = h.brittle.contains(&s.m);
        // Brick, stone, plaster, tiles: they drink water.
        let drinks = brittle || was.rough >= 0.9;
        let wall = 1.0 - smooth(0.30, 0.62, n.y.abs());
        let top = smooth(0.25, 0.70, n.y);
        let huge = self.cloud(q, 0.21, 3, 3.0);
        let big = self.cloud(q, 0.80, 4, 13.0);
        let mid = self.cloud(q, 3.3, 4, 31.0);
        let fine = self.cloud(q, 19.0, 3, 71.0);
        // Rows of `f` a metre along the wall, drawn out downwards.
        let col = |f: f64, slow: f64, seed: f64| self.drawn(s, f, slow, seed + h.seed);
        // Along the wall, whichever way it looks.
        let t = Y.cross(n);
        let t = if t.len() > 0.05 { t.unit() } else { X };
        let along = q.dot(t);

        // No wall is even: clouds, runs, and lifts of the scaffold.
        let lift = (p.y / 1.9 + 0.3 * (huge - 0.5)).floor();
        let mut tone = 0.90 * (huge - 0.5)
            + 0.85 * (big - 0.5)
            + 0.55 * (mid - 0.5)
            + 0.20 * (fine - 0.5)
            + 0.62 * wall * (col(1.3, 0.16, 500.0) - 0.5)
            + 0.05 * wall * (hash(lift, (n.x * 3.0).round(), (n.z * 3.0).round()) - 0.5)
            + 0.10 * (s.sheet - 0.5);
        // Mended places, their edges broken.
        if h.patches > 0.0 && wall > 0.5 && drinks {
            let (cw, ch) = (2.3, 1.7);
            let (a, b) = ((along / cw).floor(), (p.y / ch).floor());
            let r = |k: f64| hash(a + k * 17.0, b + k * 5.0, (n.x * 2.0).round() + k);
            if r(1.0) < h.patches * 0.30 {
                let mid_at = [mix(0.35, 0.65, r(2.0)), mix(0.35, 0.65, r(3.0))];
                let half = [mix(0.10, 0.34, r(4.0)) * cw, mix(0.10, 0.34, r(5.0)) * ch];
                let d = [
                    ((along / cw - a - mid_at[0]) * cw).abs() - half[0],
                    ((p.y / ch - b - mid_at[1]) * ch).abs() - half[1],
                ];
                let edge = d[0].max(d[1]) + 0.16 * (mid - 0.5) + 0.05 * (fine - 0.5);
                let on = 1.0 - smooth(-self.px, self.px * 1.5 + 0.006, edge);
                tone += on * h.patches.sqrt() * (0.42 * r(6.0) - 0.14);
                // A dark line where new meets old.
                tone -= 0.20 * h.patches * (1.0 - smooth(0.0, self.px + 0.012, edge.abs()));
            }
        }
        let warm = h.tone * (big + huge - 1.0) * 0.30;
        let k = (1.0 + h.tone * tone).max(0.0);
        o.color = [
            o.color[0] * k * (1.0 + warm * 0.35),
            o.color[1] * k,
            o.color[2] * k * (1.0 - warm * 0.55),
        ];
        o.rough *= 1.0 + 0.25 * h.tone * (mid - 0.5 + 0.6 * (fine - 0.5));

        // The sun bleaches what looks up and paint on the sunny side.
        if self.fade > 0.0 && kind != "metal" {
            let sun = top.max(0.45 * smooth(0.2, 0.9, n.z)) * smooth(0.25, 0.75, s.light);
            let k = self.fade * sun * (0.4 + 1.1 * (big - 0.25)).clamp(0.0, 1.0) * 0.45;
            let g = 0.2126 * o.color[0] + 0.7152 * o.color[1] + 0.0722 * o.color[2];
            o.color = mix3(o.color, [g * 1.12 + 0.02, g * 1.11 + 0.02, g * 1.08 + 0.018], k);
        }

        // Painted wood and iron: worn at the edges.
        if self.chips > 0.0 && !drinks && kind == "paint" {
            let width = 0.006f64.max(self.px * 0.9);
            let out = (-s.rim / width).exp().max(s.edge * 0.7);
            let foot = 0.25 * (1.0 - smooth(0.0, 0.6, p.y - h.foot));
            let x = out * 0.62 + foot + (mid - 0.5) * 0.7 + (fine - 0.5) * 0.9
                - (1.02 - self.chips * 0.72);
            let dark = was.color[1] < 0.03;
            let (under, r) = if dark && self.rust > 0.0 {
                (mix3(RUST[0], RUST[1], fine), 0.9)
            } else {
                ([0.235, 0.190, 0.140], 0.85)
            };
            // Where a texel is larger than a chip it is only a share of it.
            let coarse = (self.px / 0.008).clamp(1.0, 5.0);
            o.under(smooth(0.0, 0.06 * coarse, x) * 0.85 / coarse, under, r, 0.0);
        }

        // Bumped into and dragged about: short pale strokes, rubbed edges, a
        // foot that scraped over stone. Most of it on plastic and dull paint.
        if self.scuffs > 0.15 && !drinks && kind != "metal" {
            let line = self.lines(s, self.scuffs * 0.30);
            let width = 0.009f64.max(self.px);
            let out = (-s.rim / width).exp().max(s.edge * 0.8);
            let foot = 1.0 - smooth(0.02, 0.17, p.y - h.foot);
            let x = out * 0.60 + foot * 0.45 + (mid - 0.5) * 0.9 + (fine - 0.5) * 0.9
                - (1.06 - self.scuffs * 0.50);
            let k = (0.55 * line).max(smooth(0.0, 0.45, x));
            o.color = o.color.map(|c| mix(c, c * 1.5 + 0.050, 0.75 * k));
            o.rough = mix(o.rough, 0.78, 0.6 * k);
        }

        // Fine cracks that wander, thicker where it settled.
        if h.cracks > 0.0 && brittle && wall > 0.3 {
            let mut most = 0.0f64;
            for (f, seed, share) in [(0.55, 210.0, 1.0), (1.5, 260.0, 0.6)] {
                let bend = v(
                    self.cloud(q, 2.1, 3, seed) - 0.5,
                    self.cloud(q, 1.9, 3, seed + 9.0) - 0.5,
                    0.0,
                );
                let c = clouds(
                    (q + t * (bend.x * 0.55) + Y * (bend.y * 0.55)) * f + v(seed, 0.0, seed * 0.3),
                    2,
                    0,
                );
                let off = (c - 0.5).abs() / (f * 1.25);
                let real = mix(0.0012, 0.0042, big);
                let wide = real.max(self.px * 0.62);
                let here = smooth(
                    0.60 - 0.34 * h.cracks,
                    0.70 - 0.22 * h.cracks,
                    self.cloud(q, 0.37, 2, seed + 40.0),
                );
                let line = (1.0 - smooth(wide * 0.35, wide * 1.25, off)) * (real / wide).sqrt();
                most = most.max(line * here * share);
            }
            o.under(most * 0.85 * h.cracks.sqrt(), [0.030, 0.027, 0.023], 0.95, 0.0);
        }

        // Dirt that no rain reaches, and corners nobody sweeps.
        let shut = 1.0 - s.near;
        if self.soot > 0.0 {
            let dry = smooth(0.42, 0.06, s.light);
            let k = self.soot * dry * (0.35 + 1.1 * (0.6 * mid + 0.4 * big)).min(1.0);
            o.under(k * 0.50, [0.040, 0.036, 0.031], 0.93, 0.0);
        }
        if self.grime > 0.0 {
            let k = self.grime * smooth(0.22, 0.95, shut + 0.5 * (mid - 0.5) + 0.3 * (fine - 0.5));
            o.under(k * 0.66, RUN, 0.90, 0.0);
        }

        // Rain: it runs off sills, ledges and copings, most at their ends, and
        // leaves what it carried.
        let green = h.moss * smooth(0.42, 0.68, huge);
        let hangs = smooth(-0.45, -0.15, n.y) * smooth(0.96, 0.86, n.y);
        if self.streaks > 0.0 && hangs > 0.0 {
            // Many thin ones of different length, not a few broad bars.
            let (a, b, c) = (col(9.0, 0.22, 100.0), col(31.0, 0.45, 120.0), col(83.0, 0.9, 130.0));
            let lines = (0.62 * smooth(0.46, 0.80, a)
                + 0.50 * smooth(0.48, 0.82, b)
                + 0.34 * smooth(0.50, 0.85, c))
            .min(1.0);
            let broken = (0.55 + 0.9 * (0.5 * mid + 0.5 * fine)).clamp(0.5, 1.15);
            let some = smooth(0.34, 0.72, col(1.9, 0.0, 160.0));
            let mut line = 0.0f64;
            if s.below >= 0.0 {
                let long =
                    (0.10 + 1.10 * col(13.0, 0.0, 140.0).powi(2) + 0.30 * col(3.1, 0.0, 145.0))
                        .min(1.0);
                let far = (1.0 - s.below / (self.run() * long)).max(0.0);
                line = (lines * 0.92 + 0.10 * far)
                    * far.powf(0.9)
                    * (0.20 + 0.80 * some)
                    * (1.0 - 0.8 * s.deep);
                let ends = (0.30 * far + lines)
                    * (1.0 - s.below / (self.run() * mix(0.35, 1.0, long))).max(0.0);
                line = line.max(s.end * ends.min(1.0)) * broken;
                // The strip close under it stays dry and keeps its dust.
                line = line.max(smooth(0.15, 0.01, s.below) * (0.25 + 0.5 * mid) * (1.0 - s.deep));
            }
            // And faint curtains where nothing is above.
            let free = lines * broken * smooth(0.44, 0.72, big) * (0.26 + 0.20 * top);
            let k = self.streaks * line.max(free) * hangs;
            let c = match s.bleed {
                1 if self.rust > 0.0 => mix3(RUN, STAIN, (0.45 + self.rust).min(1.0)),
                2 => mix3(RUN, [0.115, 0.300, 0.230], 0.75),
                3 => mix3(RUN, [0.560, 0.570, 0.560], 0.70),
                _ => mix3(RUN, ALGAE[0], green),
            };
            let strong = if s.bleed > 0 { 0.88 } else { 0.80 };
            o.under(k * strong * if kind == "metal" { 0.4 } else { 1.0 }, c, 0.92, 0.0);
        }

        // At its foot the ground's water climbs, and rain throws up earth.
        let y = p.y - h.foot;
        let high =
            0.12 + 1.25 * self.cloud(v(along, 0.0, n.x * 9.0 + h.seed), 0.75, 3, 610.0).powf(1.8);
        if h.damp > 0.0 && drinks && y < 2.6 {
            let k = (1.0 - smooth(high * 0.30, high, y + 0.16 * (mid - 0.5))) * wall.max(0.35);
            o.under(
                k * h.damp * 0.80,
                mix3([0.052, 0.046, 0.036], ALGAE[0], (0.25 + green).min(0.8)),
                0.80,
                0.0,
            );
            let near = (1.0 - y / 0.55).clamp(0.0, 1.0);
            let dots = self.specks(q, 34.0, near * near * h.damp * 0.8, 7.0).max(self.specks(
                q,
                14.0,
                near * h.damp * 0.35,
                19.0,
            ));
            o.under(dots * 0.55, self.dirt.map(|c| c * 0.8), 0.92, 0.0);
            o.under(
                near.powi(2) * h.damp * 0.42 * (0.4 + mid),
                self.dirt.map(|c| c * 0.7),
                0.92,
                0.0,
            );
        }
        if h.salt > 0.0 && drinks && wall > 0.3 {
            // A white line where the damp ends, and bloom here and there.
            let line =
                (-((y - high) / 0.10).powi(2)).exp() * h.damp.sqrt() * smooth(0.40, 0.65, mid);
            let bloom = smooth(0.62, 0.80, 0.6 * big + 0.4 * mid)
                * smooth(0.45, 0.60, huge)
                * smooth(0.30, 0.60, fine);
            o.under((line * 0.55 + bloom * 0.45) * h.salt, [0.62, 0.61, 0.58], 0.96, 0.0);
        }

        // Moss and lichen: on roofs, sills, copings, steps; first where it is
        // shaded and dries late.
        if h.moss > 0.0 && n.y > 0.12 {
            let late = 0.32 * (1.0 - s.light) + 0.14 * smooth(0.2, -0.8, n.z) + 0.30 * shut;
            let x = h.moss * 0.62
                + late
                + 0.75 * (mid - 0.5)
                + 0.60 * (big - 0.5)
                + 0.35 * (fine - 0.5)
                - 0.62;
            let c = mix3(ALGAE[0], ALGAE[1], 0.35 + 0.9 * (fine - 0.3));
            o.under(smooth(0.0, 0.10, x) * smooth(0.12, 0.45, n.y) * 0.80, c, 0.95, 0.0);
            o.under(smooth(-0.22, 0.02, x) * h.moss * 0.30 * top, ALGAE[0], 0.9, 0.0);
            if drinks {
                let spot = self.specks(q, 11.0, h.moss * 0.42 * smooth(0.35, 0.6, big), 41.0);
                let c = if hash((q.x * 11.0).floor(), 3.0, (q.z * 11.0).floor()) > 0.72 {
                    [0.42, 0.250, 0.045]
                } else {
                    [0.44, 0.45, 0.37]
                };
                o.under(spot * 0.55 * smooth(0.12, 0.5, n.y), c, 0.95, 0.0);
            }
        }
        if self.film > 0.0 {
            let k = self.film * top * (0.25 + 0.8 * mid) * 0.6;
            o.under(k, self.dirt, 0.92, 0.0);
        }
        // Iron rusts through its paint.
        if self.rust > 0.0 && h.bleeds.contains(&(s.m, 1)) {
            let x = self.rust * 0.62
                + 0.30 * s.edge
                + 0.35 * shut
                + 0.9 * (mid - 0.5)
                + 0.7 * (fine - 0.5)
                - 0.66;
            o.under(smooth(0.0, 0.10, x), mix3(RUST[0], RUST[1], 0.2 + fine), 0.93, 0.0);
        }
        self.touched(s, &mut o, mid, fine);
        o.rough = o.rough.clamp(0.02, 1.0);
        o.color = o.color.map(|c| c.clamp(0.0, 1.0));
        o
    }

    /// What is left of a skin after its years.
    pub fn on(&self, s: &Spot, was: Skin) -> Skin {
        if let Some((road, all)) = &self.asphalt
            && s.n.y > 0.7
            && let Some((_, paint)) = all.iter().find(|a| a.0 == s.m)
        {
            let tone = road.tone([s.p.x, s.p.z], *paint);
            let mut o = was;
            o.color = [0, 1, 2].map(|k| was.color[k] * tone[k]);
            let (mid, fine) = (self.cloud(s.p, 3.3, 4, 31.0), self.cloud(s.p, 19.0, 3, 71.0));
            self.touched(s, &mut o, mid, fine);
            o.color = o.color.map(|c| c.clamp(0.0, 1.0));
            return o;
        }
        if let Some(h) = &self.house {
            if h.grown.contains(&s.m) {
                return self.grown(h, s, was);
            }
            return if h.spare.contains(&s.m) { was } else { self.weathered(h, s, was) };
        }
        let mut o = was;
        let (p, n, u) = (s.p, s.n, self.unit);
        let kind = mats::base(s.m).surface;
        let (metal, rubber) = (kind == "metal", kind == "rubber");
        let alloy = self.alloy.contains(&s.m);
        // Stone, earth, cardboard, cloth: nothing on it could chip or rust.
        let raw = kind == "paint" && was.rough >= 0.9;
        let steel = !alloy
            && !raw
            && (kind == "paint" || matches!(s.m, Mat::Steel | Mat::Dark | Mat::Gloss));
        let plates = self.plates && !alloy && !s.wheel && n.y.abs() < 0.72 && kind == "paint";
        let q = if s.wheel { p + v(0.0, 0.0, 50.0) } else { p };
        let big = self.cloud(q, 0.9 / u, 4, 3.0);
        let mid = self.cloud(q, 5.5 / u, 4, 31.0);
        let fine = self.cloud(q, 62.0 / u.powf(1.2), 3, 71.0);
        let top = if s.wheel { 0.0 } else { smooth(0.25, 0.9, n.y) };
        let steep = smooth(0.25, 0.75, (self.flow - n * self.flow.dot(n)).len());
        // From here on every place is a little different from the next.
        let mut tone =
            self.fade * (0.20 * (big - 0.5) + 0.12 * (mid - 0.5) + 0.05 * (s.sheet - 0.5));
        let mut seam = 0.0;
        if plates {
            // The plates a hull is welded of: each took the paint its own way.
            let row = (p.y / 2.15).floor();
            let z = p.z + hash(row, 1.0, 5.0) * 7.6;
            let plate = (z / 7.6).floor();
            let side = if n.x < 0.0 { 40.0 } else { 0.0 };
            tone += self.fade * 0.30 * (hash(row, plate, side) - 0.5);
            o.rough += 0.12 * (hash(row, plate, side + 7.0) - 0.5);
            let off = |x: f64, w: f64| (x.rem_euclid(w)).min(w - x.rem_euclid(w));
            let d = off(z, 7.6).min(off(p.y, 2.15));
            let w = (0.022f64).max(self.px * 0.6);
            seam = (1.0 - smooth(w * 0.4, w, d)) * (0.022 / w).min(1.0).sqrt();
            tone -= 0.17 * seam;
        }
        o.color = o.color.map(|c| c * (1.0 + tone).max(0.0));
        let worn = (self.fade + self.scuffs + self.grime).min(1.0);
        let wob = 0.55 * (mid - 0.5) + 0.40 * (fine - 0.5) + 0.35 * (big - 0.5);
        o.rough *= 1.0 + worn * wob * if metal { 1.5 } else { 0.9 };
        if s.m == Mat::Disc {
            // Turned smooth by the pads: rings.
            let r = (p.y * p.y + p.z * p.z).sqrt();
            let ring =
                noise(v(r * 900.0, 0.0, 4.0), 0) * 0.6 + noise(v(r * 260.0, 0.0, 9.0), 0) * 0.4;
            o.rough *= 0.72 + 0.62 * ring;
            o.color = o.color.map(|c| c * (0.90 + 0.20 * ring));
        }
        if !metal && !s.wheel {
            // The sun takes colour and gloss from what looks up.
            let k = self.fade * top * (0.35 + 1.1 * (big - 0.25)).clamp(0.0, 1.0) * 0.55;
            let g = 0.2126 * o.color[0] + 0.7152 * o.color[1] + 0.0722 * o.color[2];
            o.color = mix3(o.color, [g * 1.16 + 0.030, g * 1.15 + 0.029, g * 1.12 + 0.026], k);
            o.rough += 0.20 * k;
            o.coat *= 1.0 - 0.7 * k;
        }
        // Scratches: on lacquer they break the shine, on plastic they are grey.
        let hold = if top > 0.4 { 1.35 } else { 1.0 };
        let line = self.lines(s, self.scuffs * 0.42 * hold);
        if line > 0.0 && !rubber && !raw {
            let k = line * (0.35 + 0.65 * self.scuffs);
            if metal {
                o.rough = mix(o.rough, (o.rough + 0.24).min(0.8), k);
                o.color = o.color.map(|c| c * (1.0 - 0.16 * k));
            } else {
                o.color = o.color.map(|c| mix(c, c * 1.35 + 0.045, 0.55 * k));
                o.rough = mix(o.rough, 0.7, 0.6 * k);
                o.coat *= 1.0 - 0.55 * k;
            }
        }
        // Edges lose their paint first; stones hit the front.
        let width = (0.0034 * u.powf(1.1)).max(self.px * 0.9);
        let out = (-s.rim / width).exp().max(s.edge * 0.72);
        if self.chips > 0.0
            && !raw
            && (kind == "paint"
                || matches!(s.m, Mat::Rim | Mat::RimDark | Mat::Caliper | Mat::Gloss))
        {
            let grain = self.cloud(q, 170.0 / u.powf(1.25), 3, 171.0) * 0.65 + mid * 0.35;
            let mut x = out * 0.86 + grain * 0.95 - (1.56 - self.chips * 0.72);
            let hit = if self.road && !s.wheel {
                smooth(0.15, 0.7, n.z) * (1.0 - smooth(0.6, 1.3, p.y / u.max(1.0))) * 0.5
            } else {
                0.12
            };
            let dot = self.specks(q, 105.0 / u.powf(0.9), self.chips * (0.02 + 0.30 * hit), 13.0);
            x = x.max(dot * 0.34 - 0.06);
            if x > 0.0 {
                o.under(smooth(0.0, 0.05, x) * 0.95, self.primer, 0.66, 0.0);
                let (c, r, m) = if alloy { ([0.70, 0.71, 0.72], 0.42, 1.0) } else { self.bare };
                o.under(smooth(0.075, 0.13, x), c, r, m);
            }
        } else if self.chips > 0.0 && kind == "plastic" {
            // Rubbed grey where hands, feet and cargo pass.
            let k = smooth(0.0, 0.5, out * 0.9 + mid * 0.7 - (1.35 - self.scuffs * 0.6));
            o.color = o.color.map(|c| mix(c, c * 1.8 + 0.030, 0.5 * k));
        }
        // Under a roof it stays dry.
        let open = match self.water {
            Some(y) if p.y < y + 1.0 => 1.0,
            _ => smooth(0.02, 0.20, s.light),
        };
        // Rust: at edges, in corners, along seams and near the water.
        let mut wet = 0.0;
        if let Some(y) = self.water {
            let rel = (p.y - y) / self.band;
            wet = (-(rel - 0.6).powi(2) / 1.6).exp();
        }
        if self.rust > 0.0 && steel {
            let seat = 0.55 * out + 0.40 * (1.0 - s.near) + 0.42 * wet + 0.34 * seam;
            let x = self.rust * 0.75
                + seat * 0.52
                + 1.0 * (mid - 0.5)
                + 0.55 * (fine - 0.5)
                + 0.45 * (big - 0.5)
                - 0.86;
            let x = x - 0.45 * (1.0 - open);
            let halo = smooth(-0.13, 0.02, x) * 0.42;
            o.under(halo, STAIN, 0.82, 0.0);
            let t = (fine * 0.55 + mid * 0.45 - 0.5) * 2.6 + 1.0;
            let c = if t < 1.0 {
                mix3(RUST[0], RUST[1], t.max(0.0))
            } else {
                mix3(RUST[1], RUST[2], (t - 1.0).min(1.0))
            };
            o.under(smooth(0.0, 0.09, x), c, 0.93, 0.0);
        }
        // Streaks: from what stands out, and some that rain left alone.
        if self.streaks > 0.0 && steep > 0.0 && !s.wheel {
            let f = 34.0 / u.powf(1.3);
            let slow = 0.9 / u;
            let a = self.drawn(s, f, slow, 100.0);
            let mut line = 0.0;
            if s.below >= 0.0 {
                let long = self.run() * (0.22 + 1.05 * self.drawn(s, f * 0.6, 0.0, 140.0));
                let k = (1.0 - s.below / long).max(0.0);
                line = smooth(0.36, 0.64, a) * k.powf(0.8);
            }
            let mut free = smooth(0.54, 0.80, self.drawn(s, f * 0.8, slow, 200.0))
                * smooth(0.36, 0.70, self.drawn(s, f * 0.16, slow * 2.2, 230.0))
                * 0.46;
            if plates {
                // Out of the seams between the plates it bleeds down.
                let below = 2.15 - p.y.rem_euclid(2.15);
                let row = (p.y / 2.15).floor() * 17.0;
                let long = 2.6 * self.drawn(s, f * 0.5, 0.0, 260.0 + row).powi(2);
                let from = smooth(0.56, 0.74, self.drawn(s, f * 0.9, 0.0, 280.0 + row));
                free = free.max(from * (1.0 - below / long.max(0.05)).max(0.0) * 0.75);
            }
            let k = self.streaks * steep * (line * 0.95 + free) * mix(0.06, 1.0, open);
            if k > 0.0 {
                // Rust runs over what is of steel; the rest gets the dirt only.
                let r = if steel || metal && !alloy {
                    smooth(
                        0.32,
                        0.62,
                        self.drawn(s, f * 0.34, 0.0, 300.0) + (self.rust - 0.42) * 0.7,
                    ) * (self.rust * 2.2).min(1.0)
                } else {
                    0.0
                };
                let k = if steel || metal { k } else { k * 0.5 };
                // Thin water at the sides, the thick of it in the middle.
                let k = mix(k, k.powf(1.35) * 1.25, r);
                let strong = mix(0.62, 0.95, r);
                o.under((k * strong).min(0.90), mix3(RUN, STAIN, r), 0.80, 0.0);
            }
        }
        // Dirt of the road, and dust that settles.
        let road = if s.wheel {
            0.72
        } else if self.road {
            s.mud
        } else {
            0.0
        };
        if self.film > 0.0 {
            let lies = top * (0.16 + 0.75 * (1.0 - s.light));
            let k = self.film
                * (road.powf(1.35) + lies)
                * smooth(0.20, 0.72, 0.55 * mid + 0.30 * big + 0.15 * fine + 0.22 * road - 0.06);
            let c = if s.m == Mat::Rim || s.m == Mat::RimDark || s.m == Mat::Disc {
                // What the brakes leave.
                [0.055, 0.042, 0.032]
            } else {
                self.dirt
            };
            // Dust shows most on what is black: a car that is looked after
            // was wiped there.
            let dark = 1.0 - smooth(0.02, 0.10, was.color[1]);
            let k = if rubber { k * 0.62 } else { k * (1.0 - 0.55 * dark * (1.0 - self.film)) };
            o.under((k * 0.78).min(0.9), c, 0.90, 0.0);
            let dots = self
                .specks(q, 52.0 / u, road * road * self.film * 0.62, 7.0)
                .max(self.specks(q, 118.0 / u, road * self.film * 0.55, 19.0));
            o.under(dots * 0.5 * self.film.sqrt(), c.map(|x| x * 0.86), 0.9, 0.0);
        }
        // Grime sits where nobody wipes.
        if self.grime > 0.0 {
            let shut = (1.0 - s.near) * 0.95 + (1.0 - s.light) * 0.34;
            let k =
                self.grime * smooth(0.17, 0.86, shut + 0.55 * (mid - 0.5) + 0.35 * (fine - 0.5));
            o.under((k * 0.86).min(0.92), GRIME, 0.86, 0.0);
            // Old wet places: a faint dark rim.
            let ring = 1.0 - smooth(0.0, 0.016, (mid - 0.585).abs());
            o.under(ring * self.grime * 0.13 * (0.4 + top), RUN, 0.8, 0.0);
        }
        self.touched(s, &mut o, mid, fine);
        self.wet(s, &mut o, big, mid, fine);
        o.rough = o.rough.clamp(0.02, 1.0);
        o.color = o.color.map(|c| c.clamp(0.0, 1.0));
        o
    }

    /// Smears, smoke, and the marks of tyres, oil and feet.
    fn touched(&self, s: &Spot, o: &mut Skin, mid: f64, fine: f64) {
        let p = s.p;
        if s.wheel {
            return;
        }
        for r in &self.rubs {
            let (dy, along, to) = if r.side {
                (p.y - r.at.y, p.z - r.at.z, p.x * r.at.x > 0.0 && s.n.x.abs() > 0.5)
            } else {
                (p.y - r.at.y, p.x - r.at.x, p.z * r.at.z > 0.0 && s.n.z.abs() > 0.5)
            };
            if !to || along.abs() > r.long / 2.0 || dy.abs() > r.tall {
                continue;
            }
            let t = along / r.long * 2.0;
            let grain = clouds(v(along * 9.0 / r.long, dy / r.tall * 5.0, r.at.z * 9.0), 3, 0);
            let k = (1.0 - t * t) * (1.0 - (dy / r.tall).powi(2)) * smooth(0.36, 0.66, grain);
            o.under(k * r.k * 0.8, RUBBER, 0.72, 0.0);
        }
        if self.soot > 0.0 {
            for m in &self.smokes {
                let d = p - m.at;
                let t = d.dot(m.dir);
                if t < -m.r * 1.2 || t > m.long {
                    continue;
                }
                let wide = m.r * 1.5 + t.max(0.0) * 0.16;
                let off = (d - m.dir * t).len() / wide;
                if off > 1.0 {
                    continue;
                }
                let far = 1.0 - t.max(0.0) / m.long;
                let k = (1.0 - smooth(0.30, 1.0, off)) * far.powf(1.3) * (0.55 + 0.9 * (mid - 0.1));
                // It begins softly: no line across a door.
                let k = k * smooth(-1.2, -0.3, t / m.r);
                o.under((k * self.soot * 1.15).min(0.94), SOOT, 0.94, 0.0);
            }
        }
        if self.traces.is_empty() || s.n.y < 0.55 {
            return;
        }
        let cell = [(p.x / CELL).floor() as i32, (p.z / CELL).floor() as i32];
        let Some(near) = self.cells.get(&cell) else { return };
        let soft = self.px * 0.8;
        // Of many tyres each adds to the black that is there.
        let mut left = 1.0;
        for t in near.iter().map(|i| &self.traces[*i as usize]) {
            if p.y < t.y[0] || p.y > t.y[1] {
                continue;
            }
            if t.a == t.b {
                let d = ((p.x - t.a[0]).powi(2) + (p.z - t.a[1]).powi(2)).sqrt();
                let r = t.w / 2.0;
                if d > r * 1.7 {
                    continue;
                }
                let edge = clouds(v(p.x * 2.6 / r + t.seed, p.z * 2.6 / r, t.seed * 0.3), 4, 0);
                match t.kind {
                    1 if self.asphalt.is_some() => {
                        // It soaked in: darkest where most of it dripped, and
                        // faded towards an edge that nobody can find.
                        let k = 1.0 - smooth(0.05, 1.05, d / r + (edge - 0.5) * 1.5);
                        let k = k * (0.35 + 1.1 * mid) * (0.6 + 0.8 * fine);
                        o.under((k * t.k * 0.72).clamp(0.0, 0.8), OIL, 0.4, 0.0);
                    }
                    1 => {
                        let k = 1.0 - smooth(0.80, 1.0, d / r + (edge - 0.5) * 1.1);
                        o.under(k * t.k * 0.9, OIL, 0.24, 0.0);
                    }
                    2 => {
                        let k = (1.0 - smooth(0.15, 1.0, d / r)) * (0.5 + edge);
                        o.under((k * t.k).min(0.95), SOOT, 0.95, 0.0);
                    }
                    3 => {
                        let k = 1.0 - smooth(0.55, 1.0, d / r + (edge - 0.5) * 1.4);
                        o.under(k * t.k, mix3(RUST[0], RUST[1], 0.35 + fine * 0.8), 0.93, 0.0);
                    }
                    _ => {
                        let k = (1.0 - smooth(0.3, 1.0, d / r)) * edge;
                        o.under(k * t.k * 0.6, self.dirt, 0.8, 0.0);
                    }
                }
                continue;
            }
            let (along, off, long) = across([p.x, p.z], t.a, t.b);
            let part = along / long;
            let off = off - t.bend * 4.0 * part * (1.0 - part);
            if !(-0.02..=1.02).contains(&part) || off.abs() > t.w * 0.5 + soft {
                continue;
            }
            let edge = 1.0 - smooth(t.w * 0.5 - soft, t.w * 0.5 + soft, off.abs());
            if t.kind == 4 {
                let k = edge * (1.0 - (off / t.w * 2.0).powi(2)) * smooth(0.3, 0.7, mid);
                o.under(k * t.k * 0.6, self.dirt, 0.78, 0.0);
                continue;
            }
            if self.asphalt.is_some() {
                // Rubber comes off on the stones little by little, most under
                // the middle of the tyre, and never as a band with sides.
                let u = off / t.w * 2.0;
                let side = clouds(v(along * 2.3, t.seed, 1.0), 2, 0) - 0.5;
                let body = 1.0 - smooth(0.25, 1.0, (u + side * 0.5).abs());
                let ribs = clouds(v(off / t.w * 13.0, along * 0.35, t.seed), 2, 0);
                let gaps = clouds(v(along * 3.1, off / t.w * 2.2, t.seed + 5.0), 4, 0);
                let k = body
                    * smooth(0.0, 0.30, part)
                    * (1.0 - part).max(0.0).powf(1.4)
                    * smooth(0.18, 0.70, ribs)
                    * smooth(0.30, 0.62, gaps);
                left *= 1.0 - (k * t.k * 1.5).clamp(0.0, 0.85);
                continue;
            }
            // The ribs of a tyre, a hard start, a long end.
            let ribs = clouds(v(off / t.w * 7.0, along * 0.25, t.seed), 2, 0);
            let gaps = clouds(v(along * 1.1, off / t.w * 1.5, t.seed + 5.0), 3, 0);
            let k = edge
                * smooth(0.0, 0.04, part)
                * (1.0 - part).max(0.0).powf(0.7)
                * (0.45 + 0.9 * ribs)
                * smooth(0.16, 0.52, gaps + (1.0 - part) * 0.18);
            left *= 1.0 - (k * t.k * 1.9).clamp(0.0, 0.95);
        }
        if left < 1.0 {
            o.under((1.0 - left).min(0.93), RUBBER, 0.70, 0.0);
        }
    }

    /// What the water leaves on a hull.
    fn wet(&self, s: &Spot, o: &mut Skin, big: f64, mid: f64, fine: f64) {
        let Some(y) = self.water else { return };
        let rel = (s.p.y - y) / self.band + 1.1 * (mid - 0.5) + 0.7 * (big - 0.5);
        if rel > 4.0 || s.wheel {
            return;
        }
        let k = (self.grime * 1.35).min(1.0);
        let thick = smooth(0.40, 0.62, 0.6 * mid + 0.4 * big);
        let green = smooth(0.3, -1.1, rel) * (0.22 + 0.50 * thick);
        o.under(green * k, mix3(ALGAE[0], ALGAE[1], fine), 0.70, 0.0);
        let scum = (-(rel - 0.15).powi(2) / 0.16).exp() * 0.62;
        o.under(scum * k, [0.018, 0.0185, 0.0125], 0.62, 0.0);
        let col = self.drawn(s, 30.0 / self.unit.powf(1.3), 1.4 / self.unit, 400.0);
        // It runs down a wall; a deck is washed.
        let steep = 1.0 - smooth(0.35, 0.80, s.n.y);
        let salt = (-(rel - 1.35).powi(2) / 0.9).exp() * smooth(0.40, 0.90, col) * 0.20 * steep;
        o.under(salt * k, SALT, 0.9, 0.0);
    }
}

/// How far along a line, how far beside it, and its length.
fn across(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> (f64, f64, f64) {
    let d = [b[0] - a[0], b[1] - a[1]];
    let long = (d[0] * d[0] + d[1] * d[1]).sqrt();
    let q = [p[0] - a[0], p[1] - a[1]];
    if long < 1e-9 {
        return (0.0, (q[0] * q[0] + q[1] * q[1]).sqrt(), 1e-9);
    }
    let along = (q[0] * d[0] + q[1] * d[1]) / long;
    (along, (q[0] * d[1] - q[1] * d[0]) / long, long)
}

fn hash(x: f64, y: f64, z: f64) -> f64 {
    // The middle of a cell of the noise is as good as any number.
    noise(v(x * 7.0 + 0.0, y * 13.0 + 0.0, z * 5.0 + 0.0), 0)
}

/// Whether the wear goes into a picture of the material's colour, and into
/// one of its roughness.
pub(crate) fn takes(m: Mat) -> (bool, bool) {
    let glass = mats::base(m).surface == "glass" && m != Mat::Solar;
    match m {
        _ if !m.outside() || glass => (false, false),
        // They have a finer picture of their own.
        Mat::Carbon | Mat::Deck | Mat::Solar => (false, true),
        _ => (true, true),
    }
}

/// A face of the vehicle that has a place in the unwrap.
pub(crate) struct Sheet {
    pub p: [V; 4],
    pub n: [V; 4],
    /// Sky light, edges, mud.
    pub k: [[f32; 3]; 4],
    pub m: Mat,
    /// Which of its sides are sharp edges.
    pub sharp: [bool; 4],
    /// Piece and island as one number.
    pub own: u32,
    /// The tree of what stands round it.
    pub tree: u16,
    pub wheel: bool,
}

/// Which sides of the quads of `g` are sharp: nothing goes on there, or it
/// goes on round a corner.
pub(crate) fn sharp(g: &Geo) -> Vec<[bool; 4]> {
    let key = |p: V| [p.x, p.y, p.z].map(|c| (c * 8192.0).round() as i64);
    let mut sides: HashMap<[[i64; 3]; 2], (V, bool)> = HashMap::new();
    let name = |q: &[u32; 4], k: usize| {
        let (a, b) = (key(g.p[q[k] as usize]), key(g.p[q[(k + 1) % 4] as usize]));
        if a < b { [a, b] } else { [b, a] }
    };
    let mut open: HashMap<[[i64; 3]; 2], u32> = HashMap::new();
    for q in &g.q {
        let n = g.face_normal(*q).unit();
        for k in 0..4 {
            let e = name(q, k);
            if e[0] == e[1] {
                continue;
            }
            *open.entry(e).or_insert(0) += 1;
            sides.entry(e).and_modify(|s| s.1 |= s.0.dot(n) < 0.80).or_insert((n, false));
        }
    }
    g.q.iter()
        .map(|q| {
            [0, 1, 2, 3].map(|k| {
                let e = name(q, k);
                e[0] != e[1]
                    && (sides.get(&e).is_some_and(|s| s.1) || open.get(&e).copied() == Some(1))
            })
        })
        .collect()
}

/// What stands round every second pixel both ways: how open it is, and how
/// far above it something stands out.
fn around(
    hits: &Hits,
    sheets: &[Sheet],
    trees: &[Tree],
    owners: &[Vec<u32>],
    w: &Ways,
) -> Vec<[f32; 5]> {
    let half = hits.size / 2;
    let mut out = vec![[1.0f32, -1.0, 0.0, 0.0, 0.0]; half * half];
    // Of which material each island is, for what colours the water.
    let bleeds: HashMap<u32, u8> = match &w.house {
        Some(h) if !h.bleeds.is_empty() => (sheets.iter())
            .filter_map(|s| Some((s.own, h.bleeds.iter().find(|b| b.0 == s.m)?.1)))
            .collect(),
        _ => HashMap::new(),
    };
    let near = 0.020 * w.unit.powf(1.45);
    let lift = 0.0010 * w.unit.powf(1.25);
    let (run, step) = (w.run(), w.step());
    let dirs: Vec<V> = (0..8)
        .map(|i| {
            let u = (f64::from(i) + 0.5) / 8.0;
            let a = f64::from(i) * 2.399_963_2;
            let r = (0.25 + 0.72 * u).sqrt();
            v(r * a.cos(), r * a.sin(), (1.0 - r * r).sqrt())
        })
        .collect();
    bake::rows(&mut out, half, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let Some((i, b)) = hits.first(x * 2, y * 2) else { continue };
            let s = &sheets[i / 2];
            let c = corners(i);
            let p = s.p[c[0]] * b[0] + s.p[c[1]] * b[1] + s.p[c[2]] * b[2];
            let n = (s.n[c[0]] * b[0] + s.n[c[1]] * b[1] + s.n[c[2]] * b[2]).unit();
            let tree = &trees[usize::from(s.tree)];
            let t = if n.x.abs() < 0.9 { X.cross(n).unit() } else { Y.cross(n).unit() };
            let u = n.cross(t);
            let a = noise(v(x as f64 * 0.71, y as f64 * 0.83, 2.0), 0) * 40.0;
            let (sin, cos) = a.sin_cos();
            let from = p + n * lift;
            let mut open = 0.0;
            for d in &dirs {
                let (dx, dy) = (d.x * cos - d.y * sin, d.x * sin + d.y * cos);
                if !tree.blocked(from, t * dx + u * dy + n * d.z, near) {
                    open += 0.125;
                }
            }
            o[0] = open;
            if s.wheel || w.streaks <= 0.0 {
                continue;
            }
            let back = w.flow * -1.0;
            let up = back - n * back.dot(n);
            if up.len() > 0.3
                && let Some(h) = tree.ray(p + n * step, up.unit(), run)
                && owners[usize::from(s.tree)][h.tri as usize] != s.own
            {
                o[1] = h.t as f32;
                if w.house.is_some() {
                    let own = owners[usize::from(s.tree)][h.tri as usize];
                    o[4] = f32::from(bleeds.get(&own).copied().unwrap_or(0));
                    // Whether it ends close by, and whether it is a roof.
                    let (up, aside) = (up.unit(), up.cross(n).unit());
                    let more = h.t + 0.25;
                    for by in [-0.10, -0.04, 0.04, 0.10] {
                        if !tree.blocked(p + n * step + aside * by, up, more) {
                            o[2] = 1.0;
                        }
                    }
                    if tree.blocked(p + n * 0.24, up, more + 0.4) {
                        o[3] = 1.0;
                    }
                }
            }
        }
    });
    out
}

/// The corners of a sheet that one of its two triangles has.
fn corners(tri: usize) -> [usize; 3] {
    if tri.is_multiple_of(2) { [0, 1, 2] } else { [0, 2, 3] }
}

/// The two pictures: colour, and what is left of the lacquer, roughness and
/// metal. `base` is what the colour picture holds so far, for the materials
/// that are painted.
pub(crate) fn paint(
    hits: &Hits,
    sheets: &[Sheet],
    trees: &[Tree],
    owners: &[Vec<u32>],
    w: &Ways,
    color: &mut [[f32; 4]],
    clean: &(dyn Fn(Mat) -> Skin + Sync),
) -> Vec<[f32; 4]> {
    let size = hits.size;
    let round = around(hits, sheets, trees, owners, w);
    let half = size / 2;
    let table: HashMap<Mat, Skin> = Mat::ALL.iter().map(|m| (*m, clean(*m))).collect();
    let mut both: Vec<([f32; 4], [f32; 4])> =
        color.iter().map(|c| (*c, [1.0, 0.6, 0.0, 0.0])).collect();
    bake::rows(&mut both, size, |y, row| {
        for (x, o) in row.iter_mut().enumerate() {
            let Some((i, b, inside)) = hits.at(x, y) else { continue };
            let s = &sheets[i / 2];
            let c = corners(i);
            let mut skin = table[&s.m];
            // A livery was painted before.
            if o.0[3] > 0.0 {
                skin.color = [0, 1, 2].map(|k| f64::from(o.0[k]));
            }
            let p = s.p[c[0]] * b[0] + s.p[c[1]] * b[1] + s.p[c[2]] * b[2];
            let n = (s.n[c[0]] * b[0] + s.n[c[1]] * b[1] + s.n[c[2]] * b[2]).unit();
            let k = [0, 1, 2].map(|k| (0..3).map(|j| f64::from(s.k[c[j]][k]) * b[j]).sum::<f64>());
            // Between the places that were looked at.
            let (mut near, mut below, mut sum, mut far) = (0.0, 0.0, 0.0, 0.0);
            let (mut end, mut deep, mut bleed) = (0.0, 0.0, 0.0f32);
            let (hx, hy) = ((x as f64 - 0.5) / 2.0, (y as f64 - 0.5) / 2.0);
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (a, d) = (hx.floor() as i64 + dx, hy.floor() as i64 + dy);
                if a < 0 || d < 0 || a >= half as i64 || d >= half as i64 {
                    continue;
                }
                let (a, d) = (a as usize, d as usize);
                let Some((t, _)) = hits.first(a * 2, d * 2) else { continue };
                if sheets[t / 2].own != s.own {
                    continue;
                }
                let w = (1.0 - (hx - a as f64).abs()).max(0.0)
                    * (1.0 - (hy - d as f64).abs()).max(0.0)
                    + 0.02;
                let r = round[d * half + a];
                near += f64::from(r[0]) * w;
                sum += w;
                if r[1] >= 0.0 {
                    below += f64::from(r[1]) * w;
                    end += f64::from(r[2]) * w;
                    deep += f64::from(r[3]) * w;
                    bleed = bleed.max(r[4]);
                    far += w;
                }
            }
            let near = if sum > 0.0 { near / sum } else { 1.0 };
            let (end, deep) = if far > 0.0 { (end / far, deep / far) } else { (0.0, 0.0) };
            let below = if far > sum * 0.5 { below / far } else { -1.0 };
            let mut rim = 1e9f64;
            for e in 0..4 {
                if s.sharp[e] {
                    let (a, b) = (s.p[e], s.p[(e + 1) % 4]);
                    let d = b - a;
                    let t = ((p - a).dot(d) / d.dot(d).max(1e-12)).clamp(0.0, 1.0);
                    rim = rim.min((a + d * t - p).len());
                }
            }
            let spot = Spot {
                p,
                n,
                light: k[0],
                edge: k[1],
                mud: k[2],
                near,
                below,
                end,
                deep,
                bleed: bleed as u8,
                rim,
                m: s.m,
                sheet: hash(f64::from(s.own % 997), f64::from(s.own / 997), 3.0),
                wheel: s.wheel,
            };
            let done = w.on(&spot, skin);
            let a = if inside { 1.0 } else { 0.5 };
            let [r, g, bl] = done.color.map(|c| c as f32);
            o.0 = [r, g, bl, a];
            o.1 = [done.coat as f32, done.rough as f32, done.metal as f32, a];
        }
    });
    let mut other = Vec::with_capacity(both.len());
    for (c, (a, b)) in color.iter_mut().zip(both) {
        *c = a;
        other.push(b);
    }
    other
}
