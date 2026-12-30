//! Hulls of ships, from the few lines a shipwright would draw.

use super::deck;
use crate::math::*;
use crate::mats::Mat;
use crate::mesh::{self, Cage, Geo};
use crate::spec::ShipShape;

/// The left half of a hull.
pub(crate) struct Hull {
    /// From the keel up, each from the stern to the bow.
    pub rows: Vec<Vec<V>>,
    /// The rows of the lower and the upper edge of the stripe at the
    /// waterline.
    pub boot: [usize; 2],
    /// The deck from the middle to the side, each from the stern to the bow.
    pub deck: Vec<Vec<V>>,
    /// From the side's upper edge in and down to the deck.
    pub wall: Vec<Vec<V>>,
}

/// Stops of a line in order; a place that is there twice makes a step.
fn curve(p: &[[f64; 2]]) -> Vec<(f64, f64)> {
    let mut l: Vec<(f64, f64)> = p.iter().map(|a| (a[0], a[1])).collect();
    l.sort_by(|a, b| a.0.total_cmp(&b.0));
    l
}

impl Hull {
    pub fn new(s: &ShipShape) -> Result<Hull, String> {
        let [keel, top, wide, mut water, flat, flare, full, sunk] =
            [&s.keel, &s.deck, &s.wide, &s.water, &s.flat, &s.flare, &s.full, &s.sunk]
                .map(|c| curve(c));
        if keel.len() < 2 || top.len() < 2 || wide.len() < 2 {
            return Err("a ship needs the lines keel, deck and wide, each [z, …] points".into());
        }
        let (stern, bow) = (top[0].0, top[top.len() - 1].0);
        let long = bow - stern;
        if long < 0.5 {
            return Err("a ship needs a length".into());
        }
        if water.is_empty() {
            water = wide.clone();
        }
        // Where stem and stern come out of the water the hull has no breadth.
        let steps = 1200;
        let place = |i: i32| stern + long * f64::from(i) / f64::from(steps);
        let wet: Vec<f64> = (0..=steps).map(place).filter(|z| through(&keel, *z) < -1e-6).collect();
        if let (Some(a), Some(b)) = (wet.first(), wet.last()) {
            let (a, b, near) = (*a, *b, long * 0.004);
            if a > stern + 1e-9 {
                water.retain(|w| w.0 > a + near);
                water.insert(0, (a, 0.0));
            }
            if b < bow - 1e-9 {
                water.retain(|w| w.0 < b - near);
                water.push((b, 0.0));
            }
        }
        let or = |c: &[(f64, f64)], z: f64, other: f64| {
            if c.is_empty() { other } else { through(c, z) }
        };
        let [columns, below, above] = s.n;
        let (columns, below, above) = (columns.max(8), below.max(3), above.max(2));
        let [b0, b1] = s.boot;
        let mut rows: Vec<Vec<V>> = vec![Vec::with_capacity(columns + 1); below + above + 3];
        let most = wide.iter().fold(0.0f64, |a, w| a.max(w.1));
        // Quads of the deck about as wide as they are long.
        let across = ((most * columns as f64 / long * 1.6).round() as usize).clamp(4, 24);
        let mut deck: Vec<Vec<V>> = vec![Vec::with_capacity(columns + 1); across + 1];
        let mut wall: Vec<Vec<V>> = vec![Vec::new(); 6];
        for i in 0..=columns {
            // Closer together towards the ends, where the shape bends most.
            let t = i as f64 / columns as f64;
            let t = mix(t, (1.0 - (std::f64::consts::PI * t).cos()) / 2.0, 0.55);
            let z = mix(stern, bow, t);
            let (low, high) = (through(&keel, z), through(&top, z));
            let low = low.min(high - 1e-4);
            let (x_top, x_water) = (through(&wide, z), through(&water, z).max(0.0));
            let x_flat = or(&flat, z, 0.0).min(x_water).max(0.0);
            let (hollow, boxy) = (or(&flare, z, 1.0).max(0.2), or(&full, z, 2.0).max(0.7));
            let at = |y: f64| -> f64 {
                let x = if low >= 0.0 {
                    x_top * ((y - low) / (high - low)).clamp(0.0, 1.0).powf(hollow)
                } else if y <= 0.0 {
                    // From the flat bottom round the bilge up to the water.
                    let c = (y / low).clamp(0.0, 1.0).powf(boxy / 2.0);
                    x_flat + (x_water - x_flat) * (1.0 - c * c).max(0.0).sqrt().powf(2.0 / boxy)
                } else {
                    mix(x_water, x_top, (y / high.max(1e-6)).clamp(0.0, 1.0).powf(hollow))
                };
                x.max(s.stem.min(x_top.max(0.0)))
            };
            // The stern may hang over.
            let back = s.over * (1.0 - smooth(0.0, 0.10, t));
            let put = |x: f64, y: f64| v(x, y, z - back * (y.max(0.0) / high.max(1e-6)));
            rows[0].push(put(0.0, low));
            for k in 0..=below {
                let f = k as f64 / below as f64;
                let y = if low < b0 {
                    let end = (b0 / low).clamp(0.0, 1.0).powf(boxy / 2.0).acos();
                    low * (end * f).cos().max(0.0).powf(2.0 / boxy)
                } else {
                    low
                };
                let x = if k == 0 { x_flat.max(s.stem.min(at(y))) } else { at(y) };
                rows[1 + k].push(put(x, y));
            }
            let y = b1.clamp(low, high);
            rows[2 + below].push(put(at(y), y));
            for k in 1..=above {
                let y = mix(b1.clamp(low, high), high, k as f64 / above as f64);
                rows[2 + below + k].push(put(at(y), y));
            }
            // The bulwark's cap and inner side, and the deck.
            let down = or(&sunk, z, 0.0).clamp(0.0, (high - low) * 0.96);
            let thick = if down > 0.02 { s.thick } else { s.thick.min(0.02) };
            let n = wall.len() - 1;
            for (k, w) in wall.iter_mut().enumerate() {
                if k == 0 {
                    w.push(put((at(high) - thick * 0.0).max(0.0), high));
                    continue;
                }
                // Never through the hull, which may grow narrower below.
                let y = high - down * (k - 1) as f64 / (n - 1) as f64;
                let x = (at(y).min(at(high)) - thick).max(0.0);
                w.push(put(x, y));
            }
            let edge = wall[n][i];
            for (j, d) in deck.iter_mut().enumerate() {
                let t = j as f64 / across as f64;
                let round = edge.x * s.round * (1.0 - t * t);
                d.push(v(edge.x * t, edge.y + round, edge.z));
            }
        }
        Ok(Hull { rows, boot: [1 + below, 2 + below], deck, wall })
    }

    /// Hull and deck, both halves, for what is laid on them.
    pub fn cage(&self) -> Cage {
        let mut c = Cage::default();
        let n = self.rows[0].len();
        for part in [&self.rows, &self.wall, &self.deck] {
            // The deck's rows run outwards: they are taken the other way.
            let rows: Vec<&Vec<V>> = if std::ptr::eq(part, &self.deck) {
                part.iter().rev().collect()
            } else {
                part.iter().collect()
            };
            for side in [1.0, -1.0] {
                let from = c.p.len() as u32;
                c.p.extend(rows.iter().flat_map(|r| r.iter()).map(|p| v(p.x * side, p.y, p.z)));
                let id = |j: usize, i: usize| from + (j * n + i) as u32;
                for j in 0..rows.len() - 1 {
                    for i in 0..n - 1 {
                        let q = [id(j, i), id(j + 1, i), id(j + 1, i + 1), id(j, i + 1)];
                        c.q.push(if side > 0.0 { q } else { [q[3], q[2], q[1], q[0]] });
                    }
                }
            }
        }
        c
    }

    /// The side's upper edge from one place along the ship to another.
    fn brim(&self, from: f64, to: f64, inwards: f64) -> Vec<[f64; 3]> {
        let r = &self.rows[self.rows.len() - 1];
        let (a, b) = (from.min(to), from.max(to));
        let at = |z: f64| {
            let i = r.partition_point(|p| p.z < z).clamp(1, r.len() - 1);
            let t = ((z - r[i - 1].z) / (r[i].z - r[i - 1].z).max(1e-9)).clamp(0.0, 1.0);
            r[i - 1].lerp(r[i], t)
        };
        let mut p = vec![at(a)];
        p.extend(r.iter().filter(|p| p.z > a + 0.05 && p.z < b - 0.05));
        p.push(at(b));
        p.iter().map(|p| [(p.x - inwards).max(0.0), p.y, p.z]).collect()
    }
}

pub(crate) struct Look<'a> {
    pub m: Mat,
    pub under: Mat,
    pub boot: Mat,
    pub deck: Mat,
    pub wall: Mat,
    pub cap: Mat,
    /// Railings along the side's edge: from z, to z.
    /// Where there is a deck; empty: everywhere.
    pub decks: &'a [[f64; 2]],
    pub rails: &'a [[f64; 2]],
    pub rail_h: f64,
    pub rail_m: Mat,
}

/// The hull with its deck and transom, both sides.
pub(crate) fn hull(s: &ShipShape, look: &Look<'_>) -> Result<Geo, String> {
    let h = Hull::new(s)?;
    let n = h.rows[0].len() - 1;
    let mut g = Geo::default();
    let [b0, b1] = h.boot;
    let last = h.rows.len() - 1;
    // Seen from the middle of the deck above, all of it looks away.
    for (from, to, m) in [(0, b0, look.under), (b0, b1, look.boot), (b1, last, look.m)] {
        let mut side = mesh::grid(n, to - from, m, |i, j| h.rows[from + j][i]);
        // The stem and a stern that hangs over have their colour by height.
        for k in 0..side.q.len() {
            let low = side.q[k].iter().map(|i| side.p[*i as usize].y).fold(f64::MAX, f64::min);
            if from == 0 && low > s.boot[1] - 1e-6 {
                side.m[k] = look.m;
            } else if from == 0 && low > s.boot[0] - 1e-6 {
                side.m[k] = look.boot;
            }
        }
        g.add(side.flipped().shaded(26.0).both());
        // The transom.
        let across = 8;
        let end = mesh::grid(across, to - from, m, |i, j| {
            let p = h.rows[from + j][0];
            v(p.x * (i as f64 / across as f64 * 2.0 - 1.0), p.y, p.z)
        });
        g.add(end.facing(-Z).shaded(26.0));
    }
    let deck = h.deck.len() - 1;
    // A deck that rises to its middle ends in a lip above the transom.
    if h.deck[0][0].y - h.deck[deck][0].y > 0.004 {
        let low = h.deck[deck][0].y;
        let lip = mesh::grid(deck * 2, 1, look.m, |i, j| {
            let k = i as i64 - deck as i64;
            let p = h.deck[k.unsigned_abs() as usize][0];
            v(p.x * k.signum() as f64, if j == 0 { low } else { p.y }, p.z)
        });
        g.add(lip.facing(-Z).shaded(26.0));
    }
    let flat = mesh::grid(n, deck * 2, look.deck, |i, j| {
        let k = j as i64 - deck as i64;
        let p = h.deck[k.unsigned_abs() as usize][i];
        v(p.x * k.signum() as f64, p.y, p.z)
    });
    let mut flat = flat.facing(Y);
    if !look.decks.is_empty() {
        let on = |z: f64| look.decks.iter().any(|d| z > d[0].min(d[1]) && z < d[0].max(d[1]));
        let keep: Vec<bool> = (flat.q.iter())
            .map(|q| on(q.iter().map(|i| flat.p[*i as usize].z).sum::<f64>() / 4.0))
            .collect();
        flat.keep(|i| keep[i]);
    }
    if !flat.q.is_empty() {
        g.add(flat.shaded(26.0));
    }
    let cap = mesh::grid(n, 1, look.cap, |i, j| h.wall[j][i]);
    g.add(cap.facing(Y).shaded(26.0).both());
    let inner = h.wall.len() - 1;
    if !s.sunk.is_empty() {
        let wall = mesh::grid(n, inner - 1, look.wall, |i, j| h.wall[1 + j][i]);
        g.add(wall.flipped().shaded(26.0).both());
        // The transom's inner side.
        let (a, b) = (h.wall[1][0], h.wall[inner][0]);
        if a.y - b.y > 0.02 {
            let back = mesh::grid(8, inner - 1, look.wall, |i, j| {
                let p = h.wall[1 + j][0];
                v(p.x * (i as f64 / 4.0 - 1.0), p.y, p.z + s.thick)
            });
            g.add(back.facing(Z).shaded(26.0));
            let top = mesh::grid(8, 1, look.cap, |i, j| {
                v(a.x * (i as f64 / 4.0 - 1.0), a.y + 0.0005, a.z + s.thick * j as f64)
            });
            g.add(top.facing(Y).shaded(26.0));
        }
    }
    for [a, b] in look.rails {
        let p = h.brim(*a, *b, (s.thick * 0.5).min(0.12));
        let size = [look.rail_h, (look.rail_h * 0.018).clamp(0.006, 0.02), 1.6];
        g.add(deck::rail(&p, true, size, 3, Y, look.rail_m)?.both());
    }
    Ok(g)
}
