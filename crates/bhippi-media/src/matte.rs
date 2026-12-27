//! A shape's soft edge at the picture's full size: how much of each pixel
//! belongs to it, and the thing's own colour there without its ground's.

use crate::field::Field;
use crate::planes::{Planes, along, corners, shared, spread};
use crate::strand::{self, Seen, Strand, Zone};

/// Pixels to one place at which colours are gathered.
const CELL: usize = 6;

/// The colours of a thing and of its ground near each pixel: the mean of red,
/// green and blue, and the means of their products.
pub struct Sides {
    w: usize,
    h: usize,
    of: [Vec<[f32; 9]>; 2],
}

impl Sides {
    /// From the pixels deeper than `inner` inside and further than `outer`
    /// outside; carried on to all others.
    pub fn of(is: &Planes, deep: &Field, inner: f32, outer: f32) -> Self {
        let (w, h) = (is.w.div_ceil(CELL), is.h.div_ceil(CELL));
        let mut of = [vec![([0f32; 9], 0f32); w * h], vec![([0f32; 9], 0f32); w * h]];
        for (i, d) in deep.v.iter().enumerate() {
            // Thin parts have no depth: their little counts where nothing else does.
            let (side, k) = match *d {
                d if d >= inner => (0, 1.0),
                d if d > 0.5 => (0, 0.01),
                d if d <= -outer => (1, 1.0),
                d if d < -0.5 => (1, 0.01),
                _ => continue,
            };
            let [r, g, b] = is.px(i);
            let o = &mut of[side][i / is.w / CELL * w + i % is.w / CELL];
            for (o, v) in o.0.iter_mut().zip([r, g, b, r * r, g * g, b * b, r * g, r * b, g * b]) {
                *o += v * k;
            }
            o.1 += k;
        }
        let of = of.map(|mut v| {
            for o in v.iter_mut().filter(|o| o.1 > 0.0) {
                o.0.iter_mut().for_each(|c| *c /= o.1);
                o.1 = (o.1 / (CELL * CELL / 3) as f32).min(1.0);
            }
            spread(&mut v, w, h);
            // Neighbouring places share what they know.
            let near = |i: usize| {
                let (x, y) = (i % w, i / w);
                let mut sum = ([0f32; 9], 0f32);
                for y in y.saturating_sub(1)..(y + 2).min(h) {
                    for x in x.saturating_sub(1)..(x + 2).min(w) {
                        sum.0.iter_mut().zip(v[y * w + x].0).for_each(|(s, c)| *s += c);
                        sum.1 += 1.0;
                    }
                }
                sum.0.map(|s| s / sum.1)
            };
            (0..w * h).map(near).collect()
        });
        Self { w, h, of }
    }

    /// The thing's colours (0) or its ground's (1) at a pixel.
    pub fn at(&self, side: usize, x: usize, y: usize) -> [f32; 9] {
        let to = |v: usize| (v as f32 + 0.5) / CELL as f32 - 0.5;
        let (i, k) = corners(self.w, self.h, to(x), to(y));
        std::array::from_fn(|n| (0..4).map(|j| self.of[side][i[j]][n] * k[j]).sum())
    }

    pub fn colour(&self, side: usize, x: usize, y: usize) -> [f32; 3] {
        let v = self.at(side, x, y);
        [v[0], v[1], v[2]]
    }
}

/// How far colours spread round their mean, as a matrix of six numbers: the
/// three squares, then red-green, red-blue and green-blue.
fn wide(v: &[f32; 9]) -> [f32; 6] {
    let c = [v[3] - v[0] * v[0], v[4] - v[1] * v[1], v[5] - v[2] * v[2]].map(|v| v.max(0.0));
    [c[0], c[1], c[2], v[6] - v[0] * v[1], v[7] - v[0] * v[2], v[8] - v[1] * v[2]]
}

/// The inverse of such a matrix, and its size.
fn turned([a, d, f, b, c, e]: [f32; 6]) -> ([f32; 6], f32) {
    let (x, y, z) = (d * f - e * e, c * e - b * f, b * e - c * d);
    let size = (a * x + b * y + c * z).max(1e-3);
    ([x, a * f - c * c, a * d - b * b, y, z, b * c - a * e].map(|v| v / size), size)
}

fn times([a, d, f, b, c, e]: [f32; 6], v: [f32; 3]) -> [f32; 3] {
    [a * v[0] + b * v[1] + c * v[2], b * v[0] + d * v[1] + e * v[2], c * v[0] + e * v[1] + f * v[2]]
}

/// A shape cut out: its share of each pixel, 0 to 1, and its colours.
#[derive(Debug, Clone)]
pub struct Matte {
    pub on: Vec<f32>,
    pub colour: Planes,
}

/// How wide the edge is in which each pixel is judged on its own.
#[derive(Clone, Copy)]
pub struct Edge<'a> {
    /// For a pixel: how far inside all is thing, how far outside all is ground
    /// but for strands, and how soft the edge is where colours do not tell.
    pub at: &'a (dyn Fn(usize) -> [f32; 3] + Sync),
    /// What the smallest jitter of a colour is.
    pub grain: f32,
}

/// Cuts a shape out softly. `deep` says how deep inside each pixel lies.
pub fn matte(is: &Planes, deep: &Field, sides: &Sides, edge: Edge, strands: &[Strand]) -> Matte {
    let (w, h) = (is.w, is.h);
    let mut on: Vec<f32> = deep.v.iter().map(|d| if *d > 0.0 { 1.0 } else { 0.0 }).collect();
    let mut colour = is.clone();
    let inside = |i: &usize| {
        let [inner, outer, _] = (edge.at)(*i);
        deep.v[*i] < inner && deep.v[*i] > -outer
    };
    let band: Vec<usize> = (0..w * h).filter(inside).collect();
    const PART: usize = 4000;
    const N: usize = 16;
    let told = shared(band.len().div_ceil(PART), |p| {
        band[p * PART..((p + 1) * PART).min(band.len())]
            .iter()
            .map(|i| {
                let (x, y, c) = (i % w, i / w, is.px(*i));
                let (f, b) = (sides.at(0, x, y), sides.at(1, x, y));
                let (cf, cb) = (wide(&f), wide(&b));
                // Where the colours do not tell, the edge lies where the shape says.
                let soft = (edge.at)(*i)[2];
                let hope = ((deep.v[*i] + soft / 2.0) / soft).clamp(0.0, 1.0);
                let one = |a: f32| {
                    let r: [f32; 3] = std::array::from_fn(|k| c[k] - a * f[k] - (1.0 - a) * b[k]);
                    let (p, q) = (a * a, (1.0 - a) * (1.0 - a));
                    let s: [f32; 6] = std::array::from_fn(|k| {
                        p * cf[k] + q * cb[k] + if k < 3 { edge.grain } else { 0.0 }
                    });
                    let (s, size) = turned(s);
                    let v = times(s, r);
                    let far: f32 = (0..3).map(|k| r[k] * v[k]).sum();
                    (far + size.ln() + 1.2 * (a - hope) * (a - hope), v)
                };
                let costs: [f32; N + 1] = std::array::from_fn(|k| one(k as f32 / N as f32).0);
                let at = (0..=N).min_by(|a, b| costs[*a].total_cmp(&costs[*b])).unwrap_or(0);
                let mut a = at as f32 / N as f32;
                if at > 0 && at < N {
                    let bow = costs[at - 1] + costs[at + 1] - 2.0 * costs[at];
                    if bow > 1e-6 {
                        a += ((costs[at - 1] - costs[at + 1]) / (2.0 * bow)).clamp(-0.5, 0.5)
                            / N as f32;
                    }
                }
                // How much worse a quarter more or less would be.
                let off = costs[at.saturating_sub(N / 4)].min(costs[(at + N / 4).min(N)]);
                let side = if !(N / 4..=N * 3 / 4).contains(&at) {
                    costs[if at < N / 2 { at + N / 4 } else { at - N / 4 }]
                } else {
                    off
                };
                let sure = ((side - costs[at]) / 3.0).clamp(0.02, 1.0);
                (a, sure)
            })
            .collect::<Vec<_>>()
    })
    .concat();
    let mut known = [on.clone(), vec![1f32; w * h]];
    for (i, (a, k)) in band.iter().zip(&told) {
        (known[0][*i], known[1][*i]) = (a * k, *k);
    }
    along(&mut known, is, 2.0, 9.0);
    for i in &band {
        let a = (known[0][*i] / known[1][*i].max(1e-6)).clamp(0.0, 1.0);
        // The last few percent are grain.
        on[*i] = ((a - 0.03) / 0.94).clamp(0.0, 1.0);
    }
    // The thing's own colour where its ground shines through.
    for i in &band {
        let a = on[*i];
        if a >= 0.995 {
            continue;
        }
        let (x, y, c) = (i % w, i / w, is.px(*i));
        let (f, b) = (sides.at(0, x, y), sides.at(1, x, y));
        let (cf, cb) = (wide(&f), wide(&b));
        let r: [f32; 3] = std::array::from_fn(|k| c[k] - a * f[k] - (1.0 - a) * b[k]);
        let (p, q) = (a * a, (1.0 - a) * (1.0 - a));
        let s =
            std::array::from_fn(|k| p * cf[k] + q * cb[k] + if k < 3 { edge.grain } else { 0.0 });
        let more = times(cf, times(turned(s).0, r));
        colour.put(*i, std::array::from_fn(|k| (f[k] + a * more[k]).clamp(0.0, 255.0)));
    }
    if strands.is_empty() {
        return Matte { on, colour };
    }
    // Near the thing each pixel speaks for itself, further out the strands do.
    let own = |i: usize| {
        let outer = (edge.at)(i)[1];
        ((deep.v[i] + outer) / (outer * 0.6)).clamp(0.0, 1.0)
    };
    let mut left = vec![1f32; w * h];
    let mut mixed = vec![[0f32; 4]; w * h];
    for s in strands {
        strand::drawn(s, w, h, None, |i, v| {
            left[i] *= 1.0 - v;
            (0..3).for_each(|k| mixed[i][k] += s.colour[k] * v);
            mixed[i][3] += v;
        });
    }
    for i in (0..w * h).filter(|i| mixed[*i][3] > 0.0 && deep.v[*i] < (edge.at)(*i)[0]) {
        let k = own(i);
        let (a, s) = (on[i] * k, (1.0 - left[i]) * (1.0 - k));
        let all = 1.0 - (1.0 - a) * (1.0 - s);
        if all > 0.0 {
            let c = colour.px(i);
            colour.put(
                i,
                std::array::from_fn(|n| (c[n] * a + mixed[i][n] / mixed[i][3] * s) / (a + s)),
            );
        }
        on[i] = all;
    }
    for i in (0..w * h).filter(|i| mixed[*i][3] == 0.0 && deep.v[*i] < 0.0) {
        on[i] *= own(i);
    }
    Matte { on, colour }
}

/// How strands look against what lies behind them, in one mix of the colours.
/// The same dark hair is a dark line before a white wall, and before dark cloth
/// a light one, because it shines: each place is asked which it is there.
pub struct Look {
    pub seen: Seen,
    w: usize,
    h: usize,
    /// For each place whether strands have the thing's usual colour there (0),
    /// or that of its parts with the highest (1) or lowest (2) value.
    which: Vec<u8>,
    /// How much further from the ground than that colour a strand's own is: the
    /// clearest one seen near by is all strand.
    more: Vec<f32>,
    ends: Ends,
}

/// Pixels to one place at which strands are light or dark.
const PLACE: usize = 24;

/// A thing's colours where its value is highest and lowest, near by.
struct Ends {
    w: usize,
    h: usize,
    of: [Vec<[f32; 3]>; 2],
}

impl Ends {
    const CELL: usize = 48;

    fn of(is: &Planes, deep: &Field, value: &(dyn Fn([f32; 3]) -> f32 + Sync)) -> Self {
        let (w, h) = (is.w.div_ceil(Self::CELL), is.h.div_ceil(Self::CELL));
        let mut near: Vec<Vec<(f32, usize)>> = vec![Vec::new(); w * h];
        for (i, d) in deep.v.iter().enumerate().filter(|(_, d)| **d > 1.5 && **d < 60.0) {
            if (i % is.w + i / is.w).is_multiple_of(2) && *d > 1.5 {
                near[i / is.w / Self::CELL * w + i % is.w / Self::CELL].push((value(is.px(i)), i));
            }
        }
        let mut of = [Vec::new(), Vec::new()];
        for mut v in near {
            v.sort_by(|a, b| b.0.total_cmp(&a.0));
            let n = v.len() * 12 / 100;
            let mean = |part: &[(f32, usize)]| {
                let mut m = [0f32; 3];
                part.iter().for_each(|(_, i)| {
                    (0..3).for_each(|k| m[k] += is.px(*i)[k] / part.len() as f32)
                });
                (m, if part.len() > 6 { 1.0 } else { 0.0 })
            };
            of[0].push(mean(&v[..n]));
            of[1].push(mean(&v[v.len() - n..]));
        }
        let of = of.map(|mut v| {
            spread(&mut v, w, h);
            v.into_iter().map(|v| v.0).collect()
        });
        Self { w, h, of }
    }

    fn at(&self, end: usize, x: usize, y: usize) -> [f32; 3] {
        let to = |v: usize| (v as f32 + 0.5) / Self::CELL as f32 - 0.5;
        let (i, k) = corners(self.w, self.h, to(x), to(y));
        std::array::from_fn(|n| (0..4).map(|j| self.of[end][i[j]][n] * k[j]).sum())
    }
}

impl Look {
    /// `of` is how much red, green and blue count; `reach` how far outside the
    /// thing strands may lie.
    pub fn of(is: &Planes, deep: &Field, sides: &Sides, of: [f32; 3], reach: f32) -> Self {
        let value = move |c: [f32; 3]| (0..3).map(|k| of[k] * c[k]).sum::<f32>();
        let (iw, ih) = (is.w, is.h);
        let zone = |i: usize| deep.v[i] > -reach - 12.0 && deep.v[i] < 14.0;
        let off = |i: usize| {
            if zone(i) { value(is.px(i)) - value(sides.colour(1, i % iw, i / iw)) } else { 0.0 }
        };
        let off: Vec<f32> =
            shared(ih, |y| (y * iw..(y + 1) * iw).map(off).collect::<Vec<_>>()).concat();
        // Lines are what is left when the calm part is taken away; they lean to
        // one side, the light or the dark one.
        let out: Vec<f32> =
            (0..iw * ih).map(|i| f32::from(u8::from(zone(i) && deep.v[i] < -1.5))).collect();
        let near = Field { w: iw, h: ih, v: off.iter().zip(&out).map(|(v, o)| v * o).collect() }
            .blurred(3.0);
        let many = Field { w: iw, h: ih, v: out }.blurred(3.0);
        let (w, h) = (iw.div_ceil(PLACE), ih.div_ceil(PLACE));
        let mut lean = vec![([0f32; 2], 0f32); w * h];
        let mut lines: Vec<Vec<f32>> = vec![Vec::new(); w * h];
        for i in (0..iw * ih).filter(|i| zone(*i) && deep.v[*i] < -2.5 && many.v[*i] > 0.2) {
            let r = off[i] - near.v[i] / many.v[i];
            let at = i / iw / PLACE * w + i % iw / PLACE;
            let o = &mut lean[at];
            o.0 = [o.0[0] + r * r, o.0[1] + r * r * r];
            o.1 += 1.0;
            lines[at].push(r);
        }
        for o in &mut lean {
            o.0 = o.0.map(|v| v / o.1.max(1.0));
            o.1 = (o.1 / 100.0).min(1.0);
        }
        spread(&mut lean, w, h);
        let ends = Ends::of(is, deep, &value);
        // The clearest line to either side in each place.
        let clearest: Vec<[f32; 2]> = lines
            .into_iter()
            .map(|mut v| {
                v.sort_by(f32::total_cmp);
                let n = v.len();
                if n < 100 { [0.0; 2] } else { [v[n - 1 - n / 250], -v[n / 250]] }
            })
            .collect();
        let mut which = vec![0u8; w * h];
        let mut more = vec![1f32; w * h];
        for (i, o) in which.iter_mut().enumerate() {
            let (x, y) = (i % w, i / w);
            let (mut sum, mut line) = ([0f32; 2], [0f32; 2]);
            for y in y.saturating_sub(1)..(y + 2).min(h) {
                for x in x.saturating_sub(1)..(x + 2).min(w) {
                    let k = if (x, y) == (i % w, i / w) { 2.0 } else { 1.0 };
                    (0..2).for_each(|n| sum[n] += lean[y * w + x].0[n] * k);
                    (0..2).for_each(|n| line[n] = line[n].max(clearest[y * w + x][n]));
                }
            }
            let (x, y) = ((x * PLACE + PLACE / 2).min(iw - 1), (y * PLACE + PLACE / 2).min(ih - 1));
            let ground = value(sides.colour(1, x, y));
            let usual = value(sides.colour(0, x, y)) - ground;
            let ends = [0, 1].map(|e| value(ends.at(e, x, y)) - ground);
            // How lopsided what is left is, from about -3 to 3.
            let leans = sum[1] / sum[0].max(1e-6).powf(1.5);
            let end = if leans.abs() > 0.25 {
                usize::from(leans < 0.0)
            } else {
                usize::from(usual < 0.0)
            };
            let same = usual * [1.0, -1.0][end];
            let most = ends[end] * [1.0, -1.0][end];
            // Between many dark hairs a bright wall looks like light lines, but
            // the thing has no colour to match.
            if same < most * 0.45 && most > 8.0 && most > 0.35 * usual.abs() {
                *o = end as u8 + 1;
                more[i] = line[end] / most;
            } else {
                more[i] = line[usize::from(usual < 0.0)] / usual.abs().max(6.0);
            }
            more[i] = more[i].clamp(1.0, 6.0);
        }
        let empty = || Field::new(iw, ih);
        let seen = Seen { plain: empty(), away: empty(), part: empty() };
        let mut look = Self { seen, w, h, which, more, ends };
        let one = |i: usize| {
            let plain = value(is.px(i));
            if !zone(i) {
                return [plain, 6.0, if deep.v[i] > 0.0 { 1.0 } else { 0.0 }];
            }
            let (x, y) = (i % iw, i / iw);
            let away = value(look.colour(sides, x, y)) - value(sides.colour(1, x, y));
            // In a mix whose grain is 1, less than 6 apart is not to be told.
            let away = away.signum() * away.abs().max(6.0);
            [plain, away, if deep.v[i] > 4.0 { 1.0 } else { (off[i] / away).clamp(-1.0, 2.0) }]
        };
        let all = shared(ih, |y| (y * iw..(y + 1) * iw).map(one).collect::<Vec<_>>()).concat();
        let of = |k: usize| all.iter().map(|v| v[k]).collect();
        (look.seen.plain.v, look.seen.away.v, look.seen.part.v) = (of(0), of(1), of(2));
        look.seen.part = strand::flattened(&look.seen.part, &Zone { deep, reach, only: None });
        look.seen.plain = look.seen.plain.lines(4);
        // Inside the thing are its own strands: those outside run straight in.
        look.seen
            .plain
            .v
            .iter_mut()
            .zip(&deep.v)
            .filter(|(_, d)| **d > 0.5)
            .for_each(|(v, _)| *v = 0.0);
        look
    }

    /// The colour strands have at a pixel.
    pub fn colour(&self, sides: &Sides, x: usize, y: usize) -> [f32; 3] {
        let own =
            match self.which[(y / PLACE).min(self.h - 1) * self.w + (x / PLACE).min(self.w - 1)] {
                0 => sides.colour(0, x, y),
                e => self.ends.at(usize::from(e) - 1, x, y),
            };
        let to = |v: usize| (v as f32 + 0.5) / PLACE as f32 - 0.5;
        let more = crate::planes::between(&self.more, self.w, self.h, to(x), to(y));
        let ground = sides.colour(1, x, y);
        std::array::from_fn(|k| (ground[k] + (own[k] - ground[k]) * more).clamp(-40.0, 295.0))
    }
}

/// Gives strands their own colour, as it is without what shines through. One
/// that had a colour before keeps most of it: hair does not change its colour
/// from one frame to the next.
pub fn coloured(strands: &mut [Strand], is: &Planes, sides: &Sides, look: &Look, deep: &Field) {
    let on = strand::cover(strands, is.w, is.h);
    for s in strands {
        let (mut sum, mut all, mut full) = ([0f32; 3], 0f32, 0f32);
        strand::drawn(s, is.w, is.h, None, |i, v| {
            // Only where it lies alone.
            if deep.v[i] < -1.0 && v > on[i] * 0.75 {
                let (c, b) = (is.px(i), sides.colour(1, i % is.w, i / is.w));
                (0..3).for_each(|k| sum[k] += v * (c[k] - b[k]));
                all += v * v;
                full += v * v * v * v;
            }
        });
        let at = |t: f64| {
            let p = s.at(t).0.map(|v| v.max(0.0) as usize);
            (p[0].min(is.w - 1), p[1].min(is.h - 1))
        };
        let (x, y) = at(0.4);
        let (own, b) = (look.colour(sides, x, y), sides.colour(1, x, y));
        // One that covers a tenth of its pixels says little of its colour: the
        // ground behind it is never known that well.
        let part = full / all.max(1e-6);
        let k = part / (part + 0.04) * all / (all + 3.0);
        let now: [f32; 3] = std::array::from_fn(|n| {
            ((b[n] + sum[n] / all.max(1e-3)) * k + own[n] * (1.0 - k)).clamp(0.0, 255.0)
        });
        // One that lies a little beside its line looks paler than it is.
        let (far, way) = (
            (0..3).map(|n| (own[n] - b[n]).powi(2)).sum::<f32>(),
            (0..3).map(|n| (own[n] - b[n]) * (now[n] - b[n])).sum::<f32>(),
        );
        let less = (0.8 - way / far.max(1.0)).max(0.0);
        let now: [f32; 3] =
            std::array::from_fn(|n| (now[n] + (own[n] - b[n]) * less).clamp(0.0, 255.0));
        let stay = if s.colour == [0.0; 3] { 0.0 } else { 0.75 };
        s.colour = std::array::from_fn(|n| s.colour[n] * stay + now[n] * (1.0 - stay));
    }
}
