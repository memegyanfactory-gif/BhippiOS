//! Light that glass bends onto matte things (film only): the dark shadow of a
//! glass ball and the bright spot in it.
//!
//! A shadow ray cannot find that light, for it goes straight. So light is sent
//! the other way first: from the sun, the lamps and glowing surfaces through
//! each piece of solid glass to where it lands (photon mapping, Jensen 1996),
//! and matte surfaces then add up what landed near them. Shadow rays stop at
//! such glass in return. Mirror images of a light in glass, and light through
//! thin panes, are found by camera paths and shadow rays as before.

use std::collections::HashMap;

use super::super::film;
use super::super::math::{add, dot, normalize, scale, sub};
use super::{BakeError, Rng, Scene, V3, disk_direction};

const PI: f32 = std::f32::consts::PI;
/// Light paths for the whole scene, shared by how much light each lamp sends
/// at each glass, so every path carries about as much.
const PATHS: f32 = 6_000_000.;
const LEAST: f32 = 30_000.;
/// The least and most that landed light is spread, as parts of the glass's
/// radius: little where it is gathered, so bright lines and shadow edges stay
/// sharp, and further where it is thin, so the single paths do not show.
const SPREAD: [f32; 2] = [0.01, 0.12];
/// Landed paths that should lie within that distance.
const NEAR: f32 = 500.;
/// Each look at a place adds up one in this many of them, a different one
/// every time; a pixel's many looks see them all.
const ONE_IN: usize = 8;
/// Surfaces one light path may meet.
const MEETS: usize = 24;

#[derive(Clone, Copy)]
struct Landed {
    at: V3,
    /// Towards where it came from.
    from: V3,
    n: V3,
    power: V3,
}

/// What landed after going through one piece of glass.
struct Spot {
    spread: f32,
    lo: V3,
    hi: V3,
    /// Sorted by cell; each cell's range.
    landed: Vec<Landed>,
    cells: HashMap<[i32; 3], (u32, u32)>,
}

pub(super) struct Focus {
    spots: Vec<Spot>,
}

#[derive(Clone, Copy)]
enum Source {
    Sun,
    Lamp(usize),
    Glow,
}

/// A piece of glass and the ball round it.
struct Target {
    look: u32,
    center: V3,
    radius: f32,
}

/// The `i`th of evenly spread points in four dimensions (the R4 sequence).
fn even4(i: usize, shift: [f32; 4]) -> [f32; 4] {
    const STEP: [f64; 4] = [
        0.856_674_883_854_502_9,
        0.733_891_856_627_126,
        0.628_706_721_037_812,
        0.538_597_257_223_612,
    ];
    let i = (i + 1) as f64;
    [0, 1, 2, 3].map(|k| (f64::from(shift[k]) + i * STEP[k]).fract() as f32)
}

impl Focus {
    /// None when the scene has no solid glass that bends light.
    pub(super) fn new(scene: &Scene) -> Result<Option<Self>, BakeError> {
        let targets = targets(scene);
        let mut sources = Vec::new();
        if scene.sun.is_some() && scene.sun_shadows {
            sources.push(Source::Sun);
        }
        let lamps = scene.lamps.iter().enumerate().filter(|(_, l)| l.shadows);
        sources.extend(lamps.map(|(i, _)| Source::Lamp(i)));
        if scene.area() > 0. {
            sources.push(Source::Glow);
        }
        if targets.is_empty() || sources.is_empty() {
            return Ok(None);
        }
        let pairs: Vec<_> = targets
            .iter()
            .flat_map(|t| sources.iter().map(move |s| (t, *s, scene.flux(*s, t))))
            .filter(|(.., flux)| *flux > 0.)
            .collect();
        let whole: f32 = pairs.iter().map(|(.., flux)| flux).sum();
        let workers = bhippi_governor::threads(3).max(1);
        let work = bhippi_governor::current();
        // By how far it is spread: 2 to the power of the key, in metres.
        let mut sorted = std::collections::BTreeMap::<i32, Vec<Landed>>::new();
        for (nth, (target, source, flux)) in pairs.iter().enumerate() {
            let each = (PATHS * flux / whole).max(LEAST) as usize;
            let part = each.div_ceil(workers);
            let mut landed = Vec::new();
            std::thread::scope(|scope| {
                let handles: Vec<_> = (0..workers)
                    .map(|w| {
                        let work = &work;
                        scope.spawn(move || {
                            let _in = work.as_ref().map(|w| w.enter());
                            let mut found = Vec::new();
                            for i in (w * part).min(each)..((w + 1) * part).min(each) {
                                if i.is_multiple_of(2048) {
                                    bhippi_governor::breathe().map_err(|_| BakeError::Stopped)?;
                                }
                                let seed = ((i as u64 + 1) << 16) | nth as u64;
                                let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
                                found.extend(scene.send(*source, target, i, each, &mut rng));
                            }
                            Ok::<_, BakeError>(found)
                        })
                    })
                    .collect();
                for h in handles {
                    landed.extend(h.join().unwrap()?);
                }
                Ok::<_, BakeError>(())
            })?;
            sort_by_spread(landed, target.radius, &mut sorted);
        }
        let spots = sorted.into_iter().map(|(k, l)| Spot::new(l, (k as f32).exp2())).collect();
        Ok(Some(Self { spots }))
    }

    /// All the red light that landed anywhere.
    #[cfg(test)]
    pub(super) fn total(&self) -> f32 {
        self.spots.iter().flat_map(|s| &s.landed).map(|p| p.power[0]).sum()
    }

    /// The light that landed round `at`, as `s` sends it to the eye.
    pub(super) fn on(&self, at: V3, n: V3, s: &film::Surface, rng: &mut Rng) -> V3 {
        let mut sum = [0.; 3];
        for spot in &self.spots {
            let r = spot.spread;
            if (0..3).any(|k| at[k] < spot.lo[k] - r || at[k] > spot.hi[k] + r) {
                continue;
            }
            let (lo, hi) = (at.map(|v| cell(v - r, r)), at.map(|v| cell(v + r, r)));
            let norm = 2. * ONE_IN as f32 / (PI * r * r);
            for x in lo[0]..=hi[0] {
                for y in lo[1]..=hi[1] {
                    for z in lo[2]..=hi[2] {
                        let Some(&(a, b)) = spot.cells.get(&[x, y, z]) else { continue };
                        let skip = (rng.next() * ONE_IN as f32) as usize;
                        let here = &spot.landed[a as usize..b as usize];
                        for p in here.iter().skip(skip).step_by(ONE_IN) {
                            let away = sub(p.at, at);
                            let near = 1. - dot(away, away) / (r * r);
                            if near <= 0. || dot(p.n, n) < 0.7 || dot(away, n).abs() > 0.4 * r {
                                continue;
                            }
                            let nl = s.cosine(p.from);
                            if nl < 0.02 {
                                continue;
                            }
                            let sent = s.parts(p.from).0;
                            let k = near * norm / nl;
                            sum = [0, 1, 2].map(|c| sum[c] + sent[c] * p.power[c] * k);
                        }
                    }
                }
            }
        }
        sum
    }
}

/// Sorts landed light by how far it is to be spread.
fn sort_by_spread(
    landed: Vec<Landed>,
    radius: f32,
    sorted: &mut std::collections::BTreeMap<i32, Vec<Landed>>,
) {
    // Counted in small cells, over the nine round each.
    let h = radius * 0.03;
    let key = |v: V3| v.map(|v| (v / h).floor() as i32);
    let mut count: HashMap<[i32; 3], u32> = HashMap::new();
    for p in &landed {
        *count.entry(key(p.at)).or_default() += 1;
    }
    let level = |k: &[i32; 3]| {
        let mut near = 0;
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    near += count.get(&[k[0] + x, k[1] + y, k[2] + z]).copied().unwrap_or(0);
                }
            }
        }
        let wanted = (NEAR * 9. * h * h / (PI * near as f32)).sqrt();
        wanted.clamp(radius * SPREAD[0], radius * SPREAD[1]).log2().round() as i32
    };
    let levels: HashMap<_, _> = count.keys().map(|k| (*k, level(k))).collect();
    for p in landed {
        sorted.entry(levels[&key(p.at)]).or_default().push(p);
    }
}

fn cell(v: f32, r: f32) -> i32 {
    (v / (2. * r)).floor() as i32
}

impl Spot {
    fn new(mut landed: Vec<Landed>, spread: f32) -> Self {
        let key = |p: &Landed| p.at.map(|v| cell(v, spread));
        landed.sort_unstable_by_key(key);
        let mut cells = HashMap::new();
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        let mut first = 0;
        for group in landed.chunk_by(|a, b| key(a) == key(b)) {
            let end = first + group.len() as u32;
            cells.insert(key(&group[0]), (first, end));
            first = end;
            for p in group {
                lo = [0, 1, 2].map(|k| lo[k].min(p.at[k]));
                hi = [0, 1, 2].map(|k| hi[k].max(p.at[k]));
            }
        }
        Self { spread, lo, hi, landed, cells }
    }
}

fn targets(scene: &Scene) -> Vec<Target> {
    let mut boxes: HashMap<u32, (V3, V3)> = HashMap::new();
    for (tri, look) in scene.tris.iter().zip(&scene.look_of) {
        if !scene.looks[*look as usize].bends() {
            continue;
        }
        let b = boxes.entry(*look).or_insert(([f32::MAX; 3], [f32::MIN; 3]));
        for v in [tri.v0, tri.v1, tri.v2] {
            let v = v.to_array();
            b.0 = [0, 1, 2].map(|k| b.0[k].min(v[k]));
            b.1 = [0, 1, 2].map(|k| b.1[k].max(v[k]));
        }
    }
    let mut list: Vec<_> = boxes
        .into_iter()
        .map(|(look, (lo, hi))| {
            let center = scale(add(lo, hi), 0.5);
            let far = |v: V3| dot(sub(v, center), sub(v, center));
            let own = scene.tris.iter().zip(&scene.look_of).filter(|(_, l)| **l == look);
            let radius = own
                .flat_map(|(t, _)| [t.v0, t.v1, t.v2])
                .fold(0f32, |r, v| r.max(far(v.to_array())))
                .sqrt();
            Target { look, center, radius: radius * 1.001 }
        })
        .collect();
    list.sort_by_key(|t| t.look);
    list
}

/// A direction from `from` into the ball of `target`, and the solid angle they
/// are spread over.
fn towards(from: V3, target: &Target, u: [f32; 2]) -> (V3, f32) {
    let to = sub(target.center, from);
    let sin2 = target.radius * target.radius / dot(to, to).max(1e-12);
    let most = if sin2 < 1. { (1. - sin2).sqrt() } else { -1. };
    // 1 - cos, kept exact for a small far target.
    let cap = if sin2 < 1. { sin2 / (1. + most) } else { 2. };
    let down = cap * u[0];
    let r = (down * (2. - down)).max(0.).sqrt();
    let (sin, cos) = (std::f32::consts::TAU * u[1]).sin_cos();
    let axis = normalize(to);
    let (t, b) = film::frame(axis);
    let flat = add(scale(t, r * cos), scale(b, r * sin));
    (normalize(add(flat, scale(axis, 1. - down))), std::f32::consts::TAU * cap)
}

impl Scene {
    /// About how much light `source` sends at `target`.
    fn flux(&self, source: Source, target: &Target) -> f32 {
        let bright = |c: V3| c[0].max(c[1]).max(c[2]);
        let disc = PI * target.radius * target.radius;
        let seen = |from: V3| {
            let to = sub(target.center, from);
            disc / dot(to, to).max(target.radius * target.radius)
        };
        match source {
            Source::Sun => self.sun.map_or(0., |(_, rgb)| bright(rgb) * disc),
            Source::Lamp(k) => {
                let lamp = &self.lamps[k];
                let to = sub(target.center, lamp.pos);
                let near = dot(to, to).sqrt() - target.radius < lamp.range;
                if near { bright(lamp.rgb) * seen(lamp.pos) } else { 0. }
            }
            Source::Glow => {
                (0..64)
                    .map(|i| {
                        let [a, b, c, _] = even4(i, [0.5; 4]);
                        let (tri, point, _) = self.emitter_point([a, b, c]);
                        bright(self.looks[self.look_of[tri] as usize].glow) * seen(point)
                    })
                    .sum::<f32>()
                    / 64.
                    * self.area()
            }
        }
    }

    /// The `i`th of `count` light paths from `source` at `target`: where it
    /// lands, if it goes through the glass and then meets something matte.
    fn send(
        &self,
        source: Source,
        target: &Target,
        i: usize,
        count: usize,
        rng: &mut Rng,
    ) -> Option<Landed> {
        let [a, b, c, d] = even4(i, [0.11, 0.37, 0.59, 0.83]);
        let (mut from, mut dir, mut power, range);
        match source {
            Source::Sun => {
                let (axis, rgb) = self.sun?;
                let l = if self.sun_size > 0. {
                    disk_direction(axis, self.sun_size, [a, b])
                } else {
                    axis
                };
                let (t, s) = film::frame(l);
                let r = target.radius * c.sqrt();
                let (sin, cos) = (std::f32::consts::TAU * d).sin_cos();
                let side = add(scale(t, r * cos), scale(s, r * sin));
                let size = sub(self.hi, self.lo);
                let back = dot(size, size).sqrt() + target.radius;
                from = add(add(target.center, side), scale(l, back));
                dir = scale(l, -1.);
                power = scale(rgb, PI * target.radius * target.radius);
                range = f32::MAX;
            }
            Source::Lamp(k) => {
                let lamp = &self.lamps[k];
                let (t, s) = film::frame(normalize(sub(target.center, lamp.pos)));
                let r = lamp.size * a.sqrt();
                let (sin, cos) = (std::f32::consts::TAU * b).sin_cos();
                from = add(lamp.pos, add(scale(t, r * cos), scale(s, r * sin)));
                let (l, wide) = towards(from, target, [c, d]);
                dir = l;
                power = scale(lamp.rgb, wide * lamp.beam(dir));
                range = lamp.range;
            }
            Source::Glow => {
                let (tri, point, normal) = self.emitter_point([a, b, rng.next()]);
                let (l, wide) = towards(point, target, [c, d]);
                let look = &self.looks[self.look_of[tri] as usize];
                let cos = dot(normal, l);
                if look.closed && cos <= 0. {
                    return None;
                }
                let side = if cos < 0. { -1e-4 } else { 1e-4 };
                from = add(point, scale(normal, side));
                dir = l;
                power = scale(look.glow, look.alpha * self.area() * cos.abs() * wide);
                range = f32::MAX;
            }
        }
        if power.iter().all(|v| *v <= 0.) {
            return None;
        }
        let (mut far, mut entered) = (0f32, false);
        for _ in 0..MEETS {
            let (tri, t) = self.trace(from, dir, f32::MAX)?;
            far += t;
            let id = self.look_of[tri];
            let look = &self.looks[id as usize];
            let hit = add(from, scale(dir, t));
            let on = 1e-4 * (1. + t * 1e-2);
            if !look.casts || (look.alpha < 0.999 && rng.next() >= look.alpha) {
                from = add(hit, scale(dir, on));
                continue;
            }
            let (wide, place) = self.place(tri, hit);
            let mut n = normalize(wide);
            let exiting = dot(n, dir) > 0.;
            if exiting {
                n = scale(n, -1.);
            }
            let glass = look.transmission > 0.;
            if !glass {
                if !entered || look.blocks_from_behind(exiting) || far >= range {
                    return None;
                }
                let fade = if range < f32::MAX {
                    (1. - (far / range).powi(4)).clamp(0., 1.).powi(2)
                } else {
                    1.
                };
                let power = scale(power, fade / count as f32);
                return Some(Landed { at: hit, from: scale(dir, -1.), n, power });
            }
            if look.bends() {
                // Each piece of glass has its own light paths.
                if !entered && id != target.look {
                    return None;
                }
                entered = true;
            }
            let geometric = n;
            let corners = self.normals[tri];
            let mut smooth =
                normalize((0..3).fold([0.; 3], |sum, k| add(sum, scale(corners[k], place[k]))));
            if dot(smooth, n) < 0. {
                smooth = scale(smooth, -1.);
            }
            if dot(smooth, dir) < 0. && dot(smooth, n) > 0.1 {
                n = smooth;
            }
            let skin = look.skin(self.uv(tri, place), exiting);
            let s = film::Surface::new(n, scale(dir, -1.), &skin);
            let (next, weight, _) = s.next(rng.three())?;
            let ahead = dot(next, geometric) > 0.;
            // Mirrored on the outside: camera paths count that.
            if ahead != s.faces(next) || (ahead && !skin.inside) {
                return None;
            }
            power = [0, 1, 2].map(|c| power[c] * weight[c]);
            from = add(hit, scale(geometric, if ahead { on } else { -on }));
            dir = next;
        }
        None
    }
}
