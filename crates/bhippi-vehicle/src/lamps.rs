//! What the lamps of a vehicle do, known without unwrapping and painting it,
//! and the lights of those that are plain parts.

use std::collections::BTreeMap;

use crate::math::*;
use crate::mats::Mat;
use crate::mesh::Geo;
use crate::parts::lamp::shine;
use crate::spec::{Part, Spec};
use crate::{Light, air, pieces, warp};

/// A lamp's side in the file; what blinks is there once for each side.
pub(crate) const SIDES: [&str; 3] = ["both", "left", "right"];

/// The lamps of one material on one side.
#[derive(Clone, Debug)]
pub struct Lamp {
    /// What the material is called in the file: `lamp_turn_left`.
    pub name: String,
    /// `left`, `right` or `both`.
    pub side: &'static str,
    /// The functions in "Lamps" of the contract, and the light of each.
    pub gives: Vec<(&'static str, [f32; 3])>,
    pub quads: usize,
    /// Of an indicator: the quads whose turn never comes.
    pub still: usize,
    /// The box they lie in, in metres.
    pub lo: [f32; 3],
    pub hi: [f32; 3],
}

/// All lamps of a vehicle, and the lights its file lists for them.
#[derive(Clone, Debug, Default)]
pub struct Lamps {
    pub lamps: Vec<Lamp>,
    pub lights: Vec<Light>,
}

/// A piece of a lamp that is a plain part, not one with a cover: the box it
/// fills.
#[derive(Clone, Copy)]
pub(crate) struct Lit {
    m: Mat,
    lo: V,
    hi: V,
    /// How much of its surface looks ahead, how much back, and all of it.
    looks: [f64; 3],
}

impl Lit {
    fn mid(&self) -> V {
        (self.lo + self.hi) * 0.5
    }
    fn size(&self) -> V {
        self.hi - self.lo
    }
    /// Half of what one sees of it from ahead.
    fn half(&self) -> f64 {
        self.size().x.max(self.size().y) * 0.5
    }
    fn with(&self, p: V, q: V) -> Lit {
        let lo = v(self.lo.x.min(p.x), self.lo.y.min(p.y), self.lo.z.min(p.z));
        Lit { lo, hi: v(self.hi.x.max(q.x), self.hi.y.max(q.y), self.hi.z.max(q.z)), ..*self }
    }
    /// How much room is between two.
    fn gap(&self, o: &Lit) -> f64 {
        let apart = |k: usize| {
            (o.lo.axis(k) - self.hi.axis(k)).max(self.lo.axis(k) - o.hi.axis(k)).max(0.0)
        };
        v(apart(0), apart(1), apart(2)).len()
    }
    /// Both are of one lamp: they touch or stand in a row. An indicator is
    /// another one on the other side.
    fn joins(&self, o: &Lit) -> bool {
        let sides = self.m.blinks() && self.mid().x * o.mid().x < 0.0;
        self.m == o.m && !sides && self.gap(o) < 0.04
    }
}

/// The pieces of the lamps in a plain part.
pub(crate) fn lit(p: &Part, g: &Geo, out: &mut Vec<Lit>) {
    if matches!(p, Part::Lamp { .. } | Part::Spot(_) | Part::Mirror { .. }) {
        return;
    }
    let mut boxes: BTreeMap<(Mat, u32), Lit> = BTreeMap::new();
    for (q, m) in g.q.iter().zip(&g.m) {
        // Windows and nozzles glow; they are no lamps.
        let quiet = matches!(
            m,
            Mat::Window
                | Mat::Engine
                | Mat::Engine2
                | Mat::LampSpotBowl
                | Mat::LampFogBowl
                | Mat::LampBeamBowl
                | Mat::LampHighBowl
                | Mat::LampBulbBowl
        );
        if m.lamp().is_empty() || quiet {
            continue;
        }
        let (first, n) = (g.p[q[0] as usize], g.face_normal(*q));
        let one = Lit { m: *m, lo: first, hi: first, looks: [0.0; 3] };
        let e = boxes.entry((*m, g.isl[q[0] as usize])).or_insert(one);
        for i in q {
            let p = g.p[*i as usize];
            *e = e.with(p, p);
        }
        for (sum, a) in e.looks.iter_mut().zip([n.z.max(0.0), (-n.z).max(0.0), n.len()]) {
            *sum += a;
        }
    }
    out.extend(boxes.into_values());
}

/// Lists the lights of the lamps such pieces make. A ship has hundreds, most
/// of them small ones along its deck: each kind has its share of the room, so
/// that the lamp on the mast and those of what stands on deck have a light.
pub(crate) fn listed(mut left: Vec<Lit>, out: &mut Vec<Light>) {
    const ROOM: usize = 160;
    /// Its kind, where it is, how large, and which way it shines.
    type One = (&'static str, Vec<V>, f64, V);
    let mut kinds: BTreeMap<Mat, Vec<One>> = BTreeMap::new();
    while let Some(first) = left.first().copied() {
        // All that hang together with the first.
        let mut lamp = vec![left.remove(0)];
        let mut k = 0;
        while k < lamp.len() {
            let (near, far) = left.into_iter().partition(|o| lamp[k].joins(o));
            lamp.append(&mut { near });
            left = far;
            k += 1;
        }
        let all = lamp.iter().fold(first, |a, l| a.with(l.lo, l.hi));
        // One that lists its light itself, such as a spot lamp on a mast.
        let does = |name: &str| first.m.lamp().iter().any(|g| g.0 == name);
        let within =
            |p: &[f32; 3]| all.gap(&Lit { lo: V::of32(*p), hi: V::of32(*p), ..first }) < 0.02;
        if out.iter().any(|l| does(l.group) && l.p.iter().any(within)) {
            continue;
        }
        let at = all.mid();
        // It shines the way it looks. What looks both ways, or up, shines away
        // from the vehicle's middle.
        let [ahead, back, skin] = [0, 1, 2].map(|k| lamp.iter().map(|l| l.looks[k]).sum::<f64>());
        let fore = if (ahead - back).abs() > 0.2 * skin {
            ahead > back
        } else {
            at.z >= 0.0 || matches!(first.m, Mat::LampFog | Mat::LampSpot)
        };
        let dir = if does("tail") || does("brake") || does("reverse") || !fore { -Z } else { Z };
        let (kind, line, r) = match row(&lamp) {
            Some((line, r)) => ("strip", line, r),
            None if does("beam") || does("high") || does("fog") => ("beam", vec![at], all.half()),
            None => ("spot", vec![at], all.half()),
        };
        // An indicator in the end of a bar is seen from ahead and from behind.
        let both = first.m.blinks() && ahead.min(back) > 0.1 * skin;
        let r = r.clamp(0.0015, 0.2);
        for dir in [Some(dir), both.then_some(-dir)].into_iter().flatten() {
            kinds.entry(first.m).or_default().push((kind, line.clone(), r, dir));
        }
    }
    // The first of each kind, then the second of each, and so on.
    let most = kinds.values().map(Vec::len).max().unwrap_or(0);
    for k in 0..most {
        for (m, all) in &kinds {
            if let Some((kind, line, r, dir)) = all.get(k).filter(|_| out.len() < ROOM) {
                shine(out, kind, *m, line, *r, *dir);
            }
        }
    }
}

/// Many small lamps next to each other are one strip: a line through them,
/// and half its height, so that it is as large as all of them together.
fn row(lamp: &[Lit]) -> Option<(Vec<V>, f64)> {
    let far = |from: V| {
        let by = |a: &&Lit, b: &&Lit| (a.mid() - from).len().total_cmp(&(b.mid() - from).len());
        lamp.iter().max_by(by).map(Lit::mid)
    };
    let a = far(lamp.first()?.mid())?;
    let b = far(a)?;
    let long = (b - a).len();
    let mut half: Vec<f64> = lamp.iter().map(Lit::half).collect();
    half.sort_by(f64::total_cmp);
    let half = half[half.len() / 2];
    if long < 4.0 * half {
        return None;
    }
    let way = (b - a).unit();
    let mut line: Vec<(f64, V, f64)> =
        (lamp.iter()).map(|l| ((l.mid() - a).dot(way), l.mid(), l.size().x * l.size().y)).collect();
    line.sort_by(|a, b| a.0.total_cmp(&b.0));
    // The parts of one lamp, such as its lens and its ring, count once.
    line.dedup_by(|b, a| {
        b.0 - a.0 < half && {
            a.2 = a.2.max(b.2);
            true
        }
    });
    let wide = line.iter().map(|(s, p, _)| (*p - (a + way * *s)).len()).fold(0.0, f64::max);
    if line.len() < 3 || wide > 0.25 * long {
        return None;
    }
    let area: f64 = line.iter().map(|l| l.2 * 0.785).sum();
    let n = line.len().min(12);
    let even = (0..n).map(|k| line[k * (line.len() - 1) / (n - 1)].1).collect();
    Some((even, (area / (2.0 * (long + 2.0 * half))).min(half)))
}

/// Models a vehicle and says what its lamps do.
pub fn lamps(spec: &Spec) -> Result<Lamps, String> {
    let (shop, pieces) = pieces(&air::expanded(&warp::stretched(spec))?, false)?;
    let mut all: BTreeMap<(Mat, bool, u8), Lamp> = BTreeMap::new();
    for p in &pieces {
        for (q, m) in p.geo.q.iter().zip(&p.geo.m).filter(|(_, m)| !m.lamp().is_empty()) {
            let half = p.half(q, *m);
            let lamp = all.entry((*m, p.inside, half)).or_insert_with(|| {
                let side = SIDES[usize::from(half)];
                let mut name = m.name().to_string();
                if p.inside {
                    name += "_in";
                }
                if half > 0 {
                    name = format!("{name}_{side}");
                }
                let gives = m.lamp().to_vec();
                Lamp { name, side, gives, quads: 0, still: 0, lo: [f32::MAX; 3], hi: [f32::MIN; 3] }
            });
            lamp.quads += 1;
            lamp.still +=
                usize::from(m.blinks() && q.iter().all(|i| p.geo.uv[*i as usize][0] < 0.0));
            for i in q {
                let at = (p.geo.p[*i as usize] + p.at).f32();
                lamp.lo = [0, 1, 2].map(|k| lamp.lo[k].min(at[k]));
                lamp.hi = [0, 1, 2].map(|k| lamp.hi[k].max(at[k]));
            }
        }
    }
    Ok(Lamps { lamps: all.into_values().collect(), lights: shop.lights.take() })
}
