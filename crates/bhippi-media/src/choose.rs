//! `picture_choose`: which of several versions to keep. The agent's own
//! versions, and a proposed one such as the frames of `pose_guide`, are laid
//! onto a reference and measured the same way. The better one is named; the
//! agent may still decide by eye, because numbers see place and shape only.

use bhippi_draw::Pic;
use bhippi_draw::pic::Blend;
use serde_json::{Value, json};

use crate::args::{Args, Kind, Tool, may, must};
use crate::canvas::{self, YELLOW, resized};
use crate::clip::{Row, Want, small};
use crate::field::Edges;
use crate::files::{png, store};
use crate::geo::{P, add, mul};
use crate::look::apart;
use crate::measure::silhouette;
use crate::motion::Moves;
use crate::{Answer, Place, Problem, short};

pub const TOOL: Tool = Tool {
    name: "picture_choose",
    family: "pictures",
    about: "Checks which version is better: your own, or a proposed one such as pose_guide's frames. Lays each onto a reference (a pose, a source picture, frames of a film), measures outline, shape, colours and steadiness, shows them side by side and names the one to keep. Yours is kept when it is at least as good. Your eye has the last word.",
    params: &[
        must(
            "own",
            Kind::Texts,
            "Your versions, 1 to 5: each a picture, a folder of frames, or a pattern such as walk/*.png",
        ),
        may("ours", Kind::Text, "The proposed version, used when none of yours is as good"),
        may(
            "reference",
            Kind::Text,
            "What they should match: a picture, or a folder or video with frames",
        ),
        may(
            "match",
            Kind::Word(&["shape", "all"]),
            "shape (default): outline, place and size, as for a pose; all: colours too, as for a copy of a picture",
        ),
        may("save", Kind::Text, "Also write the sheet: a .png"),
        may("replace", Kind::Flag, "`save` may write over a file that is there"),
    ],
    run: choose,
};

/// Longest side at which pictures are measured, and at which they are shown.
const SIDE: f64 = 320.0;
const SHOWN: f64 = 640.0;
/// The most frames that are measured of each row.
const MOST: usize = 48;
/// As good is good enough: own versions win within this many points.
const CLOSE: f64 = 2.0;

/// The outline of a picture: places with the direction across each.
type Outline = Vec<(P, [f32; 2])>;

fn ridge(p: &Pic) -> (Edges, Vec<(usize, [f32; 2])>) {
    let e = Edges::all(p, 1.0);
    let least = (e.strength().part(0.98) * 0.3).max(3.0);
    let r = e.ridge(least);
    (e, r)
}

/// What a reference asks for: its silhouette when it stands on a plain
/// ground, else all its clear edges.
fn outline(p: &Pic, body: Option<&Vec<bool>>) -> Outline {
    let edges = match body {
        Some(on) => {
            let px = on.iter().map(|on| if *on { [255; 4] } else { [0, 0, 0, 255] }).collect();
            ridge(&Pic { w: p.w, h: p.h, px }).1
        }
        None => ridge(p).1,
    };
    edges.into_iter().map(|(i, n)| ([(i % p.w) as f64 + 0.5, (i / p.w) as f64 + 0.5], n)).collect()
}

/// How far each place is from the nearest edge that runs in the same way.
struct Near {
    w: usize,
    h: usize,
    /// For edges across 0°, 45°, 90° and 135°.
    far: [Vec<f32>; 4],
}

/// Which of the four ways a direction is nearest to.
fn way(n: [f32; 2]) -> usize {
    let turn = n[1].atan2(n[0]).rem_euclid(std::f32::consts::PI);
    (turn / std::f32::consts::FRAC_PI_4).round() as usize % 4
}

impl Near {
    fn of(p: &Pic) -> Self {
        let (w, h) = (p.w, p.h);
        let edges = ridge(p).1;
        let far = [0, 1, 2, 3].map(|k| {
            let mut d = vec![1e6f32; w * h];
            for (i, n) in &edges {
                // Within 40° of this way, so that none falls between two.
                let turn = n[1].atan2(n[0]) - k as f32 * std::f32::consts::FRAC_PI_4;
                if turn.cos().abs() > 0.766 {
                    d[*i] = 0.0;
                }
            }
            let slant = std::f32::consts::SQRT_2;
            let mut pass = |back: bool| {
                for j in 0..w * h {
                    let i = if back { w * h - 1 - j } else { j };
                    let (x, y) = ((i % w) as isize, (i / w) as isize);
                    let s = if back { 1 } else { -1 };
                    for (dx, dy, far) in [(s, 0, 1.0), (0, s, 1.0), (s, s, slant), (-s, s, slant)] {
                        let (u, v) = (x + dx, y + dy);
                        if u >= 0 && v >= 0 && u < w as isize && v < h as isize {
                            d[i] = d[i].min(d[v as usize * w + u as usize] + far);
                        }
                    }
                }
            };
            pass(false);
            pass(true);
            d
        });
        Self { w, h, far }
    }

    fn at(&self, p: P, n: [f32; 2]) -> f32 {
        let (x, y) = (p[0].floor(), p[1].floor());
        if x < 0.0 || y < 0.0 || x >= self.w as f64 || y >= self.h as f64 {
            return 1e6;
        }
        self.far[way(n)][y as usize * self.w + x as usize]
    }
}

/// How a version lies on the reference: a place of the reference is found in
/// the version at `place × scale + shift`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Lie {
    shift: P,
    scale: f64,
}

impl Lie {
    fn of(&self, p: P) -> P {
        add(mul(p, self.scale), self.shift)
    }

    /// The best place for these outlines on these versions together. The
    /// middle of the picture stays where it is while the size changes.
    fn best(pairs: &[(&Outline, &Near)], fit: f64, middle: [P; 2]) -> Self {
        let good = |l: &Self, near: f32| -> f64 {
            let (mut sum, mut n) = (0.0, 0usize);
            for (o, v) in pairs {
                let step = (o.len() / 500).max(1);
                for (p, way) in o.iter().step_by(step) {
                    sum += f64::from((1.0 - v.at(l.of(*p), *way) / near).max(0.0));
                    n += 1;
                }
            }
            sum / n.max(1) as f64
        };
        let put = |scale: f64, by: P| Self {
            scale,
            shift: add(
                [middle[1][0] - middle[0][0] * scale, middle[1][1] - middle[0][1] * scale],
                by,
            ),
        };
        let long = SIDE;
        let mut best = (put(fit, [0.0; 2]), f64::MIN, (fit, [0.0f64; 2]));
        for k in -3i32..=3 {
            for y in -5i32..=5 {
                for x in -5i32..=5 {
                    let (s, by) = (
                        fit * 1.06f64.powi(k),
                        [f64::from(x), f64::from(y)].map(|v| v * long * 0.018),
                    );
                    let l = put(s, by);
                    // As it is, unless another place is clearly better.
                    let own = f64::from(k.abs()) * 0.006 + f64::from(x.abs() + y.abs()) * 0.002;
                    let g = good(&l, long as f32 * 0.03) - own;
                    if g > best.1 {
                        best = (l, g, (s, by));
                    }
                }
            }
        }
        let (mut s, mut by) = best.2;
        let mut step = long * 0.009;
        let near = long as f32 * 0.012;
        let mut now = good(&best.0, near);
        while step > 0.1 {
            let mut moved = false;
            for (dx, dy, ds) in [
                (1.0, 0.0, 0.0),
                (-1.0, 0.0, 0.0),
                (0.0, 1.0, 0.0),
                (0.0, -1.0, 0.0),
                (0.0, 0.0, 1.0),
                (0.0, 0.0, -1.0),
            ] {
                let t = (s * (1.0 + ds * step * 2.0 / long), add(by, [dx * step, dy * step]));
                let g = good(&put(t.0, t.1), near);
                if g > now + 1e-6 {
                    ((s, by), now, moved) = (t, g, true);
                }
            }
            if !moved {
                step /= 2.0;
            }
        }
        put(s, by)
    }
}

/// What was measured of one frame of a version.
#[derive(Debug, Clone, Copy, Default)]
struct Found {
    /// Share of the reference's outline that has an edge of the version
    /// within one percent of the size, and how much of that is chance.
    line: f64,
    chance: f64,
    /// How much of both silhouettes is common to both.
    body: Option<f64>,
    colours: f64,
}

impl Found {
    fn points(&self, colours: bool) -> f64 {
        let line = ((self.line - self.chance) / (1.0 - self.chance).max(0.05)).clamp(0.0, 1.0);
        let shape = self.body.map_or(line, |b| (line + b) / 2.0) * 100.0;
        if colours { shape * 0.6 + (100.0 - self.colours * 4.0).max(0.0) * 0.4 } else { shape }
    }
}

struct Reference {
    row: Row,
    outlines: Vec<Outline>,
    bodies: Vec<Option<Vec<bool>>>,
    tiny: Vec<Pic>,
    moves: Moves,
}

struct Version {
    name: String,
    ours: bool,
    row: Row,
    lie: Lie,
    found: Vec<Found>,
    moves: Moves,
    /// Jumps the reference does not have.
    jumps: Vec<usize>,
    points: Option<f64>,
}

/// Frame `i` of `n` in a row of `m`: at the same share of its way.
fn same(i: usize, n: usize, m: usize) -> usize {
    if n <= 1 || m <= 1 { 0 } else { (i * (m - 1) + (n - 1) / 2) / (n - 1) }
}

fn measured(r: &Reference, v: &Row) -> (Lie, Vec<Found>) {
    let n = r.tiny.len().max(v.frames.len());
    let tiny: Vec<Pic> = v.frames.iter().map(|f| small(&f.1, SIDE)).collect();
    let near: Vec<Near> = tiny.iter().map(Near::of).collect();
    let pair = |i: usize| (same(i, n, r.tiny.len()), same(i, n, tiny.len()));
    let (a, b) = (&r.tiny[0], &tiny[0]);
    let fit = (b.w as f64 / a.w as f64).min(b.h as f64 / a.h as f64);
    let middle = [[a.w as f64 / 2.0, a.h as f64 / 2.0], [b.w as f64 / 2.0, b.h as f64 / 2.0]];
    // One place for the whole row: a frame that is off stays off.
    let few: Vec<usize> = if n <= 3 { (0..n).collect() } else { vec![0, n / 3, n * 2 / 3] };
    let pairs: Vec<(&Outline, &Near)> =
        few.iter().map(|i| pair(*i)).map(|(x, y)| (&r.outlines[x], &near[y])).collect();
    let lie = Lie::best(&pairs, fit, middle);
    let found = (0..n)
        .map(|i| {
            let (x, y) = pair(i);
            let (o, v) = (&r.outlines[x], &near[y]);
            let close = (SIDE * 0.01) as f32;
            let share = |by: P| {
                let hit = o.iter().filter(|(p, w)| v.at(add(lie.of(*p), by), *w) <= close).count();
                hit as f64 / o.len().max(1) as f64
            };
            // Beside its place an outline meets edges only by chance.
            let beside: Vec<f64> = (0..8)
                .map(|k| (f64::from(k) * std::f64::consts::FRAC_PI_4).sin_cos())
                .map(|(s, c)| share([c * SIDE * 0.1, s * SIDE * 0.1]))
                .collect();
            let line = share([0.0; 2]);
            let chance = (beside.iter().sum::<f64>() / 8.0).min(line);
            let (a, b) = (&r.tiny[x], &tiny[y]);
            let back = |p: P| {
                let q = lie.of(p);
                (q[0] >= 0.0 && q[1] >= 0.0 && q[0] < b.w as f64 && q[1] < b.h as f64)
                    .then(|| q[1] as usize * b.w + q[0] as usize)
            };
            let each =
                (0..a.px.len()).map(|i| back([(i % a.w) as f64 + 0.5, (i / a.w) as f64 + 0.5]));
            let body = r.bodies[x].as_ref().zip(silhouette(b)).map(|(on, other)| {
                let (mut both, mut any) = (0usize, 0usize);
                for (i, j) in each.clone().enumerate() {
                    let (a, b) = (on[i], j.is_some_and(|j| other[j]));
                    both += usize::from(a && b);
                    any += usize::from(a || b);
                }
                both as f64 / any.max(1) as f64
            });
            let laid =
                Pic { w: a.w, h: a.h, px: each.map(|j| j.map_or([0; 4], |j| b.px[j])).collect() };
            let colours = apart(a, &laid).v.iter().map(|v| f64::from(*v)).sum::<f64>()
                / a.px.len() as f64
                / 2.55;
            Found { line, chance, body, colours }
        })
        .collect();
    (lie, found)
}

fn mean(v: impl Iterator<Item = f64>) -> f64 {
    let (s, n) = v.fold((0.0, 0usize), |(s, n), v| (s + v, n + 1));
    s / n.max(1) as f64
}

/// The reference's outline drawn over a version.
fn marked(p: &Pic, tile: &mut Pic, o: &Outline, lie: &Lie) {
    let k = tile.w as f64 / (p.w as f64 * (SIDE / p.w.max(p.h) as f64).min(1.0));
    for (at, _) in o {
        let [x, y] = mul(lie.of(*at), k).map(|v| v as f32);
        canvas::dot(tile, [x, y], (k as f32 * 0.55).max(0.75), YELLOW);
    }
}

fn choose(a: &Args, place: &Place) -> Result<Answer, Problem> {
    let own = a.texts("own");
    if own.is_empty() || own.len() > 5 {
        return Err(a.wrong(
            "own",
            "It takes 1 to 5 versions.",
            "Give each as a picture or a folder of frames.",
        ));
    }
    let colours = a.text("match") == Some("all");
    let want = Want { from: None, to: None, most: MOST, moments: MOST / 2, long: SHOWN };
    let read = |name: &str| Row::read(place, &[name], want);
    let reference = match a.text("reference") {
        None => None,
        Some(name) => {
            let row = read(name)?;
            let tiny: Vec<Pic> = row.frames.iter().map(|f| small(&f.1, SIDE)).collect();
            let bodies: Vec<Option<Vec<bool>>> = tiny.iter().map(silhouette).collect();
            let outlines: Vec<Outline> =
                tiny.iter().zip(&bodies).map(|(p, b)| outline(p, b.as_ref())).collect();
            if outlines.iter().any(|o| o.len() < 12) {
                return Err(a.wrong(
                    "reference",
                    format!("{name} has no clear edges."),
                    "Give a picture that shows the thing clearly.",
                ));
            }
            let moves = Moves::of(&tiny, row.fps.is_some());
            Some(Reference { row, outlines, bodies, tiny, moves })
        }
    };
    let names: Vec<(&str, bool)> =
        own.iter().map(|n| (*n, false)).chain(a.text("ours").map(|n| (n, true))).collect();
    let mut versions = Vec::new();
    for (name, ours) in names {
        let row = read(name)?;
        let frames: Vec<Pic> = row.frames.iter().map(|f| small(&f.1, SIDE)).collect();
        let moves = Moves::of(&frames, row.fps.is_some());
        let sharp = |m: &Moves| -> Vec<usize> { m.jumps.iter().chain(&m.cuts).copied().collect() };
        let n = moves.change.len();
        let jumps: Vec<usize> = sharp(&moves)
            .into_iter()
            .filter(|i| {
                // The reference may jump at the same moment.
                reference.as_ref().is_none_or(|r| {
                    let m = r.moves.change.len();
                    !sharp(&r.moves).iter().any(|j| same(*i, n, m.max(1)).abs_diff(*j) <= 1)
                })
            })
            .collect();
        let (lie, found) = match &reference {
            Some(r) => measured(r, &row),
            None => (Lie { shift: [0.0; 2], scale: 1.0 }, Vec::new()),
        };
        let mut v =
            Version { name: name.into(), ours, row, lie, found, moves, jumps, points: None };
        if let Some(r) = &reference {
            let mut points = mean(v.found.iter().map(|f| f.points(colours)));
            points -= (v.jumps.len() as f64 * 2.0).min(20.0);
            // A loop that no longer closes.
            if r.moves.seam > 0.0
                && r.moves.seam < 1.6
                && v.moves.seam > r.moves.seam.max(0.8) * 2.0
            {
                points -= 5.0;
            }
            v.points = Some(points.max(0.0));
        }
        versions.push(v);
    }

    let mut out = Answer::default();
    let score = |v: &&Version| v.points.unwrap_or(0.0);
    let best = |ours: bool| {
        versions.iter().filter(|v| v.ours == ours).max_by(|a, b| score(a).total_cmp(&score(b)))
    };
    let (mine, theirs) = (best(false), best(true));
    let mut kept = None;
    if reference.is_some() {
        let said = |v: &Version| {
            let n = v.points.unwrap_or(0.0);
            format!(
                "{} has {n:.0} of 100 points",
                if v.ours { "the proposed one" } else { &v.name }
            )
        };
        // The proposed one may be the reference itself: it always matches, so
        // yours only has to be close.
        let itself = a.text("ours").is_some() && a.text("ours") == a.text("reference");
        let (keep, why) = match (mine, theirs) {
            (Some(m), Some(t)) if itself => {
                let close = score(&m) >= 85.0;
                let more = "The proposed one is the reference itself and always matches; a third picture, such as a frame of a film, would judge both";
                (
                    if close { m } else { t },
                    format!(
                        "{}, which is {}. {more}.",
                        said(m),
                        if close { "close" } else { "not close enough" }
                    ),
                )
            }
            (Some(m), Some(t)) if score(&m) + CLOSE >= score(&t) => {
                (m, format!("Yours is at least as good: {}, {}.", said(m), said(t)))
            }
            (Some(m), Some(t)) => (
                t,
                format!("The proposed one is closer to the reference: {}, {}.", said(t), said(m)),
            ),
            (Some(m), None) => {
                let low = if score(&m) < 60.0 {
                    " That is not close; a proposed one from pose_guide, picture_trace or draw_run may be."
                } else {
                    ""
                };
                (m, format!("{}.{low}", said(m)))
            }
            (None, t) => (t.unwrap_or(&versions[0]), String::new()),
        };
        kept = Some(keep.name.clone());
        out.fact("keep", keep.name.clone());
        out.fact("kept_is", if keep.ours { "ours" } else { "own" });
        out.fact("why", why);
    } else {
        out.fact("keep", "Decide by eye: without a reference there is nothing to measure against. A reference can be the source picture, a frame of a film, or a frame of pose_guide.");
    }
    let k = |v: &Version| {
        v.row.size[0].max(v.row.size[1]) as f64 / SIDE.min(v.row.size[0].max(v.row.size[1]) as f64)
    };
    let facts = |v: &Version| {
        let mut f = json!({ "name": v.name });
        if let Some(p) = v.points {
            f["points"] = short(p, 1);
            f["outline_met_percent"] = short(mean(v.found.iter().map(|f| f.line)) * 100.0, 1);
            f["met_by_chance_percent"] = short(mean(v.found.iter().map(|f| f.chance)) * 100.0, 1);
            if v.found.iter().all(|f| f.body.is_some()) {
                f["shape_in_common_percent"] =
                    short(mean(v.found.iter().filter_map(|f| f.body)) * 100.0, 1);
            }
            f["colours_off_percent"] = short(mean(v.found.iter().map(|f| f.colours)), 1);
            if let Some(r) = &reference {
                // Where the middle of the reference has gone, and how large it is.
                let (a, b) = (&r.tiny[0], small(&v.row.frames[0].1, SIDE));
                let fit = (b.w as f64 / a.w as f64).min(b.h as f64 / a.h as f64);
                let at = v.lie.of([a.w as f64 / 2.0, a.h as f64 / 2.0]);
                f["moved_px"] = json!([
                    short((at[0] - b.w as f64 / 2.0) * k(v), 1),
                    short((at[1] - b.h as f64 / 2.0) * k(v), 1)
                ]);
                f["size_times"] = short(v.lie.scale / fit, 3);
            }
        }
        if v.row.frames.len() > 1 {
            f["frames"] = json!(v.row.all);
            let mut worst: Vec<usize> = (0..v.found.len()).collect();
            worst.sort_by(|a, b| {
                v.found[*a].points(colours).total_cmp(&v.found[*b].points(colours))
            });
            let n = v.found.len();
            if n > 0 {
                let named = |i: &usize| {
                    json!([
                        v.row.number(same(*i, n, v.row.frames.len())),
                        short(v.found[*i].points(colours), 0)
                    ])
                };
                f["worst_frames_and_points"] =
                    worst.iter().take(3).map(named).collect::<Vec<Value>>().into();
            }
            f["jumps_at_frames"] =
                json!(v.jumps.iter().map(|i| v.row.number(i + 1)).collect::<Vec<_>>());
            f["last_to_first_times_usual"] = short(v.moves.seam, 2);
        }
        f
    };
    out.fact("versions", versions.iter().map(facts).collect::<Vec<_>>());
    out.fact("note", "Numbers see place, shape and steadiness only; an outline cannot tell a left leg from a right one. Look at sides, hands, faces, objects and style on the sheet; when your eye says otherwise, trust it.");

    let sheet = sheet(reference.as_ref(), &versions, kept.as_deref());
    if let Some(save) = a.text("save") {
        let path = place.write(save, &[".png"], a.flag("replace"))?;
        store(&path, &png(&sheet)?)?;
        out.fact("saved", place.named(&path));
    }
    let said = if reference.is_some() {
        "The versions beside the reference; yellow is the reference's outline laid over each"
    } else {
        "The versions side by side"
    };
    out.show(format!("{said}."), sheet);
    Ok(out)
}

fn sheet(reference: Option<&Reference>, versions: &[Version], kept: Option<&str>) -> Pic {
    let rows = versions
        .iter()
        .map(|v| v.row.frames.len())
        .chain(reference.map(|r| r.tiny.len()))
        .max()
        .unwrap_or(1);
    let all = versions.len() + usize::from(reference.is_some());
    let named = |v: &Version, more: &str| {
        let own = if v.ours { "ours" } else { "own" };
        let mark = if kept == Some(&v.name) { "KEEP  " } else { "" };
        format!("{mark}{own}: {}{more}", v.name)
    };
    let points = |v: &Version, i: Option<usize>| match (v.points, i) {
        (Some(p), None) => format!("  {p:.0} points"),
        (Some(_), Some(i)) => format!("  {:.0} points", v.found[i].points(false)),
        _ => String::new(),
    };
    let shape = &versions[0].row.frames[0].1;
    // Moving rows: one line for each version, frames across. Pictures: one
    // column for each, below it with the outline.
    let (columns, lines) =
        if rows > 1 { (rows.min(6), all) } else { (all, if reference.is_some() { 2 } else { 1 }) };
    let z = ((1480.0 / columns as f64 - 12.0) / shape.w as f64)
        .min((1180.0 / lines as f64 - 36.0) / shape.h as f64)
        .min(1.6);
    let (w, h) = (shape.w as f64 * z, shape.h as f64 * z);
    let tile = |p: &Pic| {
        let z = (w / p.w as f64).min(h / p.h as f64);
        let size = [p.w, p.h].map(|v| ((v as f64 * z).round() as usize).max(1));
        let mut q = resized(p, [0.0, 0.0, p.w as f64, p.h as f64], size[0], size[1]);
        canvas::on_checks(&mut q);
        q
    };
    let mut tiles: Vec<(String, Pic)> = Vec::new();
    if rows > 1 {
        let n = versions.iter().map(|v| v.found.len().max(v.row.frames.len())).max().unwrap_or(1);
        let picks: Vec<usize> = (0..columns)
            .map(|c| if columns == 1 { 0 } else { c * (n - 1) / (columns - 1) })
            .collect();
        if let Some(r) = reference {
            for i in &picks {
                let j = same(*i, n, r.row.frames.len());
                tiles.push((format!("reference {}", r.row.number(j)), tile(&r.row.frames[j].1)));
            }
        }
        for v in versions {
            for (c, i) in picks.iter().enumerate() {
                let j = same(*i, n, v.row.frames.len());
                let p = &v.row.frames[j].1;
                let mut t = tile(p);
                let mut more = format!(" {}", v.row.number(j));
                if let Some(r) = reference {
                    let m = v.found.len();
                    let own = same(*i, n, m);
                    marked(p, &mut t, &r.outlines[same(own, m, r.outlines.len())], &v.lie);
                    more += &points(v, Some(own));
                }
                tiles.push((if c == 0 { named(v, &more) } else { more.trim().to_string() }, t));
            }
        }
    } else {
        if let Some(r) = reference {
            tiles.push(("reference".into(), tile(&r.row.frames[0].1)));
        }
        for v in versions {
            tiles.push((named(v, &points(v, None)), tile(&v.row.frames[0].1)));
        }
        if let Some(r) = reference {
            let own = Lie { shift: [0.0; 2], scale: 1.0 };
            let p = &r.row.frames[0].1;
            let mut t = tile(p);
            for c in &mut t.px {
                *c = [c[0] / 3 + 12, c[1] / 3 + 12, c[2] / 3 + 14, 255];
            }
            marked(p, &mut t, &r.outlines[0], &own);
            tiles.push(("its outline".into(), t));
            for v in versions {
                let p = &v.row.frames[0].1;
                let mut t = tile(p);
                marked(p, &mut t, &r.outlines[0], &v.lie);
                tiles.push(("with the reference's outline".into(), t));
            }
        }
    }
    let mut out = canvas::sheet(&tiles, columns);
    if out.w < 420 {
        let mut wide = canvas::blank(420, out.h, canvas::GROUND);
        wide.lay(&out, [0, 0], 1.0, Blend::Normal);
        out = wide;
    }
    out
}
