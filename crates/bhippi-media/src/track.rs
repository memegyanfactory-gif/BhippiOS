//! `motion_track`: where a thing is in every frame, to a fraction of a pixel.
//! A point as small as the tip of a pen, also while it is hidden; a flat thing
//! by its corners; hundreds of points at once; what a point draws on a surface,
//! such as handwriting; and pictures laid onto what is followed.

mod marks;

use bhippi_draw::Pic;
use bhippi_draw::pic::{BLENDS, Blend, Colour};
use serde_json::{Map, Value, json};

use crate::args::{Args, Kind, Tool, may, must};
use crate::camera::runs;
use crate::canvas::{self, CYAN, GREEN, MUTED, TEXT, View, YELLOW};
use crate::chart::{self, Plot};
use crate::clip::{Frames, small};
use crate::files::{picture, store};
use crate::film::{Card, Film, masks};
use crate::geo::{P, far, mul, sub};
use crate::layer::Sizes;
use crate::motion::shots;
use crate::planes::{Planes, shared};
use crate::point::{Followed, How, Thing, contains, follow};
use crate::tracks::{Gray, Points, points};
use crate::written::{Written, written};
use crate::{Answer, Place, Problem, short};

pub const TOOL: Tool = Tool {
    name: "motion_track",
    family: "film",
    about: "Follows points and flat things through a film to a fraction of a pixel: the tip of a pen, an eye, the corner of a logo, a sign, a sheet of paper; or hundreds of points it finds itself. Say once where a thing is. A part that is hidden is worked out from the part that can be seen. Gives place, angle and size in every frame and how sure each is, shows the least sure ones enlarged, reads what a point draws on a surface, such as handwriting, and lays pictures onto what it follows. Correct any frame with one more line.",
    params: &[
        must("video", Kind::Text, "The film, a folder of frames, or a picture row"),
        must(
            "things",
            Kind::Text,
            "What to follow, one line each. point tip 1: x,y (a name, a frame, the place in the picture's own pixels; decimals count) | point tip 1: x,y by x,y x,y x,y ... (by: the outline of the stiff thing it belongs to, such as the pen without the fingers; the point itself may be hidden) | flat paper 1: x,y x,y x,y x,y (a flat thing by its corners, from its top left one round to the right; corners may lie outside the picture; `by` and an outline when only a part of it can be seen) | key tip 90: x,y (its place on another frame) | hidden tip 40-52 | draw tip on paper (what the tip draws there) | many dots 1: x,y x,y x,y ... (points found by itself inside an outline; without an outline everywhere) | put logo.png on paper (lays a picture onto a flat thing; onto a part of it or onto a point thing with 4 corners after a colon). At the end of a line, only when needed: size=40 (how much round a point it is known by), as=move, turn, size, tilt or flat (how it may change; else found out), real=21x29.7cm (how large the flat thing is, to get lengths), count=300 (for many), blend=multiply, opacity=0.8, behind=MASKS (for put: a folder of masks, white where something is in front)",
        ),
        may("from", Kind::Whole, "First frame, counted from 1"),
        may("to", Kind::Whole, "Last frame"),
        may(
            "show",
            Kind::Numbers,
            "Frames to show enlarged, up to 12; else the least sure ones and some between",
        ),
        may("save", Kind::Text, "Write the numbers of every frame to this .json or .csv file"),
        may(
            "out",
            Kind::Text,
            "Write a film (.mp4 or .mov, with the film's sound) or a folder of PNG frames: with the pictures laid in when there are `put` lines, else with the marks, what was drawn, and the numbers",
        ),
        may(
            "marks",
            Kind::Flag,
            "Draw the marks and numbers into it too when pictures are laid in",
        ),
        may("replace", Kind::Flag, "A file that is there may be written over"),
    ],
    run,
};

/// One thing as the agent said it.
#[derive(Debug, Clone, PartialEq)]
struct Said {
    name: String,
    flat: bool,
    frame: usize,
    /// The point, or the corners of a flat thing.
    places: Vec<P>,
    by: Vec<P>,
    size: Option<f64>,
    how: Option<How>,
    real: Option<[f64; 2]>,
    /// What lengths are counted in, when `real` says so.
    unit: String,
    keys: Vec<(usize, P)>,
    hidden: Vec<[usize; 2]>,
}

/// Points that are to be found by themselves.
#[derive(Debug, Clone, PartialEq)]
struct Dots {
    name: String,
    frame: usize,
    area: Vec<P>,
    count: usize,
}

/// A picture to be laid onto a followed thing.
#[derive(Debug, Clone, PartialEq)]
struct Put {
    file: String,
    on: usize,
    corners: [P; 4],
    blend: Blend,
    solid: f32,
    behind: Option<String>,
}

#[derive(Debug, Default)]
struct Asked {
    things: Vec<Said>,
    /// Which point draws on which flat thing.
    draws: Vec<[usize; 2]>,
    many: Vec<Dots>,
    puts: Vec<Put>,
}

/// Points found by themselves, as they went.
struct Many {
    name: String,
    points: Points,
}

fn wrong(line: &str, why: &str) -> Problem {
    let line: String = line.chars().take(70).collect();
    Problem::new(
        "bad_command",
        format!("`{line}`: {why}"),
        "Write lines such as `point tip 1: 412.5,280` or `flat paper 1: 80,60 900,75 880,640 70,610`.",
    )
}

const HOWS: [(&str, How); 5] = [
    ("move", How::Move),
    ("turn", How::Turn),
    ("size", How::Size),
    ("tilt", How::Tilt),
    ("flat", How::Flat),
];

fn read(text: &str) -> Result<Asked, Problem> {
    let mut out: Vec<Said> = Vec::new();
    let mut asked = Asked::default();
    let lines =
        text.lines().filter(|l| !l.trim_start().starts_with('#')).flat_map(|l| l.split([';', '|']));
    for line in lines.map(str::trim).filter(|l| !l.is_empty()) {
        let (head, rest) =
            line.split_once(": ").or_else(|| line.split_once(':')).unwrap_or((line, ""));
        let head: Vec<&str> = head.split_whitespace().collect();
        let word = head.first().copied().unwrap_or("").to_lowercase();
        let name = *head.get(1).ok_or_else(|| wrong(line, "the name is missing."))?;
        let find = |out: &[Said], name: &str| {
            out.iter()
                .position(|s| s.name == name)
                .ok_or_else(|| wrong(line, &format!("nothing named {name} is followed yet.")))
        };
        if word == "draw" || word == "draws" {
            let [_, name, on, surface] = head[..] else {
                return Err(wrong(line, "write `draw tip on paper`."));
            };
            let (a, b) = (find(&out, name)?, find(&out, surface)?);
            if on != "on" || out[a].flat || !out[b].flat {
                return Err(wrong(line, "a point draws on a flat thing: `draw tip on paper`."));
            }
            asked.draws.push([a, b]);
            continue;
        }
        if word == "put" {
            asked.puts.push(put(line, &head, rest, &out, find)?);
            continue;
        }
        if word == "hidden" {
            let i = find(&out, name)?;
            for part in head[2..]
                .iter()
                .flat_map(|p| p.split(','))
                .chain(rest.split([',', ' ']))
                .filter(|p| !p.is_empty())
            {
                let (a, b) = part.split_once('-').unwrap_or((part, part));
                let of = |v: &str| v.trim().parse::<usize>().ok().filter(|v| *v > 0);
                let (Some(a), Some(b)) = (of(a), of(b)) else {
                    return Err(wrong(line, "write frames as 40-52."));
                };
                out[i].hidden.push([a.min(b), a.max(b)]);
            }
            continue;
        }
        if !["point", "flat", "key", "many"].contains(&word.as_str()) {
            return Err(wrong(
                line,
                "this word is not known. Words: point, flat, key, hidden, draw, many, put.",
            ));
        }
        // Options may stand before the colon too: `many dots count=200`.
        let (early, head): (Vec<&str>, Vec<&str>) = head.into_iter().partition(|w| w.contains('='));
        let frame: usize = head
            .get(2)
            .unwrap_or(&"1")
            .parse()
            .ok()
            .filter(|f| *f > 0)
            .ok_or_else(|| wrong(line, "the frame must be a number from 1 on."))?;
        let mut said = Said {
            name: name.into(),
            flat: word == "flat",
            frame,
            places: Vec::new(),
            by: Vec::new(),
            size: None,
            how: None,
            real: None,
            unit: "units".into(),
            keys: Vec::new(),
            hidden: Vec::new(),
        };
        let mut count = 300;
        let (mut at, mut by) = (Vec::new(), Vec::new());
        let mut second = false;
        for part in early
            .into_iter()
            .chain(rest.split([',', ' ', '\t', '[', ']', '(', ')']))
            .filter(|p| !p.is_empty())
        {
            if part == "by" {
                second = true;
            } else if let Some((k, v)) = part.split_once('=') {
                match k {
                    "size" => {
                        said.size =
                            Some(v.parse().ok().filter(|v| (6.0..=2000.0).contains(v)).ok_or_else(
                                || wrong(line, "size is a number of pixels, 6 or more."),
                            )?)
                    }
                    "as" => {
                        said.how =
                            Some(HOWS.iter().find(|h| h.0 == v).map(|h| h.1).ok_or_else(|| {
                                wrong(line, "as is one of move, turn, size, tilt, flat.")
                            })?)
                    }
                    "real" => {
                        let end = v.trim_end_matches(char::is_alphabetic);
                        if end.len() < v.len() {
                            said.unit = v[end.len()..].into();
                        }
                        let n: Vec<f64> = end
                            .split('x')
                            .filter_map(|v| v.parse().ok())
                            .filter(|v| *v > 0.0)
                            .collect();
                        let [w, h] = n[..] else {
                            return Err(wrong(
                                line,
                                "write real=21x29.7cm: along the first side, then along the second.",
                            ));
                        };
                        said.real = Some([w, h]);
                    }
                    "count" => {
                        count = v
                            .parse()
                            .ok()
                            .filter(|v| (10..=2000).contains(v))
                            .ok_or_else(|| wrong(line, "count is a number from 10 to 2000."))?
                    }
                    _ => {
                        return Err(wrong(
                            line,
                            "only size=, as=, real= and count= can be set here.",
                        ));
                    }
                }
            } else {
                let v = part
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| wrong(line, "places must be numbers: x,y."))?;
                if second { by.push(v) } else { at.push(v) }
            }
        }
        if at.len() % 2 == 1 || by.len() % 2 == 1 {
            return Err(wrong(line, "every place needs an x and a y."));
        }
        let pairs = |v: Vec<f64>| v.chunks(2).map(|c| [c[0], c[1]]).collect::<Vec<P>>();
        (said.places, said.by) = (pairs(at), pairs(by));
        if word == "many" {
            if (1..3).contains(&said.places.len()) {
                return Err(wrong(
                    line,
                    "an outline needs at least 3 places; without one, points are found everywhere.",
                ));
            }
            asked.many.push(Dots { name: said.name, frame, area: said.places, count });
            continue;
        }
        if word == "key" {
            let i = find(&out, name)?;
            let [p] = said.places[..] else { return Err(wrong(line, "a key is one place: x,y.")) };
            out[i].keys.push((frame, p));
            continue;
        }
        let enough = if said.flat {
            said.places.len() >= 3
        } else {
            said.places.len() == 1 && !(1..3).contains(&said.by.len())
        };
        if !enough {
            return Err(wrong(
                line,
                if said.flat {
                    "a flat thing needs its corners, at least 3."
                } else {
                    "a point is one place x,y; an outline after `by` needs at least 3."
                },
            ));
        }
        if out.iter().any(|s| s.name == said.name) {
            return Err(wrong(
                line,
                "this name is used already. For its place on another frame write `key`.",
            ));
        }
        out.push(said);
    }
    if out.is_empty() && asked.many.is_empty() {
        return Err(Problem::new(
            "bad_value",
            "There is nothing to follow.",
            "Give things, such as `point tip 1: 412.5,280`, or `many dots` for points it finds itself.",
        ));
    }
    asked.things = out;
    Ok(asked)
}

/// Reads `put FILE on NAME: x,y x,y x,y x,y blend= opacity= behind=`.
fn put(
    line: &str,
    head: &[&str],
    rest: &str,
    things: &[Said],
    find: impl Fn(&[Said], &str) -> Result<usize, Problem>,
) -> Result<Put, Problem> {
    let [_, file, "on", name, more @ ..] = head else {
        return Err(wrong(line, "write `put logo.png on paper`."));
    };
    let on = find(things, name)?;
    let (mut at, mut blend, mut solid, mut behind) = (Vec::new(), Blend::Normal, 1.0, None);
    for part in more.iter().copied().chain(rest.split([',', ' ', '\t'])).filter(|p| !p.is_empty()) {
        match part.split_once('=') {
            Some(("blend", b)) if BLENDS.contains(&b) => blend = Blend::named(b),
            Some(("opacity", o)) => {
                solid = o
                    .parse()
                    .ok()
                    .filter(|o| (0.0..=1.0).contains(o))
                    .ok_or_else(|| wrong(line, "opacity goes from 0 to 1."))?
            }
            Some(("behind", b)) => behind = Some(b.to_string()),
            Some(_) => {
                return Err(wrong(
                    line,
                    "only blend=normal, multiply, screen or add, opacity= and behind= can be set here.",
                ));
            }
            None => at.push(
                part.parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| wrong(line, "places must be numbers: x,y."))?,
            ),
        }
    }
    let corners: Vec<P> = if at.is_empty() && things[on].flat {
        things[on].places.clone()
    } else {
        at.chunks(2).filter(|c| c.len() == 2).map(|c| [c[0], c[1]]).collect()
    };
    let corners: [P; 4] = corners.try_into().map_err(|_| wrong(line, "a picture needs its 4 corners, from its top left one round to the right, on the frame the thing was first given on: `put logo.png on tip: x,y x,y x,y x,y`."))?;
    Ok(Put { file: file.to_string(), on, corners, blend, solid, behind })
}

/// How much round a point it is known by, when nobody says: enough to hold on
/// to in both directions.
fn round_it(is: &Planes, at: P) -> f64 {
    let hold = |half: i32| {
        let (mut xx, mut yy, mut xy) = (0f64, 0f64, 0f64);
        let px = |x: i32, y: i32| {
            let c = |v: i32, n: usize| v.clamp(0, n as i32 - 1) as usize;
            is.px(c(y, is.h) * is.w + c(x, is.w)).iter().sum::<f32>() / 3.0
        };
        let (x0, y0) = (at[0].round() as i32, at[1].round() as i32);
        for y in y0 - half..=y0 + half {
            for x in x0 - half..=x0 + half {
                let (a, b) = (
                    f64::from(px(x + 1, y) - px(x - 1, y)),
                    f64::from(px(x, y + 1) - px(x, y - 1)),
                );
                (xx, yy, xy) = (xx + a * a, yy + b * b, xy + a * b);
            }
        }
        (xx + yy) / 2.0 - ((xx - yy).powi(2) / 4.0 + xy * xy).sqrt()
    };
    let scale = is.w.max(is.h) as f64 / 1280.0;
    let first = (16.0 * scale).clamp(12.0, 40.0);
    let sizes = [1.0, 1.4, 2.0, 2.8].map(|k| k * first);
    sizes.into_iter().find(|h| hold(*h as i32) > 60_000.0).unwrap_or(sizes[2])
}

fn square(at: P, half: f64) -> Vec<P> {
    [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]]
        .iter()
        .map(|s| [at[0] + s[0] * half, at[1] + s[1] * half])
        .collect()
}

/// Everything that is known of a thing.
struct Known {
    said: Said,
    way: Followed,
}

impl Known {
    /// Its place, and its corners when it is flat.
    fn places(&self, i: usize) -> Vec<P> {
        if self.said.flat {
            self.said.places.iter().filter_map(|p| self.way.other(*p, i)).collect()
        } else {
            self.way.at(i).into_iter().collect()
        }
    }

    /// Turned and grown since its first frame, in degrees and times.
    fn turn(&self, i: usize) -> Option<(f64, f64)> {
        let base =
            self.way.steps.get(self.said.frame.checked_sub(self.way.first_frame)?)?.as_ref()?.pose;
        let now = self.way.steps.get(i)?.as_ref()?.pose;
        let ends = |p: &crate::point::Pose| {
            let (o, x, y) = (p.put([0.0, 0.0]), p.put([0.5, 0.0]), p.put([0.0, 0.5]));
            (sub(x, o), sub(y, o))
        };
        let ((ax, ay), (bx, by)) = (ends(&base), ends(&now));
        let cross = |a: P, b: P| a[0] * b[1] - a[1] * b[0];
        let (c, s) = (
            ax[0] * bx[0] + ax[1] * bx[1] + ay[0] * by[0] + ay[1] * by[1],
            cross(ax, bx) + cross(ay, by),
        );
        let size = (cross(bx, by) / cross(ax, ay)).abs().sqrt();
        Some((s.atan2(c).to_degrees(), size))
    }

    /// The far end of the stiff thing a point belongs to.
    fn far_end(&self, i: usize) -> Option<P> {
        if self.said.flat || self.said.by.len() < 3 {
            return None;
        }
        let tip = self.said.places[0];
        // Along its middle: from the point through the middle of the outline,
        // as far as the outline goes.
        let by = &self.said.by;
        let mid =
            mul(by.iter().fold([0.0; 2], |a, p| [a[0] + p[0], a[1] + p[1]]), 1.0 / by.len() as f64);
        let way = crate::geo::unit(sub(mid, tip));
        let long = by.iter().map(|p| crate::geo::dot(sub(*p, tip), way)).fold(0.0, f64::max);
        self.way.other([tip[0] + way[0] * long, tip[1] + way[1] * long], i)
    }

    /// How steeply the thing stands over its point: 0 to the right, 90 up.
    fn angle(&self, i: usize) -> Option<f64> {
        let d = sub(self.far_end(i)?, self.way.at(i)?);
        Some((-d[1]).atan2(d[0]).to_degrees())
    }

    /// How fast it goes in each frame, evened over three: on the surface it
    /// draws on when there is one, else in pixels; per second when known.
    fn speed(&self, ink: Option<&Written>, fps: Option<f64>) -> Vec<Option<f64>> {
        let at = |i: usize| ink.map_or_else(|| self.way.at(i), |w| w.place(i));
        let n = self.way.steps.len();
        (0..n)
            .map(|i| {
                let (a, b) = (i.saturating_sub(1), (i + 1).min(n - 1));
                (b > a).then(|| Some(far(at(a)?, at(b)?) / (b - a) as f64 * fps.unwrap_or(1.0)))?
            })
            .collect()
    }
}

fn run(args: &Args, place: &Place) -> Result<Answer, Problem> {
    let video = args.text("video").unwrap_or_default();
    let Asked { things: said, draws, many, puts } = read(args.text("things").unwrap_or_default())?;
    let whole = |n: &str| args.number(n).map(|v| v.max(1.0) as usize);
    let named = || {
        said.iter()
            .flat_map(|s| s.keys.iter().map(|k| k.0).chain([s.frame]))
            .chain(many.iter().map(|m| m.frame))
    };
    let (first_said, last_said) = (named().min().unwrap_or(1), named().max().unwrap_or(1));
    let from = whole("from").unwrap_or(1).min(first_said);
    let frames = Frames::open(place, &[video], Some(from), whole("to").map(|t| t.max(last_said)))?;
    if last_said >= frames.first + frames.count {
        return Err(Problem::new(
            "bad_value",
            format!(
                "There is no frame {last_said}: the last one is {}.",
                frames.first + frames.count - 1
            ),
            "Frames count from 1.",
        ));
    }
    let get = |i: usize| frames.get(i).ok().map(|p| Sizes::of(Planes::of(&p)));
    let shades = |i: usize| frames.get(i).ok().map(|p| Gray::of(&p));
    // Large flat things are told from what moves in front of them by many
    // points all over the picture.
    let ground = said
        .iter()
        .any(|s| s.flat)
        .then(|| points(frames.count, &shades, 400, &|_| false, &|_, _| true));
    let mut known: Vec<Known> = Vec::new();
    for s in said {
        let at = |f: usize| f - frames.first;
        let base = Planes::of(&frames.get(at(s.frame))?);
        let point = if s.flat {
            mul(
                s.places.iter().fold([0.0; 2], |a, p| [a[0] + p[0], a[1] + p[1]]),
                1.0 / s.places.len() as f64,
            )
        } else {
            s.places[0]
        };
        let size = s.size.unwrap_or_else(|| 2.0 * round_it(&base, point));
        let outline = if s.by.len() > 2 {
            s.by.clone()
        } else if s.flat {
            s.places.clone()
        } else {
            square(point, size / 2.0)
        };
        let how = s.how.unwrap_or(if s.flat { How::Flat } else { How::Size });
        if in_the_picture(&outline, frames.size) < 24.0 {
            let what = if s.by.is_empty() { "It" } else { "What is outlined after `by`" };
            let [w, h] = frames.size;
            return Err(Problem::new(
                "not_found",
                format!(
                    "{}: {} lies outside the picture on frame {}.",
                    s.name,
                    what.to_lowercase(),
                    s.frame
                ),
                format!(
                    "The pictures are {w}x{h}; places are in their pixels, from the top left corner."
                ),
            ));
        }
        let thing = Thing {
            how,
            from: at(s.frame),
            point,
            outline,
            open: s.how.is_none(),
            keys: s.keys.iter().map(|k| (at(k.0), k.1)).collect(),
            hidden: s
                .hidden
                .iter()
                .filter(|h| h[1] >= frames.first)
                .map(|h| [h[0].max(frames.first) - frames.first, h[1] - frames.first])
                .collect(),
        };
        let mut way = follow(frames.count, &get, &thing, ground.as_ref().filter(|_| s.flat))
            .ok_or_else(|| {
                Problem::new(
                    "not_found",
                    format!("{} cannot be followed from frame {}.", s.name, s.frame),
                    "Give a place inside the picture, with something to hold on to round it.",
                )
            })?;
        way.first_frame = frames.first;
        known.push(Known { said: s, way });
    }
    let many =
        many.into_iter().map(|m| found(m, &frames, &shades)).collect::<Result<Vec<_>, _>>()?;
    let mut out = Answer::default();
    let number = |i: usize| frames.first + i;
    let seconds = |i: usize| frames.fps.map(|f| (number(i) - 1) as f64 / f);
    out.fact("frames", json!({ "from": frames.first, "to": number(frames.count - 1), "size": frames.size, "each_second": frames.fps.map(|f| short(f, 3)) }));
    let ink: Vec<Option<Written>> = draws
        .iter()
        .map(|[p, on]| {
            written(
                &frames,
                &known[*p].way,
                &known[*on].way,
                &known[*on].said.places,
                known[*on].said.real,
            )
        })
        .collect();
    if !known.is_empty() {
        out.fact(
            "things",
            known
                .iter()
                .map(|k| (k.said.name.clone(), told(k, &frames, ground.as_ref())))
                .collect::<Map<_, _>>(),
        );
    }
    if !many.is_empty() {
        out.fact(
            "many",
            many.iter().map(|m| (m.name.clone(), dots(&m.points))).collect::<Map<_, _>>(),
        );
    }
    for (d, w) in draws.iter().zip(&ink) {
        let Some(w) = w else { continue };
        let name = &known[d[0]].said.name;
        out.fact(
            &format!("drawn_by_{name}"),
            w.told(frames.fps, frames.first, &marks::one_unit(&known, &draws, d[0])),
        );
        out.show(w.caption(name, &known[d[1]].said.name), w.picture());
    }
    // The frames worth looking at.
    let shown: Vec<usize> = args
        .numbers("show")
        .iter()
        .filter_map(|n| (*n as usize).checked_sub(frames.first).filter(|i| *i < frames.count))
        .take(12)
        .collect();
    for k in &known {
        let list = if shown.is_empty() { doubtful(k, frames.count) } else { shown.clone() };
        let pic = checks(k, &frames, &list, &number)?;
        out.show(
            format!("{}: the cross marks where it is; yellow frames are guesses", k.said.name),
            pic,
        );
    }
    if !known.is_empty() {
        out.show(
            "The way each took, over its first frame, dark to light in time; and how fast it went",
            ways(&known, &frames, &ink, &draws)?,
        );
    }
    let marks = marks::Marks::new(&known, &many, &ink, &draws, frames.fps, frames.size);
    let some = |n: usize| -> Vec<usize> {
        if shown.is_empty() {
            (0..n.min(frames.count))
                .map(|k| k * (frames.count - 1) / (n.min(frames.count) - 1).max(1))
                .collect()
        } else {
            shown.iter().copied().take(6).collect()
        }
    };
    if known.is_empty() {
        let drawn = |i: usize| {
            frames.get(i).map(|p| {
                let mut p = small(&p, FEW);
                marks.on(&mut p, i);
                p
            })
        };
        out.show(
            "The points and the way each took over the last frames",
            few(&some(4), &frames, &drawn)?,
        );
    }
    let laid = puts
        .iter()
        .map(|p| {
            Ok(Laid {
                on: &known[p.on],
                card: Card::new(picture(&place.read(&p.file)?)?),
                put: p,
                front: p.behind.as_ref().map(|b| masks(place, b, &frames)).transpose()?,
            })
        })
        .collect::<Result<Vec<_>, Problem>>()?;
    let finished = |i: usize| -> Result<Pic, Problem> {
        let mut p = frames.get(i)?;
        for l in &laid {
            l.lay(&mut p, i)?;
        }
        if laid.is_empty() || args.flag("marks") {
            marks.on(&mut p, i);
        }
        Ok(p)
    };
    if !laid.is_empty() {
        out.show("The pictures laid in: look whether they stay on their place, and whether anything should be in front of them", few(&some(4), &frames, &finished)?);
    }
    if let Some(name) = args.text("save") {
        let path = place.write(name, &[".json", ".csv"], args.flag("replace"))?;
        let touches = |thing: usize, i: usize| {
            draws
                .iter()
                .zip(&ink)
                .find(|(d, _)| d[0] == thing)
                .and_then(|(_, w)| w.as_ref()?.down.get(i).copied().flatten())
        };
        let text = if name.to_lowercase().ends_with(".csv") {
            table(&known, &many, frames.count, &number, &seconds, &touches)
        } else {
            saved(video, &known, &many, &frames, &number, &seconds, &touches, &draws, &ink)
        };
        store(&path, text.as_bytes())?;
        out.fact("saved", place.named(&path));
    }
    if let Some(name) = args.text("out") {
        let mut film = Film::begin(place, name, args.flag("replace"), &frames, video)?;
        for from in (0..frames.count).step_by(6) {
            for p in shared(6.min(frames.count - from), |k| finished(from + k)) {
                film.add(&p?)?;
            }
        }
        out.fact("film", film.done()?);
    }
    out.fact("tip", "Look at the enlarged frames. Where the cross is off, add `key NAME FRAME: x,y`; where the thing cannot be seen, `hidden NAME 40-52`. A point that is small, blurred or hidden is held better with `by` and the outline of the stiff thing it belongs to (never the fingers that hold it).");
    Ok(out)
}

/// A picture on its way onto a followed thing.
struct Laid<'a> {
    on: &'a Known,
    card: Card,
    put: &'a Put,
    front: Option<Frames>,
}

impl Laid<'_> {
    fn lay(&self, p: &mut Pic, i: usize) -> Result<(), Problem> {
        let c: Vec<P> = self.put.corners.iter().filter_map(|c| self.on.way.other(*c, i)).collect();
        let Ok(c) = <[P; 4]>::try_from(c) else { return Ok(()) };
        let front =
            self.front.as_ref().map(|f| f.get(if f.count == 1 { 0 } else { i })).transpose()?;
        self.card.lay_behind(p, c, self.put.blend, self.put.solid, front.as_ref());
        Ok(())
    }
}

/// The long side of a picture that stands beside others.
const FEW: f64 = 490.0;

/// Some frames beside each other, as something draws them.
fn few(
    list: &[usize],
    frames: &Frames,
    drawn: &(dyn Fn(usize) -> Result<Pic, Problem> + Sync),
) -> Result<Pic, Problem> {
    let done = shared(list.len(), |k| drawn(list[k]).map(|p| small(&p, FEW)));
    let tiles = list
        .iter()
        .zip(done)
        .map(|(i, p)| Ok(((frames.first + i).to_string(), p?)))
        .collect::<Result<Vec<_>, Problem>>()?;
    Ok(canvas::sheet(&tiles, if frames.size[1] > frames.size[0] { 4 } else { 2 }))
}

/// Follows points it finds itself, from one frame on, shot by shot.
fn found(
    m: Dots,
    frames: &Frames,
    shades: &(dyn Fn(usize) -> Option<Gray> + Sync),
) -> Result<Many, Problem> {
    let first = m.frame - frames.first;
    let cuts: Vec<usize> = shots(frames)?.iter().map(|c| c - frames.first).collect();
    // As dense inside the outline as so many over the whole picture.
    let whole = (frames.size[0] * frames.size[1]) as f64;
    let part = if m.area.is_empty() {
        1.0
    } else {
        (crate::geo::surface(&m.area).abs() / whole).clamp(0.0005, 1.0)
    };
    let on = |i: usize, p: P| {
        if m.area.is_empty() { i >= first } else { i == first && contains(&m.area, p) }
    };
    let points = points(
        frames.count,
        shades,
        ((m.count as f64 / part) as usize).min(40_000),
        &|i| cuts.contains(&i),
        &on,
    );
    if points.tracks.iter().all(|t| t.at.len() < 2) {
        return Err(Problem::new(
            "not_found",
            format!("{}: nothing there can be followed.", m.name),
            "Points need something drawn or structured. Take a larger outline or another frame.",
        ));
    }
    Ok(Many { name: m.name, points })
}

/// Many points in numbers.
fn dots(p: &Points) -> Value {
    let mut long: Vec<usize> = p.tracks.iter().map(|t| t.seen().count()).collect();
    long.sort_unstable();
    let mut off: Vec<f64> = p.tracks.iter().flat_map(|t| t.seen().skip(1).map(|s| s.2)).collect();
    off.sort_by(f64::total_cmp);
    let mut each = vec![0usize; p.count];
    p.tracks.iter().for_each(|t| t.seen().for_each(|s| each[s.0] += 1));
    let mut sorted: Vec<usize> = each.iter().copied().filter(|n| *n > 0).collect();
    sorted.sort_unstable();
    json!({
        "points": p.tracks.len(),
        "in_a_frame": { "usual": sorted.get(sorted.len() / 2), "least": sorted.first() },
        "seen_through_all_frames": long.iter().filter(|n| **n == p.count).count(),
        "usual_life_frames": long.get(long.len() / 2),
        "lost_and_found_again": p.tracks.iter().filter(|t| t.at.iter().any(|a| !a[0].is_finite())).count(),
        "may_be_off_px": { "usual": off.get(off.len() / 2).map(|v| short(*v, 3)), "worst_of_twenty": off.get(off.len() * 19 / 20).map(|v| short(*v, 3)) },
    })
}

/// A thing in numbers.
fn told(k: &Known, frames: &Frames, ground: Option<&Points>) -> Value {
    let steps = &k.way.steps;
    let sure: Vec<usize> = (0..steps.len()).filter(|i| steps[*i].is_some_and(|s| s.sure)).collect();
    let mut off: Vec<f64> = sure
        .iter()
        .filter_map(|i| steps[*i].map(|s| s.off))
        .filter(|v| *v > 0.0 && *v < 1e6)
        .collect();
    off.sort_by(f64::total_cmp);
    let part = |t: f64| {
        off.get(((off.len().max(1) - 1) as f64 * t).round() as usize)
            .map_or(Value::Null, |v| short(*v, 3))
    };
    let guessed: Vec<usize> =
        (0..steps.len()).filter(|i| steps[*i].is_none_or(|s| !s.sure)).collect();
    let mut out = Map::new();
    out.insert("found_in".into(), json!(format!("{} of {} frames", sure.len(), steps.len())));
    if !guessed.is_empty() {
        out.insert("guessed".into(), json!(runs(&guessed, frames.first)));
    }
    out.insert("may_be_off_px".into(), json!({ "usual": part(0.5), "worst": part(1.0) }));
    let how = match k.way.how {
        How::Move => "moves only",
        How::Turn => "moves and turns, keeps its size",
        How::Size => "moves, turns and changes its size",
        How::Tilt => "moves, turns, leans",
        How::Flat => "lies in the room like a flat thing",
    };
    out.insert("it".into(), how.into());
    if k.way.shutter.0 > 0.05 {
        out.insert("shutter_open".into(), json!(format!("for {:.0} % of the time between two frames; the places are those at the middle of it", 100.0 * k.way.shutter.0)));
    }
    let mut alike: Vec<f64> = sure.iter().filter_map(|i| steps[*i].map(|s| s.alike)).collect();
    alike.sort_by(f64::total_cmp);
    if let (Some(least), Some(usual)) = (alike.first(), alike.get(alike.len() / 2)) {
        out.insert(
            "looks_as_said_percent".into(),
            json!({ "usual": (100.0 * usual).round(), "least": (100.0 * least).round() }),
        );
    }
    let mut careful: Vec<String> = Vec::new();
    if let Some(other) = ground
        .filter(|_| k.said.flat)
        .and_then(|g| elsewhere(k, g, k.said.frame - frames.first))
        .filter(|v| *v > 0.2)
    {
        careful.push(format!("{:.0} % of the points in its outline on frame {} go another way: something else lies in it. If the wrong one was followed, give after `by` the outline of the part that can be seen", 100.0 * other, k.said.frame));
    }
    if let Some((away, alike)) = k.way.twin {
        careful.push(format!("on frame {} a place {away:.0} px away looks {:.0} % the same as what is outlined: it can be taken for it. Outline more of the thing after `by`, with what is only there once", k.said.frame, 100.0 * alike));
    }
    if !careful.is_empty() {
        out.insert("careful".into(), json!(careful.join(". ")));
    }
    if !k.way.missed.is_empty() {
        let v: Vec<Value> = k
            .way
            .missed
            .iter()
            .map(|(f, d)| json!({ "frame": frames.first + f, "px": short(*d, 2) }))
            .collect();
        out.insert("keys_were_missed_by".into(), json!(v));
    }
    let leaps = leaps(&k.way);
    if !leaps.is_empty() {
        let v: Vec<Value> = leaps.iter().map(|[a, b]| json!({ "from": a + frames.first, "to": b + frames.first, "px": k.way.at(*a).zip(k.way.at(*b)).map(|(a, b)| short(far(a, b), 0)) })).collect();
        out.insert("leaps_look_at_them".into(), json!(v));
    }
    let path: Vec<P> = (0..steps.len()).filter_map(|i| k.way.at(i)).collect();
    let far_ones: f64 = path.windows(2).map(|w| far(w[0], w[1])).sum();
    out.insert("way_px".into(), short(far_ones, 1));
    // Some places, evenly taken; all of them are in the saved file.
    let every = steps.len().div_ceil(12).max(1);
    let some: Vec<Value> = (0..steps.len())
        .step_by(every)
        .filter_map(|i| {
            let p: Vec<Value> = k.places(i).iter().map(|p| json!([short(p[0], 2), short(p[1], 2)])).collect();
            let (turn, size) = k.turn(i)?;
            let p = if k.said.flat { json!(p) } else { p.into_iter().next()? };
            let mut one = json!({ "frame": frames.first + i, "at": p, "turned": short(turn, 2), "size": short(size, 4) });
            if let (Some(a), Some(o)) = (k.angle(i), one.as_object_mut()) {
                o.insert("angle".into(), short(a, 1));
            }
            Some(one)
        })
        .collect();
    out.insert("places".into(), json!(some));
    Value::Object(out)
}

/// How many square pixels of an outline lie in the picture.
fn in_the_picture(outline: &[P], [w, h]: [usize; 2]) -> f64 {
    const MANY: usize = 40;
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in outline {
        (0..2).for_each(|k| (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k])));
    }
    let (lo, hi) =
        (lo.map(|v| v.max(-0.5)), [hi[0].min(w as f64 - 0.5), hi[1].min(h as f64 - 0.5)]);
    let side = [0, 1].map(|k| (hi[k] - lo[k]).max(0.0) / MANY as f64);
    let at = |i: usize, k: usize| lo[k] + (i as f64 + 0.5) * side[k];
    let many =
        (0..MANY * MANY).filter(|i| contains(outline, [at(i % MANY, 0), at(i / MANY, 1)])).count();
    many as f64 * side[0] * side[1]
}

/// Which part of what lies in a thing's outline does not go with it.
fn elsewhere(k: &Known, all: &Points, first: usize) -> Option<f64> {
    let outline = if k.said.by.len() > 2 { &k.said.by } else { &k.said.places };
    let near = (all.size[0].max(all.size[1]) as f64 / 320.0).max(2.0);
    let (mut with, mut other) = (0usize, 0usize);
    for t in &all.tracks {
        let Some(at) = t.on(first).filter(|p| contains(outline, *p)) else { continue };
        let mut off: Vec<f64> = (first + 1..=t.last().min(first + 40))
            .filter_map(|i| Some(far(t.on(i)?, k.way.other(at, i)?)))
            .collect();
        if off.len() < 4 {
            continue;
        }
        off.sort_by(f64::total_cmp);
        if off[off.len() * 3 / 4] > near { other += 1 } else { with += 1 }
    }
    (with + other > 7).then(|| other as f64 / (with + other) as f64)
}

/// Where it goes much further from one sure frame to the next than it usually
/// does: it may have been mixed up with something that looks the same.
fn leaps(way: &Followed) -> Vec<[usize; 2]> {
    let sure: Vec<usize> =
        (0..way.steps.len()).filter(|i| way.steps[*i].is_some_and(|s| s.sure)).collect();
    let step = |a: usize, b: usize| {
        way.at(a).zip(way.at(b)).map_or(0.0, |(p, q)| far(p, q) / (b - a) as f64)
    };
    let mut all: Vec<f64> = sure.windows(2).map(|w| step(w[0], w[1])).collect();
    if all.len() < 5 {
        return Vec::new();
    }
    let every = all.clone();
    all.sort_by(f64::total_cmp);
    let most = 3.0 * all[all.len() * 9 / 10] + 12.0;
    sure.windows(2)
        .zip(every)
        .filter(|(_, v)| *v > most)
        .map(|(w, _)| [w[0], w[1]])
        .take(6)
        .collect()
}

/// The frames worth looking at: where it is least sure, and some between.
fn doubtful(k: &Known, count: usize) -> Vec<usize> {
    const MANY: usize = 12;
    let steps = &k.way.steps;
    let doubt = |i: usize| {
        steps[i].map_or(9.0, |s| {
            if s.sure { (1.0 - s.alike) + 0.5 * (1.0 - s.seen) } else { 3.0 - s.alike }
        })
    };
    let mut order: Vec<usize> = (0..count).collect();
    order.sort_by(|a, b| doubt(*b).total_cmp(&doubt(*a)));
    let mut out: Vec<usize> = Vec::new();
    let near = count / 30;
    for i in order {
        if out.len() >= MANY / 2 {
            break;
        }
        if out.iter().all(|o| o.abs_diff(i) > near) {
            out.push(i);
        }
    }
    for n in 0..MANY {
        let i = n * (count - 1) / (MANY - 1).max(1);
        if out.len() < MANY && out.iter().all(|o| o.abs_diff(i) > near / 2) {
            out.push(i);
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// A cross with an open middle, so that the place itself stays free to see.
fn cross(p: &mut Pic, at: [f32; 2], c: Colour) {
    for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
        let end = |r: f32| [at[0] + dx * r, at[1] + dy * r];
        canvas::line(p, &[end(7.0), end(24.0)], false, 3.4, [0, 0, 0, 150]);
        canvas::line(p, &[end(7.0), end(24.0)], false, 1.6, c);
    }
    canvas::dot(p, at, 2.6, [0, 0, 0, 170]);
    canvas::dot(p, at, 1.7, c);
}

/// Frames enlarged round the thing, with a cross or its corners drawn on.
fn checks(
    k: &Known,
    frames: &Frames,
    list: &[usize],
    number: &dyn Fn(usize) -> usize,
) -> Result<Pic, Problem> {
    let columns = list.len().clamp(1, 4);
    let wide = 232usize;
    let mut tiles = Vec::new();
    for i in list {
        let p = frames.get(*i)?;
        let places = k.places(*i);
        let sure = k.way.steps[*i].is_some_and(|s| s.sure);
        let c = if sure { CYAN } else { YELLOW };
        let area = if k.said.flat {
            let [w, h] = frames.size.map(|v| v as f64);
            [0.0, 0.0, w, h]
        } else {
            let half = (k.said.size.unwrap_or(40.0) * 0.6).clamp(18.0, 90.0);
            let m = places.first().copied().unwrap_or([0.0; 2]);
            [(m[0] - half).round(), (m[1] - half).round(), 2.0 * half, 2.0 * half]
        };
        let view = View { area, scale: wide as f64 / area[2] };
        let mut shown = view.of(&p);
        // The middle of a pixel lies half a pixel from its corner.
        let on: Vec<[f32; 2]> = places.iter().map(|p| view.put([p[0] + 0.5, p[1] + 0.5])).collect();
        if k.said.flat {
            canvas::line(&mut shown, &on, true, 1.6, c);
        } else if let Some(at) = on.first() {
            cross(&mut shown, *at, c);
        }
        let s = k.way.steps[*i];
        let name = match s {
            Some(s) if s.sure => format!("{}  {:.0} % alike", number(*i), s.alike * 100.0),
            _ => format!("{}  a guess", number(*i)),
        };
        tiles.push((name, shown));
    }
    Ok(canvas::sheet(&tiles, columns))
}

/// The way of each thing over a frame, and its speed below.
fn ways(
    known: &[Known],
    frames: &Frames,
    ink: &[Option<Written>],
    draws: &[[usize; 2]],
) -> Result<Pic, Problem> {
    let first = known.iter().map(|k| k.said.frame).min().unwrap_or(frames.first) - frames.first;
    let base = frames.get(first)?;
    let view = View::new(frames.size, None, Some(900.0));
    let mut shown = view.of(&base);
    canvas::bar(&mut shown, 0, 0, i32::MAX / 4, i32::MAX / 4, [16, 17, 20, 110]);
    for k in known {
        let n = k.way.steps.len();
        let line: Vec<(usize, [f32; 2])> = (0..n)
            .filter_map(|i| {
                Some((i, view.put(k.places(i).first().map(|p| [p[0] + 0.5, p[1] + 0.5])?)))
            })
            .collect();
        for w in line.windows(2) {
            let sure = k.way.steps[w[1].0].is_some_and(|s| s.sure);
            let t = w[1].0 as f32 / n.max(2) as f32;
            canvas::line(
                &mut shown,
                &[w[0].1, w[1].1],
                false,
                2.0,
                if sure { chart::ramp(0.35 + 0.65 * t) } else { YELLOW },
            );
        }
        if let Some((_, at)) = line.first() {
            canvas::label(&mut shown, [at[0] + 8.0, at[1] - 10.0], &k.said.name, TEXT);
        }
    }
    let shown = canvas::with_rulers(&shown, &view, None);
    let tall = 150;
    let mut out = canvas::blank(shown.w, shown.h + tall, canvas::GROUND);
    out.lay(&shown, [0, 0], 1.0, Blend::Normal);
    let speed = |k: &Known| -> Vec<[f64; 2]> {
        let at = |i: usize| k.places(i).first().copied();
        (1..k.way.steps.len())
            .filter_map(|i| Some([(frames.first + i) as f64, far(at(i)?, at(i - 1)?)]))
            .collect()
    };
    let lines: Vec<(usize, Vec<[f64; 2]>)> =
        known.iter().enumerate().map(|(i, k)| (i, speed(k))).take(3).collect();
    let most = lines.iter().flat_map(|l| l.1.iter().map(|p| p[1])).fold(1.0, f64::max);
    let plot = Plot {
        at: [
            canvas::LEFT as i32,
            shown.h as i32 + chart::ABOVE + 4,
            shown.w as i32 - canvas::LEFT as i32 - 12,
            tall as i32 - chart::ABOVE - chart::UNDER - 8,
        ],
        x: [frames.first as f64, (frames.first + frames.count.max(2) - 1) as f64],
        y: [0.0, most * 1.05],
        kind: Default::default(),
    };
    plot.frame(&mut out, "Pixels from one frame to the next", true);
    // Where a point touches what it draws on.
    for (d, w) in draws.iter().zip(ink) {
        let Some(w) = w else { continue };
        let mut from = None;
        for i in 0..=w.down.len() {
            let on = w.down.get(i).copied().flatten() == Some(true);
            match (on, from) {
                (true, None) => from = Some(i),
                (false, Some(a)) => {
                    let (x0, x1) = (
                        plot.put((frames.first + a) as f64, 0.0)[0],
                        plot.put((frames.first + i - 1) as f64, 0.0)[0],
                    );
                    canvas::bar(
                        &mut out,
                        x0 as i32,
                        plot.at[1] + plot.at[3] - 3,
                        (x1 - x0).max(1.0) as i32,
                        3,
                        GREEN,
                    );
                    from = None;
                }
                _ => {}
            }
        }
        let words = format!("green: {} touches {}", known[d[0]].said.name, known[d[1]].said.name);
        canvas::text(
            &mut out,
            [plot.at[0] as f32 + 330.0, plot.at[1] as f32 - 9.0],
            12.5,
            &words,
            MUTED,
        );
    }
    for (i, line) in &lines {
        plot.line(&mut out, line, 1.6, [chart::BLUE, chart::ORANGE, chart::AQUA][*i]);
    }
    if known.len() > 1 {
        let mut x = plot.at[0] as f32 + 590.0;
        for (i, _) in &lines {
            let name = &known[*i].said.name;
            canvas::dot(
                &mut out,
                [x, plot.at[1] as f32 - 13.0],
                4.0,
                [chart::BLUE, chart::ORANGE, chart::AQUA][*i],
            );
            canvas::text(&mut out, [x + 9.0, plot.at[1] as f32 - 9.0], 12.5, name, MUTED);
            x += 24.0 + bhippi_draw::shape::text_width(name, 12.5);
        }
    }
    Ok(out)
}

type Touches<'a> = &'a dyn Fn(usize, usize) -> Option<bool>;

fn table(
    known: &[Known],
    many: &[Many],
    count: usize,
    number: &dyn Fn(usize) -> usize,
    seconds: &dyn Fn(usize) -> Option<f64>,
    touches: Touches,
) -> String {
    let mut out =
        String::from("thing,frame,seconds,x,y,turned,size,sure,may_be_off,touches,corners,angle\n");
    for (n, k) in known.iter().enumerate() {
        for i in 0..count {
            let Some(s) = k.way.steps[i] else { continue };
            let Some(p) = k.way.at(i) else { continue };
            let (turn, size) = k.turn(i).unwrap_or((0.0, 1.0));
            let time = seconds(i).map_or(String::new(), |t| format!("{t:.4}"));
            let down = touches(n, i).map_or("", |d| if d { "1" } else { "0" });
            let corners: Vec<String> = if k.said.flat {
                k.places(i).iter().map(|p| format!("{:.3} {:.3}", p[0], p[1])).collect()
            } else {
                Vec::new()
            };
            let off = if s.sure { format!("{:.3}", s.off) } else { String::new() };
            let angle = k.angle(i).map_or(String::new(), |a| format!("{a:.2}"));
            out += &format!(
                "{},{},{time},{:.3},{:.3},{turn:.3},{size:.5},{},{off},{down},{},{angle}\n",
                k.said.name,
                number(i),
                p[0],
                p[1],
                u8::from(s.sure),
                corners.join(" ")
            );
        }
    }
    for m in many {
        for (n, t) in m.points.tracks.iter().enumerate() {
            for (i, p, off) in t.seen() {
                let time = seconds(i).map_or(String::new(), |t| format!("{t:.4}"));
                out += &format!(
                    "{}#{},{},{time},{:.3},{:.3},,,1,{off:.3},,,\n",
                    m.name,
                    n + 1,
                    number(i),
                    p[0],
                    p[1]
                );
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn saved(
    video: &str,
    known: &[Known],
    many: &[Many],
    frames: &Frames,
    number: &dyn Fn(usize) -> usize,
    seconds: &dyn Fn(usize) -> Option<f64>,
    touches: Touches,
    draws: &[[usize; 2]],
    ink: &[Option<Written>],
) -> String {
    let mut things = Map::new();
    for (n, k) in known.iter().enumerate() {
        let rows: Vec<Value> = (0..frames.count)
            .filter_map(|i| {
                let (s, p) = (k.way.steps[i]?, k.way.at(i)?);
                let (turn, size) = k.turn(i).unwrap_or((0.0, 1.0));
                let mut row = json!({ "frame": number(i), "x": short(p[0], 3), "y": short(p[1], 3), "turned": short(turn, 3), "size": short(size, 5), "sure": s.sure });
                let o = row.as_object_mut()?;
                if let Some(t) = seconds(i) {
                    o.insert("seconds".into(), short(t, 4));
                }
                if s.sure {
                    o.insert("may_be_off".into(), short(s.off, 3));
                }
                if let Some(d) = touches(n, i) {
                    o.insert("touches".into(), json!(d));
                }
                if let Some(a) = k.angle(i) {
                    o.insert("angle".into(), short(a, 2));
                }
                if k.said.flat {
                    o.insert("corners".into(), json!(k.places(i).iter().map(|p| json!([short(p[0], 3), short(p[1], 3)])).collect::<Vec<_>>()));
                }
                Some(row)
            })
            .collect();
        things.insert(k.said.name.clone(), json!(rows));
    }
    let mut all = json!({
        "film": video, "each_second": frames.fps, "size": frames.size,
        "about": "x and y are in the picture's own pixels; the middle of the top left pixel is 0,0. turned: degrees since its first frame, to the right as seen. size: times as large as then. angle: how the stiff thing stands over its point, 0 to the right, 90 up.",
        "things": things,
    });
    if let Some(o) = all.as_object_mut() {
        for m in many {
            let ways: Vec<Value> = m.points.tracks.iter().map(|t| json!({ "from": number(t.from), "at": t.at.iter().map(|p| if p[0].is_finite() { json!([short(p[0], 3), short(p[1], 3)]) } else { Value::Null }).collect::<Vec<_>>() })).collect();
            o.insert(m.name.clone(), json!({ "about": "each point from the frame `from` on, one place for each frame; null where it was not seen", "points": ways }));
        }
        for (d, w) in draws.iter().zip(ink) {
            if let Some(w) = w {
                o.insert(format!("drawn_by_{}", known[d[0]].said.name), w.saved(frames.first));
            }
        }
    }
    serde_json::to_string(&all).unwrap_or_default()
}
