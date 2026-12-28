//! A picture in heat colours: how light each place is, how sharp, how much
//! grain lies on it. And of two pictures the places that are farthest apart,
//! enlarged.

use bhippi_draw::Pic;
use bhippi_draw::pic::Colour;
use serde_json::{Value, json};

use crate::canvas;
use crate::chart::{AQUA, BLUE, heat, said};
use crate::field::{Edges, Field, bright};
use crate::planes::{mean_near, shared};
use crate::{Answer, short};

pub const VIEWS: [&str; 3] = ["light", "sharpness", "grain"];

/// What cannot be told is left dull.
const UNKNOWN: Colour = [58, 60, 68, 255];

/// A heat view of a picture.
pub struct Hot {
    pub pic: Pic,
    /// What stands at which share of the scale, and at its ends.
    pub at: Vec<(f64, String)>,
    pub ends: [&'static str; 2],
    pub said: &'static str,
}

/// `from`: where the part shown begins in the whole picture.
pub fn of(p: &Pic, view: &str, from: [f64; 2], out: &mut Answer) -> Hot {
    match view {
        "sharpness" => sharpness(p, from, out),
        "grain" => grain(p, from, out),
        _ => light(p, from, out),
    }
}

/// The middle of the pixel or cell with the most, or the least.
fn best(v: &[f32], w: usize, better: impl Fn(f32, f32) -> bool) -> Option<[usize; 2]> {
    let first = v.iter().position(|v| v.is_finite())?;
    let at = (first..v.len())
        .fold(first, |b, i| if v[i].is_finite() && better(v[i], v[b]) { i } else { b });
    Some([at % w, at / w])
}

fn place(at: [usize; 2], cell: usize, from: [f64; 2]) -> Value {
    let k = cell as f64;
    json!([0, 1].map(|i| short(from[i] + (at[i] as f64 + 0.5) * k, 0)))
}

fn light(p: &Pic, from: [f64; 2], out: &mut Answer) -> Hot {
    let f = Field::of(p, |c| bright(c) * f32::from(c[3]) / 255.0);
    // All of a colour gone, or no more to come: what was there is lost.
    let lost = |c: &[u8; 4]| match c {
        [_, _, _, 0] => None,
        [r, g, b, _] if *r.max(g).max(b) <= 2 => Some(BLUE),
        [r, g, b, _] if *r.min(g).min(b) >= 253 => Some(AQUA),
        _ => None,
    };
    let n = p.px.len().max(1) as f64;
    let share = |c: Colour| p.px.iter().filter(|p| lost(p) == Some(c)).count() as f64 / n * 100.0;
    out.fact("black_percent", short(share(BLUE), 1));
    out.fact("burnt_out_percent", short(share(AQUA), 1));
    out.fact("light_middle", short(f64::from(f.part(0.5)) / 2.55, 0));
    let r = (p.w.max(p.h) / 60).max(1);
    let near = mean_near(&f.v, p.w, p.h, r);
    if let (Some(lo), Some(hi)) = (best(&near, p.w, |a, b| a < b), best(&near, p.w, |a, b| a > b)) {
        out.fact("darkest_at", place(lo, 1, from));
        out.fact("lightest_at", place(hi, 1, from));
    }
    let px = p.px.iter().zip(&f.v).map(|(c, v)| lost(c).unwrap_or_else(|| heat(v / 255.0)));
    Hot {
        pic: Pic { w: p.w, h: p.h, px: px.collect() },
        at: [0, 25, 50, 75, 100].map(|v| (f64::from(v) / 100.0, format!("{v} %"))).into(),
        ends: ["dark", "light"],
        said: "how light each place is; blue: quite black, green: burnt out",
    }
}

/// An edge: its pixel, how soft it is there in pixels, how strong it is.
type Told = (usize, f32, f32);

/// How soft the edges are, in pixels. Seen through a finer and a coarser bell,
/// a soft edge loses less than a sharp one; from both follows how soft it is.
fn softness(p: &Pic) -> Vec<Told> {
    /// The two bells, in pixels of the step that is looked at.
    const BELLS: [f32; 2] = [0.8, 1.6];
    let mut out: Vec<Told> = Vec::new();
    let mut taken = vec![false; p.w * p.h];
    let mut now = p.clone();
    let mut step = 1usize;
    while now.w.min(now.h) >= 24 && step <= 16 {
        let all = [0, 0, now.w, now.h];
        let both = shared(2, |k| Edges::of(&now, all, BELLS[k]));
        let [fine, coarse] = [&both[0], &both[1]].map(Edges::strength);
        // Edges stronger than the grain.
        let least = (fine.part(0.5) * 3.0).clamp(3.0, 14.0);
        let from = out.len();
        for (i, _) in both[1].ridge(least * 0.5) {
            let (a, b) = (fine.v[i], coarse.v[i]);
            if a < least {
                continue;
            }
            let r = (a / b.max(1e-3)).powi(2).max(1.0);
            // A slope is taken over two pixels, which widens both by a third;
            // a halved picture is a little softer than what it shows.
            let [s, t] = BELLS.map(|b| b * b + 1.0 / 3.0);
            // What is softer than this step can tell, the next one does.
            let own = (t - r * s) / (r - 1.0).max(1e-3);
            let own = own - if step == 1 { 0.0 } else { 1.0 / 12.0 };
            if own > (2.2 * BELLS[1]).powi(2) {
                continue;
            }
            let half = step / 2;
            let (x, y) = (i % now.w * step + half, i / now.w * step + half);
            let at = y.min(p.h - 1) * p.w + x.min(p.w - 1);
            // What a finer step has told stands.
            let near = || {
                (y.saturating_sub(step)..(y + step + 1).min(p.h)).step_by(step.div_ceil(2)).any(
                    |y| {
                        let row = &taken[y * p.w..(y + 1) * p.w];
                        row[x.saturating_sub(2 * step)..(x + 2 * step + 1).min(p.w)].contains(&true)
                    },
                )
            };
            if step == 1 || !near() {
                // It stands for as many pixels as its step is wide.
                out.push((at, own.max(0.0).sqrt() * step as f32, a.min(60.0) * step as f32));
            }
        }
        out[from..].iter().for_each(|o| taken[o.0] = true);
        step *= 2;
        let size = [p.w, p.h].map(|v| (v / step).max(1));
        let area = [0.0, 0.0, (size[0] * step) as f64, (size[1] * step) as f64];
        now = canvas::resized(p, area, size[0], size[1]);
    }
    out
}

fn sharpness(p: &Pic, from: [f64; 2], out: &mut Answer) -> Hot {
    /// From sharp to soft, in pixels, and into how many steps that is parted.
    const ENDS: [f32; 2] = [0.5, 16.0];
    const STEPS: usize = 11;
    let whole = (ENDS[1] / ENDS[0]).log2();
    let cell = p.w.max(p.h).div_ceil(480);
    let (w, h) = (p.w.div_ceil(cell), p.h.div_ceil(cell));
    let mut all = vec![vec![0f32; w * h]; STEPS];
    for (i, soft, much) in softness(p) {
        let step = (soft.max(ENDS[0]) / ENDS[0]).log2() / whole * (STEPS - 1) as f32;
        let i = i / p.w / cell * w + i % p.w / cell;
        all[(step.round() as usize).min(STEPS - 1)][i] += much;
    }
    let near = shared(STEPS, |k| mean_near(&mean_near(&all[k], w, h, 5), w, h, 5));
    // The sharpest third says how sharp a place is: soft shades lie beside
    // sharp edges in every picture, but one odd point is not enough.
    let v: Vec<f32> = (0..w * h)
        .map(|i| {
            let sum: f32 = near.iter().map(|n| n[i]).sum();
            if sum < 0.05 {
                return f32::NAN;
            }
            let mut left = sum / 3.0;
            for (k, n) in near.iter().enumerate() {
                if n[i] >= left {
                    let part = (k as f32 - 0.5 + left / n[i]).clamp(0.0, (STEPS - 1) as f32);
                    return ENDS[0] * (part / (STEPS - 1) as f32 * whole).exp2();
                }
                left -= n[i];
            }
            ENDS[1]
        })
        .collect();
    let mut told: Vec<f32> = v.iter().copied().filter(|v| v.is_finite()).collect();
    told.sort_unstable_by(f32::total_cmp);
    let part = |k: f64| told.get(((told.len() as f64 - 1.0).max(0.0) * k) as usize).copied();
    if let (Some(a), Some(b), Some(c)) = (part(0.1), part(0.5), part(0.9)) {
        let px = |v: f32| short(f64::from(v), 1);
        out.fact(
            "edges_soft_px",
            json!({ "a_tenth_under": px(a), "half_under": px(b), "a_tenth_over": px(c) }),
        );
        if a > 1.7 {
            out.fact("note", "Nothing is quite sharp: enlarged, out of focus, or smoothed.");
        }
    }
    if let Some(hi) = best(&v, w, |a, b| a > b) {
        out.fact("softest_at", place(hi, cell, from));
    }
    let none = v.iter().filter(|v| v.is_nan()).count() as f64 / v.len().max(1) as f64;
    out.fact("no_edges_to_tell_from_percent", short(none * 100.0, 0));
    let share = |v: f32| 1.0 - (v / ENDS[0]).log2() / whole;
    let one = |i: usize| {
        let v = v[i / p.w / cell * w + i % p.w / cell];
        if v.is_nan() { UNKNOWN } else { heat(share(v)) }
    };
    Hot {
        pic: Pic { w: p.w, h: p.h, px: (0..p.w * p.h).map(one).collect() },
        at: [16.0, 8.0, 4.0, 2.0, 1.0, 0.5]
            .map(|v: f32| (f64::from(share(v)), format!("{} px", said(f64::from(v)))))
            .into(),
        ends: ["soft", "sharp"],
        said: "how soft the edges are at each place, in pixels; dull: no edges to tell from",
    }
}

/// How much grain lies on each cell, in levels of 255. An edge or a shade
/// that goes on evenly is no grain; fine texture is.
fn grains(p: &Pic) -> (Field, usize) {
    let cell = (p.w.max(p.h) / 130).max(6);
    let (cw, ch) = (p.w.div_ceil(cell), p.h.div_ceil(cell));
    let f = Field::of(p, bright);
    let rows = shared(ch, |b| {
        let mut row = Vec::with_capacity(cw);
        let mut v = Vec::new();
        for a in 0..cw {
            v.clear();
            for y in (b * cell).max(1)..((b + 1) * cell).min(p.h.saturating_sub(1)) {
                for x in (a * cell).max(1)..((a + 1) * cell).min(p.w.saturating_sub(1)) {
                    let at = |dx: usize, dy: usize| f.v[(y + dy - 1) * p.w + x + dx - 1];
                    let ends = at(0, 0) + at(2, 0) + at(0, 2) + at(2, 2);
                    let sides = at(1, 0) + at(0, 1) + at(2, 1) + at(1, 2);
                    v.push((ends - 2.0 * sides + 4.0 * at(1, 1)).abs());
                }
            }
            if v.is_empty() {
                row.push(f32::NAN);
                continue;
            }
            // The middle of them: an edge is in fewer than half.
            let mid = v.len() / 2;
            row.push(*v.select_nth_unstable_by(mid, f32::total_cmp).1 / (6.0 * 0.6745));
        }
        row
    });
    (Field { w: cw, h: ch, v: rows.into_iter().flatten().collect() }, cell)
}

fn grain(p: &Pic, from: [f64; 2], out: &mut Answer) -> Hot {
    let (g, cell) = grains(p);
    let known: Vec<f32> = g.v.iter().copied().filter(|v| v.is_finite()).collect();
    let part = |k: f64| {
        let mut v = known.clone();
        v.sort_unstable_by(f32::total_cmp);
        v.get(((v.len() as f64 - 1.0).max(0.0) * k) as usize).copied().unwrap_or(0.0)
    };
    let level = |k: f64| short(f64::from(part(k)), 2);
    out.fact(
        "grain_levels",
        json!({ "quiet": level(0.1), "middle": level(0.5), "rough": level(0.9) }),
    );
    if let (Some(lo), Some(hi)) = (best(&g.v, g.w, |a, b| a < b), best(&g.v, g.w, |a, b| a > b)) {
        out.fact("quietest_at", place(lo, cell, from));
        out.fact("roughest_at", place(hi, cell, from));
    }
    // One scale for all pictures, fine where there is little.
    let share = |v: f32| (v / 16.0).clamp(0.0, 1.0).cbrt();
    let one = |i: usize| {
        let v = g.v[i / p.w / cell * g.w + i % p.w / cell];
        if v.is_nan() { UNKNOWN } else { heat(share(v)) }
    };
    let ticks = [0.0, 0.1, 0.5, 2.0, 6.0, 16.0].map(|v: f32| {
        let words = said(f64::from(v)) + if v == 16.0 { " levels" } else { "" };
        (f64::from(share(v)), words)
    });
    Hot {
        pic: Pic { w: p.w, h: p.h, px: (0..p.w * p.h).map(one).collect() },
        at: ticks.into(),
        ends: ["clean", "rough"],
        said: "how much grain or fine texture lies on each place: a patch that was pasted, painted over or smoothed has other grain than its surroundings",
    }
}

/// The places where two pictures are farthest apart, each some way from the
/// others: its middle and by how much, in levels of 255.
pub fn worst(f: &Field, most: usize) -> Vec<([f64; 2], f32)> {
    let r = (f.w.max(f.h) / 110).max(1);
    let mut v = mean_near(&f.v, f.w, f.h, r);
    let mut out: Vec<([f64; 2], f32)> = Vec::new();
    let far = [f.w.div_ceil(6), f.h.div_ceil(5)];
    for _ in 0..most {
        let (at, levels) =
            v.iter().enumerate().fold((0, 0f32), |b, (i, v)| if *v > b.1 { (i, *v) } else { b });
        // Far less than the worst is not worth a look.
        if levels < 3.0 || out.first().is_some_and(|o| levels < o.1 * 0.15) {
            break;
        }
        let (x, y) = (at % f.w, at / f.w);
        out.push(([x as f64 + 0.5, y as f64 + 0.5], levels));
        for b in y.saturating_sub(far[1])..(y + far[1]).min(f.h) {
            v[b * f.w + x.saturating_sub(far[0])..b * f.w + (x + far[0]).min(f.w)].fill(0.0);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{bar, blank};

    /// Bars with edges as soft as wanted, on a ground of grain.
    fn bars(soft: f32, grain: f32) -> Pic {
        let mut f = Field::new(420, 300);
        let mut seed = 7u32;
        for (i, v) in f.v.iter_mut().enumerate() {
            *v = if (i % 420 / 60).is_multiple_of(2) { 60.0 } else { 190.0 };
        }
        let mut f = if soft > 0.0 { f.blurred(soft) } else { f };
        for v in &mut f.v {
            // Twelve even numbers together make a bell of width 1.
            let sum: f32 = (0..12)
                .map(|_| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (seed >> 8) as f32 / 16_777_216.0
                })
                .sum();
            *v += (sum - 6.0) * grain;
        }
        let one = |v: &f32| {
            let v = v.round().clamp(0.0, 255.0) as u8;
            [v, v, v, 255]
        };
        Pic { w: f.w, h: f.h, px: f.v.iter().map(one).collect() }
    }

    fn middle(p: &Pic) -> f32 {
        let mut v: Vec<f32> = softness(p).iter().map(|t| t.1).collect();
        assert!(v.len() > 100, "{} places told", v.len());
        v.sort_unstable_by(f32::total_cmp);
        v[v.len() / 2]
    }

    #[test]
    fn how_soft_an_edge_is_comes_out_in_pixels() {
        for (soft, grain) in
            [(1.0, 0.0), (1.0, 2.0), (2.0, 0.0), (2.0, 2.0), (4.0, 1.0), (8.0, 1.0)]
        {
            let found = middle(&bars(soft, grain));
            assert!((found / soft - 1.0).abs() < 0.2, "{soft} with grain {grain}: {found}");
        }
        assert!(middle(&bars(0.0, 1.0)) < 0.6);
    }

    #[test]
    fn grain_is_measured_and_a_smooth_patch_is_found() {
        for grain in [1.0, 3.0, 6.0] {
            let (g, _) = grains(&bars(1.5, grain));
            let mid = g.part(0.5);
            assert!((mid / grain - 1.0).abs() < 0.15, "{grain}: {mid}");
        }
        let mut p = bars(1.5, 4.0);
        bar(&mut p, 130, 100, 40, 40, [190, 190, 190, 255]);
        let mut out = Answer::default();
        let hot = grain(&p, [1000.0, 0.0], &mut out);
        let at = |x: usize, y: usize| bright(hot.pic.px[y * 420 + x]);
        assert!(at(150, 120) < 0.3 * at(150, 220), "{} {}", at(150, 120), at(150, 220));
        let facts = json!(out.facts);
        let quiet = facts["quietest_at"].as_array().unwrap();
        assert!((1130.0..1170.0).contains(&quiet[0].as_f64().unwrap()), "{quiet:?}");
    }

    #[test]
    fn light_marks_what_is_lost() {
        let mut p = blank(100, 80, [120, 120, 120, 255]);
        bar(&mut p, 0, 0, 20, 80, [0, 1, 2, 255]);
        bar(&mut p, 90, 0, 10, 80, [255, 254, 255, 255]);
        let mut out = Answer::default();
        let hot = light(&p, [0.0; 2], &mut out);
        assert_eq!([hot.pic.px[5], hot.pic.px[95]], [BLUE, AQUA]);
        let facts = json!(out.facts);
        assert_eq!(
            (facts["black_percent"].as_f64(), facts["burnt_out_percent"].as_f64()),
            (Some(20.0), Some(10.0))
        );
    }

    #[test]
    fn the_worst_places_lie_apart() {
        let mut f = Field::new(300, 200);
        for (x, y, v) in [(50, 40, 90.0), (56, 44, 80.0), (220, 150, 60.0)] {
            for i in 0..100 {
                f.v[(y + i / 10) * 300 + x + i % 10] = v;
            }
        }
        let all = worst(&f, 3);
        assert_eq!(all.len(), 2, "{all:?}");
        assert!((all[1].0[0] - 225.0).abs() < 5.0 && (all[1].0[1] - 155.0).abs() < 5.0, "{all:?}");
        assert!(worst(&Field::new(300, 200), 3).is_empty());
    }
}
