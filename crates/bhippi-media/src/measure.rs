//! `picture_measure`: what a ruler, a pair of compasses and a colour picker
//! tell of a picture, to a part of a pixel; and where one picture lies in, or
//! how far it is moved against, another.

use bhippi_draw::Pic;
use bhippi_draw::args::hex_of;
use bhippi_draw::pic::Colour;
use serde_json::{Value, json};

use crate::args::{Args, Kind, Tool, may, must};
use crate::canvas::{self, CYAN, RED, View, YELLOW, with_rulers};
use crate::field::{Edges, Field, bright};
use crate::files::picture;
use crate::geo::{self, P, add, dot, far, mul, sub, unit};
use crate::planes::shared;
use crate::trace::cut_to;
use crate::{Answer, Place, Problem, short};

pub const TOOL: Tool = Tool {
    name: "picture_measure",
    family: "pictures",
    about: "Measures a picture and shows where. By itself: box, middle, margins, symmetry and main colours of the thing in it. With points: colours, lengths, angles. With line: every edge along it and the widths between. With circle: the exact circle there and how round it is. With `with` or `find`: how far a second picture is moved and scaled, or where a small one lies in it.",
    params: &[
        must("file", Kind::Text, "The picture"),
        may("area", Kind::Numbers, "Only this part: [left, top, width, height]"),
        may(
            "points",
            Kind::Numbers,
            "[x, y, x, y, …]: the colour at each, the way from each to the next",
        ),
        may(
            "line",
            Kind::Numbers,
            "[x0, y0, x1, y1]: the edges met on the way from one to the other",
        ),
        may(
            "circle",
            Kind::Numbers,
            "[x, y] about the middle of something round, or [x, y, radius]",
        ),
        may("with", Kind::Text, "A second picture of the same thing"),
        may("find", Kind::Text, "A small picture to look for in this one"),
    ],
    run: measure,
};

fn at(p: P) -> Value {
    json!([short(p[0], 1), short(p[1], 1)])
}

fn measure(a: &Args, place: &Place) -> Result<Answer, Problem> {
    let p = picture(&place.read(a.text("file").unwrap_or_default())?)?;
    let size = [p.w, p.h];
    let mut out = Answer::default();
    out.fact("size", json!(size));
    let area = a.area("area", size)?;
    let mut asked = false;
    if a.has("points") {
        points(a, &p, area, &mut out)?;
        asked = true;
    }
    if a.has("line") {
        line(a, &p, area, &mut out)?;
        asked = true;
    }
    if a.has("circle") {
        circle(a, &p, area, &mut out)?;
        asked = true;
    }
    if let Some(other) = a.text("with") {
        moved(&p, &picture(&place.read(other)?)?, &mut out);
        asked = true;
    }
    if let Some(small) = a.text("find") {
        find(a, &p, &picture(&place.read(small)?)?, &mut out)?;
        asked = true;
    }
    if !asked {
        thing(&p, area, &mut out);
    }
    Ok(out)
}

/// The part to show for some points, unless one was asked for.
fn near(points: &[P], size: [usize; 2], area: Option<[f64; 4]>) -> [f64; 4] {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for q in points {
        (0..2).for_each(|k| (lo[k], hi[k]) = (lo[k].min(q[k]), hi[k].max(q[k])));
    }
    let room = (far(lo, hi) * 0.15).max(16.0);
    let wide = [lo[0] - room, lo[1] - room, hi[0] - lo[0] + 2.0 * room, hi[1] - lo[1] + 2.0 * room];
    area.unwrap_or_else(|| cut_to(wide, size))
}

fn inside(a: &Args, name: &str, points: &[P], size: [usize; 2]) -> Result<(), Problem> {
    let out = points
        .iter()
        .find(|q| q[0] < 0.0 || q[1] < 0.0 || q[0] > size[0] as f64 || q[1] > size[1] as f64);
    out.map_or(Ok(()), |q| {
        let m =
            format!("[{}, {}] is outside the picture of {} by {}.", q[0], q[1], size[0], size[1]);
        Err(a.wrong(name, m, "Use the picture's own pixels, as picture_look's rulers show them."))
    })
}

fn points(a: &Args, p: &Pic, area: Option<[f64; 4]>, out: &mut Answer) -> Result<(), Problem> {
    let points = a.points("points")?;
    inside(a, "points", &points, [p.w, p.h])?;
    if points.is_empty() || points.len() > 60 {
        return Err(a.wrong("points", "Between 1 and 60 points can be measured.", "Give fewer."));
    }
    let colour = |q: &P| {
        let at = |k: usize, most: usize| (q[k].floor() as i32).min(most as i32 - 1);
        p.get(at(0, p.w), at(1, p.h)).unwrap_or_default()
    };
    let colours: Vec<String> = points.iter().map(|q| hex_of(colour(q))).collect();
    out.fact("colors", json!(colours));
    let way = |(a, b): (P, P)| {
        let d = sub(b, a);
        let turn = d[1].atan2(d[0]).to_degrees();
        json!({ "long": short(geo::long(d), 1), "right": short(d[0], 1), "down": short(d[1], 1), "degrees": short(turn, 1) })
    };
    if points.len() > 1 {
        out.fact("ways", geo::pieces(&points, false).map(way).collect::<Vec<_>>());
        out.fact("degrees_are", "0 to the right, 90 down");
    }
    if points.len() > 2 {
        let angle = |w: &[P]| {
            let (u, v) = (unit(sub(w[0], w[1])), unit(sub(w[2], w[1])));
            short(dot(u, v).clamp(-1.0, 1.0).acos().to_degrees(), 1)
        };
        out.fact("angles_at_inner_points", points.windows(3).map(angle).collect::<Vec<_>>());
    }
    let view = View::new([p.w, p.h], Some(near(&points, [p.w, p.h], area)), None);
    let mut shown = view.of(p);
    let put: Vec<[f32; 2]> = points.iter().map(|q| view.put(*q)).collect();
    canvas::line(&mut shown, &put, false, 1.6, YELLOW);
    for (i, (q, c)) in put.iter().zip(&colours).enumerate() {
        canvas::ring(&mut shown, *q, 5.0, 2.0, YELLOW);
        canvas::label(
            &mut shown,
            [q[0] + 10.0, q[1] - 12.0],
            &format!("{} {c}", i + 1),
            canvas::TEXT,
        );
    }
    out.show(format!("The points. {}", view.said([p.w, p.h])), with_rulers(&shown, &view, None));
    Ok(())
}

fn line(a: &Args, p: &Pic, area: Option<[f64; 4]>, out: &mut Answer) -> Result<(), Problem> {
    let ends = a.points("line")?;
    inside(a, "line", &ends, [p.w, p.h])?;
    let [from, to] = ends[..] else {
        return Err(a.wrong("line", "A line has two ends.", "Write [x0, y0, x1, y1]."));
    };
    let long = far(from, to);
    if long < 4.0 {
        return Err(a.wrong("line", "It is shorter than 4 pixels.", "Give a longer one."));
    }
    let way = unit(sub(to, from));
    let part = near(&ends, [p.w, p.h], None);
    let e = Edges::of(p, part.map(|v| v as usize), 0.8);
    let all = e.met(from, way, long, 3.0);
    let top = all.iter().map(|m| m.1).fold(0.0, f32::max);
    let met: Vec<(f64, f32)> = all.into_iter().filter(|m| m.1 > top * 0.15).take(60).collect();
    let places: Vec<P> = met.iter().map(|m| add(from, mul(way, m.0))).collect();
    let one = |(q, m): (&P, &(f64, f32))| json!({ "at": at(*q), "along": short(m.0, 1), "strength_percent": short(f64::from(m.1 / top) * 100.0, 0) });
    out.fact("long", short(long, 1));
    out.fact("edges", places.iter().zip(&met).map(one).collect::<Vec<_>>());
    let widths: Vec<f64> = met.windows(2).map(|w| w[1].0 - w[0].0).collect();
    out.fact("widths_between_edges", widths.iter().map(|w| short(*w, 1)).collect::<Vec<_>>());
    let view = View::new([p.w, p.h], Some(area.unwrap_or(part)), None);
    let mut shown = view.of(p);
    canvas::line(&mut shown, &[view.put(from), view.put(to)], false, 1.4, YELLOW);
    let across = geo::side(way);
    for (i, q) in places.iter().enumerate() {
        let at = view.put(*q);
        let tick = |k: f64| [at[0] + (across[0] * k) as f32, at[1] + (across[1] * k) as f32];
        canvas::line(&mut shown, &[tick(-9.0), tick(9.0)], false, 2.0, CYAN);
        if let Some(w) = widths.get(i).filter(|w| **w * view.scale > 34.0) {
            let m = view.put(add(*q, mul(way, w / 2.0)));
            let place = [m[0] + (across[0] * 16.0) as f32 - 14.0, m[1] + (across[1] * 16.0) as f32];
            canvas::label(&mut shown, place, &format!("{w:.1}"), canvas::TEXT);
        }
    }
    out.show(
        format!("Edges along the line, and the pixels between them. {}", view.said([p.w, p.h])),
        with_rulers(&shown, &view, None),
    );
    Ok(())
}

/// The outline of something round: for each direction the clearest edge, near
/// `r` when it is known.
fn rim(e: &Edges, c: P, r: Option<f64>, most: f64) -> Vec<P> {
    (0..240)
        .filter_map(|i| {
            let (s, k) = (f64::from(i) * 1.5).to_radians().sin_cos();
            let (from, long) = r.map_or((2.0, most), |r| (r * 0.6, (r * 0.8).min(most)));
            let start = add(c, mul([k, s], from));
            let good = |m: &(f64, f32)| {
                let near = r.map_or(1.0, |r| 1.0 - ((from + m.0 - r).abs() / (r * 0.4)).min(0.9));
                f64::from(m.1) * near
            };
            let met = e.met(start, [k, s], long, 4.0);
            met.into_iter()
                .max_by(|a, b| good(a).total_cmp(&good(b)))
                .map(|m| add(start, mul([k, s], m.0)))
        })
        .collect()
}

fn circle(a: &Args, p: &Pic, area: Option<[f64; 4]>, out: &mut Answer) -> Result<(), Problem> {
    let n = a.numbers("circle");
    let (c, r) = match n[..] {
        [x, y] => ([x, y], None),
        [x, y, r] if r >= 2.0 => ([x, y], Some(r)),
        _ => {
            let m = "It needs the middle and, if known, the radius.";
            return Err(a.wrong("circle", m, "Write [x, y] or [x, y, radius]."));
        }
    };
    inside(a, "circle", &[c], [p.w, p.h])?;
    let size = [p.w as f64, p.h as f64];
    let most = r.map_or(size[0].max(size[1]) / 2.0, |r| r * 1.6 + 8.0);
    let wide = [c[0] - most, c[1] - most, most * 2.0, most * 2.0];
    let part = cut_to(wide, [p.w, p.h]);
    let e = Edges::of(p, part.map(|v| v as usize), 1.0);
    let fail = || {
        let fix = "Look at the place with picture_look and give a middle inside the round thing, and its radius.";
        a.wrong("circle", "No round outline was found there.", fix)
    };
    let mut found = geo::circle(&rim(&e, c, r, most)).ok_or_else(fail)?;
    let mut rim_ = Vec::new();
    for _ in 0..3 {
        rim_ = rim(&e, found.0, Some(found.1), found.1);
        found = geo::circle(&rim_).ok_or_else(fail)?;
    }
    let (c, r) = found;
    let clear = |q: &&P| (far(**q, c) - r).abs() < (r * 0.25).max(4.0);
    let near_: Vec<P> = rim_.iter().filter(clear).copied().collect();
    if !(1.0..=size[0].max(size[1])).contains(&r) || near_.len() < 60 {
        return Err(fail());
    }
    let off: Vec<f64> = near_.iter().map(|q| far(*q, c) - r).collect();
    let mean = off.iter().map(|o| o.abs()).sum::<f64>() / off.len() as f64;
    let worst = (0..off.len()).max_by(|a, b| off[*a].abs().total_cmp(&off[*b].abs())).unwrap_or(0);
    // An egg shape shows as a wave of the radius that comes twice round.
    let (mut u, mut v) = (0.0, 0.0);
    for (q, o) in near_.iter().zip(&off) {
        let w = 2.0 * (q[1] - c[1]).atan2(q[0] - c[0]);
        (u, v) = (u + o * w.cos(), v + o * w.sin());
    }
    let flat = 2.0 * u.hypot(v) / off.len() as f64;
    out.fact("middle", json!([short(c[0], 2), short(c[1], 2)]));
    out.fact("radius", short(r, 2));
    out.fact("outline_found_percent", short(near_.len() as f64 / 2.4, 0));
    out.fact("off_the_circle", json!({ "mean": short(mean, 2), "worst": short(off[worst], 2), "worst_at": at(near_[worst]) }));
    out.fact(
        "widest_and_narrowest",
        json!([short((r + flat) * 2.0, 1), short((r - flat) * 2.0, 1)]),
    );
    if flat > 0.4 {
        out.fact("widest_way_degrees", short(v.atan2(u).to_degrees() / 2.0, 0));
    }
    let around: Vec<P> = [[-r, -r], [r, r]].map(|d| add(c, d)).to_vec();
    let view = View::new([p.w, p.h], Some(near(&around, [p.w, p.h], area)), None);
    let mut shown = view.of(p);
    canvas::ring(&mut shown, view.put(c), (r * view.scale) as f32, 2.0, YELLOW);
    for (q, o) in near_.iter().zip(&off).filter(|(_, o)| o.abs() > 1.0) {
        canvas::dot(&mut shown, view.put(*q), if o.abs() > 3.0 { 3.0 } else { 2.2 }, RED);
    }
    let m = view.put(c);
    canvas::line(&mut shown, &[[m[0] - 8.0, m[1]], [m[0] + 8.0, m[1]]], false, 1.6, YELLOW);
    canvas::line(&mut shown, &[[m[0], m[1] - 8.0], [m[0], m[1] + 8.0]], false, 1.6, YELLOW);
    out.show(
        format!(
            "Yellow: the exact circle; red: where the outline leaves it by more than a pixel. {}",
            view.said([p.w, p.h])
        ),
        with_rulers(&shown, &view, None),
    );
    Ok(())
}

/// The ground a thing stands on: the colour most of the border has.
fn ground(p: &Pic) -> Option<Colour> {
    let border = |i: &usize| {
        let (x, y) = (i % p.w, i / p.w);
        x == 0 || y == 0 || x == p.w - 1 || y == p.h - 1
    };
    let edge: Vec<Colour> = (0..p.px.len()).filter(border).map(|i| p.px[i]).collect();
    let empty = edge.iter().filter(|c| c[3] < 16).count();
    if empty * 5 > edge.len() * 3 {
        return Some([0; 4]);
    }
    let middle = [0, 1, 2, 3].map(|k| {
        let mut v: Vec<u8> = edge.iter().map(|c| c[k]).collect();
        v.sort_unstable();
        v[v.len() / 2]
    });
    let like = edge.iter().filter(|c| !apart(**c, middle)).count();
    (like * 5 > edge.len() * 3).then_some(middle)
}

/// Whether two colours are clearly different.
fn apart(a: Colour, b: Colour) -> bool {
    let of = |c: Colour, k: usize| i32::from(c[k]) * i32::from(c[3]) / 255;
    (0..3).any(|k| (of(a, k) - of(b, k)).abs() > 22) || a[3].abs_diff(b[3]) > 22
}

/// The main colours and how much of the picture each takes.
fn main_colours(p: &Pic, on: &[bool]) -> Vec<(Colour, f64)> {
    let mut bins = vec![([0f64; 3], 0f64); 4096];
    for (c, _) in p.px.iter().zip(on).filter(|(c, on)| **on && c[3] >= 128) {
        let i = c[..3].iter().fold(0, |i, v| i * 16 + usize::from(v >> 4));
        (0..3).for_each(|k| bins[i].0[k] += f64::from(c[k]));
        bins[i].1 += 1.0;
    }
    let all: f64 = bins.iter().map(|b| b.1).sum::<f64>().max(1.0);
    bins.retain(|b| b.1 > 0.0);
    bins.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut out: Vec<([f64; 3], f64)> = Vec::new();
    for (sum, n) in bins {
        let c = sum.map(|v| v / n);
        let like = |o: &([f64; 3], f64)| {
            (0..3).map(|k| (o.0[k] / o.1 - c[k]).powi(2)).sum::<f64>() < 900.0
        };
        match out.iter_mut().find(|o| like(o)) {
            Some(o) => {
                (0..3).for_each(|k| o.0[k] += sum[k]);
                o.1 += n;
            }
            None => out.push((sum, n)),
        }
    }
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out.into_iter()
        .map(|(s, n)| {
            let c = s.map(|v| (v / n).round() as u8);
            ([c[0], c[1], c[2], 255], n / all * 100.0)
        })
        .filter(|c| c.1 >= 0.5)
        .take(8)
        .collect()
}

fn thing(p: &Pic, area: Option<[f64; 4]>, out: &mut Answer) {
    let [x0, y0, w, h] = area.unwrap_or([0.0, 0.0, p.w as f64, p.h as f64]);
    let part = p.cut(x0 as i32, y0 as i32, w as usize, h as usize);
    let back = ground(&part);
    let on: Vec<bool> = part.px.iter().map(|c| back.is_none_or(|b| apart(*c, b))).collect();
    let colours = main_colours(&part, &on);
    let said: Vec<Value> = colours.iter().map(|(c, n)| json!([hex_of(*c), short(*n, 1)])).collect();
    out.fact("main_colors_percent", said);
    let view = View::new([p.w, p.h], area, None);
    let mut shown = view.of(p);
    let Some(back) = back else {
        out.fact("ground", "The border has no single colour, so there is no thing on a ground; give an area, points, a line or a circle.");
        out.show(view.said([p.w, p.h]), with_rulers(&shown, &view, None));
        return;
    };
    out.fact("ground", if back[3] < 16 { json!("empty") } else { json!(hex_of(back)) });
    let (mut lo, mut hi, mut sum, mut n) = ([usize::MAX; 2], [0; 2], [0.0; 2], 0.0);
    for (i, _) in on.iter().enumerate().filter(|(_, v)| **v) {
        let q = [i % part.w, i / part.w];
        (0..2).for_each(|k| {
            (lo[k], hi[k]) = (lo[k].min(q[k]), hi[k].max(q[k] + 1));
            sum[k] += q[k] as f64 + 0.5;
        });
        n += 1.0;
    }
    if n == 0.0 {
        out.fact("thing", "Nothing stands out from the ground.");
        return;
    }
    let from = [x0, y0];
    let (l, t) = (from[0] + lo[0] as f64, from[1] + lo[1] as f64);
    let (tw, th) = ((hi[0] - lo[0]) as f64, (hi[1] - lo[1]) as f64);
    let middle = [l + tw / 2.0, t + th / 2.0];
    let weight = [0, 1].map(|k| from[k] + sum[k] / n);
    let whole = [x0 + w / 2.0, y0 + h / 2.0];
    out.fact("box", json!([l, t, tw, th]));
    out.fact("middle", at(middle));
    out.fact("middle_of_weight", at(weight));
    out.fact(
        "margins_left_top_right_bottom",
        json!([l - x0, t - y0, x0 + w - l - tw, y0 + h - t - th]),
    );
    out.fact("off_the_middle", at(sub(middle, whole)));
    out.fact("covers_percent", short(n / on.len() as f64 * 100.0, 1));
    // The same on both sides of the box's middle?
    let has = |x: usize, y: usize| on[y * part.w + x];
    let (mut same, mut all) = (0.0, 0.0);
    for y in lo[1]..hi[1] {
        for x in lo[0]..hi[0] {
            let other = hi[0] - 1 - (x - lo[0]);
            if has(x, y) || has(other, y) {
                all += 1.0;
                let like = !apart(part.px[y * part.w + x], part.px[y * part.w + other]);
                same += f64::from(u8::from(has(x, y) == has(other, y) && like));
            }
        }
    }
    out.fact("same_left_and_right_percent", short(same / f64::max(all, 1.0) * 100.0, 1));
    let ring = [[l, t], [l + tw, t], [l + tw, t + th], [l, t + th]].map(|q| view.put(q));
    canvas::line(&mut shown, &ring, true, 1.8, YELLOW);
    let [mx, my] = view.put(middle);
    let (top, side) = (view.put([l, t]), view.put([l + tw, t + th]));
    canvas::line(&mut shown, &[[mx, top[1]], [mx, side[1]]], false, 1.0, YELLOW);
    canvas::line(&mut shown, &[[top[0], my], [side[0], my]], false, 1.0, YELLOW);
    canvas::ring(&mut shown, view.put(weight), 5.0, 2.0, CYAN);
    canvas::label(&mut shown, [top[0] + 6.0, top[1] + 14.0], &format!("{tw} × {th}"), canvas::TEXT);
    out.show(
        format!(
            "Yellow: the thing's box and its middle; blue ring: the middle of its weight. {}",
            view.said([p.w, p.h])
        ),
        with_rulers(&shown, &view, None),
    );
}

/// How alike the places of two pictures are when a point `q` of the second is
/// laid on `q · scale + shift` of the first: -1 to 1 (correlation).
struct Laid<'a> {
    first: &'a Field,
    points: Vec<(P, f32)>,
}

impl<'a> Laid<'a> {
    /// Looks at up to `most` places of the second picture where `solid` is.
    fn new(first: &'a Field, second: &Field, solid: impl Fn(usize) -> bool, most: usize) -> Self {
        let step = ((second.v.len() as f64 / most as f64).sqrt()).max(1.0);
        let (mut points, mut y) = (Vec::new(), step / 2.0);
        while y < second.h as f64 {
            let mut x = step / 2.0;
            while x < second.w as f64 {
                if solid(y as usize * second.w + x as usize) {
                    points.push(([x, y], second.at(x, y)));
                }
                x += step;
            }
            y += step;
        }
        Self { first, points }
    }

    fn alike(&self, shift: P, scale: f64, least: f64) -> f64 {
        let (mut n, mut a, mut b, mut aa, mut bb, mut ab) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for (q, v) in &self.points {
            let [x, y] = add(mul(*q, scale), shift);
            if x < 0.0 || y < 0.0 || x > self.first.w as f64 || y > self.first.h as f64 {
                continue;
            }
            let (u, v) = (f64::from(self.first.at(x, y)), f64::from(*v));
            n += 1.0;
            (a, b) = (a + u, b + v);
            (aa, bb, ab) = (aa + u * u, bb + v * v, ab + u * v);
        }
        if n < least * self.points.len() as f64 || n < 8.0 {
            return -1.0;
        }
        let (va, vb) = (aa - a * a / n, bb - b * b / n);
        // Flat places are like nothing.
        if va < n * 0.5 || vb < n * 0.5 { 0.0 } else { (ab - a * b / n) / (va * vb).sqrt() }
    }
}

impl Laid<'_> {
    /// From a place that is nearly right to the best one near it: shift and
    /// scale, in ever smaller steps.
    fn climbed(
        &self,
        from: (P, f64),
        middle: P,
        mut step: (f64, f64),
        least: f64,
    ) -> (P, f64, f64) {
        let mut now = (from.0, from.1, f64::MIN);
        while step.0 > 0.04 {
            let old = now;
            for (dx, dy, ds) in [
                (0.0, 0.0, 0.0),
                (1.0, 0.0, 0.0),
                (-1.0, 0.0, 0.0),
                (0.0, 1.0, 0.0),
                (0.0, -1.0, 0.0),
                (0.0, 0.0, 1.0),
                (0.0, 0.0, -1.0),
            ] {
                let s = old.1 + ds * step.1;
                // Growing about the middle does not move it.
                let grown = mul(middle, old.1 - s);
                let shift = add(add(old.0, grown), [dx * step.0, dy * step.0]);
                let good = self.alike(shift, s, least);
                if good > now.2 {
                    now = (shift, s, good);
                }
            }
            if now.0 == old.0 && now.1 == old.1 {
                step = (step.0 / 2.0, step.1 / 2.0);
            }
        }
        now
    }
}

pub fn grey(p: &Pic) -> Field {
    Field::of(p, |c| bright(c) * f32::from(c[3]) / 255.0)
}

/// Where a small picture lies in a frame, near a place: its top left corner
/// and how alike they are, -1 to 1.
pub fn follow(frame: &Pic, patch: &Pic, near: P, reach: f64) -> (P, f64) {
    let step = (reach / 12.0).max(1.0);
    let (a, b) = (grey(frame), grey(patch));
    let soft = |f: &Field, by: f64| if by > 1.0 { f.blurred(by as f32 * 0.5) } else { f.clone() };
    let (sa, sb) = (soft(&a, step), soft(&b, step));
    let rough = Laid::new(&sa, &sb, |_| true, 400);
    let n = (reach / step).ceil() as i32;
    let mut best = (near, f64::MIN);
    for y in -n..=n {
        for x in -n..=n {
            let at = add(near, [f64::from(x) * step, f64::from(y) * step]);
            let good = rough.alike(at, 1.0, 0.6);
            if good > best.1 {
                best = (at, good);
            }
        }
    }
    let laid = Laid::new(&a, &b, |_| true, 2500);
    let (at, _, good) = laid.climbed((best.0, 1.0), [0.0; 2], (step, 0.0), 0.6);
    (at, good)
}

/// Where the second picture lies on the first: shift, scale and how alike.
/// `free` is how far it may be moved, as a share of the first picture; None
/// looks everywhere, with all of the second picture inside.
fn lies(first: &Pic, second: &Pic, free: Option<f64>, scales: &[f64]) -> (P, f64, f64) {
    let (a, b) = (grey(first), grey(second));
    let solid = |p: &Pic, k: f64| {
        let some = p.px.iter().any(|c| c[3] < 128);
        let (w, px) = (p.w, p.px.clone());
        move |x: f64, y: f64| {
            !some || px[((y * k) as usize * w + (x * k) as usize).min(px.len() - 1)][3] >= 128
        }
    };
    let shrunk = |f: &Field, k: f64| {
        let (w, h) = ((f.w as f64 / k).round().max(1.0), (f.h as f64 / k).round().max(1.0));
        let soft = if k > 1.0 { f.blurred(k as f32 * 0.5) } else { f.clone() };
        let mut out = Field::new(w as usize, h as usize);
        for y in 0..out.h {
            for x in 0..out.w {
                out.v[y * out.w + x] = soft.at((x as f64 + 0.5) * k, (y as f64 + 0.5) * k);
            }
        }
        out
    };
    // Small first: large enough to tell the second picture's shapes apart.
    let want = if free.is_some() { 96.0 } else { 22.0 };
    let mut k = (b.w.max(b.h) as f64 / want).max(1.0);
    let least = if free.is_some() { 0.5 } else { 0.999 };
    let mut best = ([0.0; 2], 1.0, f64::MIN);
    let (sa, sb) = (shrunk(&a, k), shrunk(&b, k));
    let clear = solid(second, k);
    let laid =
        Laid::new(&sa, &sb, |i| clear((i % sb.w) as f64 + 0.5, (i / sb.w) as f64 + 0.5), 900);
    let range = |long: usize, own: f64| match free {
        Some(f) => {
            let (m, r) = ((long as f64 - own) / 2.0, long as f64 * f);
            (m - r).round() as i64..=(m + r).round() as i64
        }
        None => 0..=(long as f64 - own).floor().max(0.0) as i64,
    };
    let rows: Vec<(f64, i64)> =
        scales.iter().flat_map(|s| range(sa.h, sb.h as f64 * s).map(move |y| (*s, y))).collect();
    let found = shared(rows.len(), |n| {
        let (s, y) = rows[n];
        let one = |x: i64| ([x as f64, y as f64], s, laid.alike([x as f64, y as f64], s, least));
        range(sa.w, sb.w as f64 * s).map(one).reduce(|a, b| if b.2 > a.2 { b } else { a })
    });
    for one in found.into_iter().flatten() {
        if one.2 > best.2 {
            best = one;
        }
    }
    // Then finer and finer round the best place.
    let mut at = (mul(best.0, k), best.1, best.2);
    loop {
        k = (k / 2.0).max(1.0);
        let (sa, sb) = (shrunk(&a, k), shrunk(&b, k));
        let clear = solid(second, k);
        let laid =
            Laid::new(&sa, &sb, |i| clear((i % sb.w) as f64 + 0.5, (i / sb.w) as f64 + 0.5), 4000);
        let middle = [sb.w as f64 / 2.0, sb.h as f64 / 2.0];
        let grow = if scales.len() > 1 { 1.5 / sb.w.max(sb.h) as f64 } else { 0.0 };
        let from = (mul(at.0, 1.0 / k), at.1);
        let now = laid.climbed(from, middle, (1.0, grow), least * 0.9);
        at = (mul(now.0, k), now.1, now.2);
        if k <= 1.0 {
            return at;
        }
    }
}

fn moved(p: &Pic, other: &Pic, out: &mut Answer) {
    let scales: Vec<f64> = (-9..=9).map(|i| 1.04f64.powi(i)).collect();
    // Pictures of two sizes are first thought of as filling the same frame.
    let fit = (p.w as f64 / other.w as f64).min(p.h as f64 / other.h as f64);
    let all: Vec<f64> = scales.iter().map(|s| s * fit).collect();
    let (shift, scale, alike) = lies(p, other, Some(0.25), &all);
    out.fact("second_size", json!([other.w, other.h]));
    out.fact("alike_percent", short(alike.max(0.0) * 100.0, 1));
    if alike < 0.35 {
        out.fact(
            "second_lies",
            "The two are too different to say how one is moved against the other.",
        );
    } else {
        // Read about the middle, where growing and moving do not mix.
        let m = [other.w as f64 / 2.0, other.h as f64 / 2.0];
        let by = sub(add(mul(m, scale), shift), mul(m, fit));
        let rest =
            [(p.w as f64 - other.w as f64 * fit) / 2.0, (p.h as f64 - other.h as f64 * fit) / 2.0];
        out.fact("move_the_second_by", at(sub(by, rest)));
        out.fact("then_scale_it_about_its_middle_by", short(scale, 4));
    }
    // Red from the first, green and blue from the second: grey where alike.
    let view = View::new([p.w, p.h], None, None);
    let shown = view.of(p);
    let second = view_laid(other, shift, scale, &view, [shown.w, shown.h]);
    let one = |(a, b): (&Colour, &Colour)| {
        let grey = |c: &Colour| (bright(*c) * f32::from(c[3]) / 255.0) as u8;
        [grey(a), grey(b), grey(b), 255]
    };
    let px = shown.px.iter().zip(&second.px).map(one).collect();
    let both = Pic { w: shown.w, h: shown.h, px };
    out.show(
        format!("Both on each other after that move: grey where they agree, red only in the first, blue-green only in the second. {}", view.said([p.w, p.h])),
        with_rulers(&both, &view, None),
    );
}

/// A picture laid on a view of another one.
fn view_laid(p: &Pic, shift: P, scale: f64, view: &View, [w, h]: [usize; 2]) -> Pic {
    let mut out = Pic::new(w, h);
    for (i, c) in out.px.iter_mut().enumerate() {
        let q = [(i % w) as f64 + 0.5, (i / w) as f64 + 0.5];
        let q = mul(sub(mul(q, 1.0 / view.scale), shift), 1.0 / scale);
        if q[0] >= 0.0 && q[1] >= 0.0 && q[0] < p.w as f64 && q[1] < p.h as f64 {
            *c = p.sample(q[0] as f32, q[1] as f32).map(|v| v.round().clamp(0.0, 255.0) as u8);
        }
    }
    out
}

fn find(a: &Args, p: &Pic, small: &Pic, out: &mut Answer) -> Result<(), Problem> {
    if small.w > p.w || small.h > p.h || small.w.min(small.h) < 6 {
        let m =
            format!("It has {} by {} pixels, the picture {} by {}.", small.w, small.h, p.w, p.h);
        return Err(a.wrong(
            "find",
            m,
            "Give a picture of at least 6 by 6 pixels that fits into this one.",
        ));
    }
    let (at_, _, alike) = lies(p, small, None, &[1.0]);
    let (w, h) = (small.w as f64, small.h as f64);
    out.fact("found_percent", short(alike.max(0.0) * 100.0, 1));
    out.fact("found_box", json!([short(at_[0], 1), short(at_[1], 1), w, h]));
    if alike < 0.7 {
        out.fact("note", "This is the most alike place, but hardly the same thing.");
    }
    let view = View::new([p.w, p.h], None, None);
    let mut shown = view.of(p);
    let ring = [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]].map(|d| view.put(add(at_, d)));
    canvas::line(&mut shown, &ring, true, 2.0, YELLOW);
    out.show(
        format!("Yellow: where it lies. {}", view.said([p.w, p.h])),
        with_rulers(&shown, &view, None),
    );
    Ok(())
}

/// The silhouette of a picture: what is not its ground. None when it has no
/// clear ground.
pub fn silhouette(p: &Pic) -> Option<Vec<bool>> {
    let back = ground(p)?;
    let mut on: Vec<bool> = p.px.iter().map(|c| apart(*c, back)).collect();
    // A light part of a thing on a light ground is no hole in it: a hole shows
    // the ground exactly, such a part only nearly.
    let mut seen = on.clone();
    for start in 0..on.len() {
        if seen[start] {
            continue;
        }
        let (mut part, mut todo, mut rim) = (Vec::new(), vec![start], false);
        seen[start] = true;
        while let Some(i) = todo.pop() {
            part.push(i);
            let (x, y) = (i % p.w, i / p.w);
            rim |= x == 0 || y == 0 || x == p.w - 1 || y == p.h - 1;
            let next = [
                (x > 0, i.wrapping_sub(1)),
                (x + 1 < p.w, i + 1),
                (y > 0, i.wrapping_sub(p.w)),
                (y + 1 < p.h, i + p.w),
            ];
            for (_, j) in next.into_iter().filter(|n| n.0) {
                if !std::mem::replace(&mut seen[j], true) {
                    todo.push(j);
                }
            }
        }
        if rim {
            continue;
        }
        let off = |k: usize| {
            let sum: i64 = part.iter().map(|i| i64::from(p.px[*i][k]) - i64::from(back[k])).sum();
            (sum as f64 / part.len() as f64).abs()
        };
        if (0..4).any(|k| off(k) > 2.5) {
            part.into_iter().for_each(|i| on[i] = true);
        }
    }
    Some(on)
}

/// Where the second picture lies on the first, for tools that put them on
/// each other: shift and scale, or None when they are too different.
pub fn lie_on(first: &Pic, second: &Pic) -> Option<(P, f64)> {
    let fit = (first.w as f64 / second.w as f64).min(first.h as f64 / second.h as f64);
    let scales: Vec<f64> = (-9..=9).map(|i| 1.04f64.powi(i) * fit).collect();
    let (shift, scale, alike) = lies(first, second, Some(0.25), &scales);
    (alike >= 0.35).then_some((shift, scale))
}
