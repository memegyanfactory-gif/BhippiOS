//! `picture_trace`: the exact outline of a thing in a picture. An agent gives
//! a rough line or a point inside; the line is drawn onto the edge itself, to
//! a part of a pixel, and comes back as points, as path data for a drawing
//! and as numbers that say how far off the rough line was.

use bhippi_draw::Pic;
use serde_json::{Value, json};

use crate::args::{Args, Kind, Tool, may, must};
use crate::canvas::{self, CYAN, GREEN, RED, View, YELLOW, with_rulers};
use crate::field::{Edges, Field, bright};
use crate::files::{picture, png, store};
use crate::geo::{self, P, add, far, from_line, mul, side, slim, stepped, sub, unit};
use crate::{Answer, Place, Problem, short};

const FOLLOW: &[&str] = &["edge", "dark_line", "light_line"];

pub const TOOL: Tool = Tool {
    name: "picture_trace",
    about: "Finds the exact outline of a thing in a picture. Give a rough line (`points`) and it is laid onto the edge it runs along, or a point inside (`at`) for a patch of one colour. Returns the outline as points and as a `path` for draw_run, how far off the rough line was, and a picture of both.",
    params: &[
        must("file", Kind::Text, "The picture"),
        may("points", Kind::Numbers, "The rough line: [x, y, x, y, …] in the picture's own pixels, 6 to 40 points"),
        may("closed", Kind::Flag, "false for a line that does not come back to its start (true)"),
        may("reach", Kind::Number, "How far from the rough line to look, in pixels (found from the size of the thing)"),
        may(
            "follow",
            Kind::Word(FOLLOW),
            "edge: where two colours meet (default); dark_line or light_line: the middle of a drawn line",
        ),
        may("at", Kind::Numbers, "Instead of points: [x, y] inside a patch of one colour"),
        may("tolerance", Kind::Number, "With `at`: how far colours may differ, 0 to 100 (10)"),
        may("check", Kind::Flag, "Only say how far the given line is off, and where (false)"),
        may("detail", Kind::Number, "How far the result may stray from the edge to stay simple, in pixels (0.5)"),
        may("save", Kind::Text, "Also write the picture with the line on it, at full size: a .png"),
        may("color", Kind::Text, "Colour of the line in `save` (#ffd400)"),
        may("width", Kind::Number, "Width of the line in `save`, in pixels (3)"),
        may("cut", Kind::Text, "Also write only what the outline holds, on an empty ground: a .png"),
        may("replace", Kind::Flag, "`save` and `cut` may write over files that are there"),
    ],
    run: trace,
};

/// What a line can lie on: an edge, or the middle of a drawn line.
enum Ground {
    Edge(Edges),
    /// Brightness, and 1 for dark lines, -1 for light ones.
    Line(Field, [usize; 2], f32),
}

impl Ground {
    fn new(p: &Pic, area: [usize; 4], follow: &str) -> Self {
        if follow == "edge" {
            return Self::Edge(Edges::of(p, area, 1.0));
        }
        let [x, y, w, h] = area;
        let part = p.cut(x as i32, y as i32, w, h);
        let f = Field::of(&part, |c| bright(c) * f32::from(c[3]) / 255.0).blurred(1.0);
        Self::Line(f, [x, y], if follow == "dark_line" { 1.0 } else { -1.0 })
    }

    /// How much there is to lie on at a point, for a line that runs across `n`.
    fn strength(&self, at: P, n: P) -> f32 {
        match self {
            Self::Edge(e) => e.across(at, n),
            Self::Line(f, from, sign) => {
                let get = |k: f64| {
                    f.at(at[0] + n[0] * k - from[0] as f64, at[1] + n[1] * k - from[1] as f64)
                };
                let middle = get(0.0);
                // Thin and thick lines: the better of two widths.
                [2.0, 4.0]
                    .map(|k| {
                        // Both sides must differ, or it is only an edge.
                        let (a, b) = ((get(k) - middle) * sign, (get(-k) - middle) * sign);
                        a.min(b)
                    })
                    .into_iter()
                    .fold(0.0, f32::max)
            }
        }
    }
}

/// The way across a line at each of its points.
fn normals(p: &[P], closed: bool) -> Vec<P> {
    let n = p.len() as isize;
    let get = |i: isize| {
        if closed { p[i.rem_euclid(n) as usize] } else { p[i.clamp(0, n - 1) as usize] }
    };
    (0..n).map(|i| side(unit(sub(get(i + 2), get(i - 2))))).collect()
}

/// Moves a line onto the strongest edge near it, all along at once: each
/// point may move only a little more than the one before (dynamic
/// programming). Returns the moved points and how strong the edge is there.
fn settle(ground: &Ground, p: &[P], closed: bool, reach: f64) -> Vec<(P, f32)> {
    let n = p.len();
    let fine = if reach <= 16.0 { 0.5 } else { 1.0 };
    let half = (reach / fine).ceil() as isize;
    let many = (half * 2 + 1) as usize;
    let across = normals(p, closed);
    let mut s = vec![0f32; n * many];
    for i in 0..n {
        for k in 0..many {
            let o = (k as isize - half) as f64 * fine;
            s[i * many + k] = ground.strength(add(p[i], mul(across[i], o)), across[i]);
        }
    }
    // What a clear edge is here: the usual best of a point.
    let mut best: Vec<f32> =
        s.chunks(many).map(|c| c.iter().copied().fold(0.0, f32::max)).collect();
    best.sort_by(f32::total_cmp);
    let usual = best[n / 2].max(1.0);
    let step = far(p[0], p[1.min(n - 1)]).max(0.5);
    let free = ((step * 0.9 / fine).round() as isize).max(1);
    // A closed line is gone round twice, so that its ends agree.
    let rounds = if closed { 2 * n } else { n };
    let mut cost = vec![0f32; many];
    let mut from = vec![0i8; rounds * many];
    for r in 0..rounds {
        let i = r % n;
        let before = cost.clone();
        for k in 0..many {
            let o = (k as isize - half) as f64 * fine / reach;
            let here = 0.3 * (o * o) as f32 - (s[i * many + k] / usual).min(1.25);
            let mut least = (f32::MAX, 0);
            for d in -free..=free {
                let k = k as isize + d;
                if (0..many as isize).contains(&k) {
                    let bend = 0.2 * (d as f64 * fine / step).powi(2) as f32;
                    let c = before[k as usize] + bend;
                    if c < least.0 || (c == least.0 && d == 0) {
                        least = (c, d);
                    }
                }
            }
            cost[k] = least.0 + here;
            from[r * many + k] = least.1 as i8;
        }
        // Kept small, so that long lines stay exact.
        let low = cost.iter().copied().fold(f32::MAX, f32::min);
        cost.iter_mut().for_each(|c| *c -= low);
    }
    let mut k = (0..many).min_by(|a, b| cost[*a].total_cmp(&cost[*b])).unwrap_or(0);
    let mut place = vec![0usize; rounds];
    for r in (0..rounds).rev() {
        place[r] = k;
        k = (k as isize + isize::from(from[r * many + k])) as usize;
    }
    let first = if closed { n / 2 } else { 0 };
    let mut out = vec![([0.0; 2], 0.0); n];
    for (r, k) in place.iter().enumerate().skip(first).take(n) {
        let i = r % n;
        let o = (*k as isize - half) as f64 * fine;
        out[i] = (add(p[i], mul(across[i], o)), s[i * many + k]);
    }
    out
}

/// Without points where the moved line runs back on itself.
fn unfolded(p: &[P], closed: bool, step: f64) -> Vec<P> {
    let mut out: Vec<P> = Vec::with_capacity(p.len());
    for q in p {
        while let [.., a, b] = out[..]
            && geo::dot(sub(b, a), sub(*q, b)) < -0.5 * far(a, b) * far(b, *q)
        {
            out.pop();
        }
        out.push(*q);
    }
    stepped(&out, closed, step)
}

/// A line traced onto the edge it runs along.
pub struct Traced {
    pub line: Vec<P>,
    /// How strong the edge is at each point, against the usual one here.
    pub clear: Vec<f32>,
}

/// Lays a rough line onto an edge.
pub fn onto_edge(p: &Pic, rough: &[P], closed: bool, reach: f64, follow: &str) -> Traced {
    let size = [p.w as f64, p.h as f64];
    let more = reach * 2.0 + 6.0;
    let box_ = |k: usize| {
        let lo = rough.iter().map(|q| q[k]).fold(f64::MAX, f64::min) - more;
        let hi = rough.iter().map(|q| q[k]).fold(f64::MIN, f64::max) + more;
        let lo = lo.floor().clamp(0.0, size[k] - 1.0);
        (lo as usize, (hi.ceil().clamp(lo + 1.0, size[k]) - lo) as usize)
    };
    let ((x, w), (y, h)) = (box_(0), box_(1));
    let ground = Ground::new(p, [x, y, w, h], follow);
    let step = (geo::length(rough, closed) / 900.0).clamp(1.5, 4.0);
    let mut line = stepped(rough, closed, step);
    let mut r = reach;
    for _ in 0..4 {
        let moved: Vec<P> = settle(&ground, &line, closed, r).into_iter().map(|m| m.0).collect();
        line = unfolded(&moved, closed, step);
        r = (r / 2.0).max(2.0);
    }
    // To a part of a pixel: the middle of the hill of the edge's strength.
    let across = normals(&line, closed);
    let mut clear = Vec::with_capacity(line.len());
    let moves: Vec<f64> = line
        .iter()
        .zip(&across)
        .map(|(q, n)| {
            let (mut sum, mut mean, mut top) = (0.0, 0.0, 0f32);
            for i in -6..=6 {
                let o = f64::from(i) * 0.25;
                let v = ground.strength(add(*q, mul(*n, o)), *n);
                let k = f64::from(v).powi(4);
                (sum, mean, top) = (sum + k, mean + k * o, top.max(v));
            }
            clear.push(top);
            if sum > 0.0 { mean / sum } else { 0.0 }
        })
        .collect();
    let n = line.len();
    let calm = |i: usize| {
        // The middle one of five: single points do not stand out.
        let mut near: Vec<f64> = (0..5)
            .map(|k| {
                let k = i as isize + k - 2;
                let k = if closed { k.rem_euclid(n as isize) } else { k.clamp(0, n as isize - 1) };
                moves[k as usize]
            })
            .collect();
        near.sort_by(f64::total_cmp);
        near[2]
    };
    let line: Vec<P> = (0..n).map(|i| add(line[i], mul(across[i], calm(i)))).collect();
    // A blunt tip stays blunt: a corner moves only where the picture goes on
    // with it. A third of the way there it must look like the side it comes
    // from, not like the side it goes to.
    let look = |q: P| p.sample(q[0] as f32, q[1] as f32);
    let fits = |was: P, new: P| {
        let way = sub(new, was);
        let here = look(add(was, mul(way, 1.0 / 3.0)));
        let ahead = mul(unit(way), 3.0);
        let (own, other) = (look(sub(was, ahead)), look(add(new, ahead)));
        let apart = |a: [f32; 4], b: [f32; 4]| (0..4).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>();
        far(was, new) < 1.0 || apart(here, own) <= apart(here, other)
    };
    let line = geo::sharpened(&line, closed, step, fits);
    let mut usual = clear.clone();
    usual.sort_by(f32::total_cmp);
    let usual = usual[n / 2].max(1.0);
    Traced { line, clear: clear.into_iter().map(|c| c / usual).collect() }
}

/// The patch of like colour that holds a point, without holes: its outline
/// along the pixels' borders, how many pixels, and whether it meets the
/// picture's own border.
fn patch(p: &Pic, at: P, tolerance: f64) -> (Vec<P>, usize, bool) {
    let (w, h) = (p.w as i32, p.h as i32);
    let at = [at[0].floor() as i32, at[1].floor() as i32];
    // The usual colour round the point, not one grain of it.
    let mut near: Vec<[u8; 4]> =
        (0..9).filter_map(|i| p.get(at[0] + i % 3 - 1, at[1] + i / 3 - 1)).collect();
    let like = [0, 1, 2, 3].map(|k| {
        near.sort_unstable_by_key(|c| c[k]);
        i32::from(near[near.len() / 2][k])
    });
    let most = (tolerance * 2.55).round() as i32;
    let fits = |c: [u8; 4]| {
        if c[3] < 8 && like[3] < 8 {
            return true;
        }
        (0..4).all(|k| (i32::from(c[k]) - like[k]).abs() <= most)
    };
    let mut on = vec![false; p.px.len()];
    let mut todo = vec![at];
    let i = |x: i32, y: i32| y as usize * p.w + x as usize;
    while let Some([x, y]) = todo.pop() {
        if x < 0 || y < 0 || x >= w || y >= h || on[i(x, y)] || !(fits(p.px[i(x, y)]) || [x, y] == at) {
            continue;
        }
        on[i(x, y)] = true;
        todo.extend([[x + 1, y], [x - 1, y], [x, y + 1], [x, y - 1]]);
    }
    let many = on.iter().filter(|v| **v).count();
    let has = |x: i32, y: i32| x >= 0 && y >= 0 && x < w && y < h && on[i(x, y)];
    let border = (0..w).any(|x| has(x, 0) || has(x, h - 1)) || (0..h).any(|y| has(0, y) || has(w - 1, y));
    // Round the outside with the patch on the right hand.
    let first = on.iter().position(|v| *v).unwrap_or(0);
    let start = [(first % p.w) as i32, (first / p.w) as i32];
    let (mut q, mut way) = (start, [1, 0]);
    let mut line = Vec::new();
    loop {
        line.push([f64::from(q[0]), f64::from(q[1])]);
        q = [q[0] + way[0], q[1] + way[1]];
        // The cells ahead, to the right and to the left of the way.
        let cell = |side: i32| {
            let x = q[0] * 2 + way[0] - way[1] * side;
            let y = q[1] * 2 + way[1] + way[0] * side;
            has((x - 1).div_euclid(2), (y - 1).div_euclid(2))
        };
        way = match (cell(1), cell(-1)) {
            (false, _) => [-way[1], way[0]],
            (true, false) => way,
            (true, true) => [way[1], -way[0]],
        };
        if (q == start && way == [1, 0]) || line.len() > on.len() * 4 {
            break;
        }
    }
    (line, many, border)
}

/// How far each point of a line is from another line.
fn offs(line: &[P], onto: &[P], closed: bool) -> Vec<f64> {
    line.iter().map(|q| from_line(*q, onto, closed).0).collect()
}

fn tell_off(name: &str, line: &[P], off: &[f64], out: &mut Answer) {
    let n = off.len().max(1) as f64;
    let mean = off.iter().sum::<f64>() / n;
    let worst = off.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1));
    let (i, worst) = worst.map_or((0, 0.0), |(i, v)| (i, *v));
    let over = off.iter().filter(|v| **v > 3.0).count() as f64 / n * 100.0;
    out.fact(
        name,
        json!({
            "mean": short(mean, 2), "worst": short(worst, 1),
            "worst_at": line.get(i).map(|q| q.map(|v| short(v, 0))),
            "more_than_3_percent": short(over, 0),
        }),
    );
}

fn colour(a: &Args, or: [u8; 4]) -> Result<[u8; 4], Problem> {
    let Some(c) = a.text("color") else { return Ok(or) };
    bhippi_draw::args::hex(c)
        .ok_or_else(|| a.wrong("color", format!("{c} is no colour."), "Write it as #ffd400."))
}

fn trace(a: &Args, place: &Place) -> Result<Answer, Problem> {
    let file = a.text("file").unwrap_or_default();
    let p = picture(&place.read(file)?)?;
    let size = [p.w, p.h];
    let mut out = Answer::default();
    out.fact("size", json!(size));
    let detail = a.within("detail", 0.1, 50.0, 0.5)?;
    let long = p.w.max(p.h) as f64;
    let (given, at) = (a.points("points")?, a.points("at")?);
    let inside = |q: &P| q[0] >= 0.0 && q[1] >= 0.0 && q[0] <= p.w as f64 && q[1] <= p.h as f64;
    let closed = !a.has("closed") || a.flag("closed");
    let check = a.flag("check");

    let (rough, traced) = if let [at] = at[..] {
        if !given.is_empty() {
            let fix = "Give points for a rough outline, or at for a patch of one colour.";
            return Err(a.wrong("at", "It cannot go with `points`.", fix));
        }
        if !inside(&at) || at[0] >= p.w as f64 || at[1] >= p.h as f64 {
            let m = format!("The picture is {} by {} pixels.", p.w, p.h);
            return Err(a.wrong("at", m, "Give a point inside it."));
        }
        let (line, many, border) = patch(&p, at, a.within("tolerance", 0.0, 100.0, 10.0)?);
        out.fact("pixels", many);
        if border {
            out.fact("note", "The patch reaches the picture's border; with a smaller tolerance it may stop before.");
        }
        let t = if line.len() < 12 {
            Traced { clear: vec![1.0; line.len()], line }
        } else {
            onto_edge(&p, &rounded(&line), true, 2.0, "edge")
        };
        (None, t)
    } else {
        let need = if closed { 3 } else { 2 };
        if given.len() < need {
            let m = format!("{} points are too few.", given.len());
            return Err(a.wrong("points", m, "Give the rough line as [x, y, x, y, …], or `at`."));
        }
        if let Some(q) = given.iter().find(|q| !inside(q)) {
            let m = format!("[{}, {}] is outside the picture of {} by {}.", q[0], q[1], p.w, p.h);
            return Err(a.wrong("points", m, "Use the picture's own pixels, as picture_look's rulers show them."));
        }
        if geo::length(&given, closed) < 8.0 {
            return Err(a.wrong("points", "The line is shorter than 8 pixels.", "Give a longer one."));
        }
        // As far as a careful guess is off: by the size of the thing too.
        let (lo, hi) = bounds(&given);
        let usual = (long * 0.015).min(far(lo, hi) * 0.07).clamp(4.0, 60.0);
        let reach = a.within("reach", 1.0, 200.0, usual)?;
        out.fact("reach", short(reach, 1));
        let t = onto_edge(&p, &given, closed, reach, a.text("follow").unwrap_or("edge"));
        (Some(given), t)
    };
    let closed = rough.is_none() || closed;

    let (start, bends) = geo::smooth(&traced.line, closed, detail);
    let fine = geo::along(start, &bends, 1.0);
    let clear = traced.clear.iter().filter(|c| **c > 0.35).count() as f64;
    let clear = clear / traced.clear.len().max(1) as f64 * 100.0;
    out.fact("on_a_clear_edge_percent", short(clear, 0));
    let stations = rough.as_ref().map(|r| stepped(r, closed, 2.0));
    let off = stations.as_ref().map(|s| offs(s, &fine, closed));
    if let (Some(s), Some(o)) = (&stations, &off) {
        tell_off("given_line_off_by_pixels", s, o, &mut out);
    }
    let (lo, hi) = bounds(&fine);
    if !check {
        let simple = geo::simpler(&fine, closed, detail);
        let round = |q: &P| q.map(|v| short(v, 1));
        let shown: Vec<[Value; 2]> = simple.iter().take(240).map(round).collect();
        out.fact("path", geo::path_data(start, &bends, closed));
        out.fact("points", json!(shown.concat()));
        if simple.len() > 240 {
            out.fact("points_left_out", simple.len() - 240);
        }
        out.fact("box", json!([round(&lo), round(&sub(hi, lo))].concat()));
        out.fact("length", short(geo::length(&fine, closed), 0));
        if closed {
            out.fact("holds_pixels", short(geo::surface(&fine).abs(), 0));
        }
    }

    // The picture: near the line, the given one coloured by how far off it is.
    let all = rough.iter().flatten().chain(&fine).copied().collect::<Vec<P>>();
    let (lo, hi) = bounds(&all);
    let room = (far(lo, hi) * 0.08).max(12.0);
    let near = [lo[0] - room, lo[1] - room, hi[0] - lo[0] + room * 2.0, hi[1] - lo[1] + room * 2.0];
    let near = cut_to(near, size);
    let view = View::new(size, Some(near), None);
    let mut shown = view.of(&p);
    let put = |line: &[P]| line.iter().map(|q| view.put(*q)).collect::<Vec<_>>();
    if check {
        if let (Some(s), Some(o)) = (&stations, &off) {
            for (i, (q, r)) in geo::pieces(s, closed).enumerate() {
                let c = match o[i] {
                    d if d <= 1.5 => GREEN,
                    d if d <= 3.0 => YELLOW,
                    _ => RED,
                };
                canvas::line(&mut shown, &[view.put(q), view.put(r)], false, 2.6, c);
            }
            let worst = (0..o.len()).max_by(|a, b| o[*a].total_cmp(&o[*b])).unwrap_or(0);
            if o[worst] > 1.5 {
                let [x, y] = view.put(s[worst]);
                canvas::ring(&mut shown, [x, y], 9.0, 2.0, RED);
                canvas::label(&mut shown, [x + 14.0, y], &format!("{:.1} px off", o[worst]), RED);
            }
        }
    } else {
        if let Some(r) = &rough {
            canvas::line(&mut shown, &put(r), closed, 1.4, CYAN);
        }
        canvas::line(&mut shown, &put(&fine), closed, 2.2, YELLOW);
    }
    let what = match (check, &rough) {
        (true, _) => "the given line: green within 1.5 pixels of the edge, yellow within 3, red further",
        (_, Some(_)) => "yellow: the outline found; thin blue: the line as given",
        _ => "yellow: the outline found",
    };
    out.show(format!("{what}. {}", view.said(size)), with_rulers(&shown, &view, None));

    if let Some(save) = a.text("save") {
        let path = place.write(save, &[".png"], a.flag("replace"))?;
        let mut full = p.clone();
        let line: Vec<[f32; 2]> = if check { rough.as_ref().unwrap_or(&fine) } else { &fine }
            .iter()
            .map(|q| slim(*q))
            .collect();
        let width = a.within("width", 0.5, 200.0, 3.0)? as f32;
        canvas::line(&mut full, &line, closed, width, colour(a, YELLOW)?);
        store(&path, &png(&full)?)?;
        out.fact("saved", place.named(&path));
    }
    if let Some(cut) = a.text("cut") {
        if !closed {
            return Err(a.wrong("cut", "An open line holds nothing.", "Trace a closed outline."));
        }
        let path = place.write(cut, &[".png"], a.flag("replace"))?;
        store(&path, &png(&cut_out(&p, &fine))?)?;
        out.fact("cut", place.named(&path));
    }
    Ok(out)
}

/// Stairs of pixels made round before they are laid onto the edge.
fn rounded(line: &[P]) -> Vec<P> {
    let line = stepped(line, true, 1.0);
    let n = line.len();
    (0..n)
        .map(|i| {
            let near = (0..5).map(|k| line[(i + n + k - 2) % n]);
            mul(near.fold([0.0; 2], add), 0.2)
        })
        .collect()
}

fn bounds(p: &[P]) -> (P, P) {
    p.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), q| {
        ([lo[0].min(q[0]), lo[1].min(q[1])], [hi[0].max(q[0]), hi[1].max(q[1])])
    })
}

/// An area cut to a picture, in whole pixels.
pub fn cut_to([x, y, w, h]: [f64; 4], size: [usize; 2]) -> [f64; 4] {
    let (x0, y0) = (x.floor().max(0.0), y.floor().max(0.0));
    let x1 = (x + w).ceil().min(size[0] as f64).max(x0 + 1.0);
    let y1 = (y + h).ceil().min(size[1] as f64).max(y0 + 1.0);
    [x0, y0, x1 - x0, y1 - y0]
}

/// Only what an outline holds; its edge is soft.
fn cut_out(p: &Pic, line: &[P]) -> Pic {
    let mut mask = Pic::new(p.w, p.h);
    let line: Vec<[f32; 2]> = line.iter().map(|q| slim(*q)).collect();
    canvas::fill(&mut mask, &line, [255; 4]);
    let one = |(c, m): (&[u8; 4], &[u8; 4])| {
        let a = (u32::from(c[3]) * u32::from(m[3]) + 127) / 255;
        if a == 0 { [0; 4] } else { [c[0], c[1], c[2], a as u8] }
    };
    Pic { w: p.w, h: p.h, px: p.px.iter().zip(&mask.px).map(one).collect() }
}
