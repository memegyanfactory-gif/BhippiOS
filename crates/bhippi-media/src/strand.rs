//! Single strands: hairs, whiskers, grass, cables. Each is found as a line of
//! its own, thinner than a pixel if need be, followed smoothly over crossings
//! and small gaps, measured, and drawn again as a tapering curve.

use crate::field::Field;
use crate::geo::{P, add, dot, far, mix, mul, side, sub, unit};
use crate::planes::{Planes, shared, spread};

/// How much the picture is smoothed to find thin and wide lines, and how far
/// from their middle the sides are looked at.
const SIZES: [(f32, f64); 2] = [(0.7, 2.2), (1.6, 4.4)];
/// Pixels from one point of a strand to the next.
pub const STEP: f64 = 2.0;
/// The sharpest bend, as a turn per pixel.
const BEND: f64 = 0.11;

/// One strand, from its root to its tip. A pixel's middle is at .5.
#[derive(Debug, Clone, PartialEq)]
pub struct Strand {
    /// The same strand has the same number in every frame.
    pub id: usize,
    pub line: Vec<P>,
    /// Its shape when it was found, point for point: it bends away from that
    /// only as a whole.
    pub rest: Vec<P>,
    /// Its thickness at each point, in pixels; often less than one.
    pub wide: Vec<f32>,
    /// How far the picture blurs it, as the width of a bell in pixels.
    pub soft: f32,
    pub colour: [f32; 3],
    /// How far it stands out from the grain, in times the grain.
    pub clear: f32,
    /// Joined to the thing or to another strand.
    pub rooted: bool,
}

impl Strand {
    pub fn long(&self) -> f64 {
        crate::geo::length(&self.line, false)
    }

    /// Its thickness in the middle.
    pub fn thick(&self) -> f32 {
        self.wide[self.wide.len() / 2]
    }

    /// The point and the direction at a share (0 to 1) of the way to the tip.
    pub fn at(&self, t: f64) -> (P, P, f32) {
        let n = self.line.len() - 1;
        let v = (t.clamp(0.0, 1.0) * n as f64).min(n as f64 - 1e-9).max(0.0);
        let i = v as usize;
        let (a, b, f) = (self.line[i], self.line[(i + 1).min(n)], v - i as f64);
        let w = self.wide[i] + (self.wide[(i + 1).min(n)] - self.wide[i]) * f as f32;
        (mix(a, b, f), unit(sub(b, a)), w)
    }
}

/// One way to see a picture as light and dark: how much of red, green and
/// blue to take, and how far a thing then stands out from the grain.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mix {
    pub name: &'static str,
    pub of: [f32; 3],
    pub clear: f32,
}

/// The grain of a picture: how its colours jitter from pixel to pixel where
/// `on` says so, as spreads of red, green, blue and of their pairs.
pub fn grain(p: &Planes, on: impl Fn(usize) -> bool) -> [[f32; 3]; 3] {
    let (w, h) = (p.w, p.h);
    let mut all: Vec<[f32; 3]> = Vec::new();
    let step = ((w * h) / 200_000).max(1);
    for i in (0..w * h).step_by(step) {
        let (x, y) = (i % w, i / w);
        if x < 2 || y < 2 || x + 2 >= w || y + 2 >= h || !on(i) {
            continue;
        }
        // What two smooth neighbours on either side do not explain.
        all.push(std::array::from_fn(|k| {
            let c = &p.c[k];
            c[i] - (c[i - 2] + c[i + 2] + c[i - 2 * w] + c[i + 2 * w]) / 4.0
        }));
    }
    if all.len() < 50 {
        return [[4.0, 0.0, 0.0], [0.0, 4.0, 0.0], [0.0, 0.0, 4.0]];
    }
    // The calmer half: lines and edges are no grain.
    let size = |v: &[f32; 3]| v.iter().map(|v| v * v).sum::<f32>();
    all.sort_by(|a, b| size(a).total_cmp(&size(b)));
    all.truncate(all.len() * 6 / 10);
    let mut n = [[0f32; 3]; 3];
    for v in &all {
        (0..9).for_each(|i| n[i / 3][i % 3] += v[i / 3] * v[i % 3]);
    }
    // The part that was left out is the louder one.
    n = n.map(|r| r.map(|v| v / all.len() as f32 * 2.6));
    (0..3).for_each(|k| n[k][k] += 0.4);
    n
}

/// Red, green, blue, their common light and the mix in which a colour stands
/// out most from another, given the grain; each scaled so that the grain is 1.
pub fn mixes(own: [f32; 3], ground: [f32; 3], grain: &[[f32; 3]; 3]) -> [Mix; 5] {
    let away: [f32; 3] = std::array::from_fn(|k| own[k] - ground[k]);
    let best = crate::geo::solved(*grain, away).unwrap_or_default();
    let one = |name, of: [f32; 3]| {
        let noise: f32 = (0..9).map(|i| of[i / 3] * grain[i / 3][i % 3] * of[i % 3]).sum();
        let of = of.map(|v| v / noise.max(1e-9).sqrt());
        Mix { name, of, clear: (0..3).map(|k| of[k] * away[k]).sum::<f32>().abs() }
    };
    [
        one("red", [1.0, 0.0, 0.0]),
        one("green", [0.0, 1.0, 0.0]),
        one("blue", [0.0, 0.0, 1.0]),
        one("light", [0.2126, 0.7152, 0.0722]),
        one("mix", if best == [0.0; 3] { [0.33; 3] } else { best }),
    ]
}

/// What strands are looked for in.
#[derive(Clone)]
pub struct Seen {
    /// Only the thin lines of the picture, in one mix of its colours in which
    /// the grain is 1. The edge of a shoulder is no line, and a wall's shades
    /// push no strand aside.
    pub plain: Field,
    /// How far a strand's own colour lies above (or below) its ground there.
    pub away: Field,
    /// How much of each pixel is strand: the ground is 0, a strand's colour 1.
    pub part: Field,
}

/// The lines of a picture, thin and wide ones.
pub struct Lines<'a> {
    seen: &'a Seen,
    soft: Vec<Field>,
    /// How restless the picture is near each place, for each size: a line has
    /// to be clearer than that. Calm walls show the faintest hair.
    restless: Vec<Field>,
}

/// Pixels to one place at which restlessness is measured.
const CELL: usize = 20;
/// How many times clearer than its surroundings a line must be to go on, and
/// to begin.
pub const LEAST: [f32; 2] = [1.5, 3.4];
/// What the faintest line needs, as a share of the strand's own colour, and in
/// times the grain.
const FAINT: f32 = 0.004;
const GRAIN: f32 = 0.12;

/// Where strands may be.
pub struct Zone<'a> {
    /// How deep inside the thing each pixel lies, below 0 outside.
    pub deep: &'a Field,
    /// How far outside strands reach.
    pub reach: f32,
    /// Only here, when it is said.
    pub only: Option<&'a [bool]>,
}

impl Zone<'_> {
    pub fn has(&self, i: usize) -> bool {
        (-self.reach..=0.5).contains(&self.deep.v[i]) && self.only.is_none_or(|o| o[i])
    }

    fn holds(&self, p: P) -> bool {
        let (w, h) = (self.deep.w, self.deep.h);
        p[0] >= 0.0 && p[1] >= 0.0 && p[0] < w as f64 && p[1] < h as f64 && {
            let i = p[1] as usize * w + p[0] as usize;
            self.deep.v[i] > -self.reach - 4.0 && self.only.is_none_or(|o| o[i])
        }
    }
}

/// The place and the direction after a way of `s` pixels on a bow.
fn bow(p: P, turn: f64, bend: f64, s: f64) -> (P, P) {
    let now = turn + bend * s;
    // The straight way to the end of a short bow.
    let mean = turn + bend * s / 2.0;
    (add(p, [mean.cos() * s, mean.sin() * s]), [now.cos(), now.sin()])
}

impl<'a> Lines<'a> {
    pub fn of(seen: &'a Seen, zone: &Zone) -> Self {
        let raw = &seen.plain;
        let (w, h) = (raw.w, raw.h);
        let soft: Vec<Field> = shared(SIZES.len(), |k| raw.blurred(SIZES[k].0));
        let (cw, ch) = (w.div_ceil(CELL), h.div_ceil(CELL));
        let restless = (0..SIZES.len())
            .map(|k| {
                let q = SIZES[k].1 as usize;
                let f = &soft[k];
                let mut near: Vec<Vec<f32>> = vec![Vec::new(); cw * ch];
                for i in (0..w * h)
                    .filter(|i| zone.deep.v[*i] < -2.0 && zone.deep.v[*i] > -zone.reach - 12.0)
                {
                    let (x, y) = (i % w, i / w);
                    if x < q || y < q || x + q >= w || y + q >= h || (x + y) % 2 == 1 {
                        continue;
                    }
                    // How far a pixel is off from what lies round it.
                    let round = (f.v[i - q] + f.v[i + q] + f.v[i - q * w] + f.v[i + q * w]) / 4.0;
                    near[y / CELL * cw + x / CELL].push((f.v[i] - round).abs());
                }
                // Lines cover less than half of a place.
                let mut cells: Vec<([f32; 1], f32)> = near
                    .into_iter()
                    .map(|mut v| {
                        if v.len() < 24 {
                            return ([0.0], 0.0);
                        }
                        let n = v.len() * 45 / 100;
                        ([*v.select_nth_unstable_by(n, f32::total_cmp).1], 1.0)
                    })
                    .collect();
                spread(&mut cells, cw, ch);
                // Where strands lie close they are not the ground's own
                // restlessness: the calmest place nearby tells that.
                let calmest = |i: usize| {
                    let (x, y) = (i % cw, i / cw);
                    let near = (y.saturating_sub(1)..(y + 2).min(ch)).flat_map(|y| {
                        (x.saturating_sub(1)..(x + 2).min(cw)).map(move |x| y * cw + x)
                    });
                    near.map(|i| cells[i].0[0]).fold(f32::MAX, f32::min)
                };
                let far = |i: usize| {
                    let at = |v: usize, n: usize| (v * CELL + CELL / 2).min(n - 1);
                    seen.away.v[at(i / cw, h) * w + at(i % cw, w)].abs()
                };
                let v = (0..cw * ch)
                    .map(|i| (cells[i].0[0].min(calmest(i) * 2.5)).max(FAINT * far(i)).max(GRAIN));
                Field { w: cw, h: ch, v: v.collect() }
            })
            .collect();
        Self { seen, soft, restless }
    }

    /// Whether strands are lighter (1) or darker (-1) than their ground here.
    fn turned(&self, p: P) -> f32 {
        let f = &self.seen.away;
        let at = |v: f64, n: usize| (v.max(0.0) as usize).min(n - 1);
        if f.v[at(p[1], f.h) * f.w + at(p[0], f.w)] < 0.0 { -1.0 } else { 1.0 }
    }

    /// How clear a line has to be here, for 1.
    pub fn calm(&self, k: usize, p: P) -> f32 {
        self.restless[k].at(p[0] / CELL as f64, p[1] / CELL as f64)
    }

    /// How clearly a line runs through these places: its middle against the
    /// stronger one of its sides, so that the edge of a surface is no line.
    fn clear(&self, k: usize, places: impl Iterator<Item = (P, P, f32)>) -> f32 {
        let (f, q) = (&self.soft[k], SIZES[k].1);
        let (mut c, mut l, mut r, mut n) = (0.0, 0.0, 0.0, 0.0);
        for (p, d, weight) in places {
            let s = mul(side(d), q);
            let k = weight * self.turned(p);
            c += f.at(p[0], p[1]) * k;
            l += f.at(p[0] + s[0], p[1] + s[1]) * k;
            r += f.at(p[0] - s[0], p[1] - s[1]) * k;
            n += weight;
        }
        (c - l.max(r)) / n
    }

    /// A straight piece of 11 pixels with its middle at `p`.
    fn piece(&self, k: usize, p: P, turn: f64) -> f32 {
        let d = [turn.cos(), turn.sin()];
        self.clear(k, (-5..=5).map(|i| (add(p, mul(d, f64::from(i))), d, 1.0)))
    }

    /// Places on lines, with their direction and size, the clearest first.
    fn seeds(&self, zone: &Zone) -> Vec<(f32, P, f64, usize)> {
        let (w, h) = (self.seen.plain.w, self.seen.plain.h);
        const ROWS: usize = 16;
        let parts = h.div_ceil(ROWS);
        let some = |n: usize| {
            let mut out = Vec::new();
            let (k, f) = (n / parts, &self.soft[n / parts]);
            let s = [1usize, 2][k];
            let from = n % parts * ROWS;
            for i in (from * w..(from + ROWS).min(h) * w).filter(|i| zone.has(*i)) {
                let (x, y) = (i % w, i / w);
                if x < 2 * s
                    || y < 2 * s
                    || x + 2 * s >= w
                    || y + 2 * s >= h
                    || (k > 0 && (x + y) % 2 == 1)
                {
                    continue;
                }
                let turn = if self.seen.away.v[i] < 0.0 { -1.0 } else { 1.0 };
                let v = |dx: i32, dy: i32| {
                    turn * f.v[((y as i32 + dy * s as i32) as usize) * w
                        + (x as i32 + dx * s as i32) as usize]
                };
                let (xx, yy) =
                    (v(1, 0) - 2.0 * v(0, 0) + v(-1, 0), v(0, 1) - 2.0 * v(0, 0) + v(0, -1));
                let xy = (v(1, 1) + v(-1, -1) - v(1, -1) - v(-1, 1)) / 4.0;
                let half = ((xx - yy) / 2.0).hypot(xy);
                let bow = -((xx + yy) / 2.0 - half);
                let p = [x as f64 + 0.5, y as f64 + 0.5];
                let calm = self.calm(k, p);
                if bow < calm {
                    continue;
                }
                // Across the line, where the light bends most.
                let across =
                    0.5 * f64::from((2.0 * xy).atan2(xx - yy)) + std::f64::consts::FRAC_PI_2;
                let n = [across.cos(), across.sin()];
                let near = |t: f64| turn * f.at(p[0] + n[0] * t, p[1] + n[1] * t);
                if v(0, 0) < near(s as f64) || v(0, 0) < near(-(s as f64)) {
                    continue;
                }
                let turn = across + std::f64::consts::FRAC_PI_2;
                let best = [-0.21, 0.0, 0.21].map(|d| (self.piece(k, p, turn + d), turn + d));
                let best =
                    best.into_iter().max_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((0.0, turn));
                if best.0 > calm * LEAST[1] {
                    out.push((best.0 / calm, p, best.1, k));
                }
            }
            out
        };
        let mut out = shared(parts * self.soft.len(), some).concat();
        out.sort_by(|a, b| b.0.total_cmp(&a.0));
        out
    }

    /// Follows a line from a place in one direction. `taken` says that a place
    /// belongs to another strand that runs the same way.
    fn walk(
        &self,
        k: usize,
        from: P,
        turn: f64,
        zone: &Zone,
        taken: &dyn Fn(P, P) -> Option<bool>,
    ) -> (Vec<P>, bool) {
        let (mut p, mut turn, mut bend) = (from, turn, 0.0f64);
        let mut line = Vec::new();
        let (mut good, mut gone, mut with) = (0usize, 0.0, 0);
        const AHEAD: [(f64, f32); 6] =
            [(1.5, 1.0), (3.0, 1.0), (4.5, 0.9), (6.0, 0.7), (8.0, 0.5), (10.0, 0.35)];
        let inside = |p: P| {
            let (x, y) = (p[0], p[1]);
            x >= 0.0 && y >= 0.0 && x < self.seen.plain.w as f64 && y < self.seen.plain.h as f64
        };
        for _ in 0..500 {
            let calm = self.calm(k, p) * LEAST[0];
            let mut best = (f32::MIN, 0.0, 0.0);
            for db in -2i32..=2 {
                let b = (bend * 0.9 + f64::from(db) * 0.022).clamp(-BEND, BEND);
                for dt in -1i32..=1 {
                    let t = turn + f64::from(dt) * 0.09;
                    let c = self.clear(
                        k,
                        AHEAD.iter().map(|(s, w)| {
                            let (q, d) = bow(p, t, b, *s);
                            (q, d, *w)
                        }),
                    );
                    // A strand bends evenly.
                    let c = c - calm * (0.10 * db.abs() as f32 + 0.10 * dt.abs() as f32);
                    if c > best.0 {
                        best = (c, t, b);
                    }
                }
            }
            let ok = best.0 > calm;
            if !ok {
                // Straight on over a gap.
                best = (best.0, turn, bend * 0.5);
            }
            let (q, d) = bow(p, best.1, best.2, STEP);
            if !inside(q) {
                break;
            }
            (p, turn, bend) = (q, d[1].atan2(d[0]), best.2);
            line.push(p);
            let deep = zone.deep.at(p[0], p[1]);
            if ok {
                (good, gone) = (line.len(), 0.0);
            } else {
                gone += STEP;
            }
            if deep > 1.0 {
                return (line, true);
            }
            let other = taken(p, d);
            with = if other.is_some() { with + 1 } else { 0 };
            if with >= 4 {
                line.truncate(line.len() - 3);
                return (line, other == Some(true));
            }
            if gone > 7.0 || !zone.holds(p) {
                break;
            }
        }
        line.truncate(good);
        (line, false)
    }

    /// Lays a line onto the middle of what is seen; `rest` is the shape it
    /// keeps.
    fn centred(&self, k: usize, line: &[P], rest: Option<&[P]>) -> Vec<P> {
        let f = &self.soft[k];
        centred(&|q, p| self.turned(p) * f.at(q[0], q[1]), &|p| self.calm(k, p), line, 3, rest)
    }

    /// How clearly each point of a line is seen together with its neighbours.
    fn clearness(&self, k: usize, line: &[P]) -> Vec<f32> {
        let n = line.len();
        let way = |i: usize| unit(sub(line[(i + 1).min(n - 1)], line[i.saturating_sub(1)]));
        (0..n)
            .map(|i| {
                let near = i.saturating_sub(3)..(i + 4).min(n);
                self.clear(k, near.map(|j| (line[j], way(j), 1.0))) / self.calm(k, line[i])
            })
            .collect()
    }

    /// The parts of a line in which a strand is really seen.
    fn parts(&self, k: usize, line: &[P]) -> Vec<Vec<P>> {
        let on = self.clearness(k, line).into_iter().map(|c| c > LEAST[0] * 0.6);
        runs(on, 5).into_iter().filter(|r| r.len() >= 5).map(|r| line[r].to_vec()).collect()
    }

    /// All strands that reach out of the thing, except those in `known`, each
    /// begun where it is clearest: at least this clear.
    pub fn strands(&self, zone: &Zone, known: &[Strand], least: f32) -> Vec<Strand> {
        const MOST: usize = 600;
        let (w, h) = (self.seen.plain.w, self.seen.plain.h);
        // For each pixel the direction of the strand that lies there, as a
        // half turn from 1 to 255, and whether that one is rooted.
        let mut used = vec![(0u8, false); w * h];
        let mark = |used: &mut Vec<(u8, bool)>, line: &[P], rooted: bool| {
            for v in line.windows(2) {
                let d = unit(sub(v[1], v[0]));
                let t = (d[1].atan2(d[0]).rem_euclid(std::f64::consts::PI) / std::f64::consts::PI
                    * 254.0) as u8
                    + 1;
                for i in 0..=2 {
                    let p = mix(v[0], v[1], f64::from(i) / 2.0);
                    for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                        let (x, y) = (p[0] + dx, p[1] + dy);
                        if x >= 0.0 && y >= 0.0 && x < w as f64 && y < h as f64 {
                            used[y as usize * w + x as usize] = (t, rooted);
                        }
                    }
                }
            }
        };
        known.iter().for_each(|s| mark(&mut used, &s.line, s.rooted));
        let mut out: Vec<Strand> = Vec::new();
        for (_, p, turn, k) in self.seeds(zone).into_iter().take_while(|s| s.0 > least) {
            if out.len() >= MOST {
                break;
            }
            let taken = |p: P, d: P| {
                if p[0] < 0.0 || p[1] < 0.0 || p[0] >= w as f64 || p[1] >= h as f64 {
                    return None;
                }
                let (t, rooted) = used[p[1] as usize * w + p[0] as usize];
                if t == 0 {
                    return None;
                }
                let own = d[1].atan2(d[0]).rem_euclid(std::f64::consts::PI) / std::f64::consts::PI
                    * 254.0
                    + 1.0;
                let off = (own - f64::from(t)).abs();
                (off.min(254.0 - off) < 254.0 * 20.0 / 180.0).then_some(rooted)
            };
            let d = [turn.cos(), turn.sin()];
            if taken(p, d).is_some() {
                continue;
            }
            let (a, a_joined) = self.walk(k, p, turn, zone, &taken);
            let (b, b_joined) = self.walk(k, p, turn + std::f64::consts::PI, zone, &taken);
            let mut line: Vec<P> = b.into_iter().rev().chain([p]).chain(a).collect();
            if line.len() < 5 {
                continue;
            }
            // The root is where it is joined, else the end nearer to the thing.
            let deep = |p: &P| zone.deep.at(p[0], p[1]);
            let (first, last) = (deep(&line[0]), deep(&line[line.len() - 1]));
            let turned = match (b_joined, a_joined) {
                (true, false) => false,
                (false, true) => true,
                _ => last > first,
            };
            if turned {
                line.reverse();
            }
            let line = self.centred(k, &line, None);
            for (n, line) in self.parts(k, &line).into_iter().enumerate() {
                let mut rooted = n == 0 && (a_joined || b_joined);
                let line = self.rooted(line, zone, &mut rooted);
                let long = crate::geo::length(&line, false);
                let clear = self.seen(k, &line);
                let out_there = line.iter().map(|p| -deep(p)).fold(f32::MIN, f32::max);
                // One that hangs in the air has to be long and clear.
                let fine =
                    if rooted { long >= 9.0 && clear > 2.4 } else { long >= 20.0 && clear > 3.6 };
                if !fine || out_there < 2.0 {
                    continue;
                }
                mark(&mut used, &line, rooted);
                let (wide, soft) = thick(&self.seen.part, &line, SIZES[k].1);
                out.push(Strand {
                    id: 0,
                    wide: tapered(&wide, long),
                    rest: line.clone(),
                    line,
                    soft,
                    colour: [0.0; 3],
                    clear,
                    rooted,
                });
            }
        }
        // What is far thicker or softer than all others is a fold or a shadow.
        let common = |f: &dyn Fn(&Strand) -> f32| {
            let mut v: Vec<f32> = known.iter().chain(&out).map(f).collect();
            v.sort_by(f32::total_cmp);
            v.get(v.len() / 2).copied().unwrap_or(1.0)
        };
        let (wide, soft) = (common(&Strand::thick), common(&|s| s.soft));
        if known.len() + out.len() >= 8 {
            out.retain(|s| s.thick() < wide * 6.0 && s.soft < (soft * 1.8).max(1.0));
        }
        self.joined(self.flowing(out, known, zone), zone)
    }

    /// Without the short strands that run across what is seen round them: in
    /// dense hair such lines are only seen where many tips lie side by side.
    fn flowing(&self, all: Vec<Strand>, known: &[Strand], zone: &Zone) -> Vec<Strand> {
        const C: usize = 8;
        let f = &self.soft[0];
        let (w, h) = (f.w, f.h);
        let (cw, ch) = (w.div_ceil(C), h.div_ceil(C));
        // Which way the picture changes in each place, and how much.
        let mut way = vec![[0f32; 3]; cw * ch];
        for i in
            (0..w * h).filter(|i| zone.deep.v[*i] < 16.0 && zone.deep.v[*i] > -zone.reach - 4.0)
        {
            let (x, y) = (i % w, i / w);
            if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                continue;
            }
            let (dx, dy) = (f.v[i + 1] - f.v[i - 1], f.v[i + w] - f.v[i - w]);
            let o = &mut way[y / C * cw + x / C];
            *o = [o[0] + dx * dx - dy * dy, o[1] + 2.0 * dx * dy, o[2] + dx * dx + dy * dy];
        }
        let near: Vec<[f32; 2]> = (0..cw * ch)
            .map(|i| {
                let (x, y) = (i % cw, i / cw);
                let mut sum = [0f32; 3];
                for (v, down) in (y.saturating_sub(2)..(y + 3).min(ch)).map(|v| (v, v.abs_diff(y)))
                {
                    for u in x.saturating_sub(2)..(x + 3).min(cw) {
                        let k = [1.0, 0.7, 0.3][down] * [1.0, 0.7, 0.3][u.abs_diff(x)];
                        (0..3).for_each(|n| sum[n] += way[v * cw + u][n] * k);
                    }
                }
                // Lines run where it changes least.
                [-sum[0], -sum[1]].map(|v| v / sum[2].max(1e-6))
            })
            .collect();
        let pieces = |s: &Strand| -> Vec<(usize, P, f64)> {
            let one = |v: &[P]| {
                let p = mix(v[0], v[1], 0.5);
                let at = [0, 1].map(|k| (p[k].max(0.0) as usize / C).min([cw, ch][k] - 1));
                (at[1] * cw + at[0], unit(sub(v[1], v[0])), far(v[0], v[1]))
            };
            s.line.windows(2).map(one).collect()
        };
        // Pixels of strands in each place.
        let mut many = vec![0f32; cw * ch];
        known.iter().chain(&all).flat_map(&pieces).for_each(|(i, _, l)| many[i] += l as f32);
        let many = crate::planes::mean_near(&many, cw, ch, 1);
        let stays = |s: &Strand| {
            // From 1, with all others, to -1, across all others; and how
            // crowded it is there, in pixels of strands to a pixel.
            let (mut with, mut crowd, mut long) = (0.0, 0.0, 0.0);
            for (i, d, l) in pieces(s) {
                let n = near[i].map(f64::from);
                with += ((d[0] * d[0] - d[1] * d[1]) * n[0] + 2.0 * d[0] * d[1] * n[1]) * l;
                crowd += f64::from(many[i]) / (C * C) as f64 * l;
                long += l;
            }
            let (with, crowd) = (with / long, crowd / long);
            // The longer and clearer it is, the more it may go its own way;
            // but among many tips a line across them is no strand.
            let free = (long / 100.0).min(0.6) * f64::from(s.clear / 6.0).min(1.5);
            with > 0.16 - free * (1.0 - (crowd - 0.15) / 0.2).clamp(0.0, 1.0)
        };
        let stays: Vec<bool> = all.iter().map(stays).collect();
        all.into_iter().zip(stays).filter(|s| s.1).map(|s| s.0).collect()
    }

    /// Pieces of one strand made one again: where it crosses others it breaks.
    fn joined(&self, mut all: Vec<Strand>, zone: &Zone) -> Vec<Strand> {
        const GAP: f64 = 16.0;
        let end = |l: &[P], tip: bool| {
            let n = l.len();
            let k = 4.min(n - 1);
            if tip {
                (l[n - 1], unit(sub(l[n - 1], l[n - 1 - k])))
            } else {
                (l[0], unit(sub(l[k], l[0])))
            }
        };
        // The best next piece for each: near, straight on, in the same light.
        let mut pairs = Vec::new();
        for (a, s) in all.iter().enumerate() {
            let (p, d) = end(&s.line, true);
            for (b, t) in all.iter().enumerate().filter(|(b, t)| *b != a && !t.rooted) {
                let (q, e) = end(&t.line, false);
                let (gap, way) = (far(p, q), unit(sub(q, p)));
                let straight =
                    if gap < 2.5 { dot(d, e) } else { dot(d, e).min(dot(d, way)).min(dot(way, e)) };
                let like = (s.thick() / t.thick().max(1e-3)).clamp(1e-3, 1e3).ln().abs();
                if gap < GAP && straight > 0.88 && like < 1.4 {
                    pairs.push((gap + (1.0 - straight) * 60.0 + f64::from(like) * 3.0, a, b));
                }
            }
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut next, mut before) = (vec![None; all.len()], vec![None; all.len()]);
        for (_, a, b) in pairs {
            // No ring.
            let mut first = Some(a);
            while let Some(i) = first.filter(|i| *i != b) {
                first = before[i];
            }
            if next[a].is_none() && before[b].is_none() && first.is_none() {
                (next[a], before[b]) = (Some(b), Some(a));
            }
        }
        let mut out = Vec::new();
        for i in (0..all.len()).filter(|i| before[*i].is_none()) {
            let mut s = all[i].clone();
            let mut at = next[i];
            if at.is_none() {
                out.push(s);
                continue;
            }
            while let Some(k) = at {
                let t = &all[k];
                let (p, q) = (s.line[s.line.len() - 1], t.line[0]);
                let n = (far(p, q) / STEP) as usize;
                s.line.extend((1..=n).map(|i| mix(p, q, i as f64 / (n + 1) as f64)));
                s.line.extend(&t.line);
                s.clear = s.clear.max(t.clear);
                at = next[k];
            }
            let k = usize::from(s.thick() > 2.5);
            let even = vec![0.0; s.line.len()];
            s.line = self.centred(k, &evenly(&s.line, &even).0, None);
            s.line = self.rooted(std::mem::take(&mut s.line), zone, &mut s.rooted);
            let (wide, soft) = thick(&self.seen.part, &s.line, SIZES[k].1);
            (s.wide, s.soft, s.rest) = (tapered(&wide, s.long()), soft, s.line.clone());
            out.push(s);
        }
        all.clear();
        out
    }

    /// The known strands and all others, the faintest too: what is found is
    /// taken away, and what is left is searched again. New ones have no number.
    pub fn every(
        seen: &Seen,
        zone: &Zone,
        known: Vec<Strand>,
        rounds: usize,
        thickest: f32,
    ) -> Vec<Strand> {
        let mut all = known;
        let mut left = std::borrow::Cow::Borrowed(seen);
        // Hairs do not come from nowhere: beside known ones only a long and
        // clear line is a new one.
        let fresh = all.is_empty();
        let mut least = if fresh { (0.0, 0.0) } else { (24.0, 4.0) };
        let mut on = if fresh { Vec::new() } else { fitted(&mut all, &seen.part, 2, false) };
        for round in 0..rounds {
            if !on.is_empty() {
                let left = left.to_mut();
                for (i, on) in on.iter().enumerate() {
                    left.part.v[i] = seen.part.v[i] - on;
                    left.plain.v[i] = seen.plain.v[i] - on * seen.away.v[i];
                }
            }
            let more =
                Lines::of(&left, zone).strands(zone, &all, if fresh { LEAST[1] } else { 6.0 });
            let bent = |s: &Strand| {
                let turn = |v: &[P]| {
                    dot(unit(sub(v[2], v[0])), unit(sub(v[4], v[2]))).clamp(-1.0, 1.0).acos()
                };
                s.line.windows(5).step_by(2).map(turn).sum::<f64>() / s.long()
            };
            let good = |s: &Strand| {
                s.thick() <= thickest
                    && s.long() >= least.0
                    && s.clear >= least.1
                    && (least.0 < 20.0 || bent(s) < 0.03)
            };
            let more: Vec<Strand> = more.into_iter().filter(good).collect();
            // The second look also meets what the first one drew a little off.
            least = (least.0.max(14.0), least.1.max(3.2));
            let last = more.len() * 20 < all.len() || round + 1 == rounds;
            let some = more.len();
            all.extend(more);
            if some > 0 {
                on = fitted(&mut all, &seen.part, if last && round > 0 { 5 } else { 3 }, fresh);
            }
            if last {
                break;
            }
        }
        // Where much more lies beside a strand than all strands explain, there
        // is a fold or a shadow and no strand.
        let rest =
            |i: usize| if zone.deep.v[i] > -2.0 { 0.0 } else { (seen.part.v[i] - on[i]).max(0.0) };
        let left = Field { w: zone.deep.w, h: zone.deep.h, v: (0..on.len()).map(rest).collect() };
        let left = left.blurred(1.5);
        let alone = |s: &Strand, i: usize| {
            let n = s.line.len();
            let d = unit(sub(s.line[(i + 1).min(n - 1)], s.line[i.saturating_sub(1)]));
            let near =
                [-3.5, 3.5].map(|t| add(s.line[i], mul(side(d), t))).map(|p| left.at(p[0], p[1]));
            near[0].max(near[1]) * 0.6 < (s.wide[i] / (s.soft.hypot(0.29) * 2.5)).min(1.0)
        };
        // Nor is one a strand that is far thicker than all others.
        let mut wide: Vec<f32> = all.iter().map(Strand::thick).collect();
        wide.sort_by(f32::total_cmp);
        let most = wide.get(wide.len() / 2).map_or(f32::MAX, |w| (w * 7.0).max(1.2));
        let mut out = Vec::new();
        for mut s in all {
            if s.id > 0 {
                out.push(s);
                continue;
            }
            if s.thick() > most && wide.len() >= 8 {
                continue;
            }
            // The longest part that is a strand; a few points may be unsure.
            let runs = runs((0..s.line.len()).map(|i| alone(&s, i)), 3);
            let Some(r) =
                runs.into_iter().max_by_key(|r| r.end - r.start).filter(|r| r.end - r.start >= 6)
            else {
                continue;
            };
            s.rooted &= r.start < 3;
            let whole = r.len() + 3 >= s.line.len();
            if !whole {
                (s.line, s.rest, s.wide) =
                    (s.line[r.clone()].to_vec(), s.rest[r.clone()].to_vec(), s.wide[r].to_vec());
                s.wide = tapered(&s.wide, s.long());
            }
            out.push(s);
        }
        out
    }

    /// A strand of the frame before in this one: `to` says where its places
    /// went, and from there it is laid onto what is seen. Its clearness says
    /// whether it is still there.
    pub fn carried(&self, s: &Strand, to: &dyn Fn(P) -> P) -> Strand {
        const SIDE: usize = 10;
        const N: usize = 2 * SIDE + 1;
        let k = usize::from(s.thick() > 2.5);
        let mut s = s.clone();
        s.line.iter_mut().for_each(|p| *p = to(*p));
        // Much longer or shorter than it was: its points are set anew.
        let step = s.long() / (s.line.len() - 1) as f64;
        if !(0.6 * STEP..1.7 * STEP).contains(&step) {
            (s.line, s.wide) = evenly(&s.line, &s.wide);
            s.rest = s.line.clone();
        }
        let line = &s.line;
        let n = line.len();
        let (f, q) = (&self.soft[k], SIZES[k].1);
        let way = |i: usize| unit(sub(line[(i + 1).min(n - 1)], line[i.saturating_sub(1)]));
        let off = |j: usize| (j as f64 - SIDE as f64) * 0.5;
        // How much of a line is seen beside each point, in times what is calm.
        let seen: Vec<[f32; N]> = (0..n)
            .map(|i| {
                let s = side(way(i));
                let turn = self.turned(line[i]);
                let at = |t: f64| turn * f.at(line[i][0] + s[0] * t, line[i][1] + s[1] * t);
                let calm = self.calm(k, line[i]);
                std::array::from_fn(|j| {
                    let t = off(j);
                    ((at(t) - at(t - q).max(at(t + q))) / calm).clamp(-2.0, 5.0)
                        - 0.05 * (t * t) as f32
                })
            })
            .collect();
        // The best way through all of them that bends no more than it has to.
        let mut best = vec![[0f32; N]; n];
        let mut from = vec![[0usize; N]; n];
        best[0] = seen[0];
        for i in 1..n {
            for j in 0..N {
                let (at, most) = (j.saturating_sub(2)..(j + 3).min(N))
                    .map(|p| (p, best[i - 1][p] - 0.8 * (p as f32 - j as f32).powi(2)))
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                    .unwrap_or((j, 0.0));
                (best[i][j], from[i][j]) = (most + seen[i][j], at);
            }
        }
        let mut j =
            (0..N).max_by(|a, b| best[n - 1][*a].total_cmp(&best[n - 1][*b])).unwrap_or(SIDE);
        let mut out = line.clone();
        for i in (0..n).rev() {
            out[i] = add(line[i], mul(side(way(i)), off(j)));
            j = from[i][j];
        }
        for _ in 0..2 {
            let old = out.clone();
            for i in 1..n - 1 {
                out[i] = std::array::from_fn(|k| {
                    (old[i - 1][k] + 2.0 * old[i][k] + old[i + 1][k]) / 4.0
                });
            }
        }
        let clear = self.seen(k, &out);
        // Not seen: it stays where the thing carries it.
        if clear > LEAST[0] {
            s.line = self.centred(k, &out, Some(&s.rest));
        }
        s.clear = clear;
        s
    }

    /// How clearly a whole line is seen, in times what is calm there.
    fn seen(&self, k: usize, line: &[P]) -> f32 {
        let calm = line.iter().map(|p| self.calm(k, *p)).sum::<f32>() / line.len() as f32;
        self.clear(k, line.windows(2).map(|v| (v[0], unit(sub(v[1], v[0])), 1.0))) / calm
    }

    /// Goes on straight from the root into the thing when it lies close by.
    fn rooted(&self, mut line: Vec<P>, zone: &Zone, rooted: &mut bool) -> Vec<P> {
        // Nothing is seen of it inside.
        let out = line.iter().position(|p| zone.deep.at(p[0], p[1]) < -0.5).unwrap_or(0);
        line.drain(..out.min(line.len().saturating_sub(5)));
        let d = unit(sub(line[0], line[3.min(line.len() - 1)]));
        for s in 1..=8 {
            let p = add(line[0], mul(d, f64::from(s) * STEP));
            if zone.deep.at(p[0], p[1]) > 0.0 {
                *rooted = true;
                let more = (1..=s).rev().map(|s| add(line[0], mul(d, f64::from(s) * STEP)));
                return more.chain(line.iter().copied()).collect();
            }
        }
        line
    }
}

/// Where a row of yes and no says yes, over gaps of up to `gap`.
fn runs(on: impl Iterator<Item = bool>, gap: usize) -> Vec<std::ops::Range<usize>> {
    let mut out: Vec<std::ops::Range<usize>> = Vec::new();
    for (i, _) in on.enumerate().filter(|v| v.1) {
        match out.last_mut() {
            Some(r) if i <= r.end + gap => r.end = i + 1,
            _ => out.push(i..i + 1),
        }
    }
    out
}

/// Lays a line onto the middle of what is seen in `f`, between the pixels, as a
/// hair lies: in one even bow, however restless the picture is.
/// `f` says what is seen at a place beside a point. From the shape of `rest`
/// the line moves and bends only as a whole.
fn centred(
    f: &dyn Fn(P, P) -> f32,
    calm: &dyn Fn(P) -> f32,
    line: &[P],
    rounds: usize,
    rest: Option<&[P]>,
) -> Vec<P> {
    const SIDE: i32 = 5;
    let n = line.len();
    let mut out = line.to_vec();
    for round in 0..rounds {
        let way = |i: usize| unit(sub(out[(i + 1).min(n - 1)], out[i.saturating_sub(1)]));
        // What lies across each point, together with its neighbours.
        let across: Vec<[f32; 2 * SIDE as usize + 1]> = (0..n)
            .map(|i| {
                let s = side(way(i));
                std::array::from_fn(|t| {
                    f(add(out[i], mul(s, f64::from(t as i32 - SIDE) * 0.5)), out[i])
                })
            })
            .collect();
        let (mut to, mut sure) = (Vec::with_capacity(n), Vec::with_capacity(n));
        for i in 0..n {
            let near = &across[i.saturating_sub(2)..(i + 3).min(n)];
            let v: Vec<f32> = (0..across[0].len())
                .map(|t| near.iter().map(|a| a[t]).sum::<f32>() / near.len() as f32)
                .collect();
            let (m, calm) = (SIDE as usize, calm(out[i]));
            // The nearest top; a higher one further off is another strand.
            let score = |t: usize| v[t] - 0.06 * calm * (t as f32 - m as f32).powi(2);
            let b = (1..v.len() - 1).max_by(|a, b| score(*a).total_cmp(&score(*b))).unwrap_or(m);
            let bow = v[b - 1] + v[b + 1] - 2.0 * v[b];
            let more = if bow < -1e-6 {
                f64::from((v[b - 1] - v[b + 1]) / (2.0 * bow)).clamp(-0.5, 0.5)
            } else {
                0.0
            };
            let off = if bow < -1e-6 { (b as f64 - m as f64 + more) * 0.5 } else { 0.0 };
            to.push(add(out[i], mul(side(way(i)), off)));
            // The clearer it is, the closer the line keeps to it.
            sure.push(f64::from((-bow / calm * 3.0).clamp(0.02, 30.0)));
        }
        out = if let Some(rest) = rest {
            let off: Vec<P> = to.iter().zip(rest).map(|(t, r)| sub(*t, *r)).collect();
            stiff(&off, &sure, 600.0, 0.0).into_iter().zip(rest).map(|(o, r)| add(*r, o)).collect()
        } else {
            stiff(&to, &sure, 2.0, if round == 0 { 300.0 } else { 900.0 })
        };
    }
    out
}

/// Lays each strand anew onto what the others leave of the picture.
fn refined(all: &mut [Strand], raw: &Field, on: &[f32]) {
    let (w, h) = (raw.w, raw.h);
    let new = shared(all.len(), |n| {
        let s = &all[n];
        const MORE: f64 = 7.0;
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        s.line
            .iter()
            .for_each(|p| (0..2).for_each(|k| (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k]))));
        let x0 = [0, 1].map(|k| (lo[k] - MORE).max(0.0) as usize);
        let x1 = [(hi[0] + MORE).max(0.0) as usize + 1, (hi[1] + MORE).max(0.0) as usize + 1];
        let (x1, y1) = (x1[0].min(w), x1[1].min(h));
        if x1 <= x0[0] + 4 || y1 <= x0[1] + 4 {
            return s.line.clone();
        }
        let (bw, bh) = (x1 - x0[0], y1 - x0[1]);
        let at = |i: usize| (i / w - x0[1]) * bw + i % w - x0[0];
        let mut own = Field::new(bw, bh);
        for (i, v) in own.v.iter_mut().enumerate() {
            let i = (i / bw + x0[1]) * w + i % bw + x0[0];
            *v = raw.v[i].clamp(-0.5, 1.2) - on[i];
        }
        drawn(s, w, h, None, |i, v| {
            if (x0[0]..x1).contains(&(i % w)) && (x0[1]..y1).contains(&(i / w)) {
                own.v[at(i)] += v * (1.0 - on[i]) / (1.0 - v).max(0.02);
            }
        });
        let own = own.blurred(0.5);
        let from = x0.map(|v| v as f64);
        let [line, rest] =
            [&s.line, &s.rest].map(|l| l.iter().map(|p| sub(*p, from)).collect::<Vec<P>>());
        // What is calm for a strand is a small part of itself.
        let calm = (s.thick() / (s.soft.hypot(0.6) * 2.5) * 0.12).max(FAINT);
        centred(&|q, _| own.at(q[0], q[1]), &|_| calm, &line, 2, Some(&rest))
            .into_iter()
            .map(|p| add(p, from))
            .collect()
    });
    for (s, line) in all.iter_mut().zip(new) {
        s.line = line;
    }
}

/// The stiffest line close to these places: `straight` says how much a bend
/// costs, `even` how much a change of it. `sure` is how much each place counts.
fn stiff(to: &[P], sure: &[f64], straight: f64, even: f64) -> Vec<P> {
    let n = to.len();
    if n < 4 {
        return to.to_vec();
    }
    // Rows of a symmetric matrix, from the middle to three beside it: what is
    // seen, the bend at three points and its change between four.
    let mut m = vec![[0f64; 4]; n];
    for (m, s) in m.iter_mut().zip(sure) {
        m[0] = *s;
    }
    for (d, hard) in [(&[1.0, -2.0, 1.0][..], straight), (&[-1.0, 3.0, -3.0, 1.0][..], even)] {
        for i in 0..=n - d.len() {
            for a in 0..d.len() {
                for b in a..d.len() {
                    m[i + a][b - a] += hard * d[a] * d[b];
                }
            }
        }
    }
    // Solved from the first to the last and back.
    let mut v: Vec<P> = to.iter().zip(sure).map(|(p, s)| mul(*p, *s)).collect();
    for i in 0..n {
        for k in 1..4.min(n - i) {
            let f = m[i][k] / m[i][0];
            for j in k..4.min(n - i) {
                m[i + k][j - k] -= f * m[i][j];
            }
            v[i + k] = sub(v[i + k], mul(v[i], f));
        }
    }
    for i in (0..n).rev() {
        for k in 1..4.min(n - i) {
            v[i] = sub(v[i], mul(v[i + k], m[i][k]));
        }
        v[i] = mul(v[i], 1.0 / m[i][0]);
    }
    v
}

/// The same line with its points as far apart as they were at first.
fn evenly(line: &[P], wide: &[f32]) -> (Vec<P>, Vec<f32>) {
    let mut at = vec![0.0];
    line.windows(2).for_each(|v| at.push(at[at.len() - 1] + far(v[0], v[1])));
    let long = at[at.len() - 1];
    let n = ((long / STEP).round() as usize).max(4);
    let mut i = 0;
    let one = |k: usize| {
        let want = long * k as f64 / n as f64;
        while i + 2 < at.len() && at[i + 1] < want {
            i += 1;
        }
        let t = ((want - at[i]) / (at[i + 1] - at[i]).max(1e-9)).clamp(0.0, 1.0);
        (mix(line[i], line[i + 1], t), wide[i] + (wide[i + 1] - wide[i]) * t as f32)
    };
    (0..=n).map(one).unzip()
}

/// Strands that came to lie on one another are one: the clearest stays.
pub fn apart(all: Vec<Strand>, w: usize, h: usize) -> Vec<Strand> {
    let mut order: Vec<usize> = (0..all.len()).collect();
    order.sort_by(|a, b| {
        (all[*b].clear * all[*b].long() as f32).total_cmp(&(all[*a].clear * all[*a].long() as f32))
    });
    let mut used = vec![[0f32; 2]; w * h];
    let mut stays = vec![false; all.len()];
    for i in order {
        let l = &all[i].line;
        let pieces = || {
            l.windows(2).filter_map(|v| {
                let p = mix(v[0], v[1], 0.5);
                let here =
                    p[0] >= 1.0 && p[1] >= 1.0 && p[0] + 1.0 < w as f64 && p[1] + 1.0 < h as f64;
                here.then(|| {
                    (p[1] as usize * w + p[0] as usize, unit(sub(v[1], v[0])).map(|v| v as f32))
                })
            })
        };
        let along = |i: usize, d: [f32; 2]| (used[i][0] * d[0] + used[i][1] * d[1]).abs() > 0.94;
        let (mut on, mut n) = (0, 0);
        for (i, d) in pieces() {
            n += 1;
            on += usize::from([i, i - 1, i + 1, i - w, i + w].iter().any(|i| along(*i, d)));
        }
        stays[i] = n > 0 && on * 10 < n * 6;
        if stays[i] {
            pieces().for_each(|(i, d)| used[i] = d);
        }
    }
    all.into_iter().zip(stays).filter(|s| s.1).map(|s| s.0).collect()
}

/// What strands lie on: the calm lower side of a picture in which they are
/// bright. A wall is never lit evenly.
pub fn flattened(raw: &Field, zone: &Zone) -> Field {
    const C: usize = 12;
    let (w, h) = (raw.w, raw.h);
    let (cw, ch) = (w.div_ceil(C), h.div_ceil(C));
    let mut near: Vec<Vec<f32>> = vec![Vec::new(); cw * ch];
    for i in (0..w * h).filter(|i| zone.deep.v[*i] < -1.5 && zone.deep.v[*i] > -zone.reach - 12.0) {
        if (i % w + i / w).is_multiple_of(2) {
            near[i / w / C * cw + i % w / C].push(raw.v[i]);
        }
    }
    let mut cells: Vec<([f32; 1], f32)> = (0..cw * ch)
        .map(|i| {
            let (x, y) = (i % cw, i / cw);
            let mut v: Vec<f32> = Vec::new();
            for y in y.saturating_sub(1)..(y + 2).min(ch) {
                (x.saturating_sub(1)..(x + 2).min(cw)).for_each(|x| v.extend(&near[y * cw + x]));
            }
            if v.len() < 60 {
                return ([0.0], 0.0);
            }
            let n = v.len() / 4;
            ([*v.select_nth_unstable_by(n, f32::total_cmp).1], 1.0)
        })
        .collect();
    spread(&mut cells, cw, ch);
    let low = Field { w: cw, h: ch, v: cells.into_iter().map(|c| c.0[0]).collect() };
    let at = |v: usize| (v as f64 + 0.5) / C as f64;
    let one = |i: usize| {
        if zone.deep.v[i] > 0.0 { raw.v[i] } else { raw.v[i] - low.at(at(i % w), at(i / w)) }
    };
    Field { w, h, v: (0..w * h).map(one).collect() }
}

/// How much of a strand lies across each of its points, in pixels, and how
/// blurred it is.
fn thick(raw: &Field, line: &[P], q: f64) -> (Vec<f32>, f32) {
    let n = line.len();
    let around = (q / 0.5) as i32;
    let across: Vec<Vec<f32>> = (0..n)
        .map(|i| {
            let s = side(unit(sub(line[(i + 1).min(n - 1)], line[i.saturating_sub(1)])));
            let one = |t: i32| {
                let p = add(line[i], mul(s, f64::from(t) * 0.5));
                raw.at(p[0], p[1])
            };
            (-around - 3..=around + 3).map(one).collect()
        })
        .collect();
    let (m, edge) = ((around + 3) as usize, around as usize);
    let (mut wide, mut blurs) = (Vec::with_capacity(n), Vec::with_capacity(n));
    for i in 0..n {
        let near = &across[i.saturating_sub(3)..(i + 4).min(n)];
        let v: Vec<f32> = (0..2 * m + 1)
            .map(|j| near.iter().map(|r| r[j]).sum::<f32>() / near.len() as f32)
            .collect();
        // The ground beside it: the darkest near either side.
        let low = |r: std::ops::Range<usize>| v[r].iter().copied().fold(f32::MAX, f32::min);
        let (a, b) = (low(0..m - edge + 3), low(m + edge - 2..v.len()));
        let base = |j: usize| a + (b - a) * j as f32 / (v.len() - 1) as f32;
        wide.push((m - edge..=m + edge).map(|j| (v[j] - base(j)).max(0.0) * 0.5).sum());
        // How blurred it is, on this one place: how much lies further out
        // than next to the middle, wherever the middle is just here.
        let one = &across[i];
        let c = (m - 2..=m + 2).max_by(|a, b| one[*a].total_cmp(&one[*b])).unwrap_or(m);
        let top = one[c] - base(c);
        let near = (one[c - 2] - base(c - 2) + one[c + 2] - base(c + 2)) / 2.0;
        if top > 0.25 * (v[m] - base(m)) && near > 0.0 && near < top {
            // A bell falls to `near` one pixel from its middle.
            blurs.push((0.5 / (top / near).ln()).sqrt());
        }
    }
    blurs.sort_by(f32::total_cmp);
    let all = blurs.get(blurs.len() / 2).copied().unwrap_or(0.8);
    // Reading between pixels blurs by 0.35 and a pixel itself by 0.29.
    let soft = (all * all - 0.35 * 0.35 - 0.29 * 0.29).max(0.0).sqrt();
    (wide, soft.clamp(0.3, 2.5))
}

/// Makes strands as thick as the picture says when all are drawn together:
/// where they lie over each other they share what is seen. Those of which
/// nothing is left are gone. Returns what all cover. `sharp` also asks how
/// blurred each is.
pub fn fitted(all: &mut Vec<Strand>, raw: &Field, rounds: usize, sharp: bool) -> Vec<f32> {
    let (w, h) = (raw.w, raw.h);
    let mut on = cover(all, w, h);
    for round in 0..rounds {
        let wide = shared(all.len(), |i| {
            let s = &all[i];
            let n = s.line.len();
            let (mut seen, mut have) = (vec![0f32; n], vec![0f32; n]);
            placed(s, w, h, None, |i, v, at| {
                let at = (at + 0.5) as usize;
                seen[at] += v * raw.v[i].clamp(-0.5, 1.2);
                have[at] += v * on[i];
            });
            let wide: Vec<f32> = (0..n)
                .map(|i| {
                    let r = i.saturating_sub(4)..(i + 5).min(n);
                    let (a, b) = (seen[r.clone()].iter().sum::<f32>(), have[r].iter().sum::<f32>());
                    if b > 1e-4 { s.wide[i] * (a / b).clamp(0.3, 1.7) } else { s.wide[i] }
                })
                .collect();
            level(&wide)
        });
        all.iter_mut().zip(wide).for_each(|(s, w)| s.wide = w);
        on = cover(all, w, h);
        if round % 2 == 1 {
            refined(all, raw, &on);
            on = cover(all, w, h);
        }
        if round == 2 && sharp {
            sharpened(all, raw, &on);
            on = cover(all, w, h);
        }
    }
    for s in all.iter_mut() {
        s.wide = tapered(&s.wide, s.long());
    }
    all.retain(|s| s.thick() > 0.045);
    cover(all, w, h)
}

/// Makes each strand as sharp as it is seen.
fn sharpened(all: &mut [Strand], raw: &Field, on: &[f32]) {
    const SOFT: [f32; 9] = [0.2, 0.35, 0.5, 0.65, 0.8, 1.0, 1.25, 1.6, 2.1];
    let (w, h) = (raw.w, raw.h);
    let best = shared(all.len(), |n| {
        let s = &all[n];
        // What the others leave of each pixel, and what is seen there.
        let mut near: Vec<(usize, f32)> = Vec::new();
        drawn(s, w, h, None, |i, v| near.push((i, (1.0 - on[i]) / (1.0 - v).max(0.02))));
        let rest: std::collections::HashMap<usize, f32> = near.into_iter().collect();
        let off = |soft: f32| {
            let mut own = rest.clone();
            let mut sum = 0.0;
            drawn(s, w, h, Some(soft), |i, v| {
                if let Some(r) = own.remove(&i) {
                    sum += (1.0 - r * (1.0 - v) - raw.v[i].clamp(-0.3, 1.2)).powi(2);
                }
            });
            // Pixels it does not reach when it is that sharp.
            sum + own
                .into_iter()
                .map(|(i, r)| (1.0 - r - raw.v[i].clamp(-0.3, 1.2)).powi(2))
                .sum::<f32>()
        };
        SOFT.map(off)
    });
    // All are seen through the same lens, so what most say counts for each: a
    // strand that lies a little beside its line would rather be blurred.
    let mut sum = [0f32; SOFT.len()];
    for (s, off) in all.iter().zip(&best) {
        let least = off.iter().copied().fold(f32::MAX, f32::min).max(1e-6);
        let k = s.clear.min(30.0);
        sum.iter_mut().zip(off).for_each(|(a, o)| *a += (o / least - 1.0).min(1.0) * k);
    }
    let low = |v: &[f32]| (0..v.len()).min_by(|a, b| v[*a].total_cmp(&v[*b])).unwrap_or(0);
    let usual = low(&sum);
    for (s, off) in all.iter_mut().zip(best) {
        let near = usual.saturating_sub(2)..(usual + 3).min(SOFT.len());
        s.soft = SOFT[near.start + low(&off[near.clone()])];
    }
}

/// Thickness that changes slowly: where strands cross, each gets now too much
/// and now too little of what is seen.
fn level(wide: &[f32]) -> Vec<f32> {
    const FAR: usize = 12;
    let n = wide.len();
    let one = |i: usize| {
        let r = i.saturating_sub(FAR)..(i + FAR + 1).min(n);
        let bell = |k: usize| 1.0 - (k.abs_diff(i) as f32 / (FAR + 1) as f32).powi(2);
        r.clone().map(|k| wide[k] * bell(k)).sum::<f32>() / r.map(bell).sum::<f32>()
    };
    (0..n).map(one).collect()
}

/// Thickness as a hair has it: it ends in a point.
fn tapered(wide: &[f32], long: f64) -> Vec<f32> {
    let n = wide.len();
    let end = (long * 0.2).clamp(4.0, 24.0);
    let one = |(i, w): (usize, f32)| {
        let left = (n - 1 - i) as f64 * long / (n - 1).max(1) as f64;
        w * ((left / end).min(1.0).sqrt() as f32)
    };
    level(wide).into_iter().enumerate().map(one).collect()
}

/// The share of a bell's area below a value (Abramowitz and Stegun 7.1.25).
fn below(v: f32) -> f32 {
    let x = v.abs() / std::f32::consts::SQRT_2;
    let t = 1.0 / (1.0 + 0.47047 * x);
    let e =
        1.0 - (0.347_985_6 * t - 0.095_879_8 * t * t + 0.747_855_6 * t * t * t) * (-x * x).exp();
    if v >= 0.0 { 0.5 + e / 2.0 } else { 0.5 - e / 2.0 }
}

/// How much of each pixel one strand covers. Calls `put` with the pixel and
/// its share, once for each pixel.
pub fn drawn(s: &Strand, w: usize, h: usize, blur: Option<f32>, mut put: impl FnMut(usize, f32)) {
    placed(s, w, h, blur, |i, v, _| put(i, v));
}

/// How far the nearest place of a line is, how thick the strand is there and
/// at which of its points that is.
type Near = (f32, f32, f32);

thread_local! {
    static ROOM: std::cell::Cell<(Vec<Near>, Vec<usize>)> = const { std::cell::Cell::new((Vec::new(), Vec::new())) };
}

/// The same, and at which of the strand's points each pixel lies.
fn placed(s: &Strand, w: usize, h: usize, blur: Option<f32>, mut put: impl FnMut(usize, f32, f32)) {
    // A pixel itself blurs like a bell of 0.29.
    let soft = blur.unwrap_or(s.soft).hypot(0.29);
    let most = s.wide.iter().copied().fold(0.0, f32::max);
    let reach = f64::from(most / 2.0 + soft * 3.0) + 0.5;
    // The nearest place on the line, and how thick it is there. The room for
    // it is kept: thousands of short lines are drawn one after the other.
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in &s.line {
        (0..2).for_each(|k| (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k])));
    }
    let (x0, y0) = ((lo[0] - reach).max(0.0) as usize, (lo[1] - reach).max(0.0) as usize);
    let (x1, y1) = (
        ((hi[0] + reach).max(0.0) as usize + 1).min(w),
        ((hi[1] + reach).max(0.0) as usize + 1).min(h),
    );
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let bw = x1 - x0;
    let (mut near, mut met) = ROOM.take();
    if near.len() < bw * (y1 - y0) {
        near.resize(bw * (y1 - y0), (f32::MAX, 0.0, 0.0));
    }
    for (i, v) in s.line.windows(2).enumerate() {
        let d = sub(v[1], v[0]);
        let l = dot(d, d).max(1e-9);
        let a = [0, 1].map(|k| (v[0][k].min(v[1][k]) - reach).max(0.0) as usize);
        let b = [
            ((v[0][0].max(v[1][0]) + reach).max(0.0) as usize + 1).min(w),
            ((v[0][1].max(v[1][1]) + reach).max(0.0) as usize + 1).min(h),
        ];
        for y in a[1]..b[1] {
            for x in a[0]..b[0] {
                let p = [x as f64 + 0.5, y as f64 + 0.5];
                let t = (dot(sub(p, v[0]), d) / l).clamp(0.0, 1.0);
                let r = far(p, add(v[0], mul(d, t))) as f32;
                if r >= reach as f32 {
                    continue;
                }
                let here = (y - y0) * bw + x - x0;
                let o = &mut near[here];
                if o.0 == f32::MAX {
                    met.push(here);
                }
                if r < o.0 {
                    *o = (
                        r,
                        s.wide[i] + (s.wide[i + 1] - s.wide[i]) * t as f32,
                        i as f32 + t as f32,
                    );
                }
            }
        }
    }
    for i in met.drain(..) {
        let (r, wide, at) = std::mem::replace(&mut near[i], (f32::MAX, 0.0, 0.0));
        let v = below((r + wide / 2.0) / soft) - below((r - wide / 2.0) / soft);
        if v > 0.002 {
            put((i / bw + y0) * w + i % bw + x0, v.min(1.0), at);
        }
    }
    ROOM.set((near, met));
}

/// All strands together: how much of each pixel they cover.
pub fn cover(all: &[Strand], w: usize, h: usize) -> Vec<f32> {
    let mut left = vec![1f32; w * h];
    for s in all {
        drawn(s, w, h, None, |i, v| left[i] *= 1.0 - v);
    }
    left.into_iter().map(|v| 1.0 - v).collect()
}
