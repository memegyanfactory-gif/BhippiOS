//! `camera_track`: how the camera moved. Many points are found and followed by
//! themselves; from them the camera's path, turn and lens are worked out in 3D,
//! so that things can be pinned into the scene, or the picture is steadied.

mod saved;
mod shown;
mod steady;

use bhippi_draw::pic::{BLENDS, Blend};
use serde_json::{Map, Value, json};

use crate::args::{Args, Kind, Tool, may, must};
use crate::clip::Frames;
use crate::files::{picture, store};
use crate::film::{Card, Film, masks};
use crate::geo::P;
use crate::motion::shots;
use crate::planes::{Planes, shared};
use crate::point::contains;
use crate::space::{
    Eye, Lens, M, Scene, V, Way, cross, dot, less, long, over, plus, solved, times, turn, unit,
};
use crate::tracks::{Gray, Points, points};
use crate::{Answer, Place, Problem, short};

pub const TOOL: Tool = Tool {
    name: "camera_track",
    family: "film",
    about: "Works out how the camera moved from the film alone, in 3D: its path, its turn and its lens in every frame, and where hundreds of points of the scene are. With that, pictures, signs or 3D things can be pinned into the scene so that they stick. Shows a test grid and boxes laid into the film, the path from above, and by how many pixels the points miss. Writes the camera for Blender, Nuke and other 3D programs. Or steadies a shaky film (steady).",
    params: &[
        must(
            "video",
            Kind::Text,
            "The film, a folder of frames, or a picture row; one shot without a cut",
        ),
        may("from", Kind::Whole, "First frame, counted from 1"),
        may("to", Kind::Whole, "Last frame"),
        may(
            "scene",
            Kind::Text,
            "What you know or want in the scene, one line each, places in the picture's own pixels on the frame named. ground 1: x,y x,y x,y ... (an area that lies on the floor; else the floor is guessed) | real 1: x,y x,y = 2.0 (two places on the floor and how far apart they really are; gives the scale) | pin lamp 1: x,y (a place whose way through the film you want) | put sign.png 1: x,y x,y x,y x,y (lays a picture into the scene by its corners, from its top left one round to the right; blend=multiply, opacity=0.8 and behind=MASKS when wanted: a folder of masks, white where something stands in front of it)",
        ),
        may(
            "leave_out",
            Kind::Texts,
            "What moves by itself or lies over the film, when it disturbs: outlines as \"x,y x,y x,y ...\", or a folder of masks (white: leave out). Smaller moving things are told apart anyway",
        ),
        may(
            "lens_mm",
            Kind::Number,
            "The lens if you know it, as on a 36 mm wide film; else it is found",
        ),
        may("zooms", Kind::Flag, "The lens changes during the shot"),
        may(
            "steady",
            Kind::Word(&["still", "smooth"]),
            "Steady the film instead: still (as on a tripod) or smooth (the camera's own way stays, the shaking goes)",
        ),
        may(
            "seconds",
            Kind::Number,
            "With steady=smooth: over how long it is evened, 0.1 to 5; without it 0.7",
        ),
        may(
            "out",
            Kind::Text,
            "Write the result: a .mp4 or .mov file with the film's sound, or a folder for PNG frames. Without `put` lines it shows the test grid and boxes",
        ),
        may(
            "save",
            Kind::Text,
            "Write the camera of every frame to a file: .json, .csv, .chan (Nuke), .py (Blender script) or .gltf (3D programs)",
        ),
        may("show", Kind::Numbers, "Frames to show, up to 6"),
        may("replace", Kind::Flag, "Files that are there may be written over"),
    ],
    run,
};

/// Frames that are gone through at once.
const MOST: usize = 1500;

/// A picture to be laid into the scene.
struct Put {
    file: String,
    frame: usize,
    corners: [P; 4],
    blend: Blend,
    solid: f32,
    behind: Option<String>,
}

#[derive(Default)]
struct Said {
    ground: Option<(usize, Vec<P>)>,
    real: Option<(usize, [P; 2], f64)>,
    pins: Vec<(String, usize, P)>,
    puts: Vec<Put>,
}

fn wrong(line: &str, why: &str) -> Problem {
    let line: String = line.chars().take(70).collect();
    Problem::new(
        "bad_command",
        format!("`{line}`: {why}"),
        "Write lines such as `ground 1: 100,600 900,600 1200,700 20,700` or `pin lamp 1: 412,280`.",
    )
}

fn read(text: &str) -> Result<Said, Problem> {
    let mut out = Said::default();
    let lines =
        text.lines().filter(|l| !l.trim_start().starts_with('#')).flat_map(|l| l.split([';', '|']));
    for line in lines.map(str::trim).filter(|l| !l.is_empty()) {
        let (head, rest) = line
            .split_once(": ")
            .or_else(|| line.split_once(':'))
            .ok_or_else(|| wrong(line, "a colon is missing after the frame."))?;
        let head: Vec<&str> = head.split_whitespace().collect();
        let named = matches!(head.first(), Some(&("pin" | "put")));
        let number = head.get(1 + usize::from(named)).unwrap_or(&"1");
        let frame: usize = number
            .parse()
            .ok()
            .filter(|f| *f > 0)
            .ok_or_else(|| wrong(line, "the frame must be a number from 1 on."))?;
        let (rest, equal) = rest.split_once(" = ").map_or((rest, None), |(a, b)| (a, Some(b)));
        let (mut v, mut blend, mut solid, mut behind) = (Vec::new(), Blend::Normal, 1.0, None);
        for part in rest.split([',', ' ', '\t']).filter(|p| !p.is_empty()) {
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
                None => v.push(
                    part.parse::<f64>()
                        .ok()
                        .filter(|v| v.is_finite())
                        .ok_or_else(|| wrong(line, "places must be numbers: x,y."))?,
                ),
            }
        }
        if v.len() % 2 == 1 {
            return Err(wrong(line, "every place needs an x and a y."));
        }
        let at: Vec<P> = v.chunks(2).map(|c| [c[0], c[1]]).collect();
        match (head[0], &at[..]) {
            ("ground", [_, _, _, ..]) => out.ground = Some((frame, at)),
            ("ground", _) => return Err(wrong(line, "an area needs at least 3 places.")),
            ("real", [a, b]) => {
                let long = equal
                    .and_then(|e| e.trim().parse::<f64>().ok())
                    .filter(|e| *e > 0.0)
                    .ok_or_else(|| wrong(line, "write how far apart they are: `= 2.0`."))?;
                out.real = Some((frame, [*a, *b], long));
            }
            ("pin", [a]) => out.pins.push((head.get(1).unwrap_or(&"pin").to_string(), frame, *a)),
            ("put", [a, b, c, d]) => out.puts.push(Put {
                file: head.get(1).unwrap_or(&"").to_string(),
                frame,
                corners: [*a, *b, *c, *d],
                blend,
                solid,
                behind,
            }),
            ("put", _) => return Err(wrong(line, "a picture needs its 4 corners.")),
            ("real" | "pin", _) => return Err(wrong(line, "`real` takes two places, `pin` one.")),
            _ => return Err(wrong(line, "this word is not known. Words: ground, real, pin, put.")),
        }
    }
    Ok(out)
}

/// Places where no points are looked for.
enum Out {
    Outline(Vec<P>),
    Masks(Frames),
}

fn left_out(a: &Args, place: &Place, frames: &Frames) -> Result<Vec<Out>, Problem> {
    a.texts("leave_out")
        .into_iter()
        .map(|t| {
            let v: Option<Vec<f64>> = t.split([',', ' ', ';']).filter(|p| !p.is_empty()).map(|p| p.parse().ok()).collect();
            match v {
                Some(v) if v.len() >= 6 && v.len() % 2 == 0 => Ok(Out::Outline(v.chunks(2).map(|c| [c[0], c[1]]).collect())),
                Some(_) => Err(a.wrong("leave_out", format!("`{t}` is no outline."), "Give at least 3 places: \"x,y x,y x,y\".")),
                None => {
                    let all = Frames::open(place, &[t], None, None)?;
                    if all.size != frames.size || (all.count > 1 && all.count < frames.count) {
                        return Err(a.wrong("leave_out", format!("{t} does not fit the film: {} pictures of {} by {}.", all.count, all.size[0], all.size[1]), "One mask for each frame, or a single one for all, as large as the film."));
                    }
                    Ok(Out::Masks(all))
                }
            }
        })
        .collect()
}

/// The way of the film: its frames, the points followed, and where the shot ends.
struct Shot<'a> {
    video: &'a str,
    frames: Frames,
    points: Points,
    next: Option<usize>,
}

fn run(a: &Args, place: &Place) -> Result<Answer, Problem> {
    let video = a.text("video").unwrap_or_default();
    let said = read(a.text("scene").unwrap_or_default())?;
    let whole = |n: &str| a.number(n).map(|v| v.max(1.0) as usize);
    let mut frames = Frames::open(place, &[video], whole("from"), whole("to"))?;
    if frames.count < 3 || frames.count > MOST {
        let m = format!("There are {} frames.", frames.count);
        return Err(Problem::new(
            "bad_value",
            m,
            format!("Give from and to: 3 to {MOST} frames of one shot."),
        ));
    }
    // Only one shot at a time: the first.
    let cut = shots(&frames)?.get(1).map(|c| c - frames.first).filter(|c| *c >= 3);
    let next = cut.map(|c| frames.first + c);
    if let Some(c) = cut {
        frames.count = c;
    }
    let out = left_out(a, place, &frames)?;
    let masks: Vec<Vec<Vec<bool>>> = out
        .iter()
        .filter_map(|o| match o {
            Out::Masks(m) => Some(shared(m.count, |i| {
                m.get(i)
                    .map(|p| p.px.iter().map(|c| c[3] > 127 && c[0] > 127).collect())
                    .unwrap_or_default()
            })),
            Out::Outline(_) => None,
        })
        .collect();
    let [w, h] = frames.size;
    let free = |i: usize, p: P| {
        let k = p[1].round().clamp(0.0, (h - 1) as f64) as usize * w
            + p[0].round().clamp(0.0, (w - 1) as f64) as usize;
        out.iter().all(|o| !matches!(o, Out::Outline(o) if contains(o, p)))
            && masks.iter().all(|m| {
                !m.get(i).or(m.first()).is_some_and(|m| m.get(k).copied().unwrap_or(false))
            })
    };
    let shades = |i: usize| frames.get(i).ok().map(|p| Gray::of(&p));
    let mut points = points(frames.count, &shades, 420, &|_| false, &free);
    if !masks.is_empty() {
        // Under a mask a point is not seen.
        for t in &mut points.tracks {
            for k in 0..t.at.len() {
                if t.at[k][0].is_finite() && !free(t.from + k, t.at[k]) {
                    t.at[k] = [f64::NAN; 2];
                }
            }
            while t.at.last().is_some_and(|p| !p[0].is_finite()) {
                t.at.pop();
                t.off.pop();
            }
        }
        points.tracks.retain(|t| t.seen().count() > 1);
    }
    let shot = Shot { video, frames, points, next };
    if a.has("steady") {
        return steady::run(a, place, &shot);
    }
    let lens = a
        .number("lens_mm")
        .map(|_| a.within("lens_mm", 4.0, 2000.0, 35.0))
        .transpose()?
        .map(|mm| mm / 36.0 * w as f64);
    let scene = solved(&shot.points, lens, a.flag("zooms")).ok_or_else(|| {
        let n = shot.points.tracks.iter().filter(|t| t.seen().count() > 8).count();
        Problem::new(
            "not_found",
            format!("The camera could not be worked out: only {n} points could be followed for more than 8 frames."),
            "It needs a scene with something drawn or structured in it that stands still. Try a shorter part, or leave out what moves (leave_out).",
        )
    })?;
    told(a, place, &shot, &scene, &said)
}

/// The scene in axes that people use: x right, y up, the floor at 0.
pub(crate) struct World {
    axes: M,
    from: V,
    scale: f64,
    /// The floor: its upward side and its height, in the solver's own axes.
    pub floor: Option<(V, f64)>,
    pub given: bool,
    pub on_floor: usize,
    pub real: bool,
}

impl World {
    pub fn out(&self, x: V) -> V {
        times(turn(&self.axes, less(x, self.from)), self.scale)
    }

    pub fn back(&self, x: V) -> V {
        plus(turn(&over(&self.axes), times(x, 1.0 / self.scale)), self.from)
    }

    /// Where the camera stands and how it is turned: its right, its up and
    /// its back as columns.
    pub fn eye(&self, e: &Eye) -> (V, M) {
        let to = |v: V| turn(&self.axes, v);
        (self.out(e.place()), over(&[to(e.r[0]), times(to(e.r[1]), -1.0), times(to(e.r[2]), -1.0)]))
    }
}

/// Pan, tilt and roll in degrees, applied roll first (Nuke's ZXY).
pub(crate) fn angles(m: &M) -> [f64; 3] {
    let tilt = (-m[1][2]).clamp(-1.0, 1.0).asin();
    [m[0][2].atan2(m[2][2]), tilt, m[1][0].atan2(m[1][1])].map(f64::to_degrees)
}

/// The flat ground most of some points lie on: its normal, its height, and
/// which points.
fn flat(
    at: &[V],
    near: &[f64],
    fits: &dyn Fn(V) -> bool,
    limit: f64,
) -> Option<(V, f64, Vec<usize>)> {
    if at.len() < 3 {
        return None;
    }
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut chance = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let on = |n: V, d: f64| -> Vec<usize> {
        (0..at.len()).filter(|i| (dot(n, at[*i]) - d).abs() < limit * near[*i]).collect()
    };
    let mut best: Option<(V, f64, Vec<usize>)> = None;
    for _ in 0..600 {
        let [a, b, c] = [chance(at.len()), chance(at.len()), chance(at.len())].map(|i| at[i]);
        let n = cross(less(b, a), less(c, a));
        if long(n) < 1e-12 {
            continue;
        }
        let n = unit(n);
        if !fits(n) && !fits(times(n, -1.0)) {
            continue;
        }
        let some = on(n, dot(n, a));
        if best.as_ref().is_none_or(|b| some.len() > b.2.len()) {
            best = Some((n, dot(n, a), some));
        }
    }
    let (mut n, mut d, mut some) = best?;
    for _ in 0..4 {
        // Closest to all of them: the direction in which they spread least.
        let mid =
            times(some.iter().fold([0.0; 3], |s, i| plus(s, at[*i])), 1.0 / some.len() as f64);
        let mut m = [[0f64; 3]; 3];
        for i in &some {
            let v = times(less(at[*i], mid), 1.0 / near[*i]);
            (0..3).for_each(|r| (0..3).for_each(|c| m[r][c] += v[r] * v[c]));
        }
        let most = (m[0][0] + m[1][1] + m[2][2]).max(1e-12);
        // Turned round step by step, the largest direction first.
        for _ in 0..200 {
            let v = turn(&m, n);
            n = unit(less(times(n, most), v));
        }
        d = dot(n, mid);
        let now = on(n, d);
        if now.len() < 3 {
            break;
        }
        some = now;
    }
    if !fits(n) {
        (n, d) = (times(n, -1.0), -d);
    }
    Some((n, d, some))
}

impl World {
    fn of(shot: &Shot, scene: &Scene, said: &Said) -> Result<Self, Problem> {
        let known: Vec<&Eye> = scene.eyes.iter().flatten().collect();
        let up = unit(known.iter().fold([0.0; 3], |s, e| less(s, e.r[1])));
        let middle = |mut v: Vec<f64>| {
            let k = v.len() / 2;
            if v.is_empty() { 1.0 } else { *v.select_nth_unstable_by(k, f64::total_cmp).1 }
        };
        let mean = times(
            known.iter().fold([0.0; 3], |s, e| plus(s, e.place())),
            1.0 / known.len().max(1) as f64,
        );
        let near: Vec<f64> = scene.spots.iter().map(|s| long(less(s.at, mean)).max(1e-9)).collect();
        let at: Vec<V> = scene.spots.iter().map(|s| s.at).collect();
        let below = |n: V, d: f64| known.iter().all(|e| dot(n, e.place()) > d);
        let mut floor = None;
        let mut on_floor = 0;
        if scene.way == Way::Moving {
            if let Some((frame, area)) = &said.ground {
                let i = shot.at(*frame, "ground")?;
                let own: Vec<usize> = (0..at.len())
                    .filter(|k| {
                        shot.points.tracks[scene.spots[*k].track]
                            .on(i)
                            .is_some_and(|p| contains(area, p))
                    })
                    .collect();
                let found = flat(
                    &own.iter().map(|k| at[*k]).collect::<Vec<_>>(),
                    &own.iter().map(|k| near[*k]).collect::<Vec<_>>(),
                    &|n| dot(n, up) > 0.0,
                    0.012,
                );
                let Some((n, d, some)) = found else {
                    return Err(Problem::new(
                        "not_found",
                        format!(
                            "Only {} followed points lie in the ground area on frame {frame}; it needs 3.",
                            own.len()
                        ),
                        "Make the area larger, or give it on another frame.",
                    ));
                };
                (floor, on_floor) = (Some((n, d)), some.len());
            } else if let Some((n, d, some)) = flat(&at, &near, &|n| dot(n, up) > 0.8, 0.008)
                && some.len() * 7 > at.len()
                && below(n, d)
            {
                (floor, on_floor) = (Some((n, d)), some.len());
            }
        }
        let up = floor.map_or(up, |f| f.0);
        let first = known.first().map_or([0.0; 3], |e| e.place());
        let ahead = known.first().map_or([0.0, 0.0, 1.0], |e| e.r[2]);
        let mut back = less(times(up, dot(ahead, up)), ahead);
        if long(back) < 0.05 {
            // It looks straight down: its own up is what lies ahead.
            back = known.first().map_or([0.0, 0.0, 1.0], |e| e.r[1]);
            back = less(back, times(up, dot(back, up)));
        }
        let back = unit(back);
        let axes = [cross(up, back), up, back];
        let from = floor.map_or(first, |(n, d)| less(first, times(n, dot(n, first) - d)));
        let mut out = Self {
            axes,
            from,
            scale: 1.0,
            floor,
            given: said.ground.is_some(),
            on_floor,
            real: false,
        };
        out.scale = if scene.way == Way::Moving { 10.0 / middle(near) } else { 1.0 };
        if let Some((frame, [a, b], real)) = &said.real {
            let i = shot.at(*frame, "real")?;
            if scene.way != Way::Moving {
                return Err(Problem::new(
                    "bad_value",
                    "The camera does not move through the scene, so distances cannot be known.",
                    "Leave `real` out.",
                ));
            }
            let (a, b) = (out.pinned(shot, scene, i, *a), out.pinned(shot, scene, i, *b));
            let (Some(a), Some(b)) = (a, b) else {
                return Err(Problem::new(
                    "not_found",
                    "The two places of `real` cannot be found in the scene.",
                    "Give places near followed points on the ground.",
                ));
            };
            (out.scale, out.real) = (real / long(less(a, b)).max(1e-12), true);
        }
        Ok(out)
    }

    /// Where in the scene a place of the picture lies: on the floor or the flat
    /// part on which lies what is followed round it, unless how it looks in
    /// other frames says that it stands nearer or farther away.
    fn pinned(&self, shot: &Shot, scene: &Scene, frame: usize, p: P) -> Option<V> {
        let (eye, lens) = (scene.eyes.get(frame)?.as_ref()?, scene.lens.get(frame)?);
        let mid = shot.middle();
        let way = turn(&over(&eye.r), lens.way([p[0] - mid[0], p[1] - mid[1]]));
        let from = eye.place();
        if scene.way != Way::Moving {
            return Some(plus(from, times(unit(way), 10.0)));
        }
        // The nearest followed points. Those seen on this frame first: behind
        // a thing lie others, at the same place of the picture.
        let near = |seen: bool| -> Vec<(f64, V)> {
            let own = scene
                .spots
                .iter()
                .filter(|s| !seen || shot.points.tracks[s.track].on(frame).is_some());
            let mut v: Vec<(f64, V)> = own
                .filter_map(|s| Some((crate::geo::far(shot.seen(scene, frame, s.at)?, p), s.at)))
                .collect();
            v.sort_by(|a, b| a.0.total_cmp(&b.0));
            v.truncate(8);
            let nearest = v.first().map_or(0.0, |n| n.0);
            v.retain(|n| n.0 < 2.5 * nearest + 40.0);
            v
        };
        let some = Some(near(true)).filter(|v| v.len() >= 3).unwrap_or_else(|| near(false));
        let deep = |x: V| dot(eye.r[2], less(x, from));
        let on = |n: V, d: f64, limit: f64| {
            some.iter().filter(|x| (dot(n, x.1) - d).abs() < limit * deep(x.1)).count()
        };
        let cut = |n: V, d: f64| {
            Some((d - dot(n, from)) / dot(n, way)).filter(|k| *k > 0.0 && k.is_finite())
        };
        let floor = self
            .floor
            .filter(|(n, d)| 2 * on(*n, *d, 0.02) >= some.len())
            .and_then(|(n, d)| Some((cut(n, d)?, n)));
        // A flat part that is not seen nearly from its side.
        let level = || -> Option<(f64, V)> {
            let at: Vec<V> = some.iter().map(|x| x.1).collect();
            let near: Vec<f64> = at.iter().map(|x| deep(*x).max(1e-9)).collect();
            let (n, d, own) = flat(&at, &near, &|_| true, 0.006)
                .filter(|f| f.2.len() >= 4 && 3 * f.2.len() >= 2 * at.len())?;
            let k = cut(n, d)?;
            let (lo, hi) =
                own.iter().fold((f64::MAX, 0f64), |s, i| (s.0.min(near[*i]), s.1.max(near[*i])));
            (dot(n, unit(way)).abs() > 0.15 && k > 0.8 * lo && k < 1.25 * hi).then_some((k, n))
        };
        let usual = || -> Option<(f64, V)> {
            let (sum, all) = some.iter().fold((0.0, 0.0), |(s, a), (far, x)| {
                let w = 1.0 / (far * far + 9.0);
                (s + w / deep(*x).max(1e-9), a + w)
            });
            (sum > 0.0).then_some((all / sum, eye.r[2]))
        };
        let (start, side) = floor.or_else(level).or_else(usual)?;
        let k = looked_up(shot, scene, frame, p, start, side, floor.is_some()).unwrap_or(start);
        Some(plus(from, times(way, k)))
    }
}

/// How deep a place of a frame lies, by its look in other frames: only at its
/// true distance lies the same round it there. `start` is what the points
/// round it say, `side` how the thing there is turned; with `firm` it takes
/// much to leave that. None when the look says nothing.
fn looked_up(
    shot: &Shot,
    scene: &Scene,
    frame: usize,
    p: P,
    start: f64,
    side: V,
    firm: bool,
) -> Option<f64> {
    /// Frames it is compared with.
    const FRAMES: usize = 10;
    let mid = shot.middle();
    let [w, h] = shot.frames.size.map(|v| v as f64);
    let (eye, lens) = (scene.eyes.get(frame)?.as_ref()?, scene.lens.get(frame)?);
    let from = eye.place();
    let way = |q: P| turn(&over(&eye.r), lens.way([q[0] - mid[0], q[1] - mid[1]]));
    let own = way(p);
    let step = (w.max(h) / 1000.0).max(1.0);
    let inside = |q: P| q[0] >= 0.0 && q[1] >= 0.0 && q[0] <= w - 1.0 && q[1] <= h - 1.0;
    let round: Vec<P> = (-6..=6i32)
        .flat_map(|y| {
            (-6..=6i32).map(move |x| [p[0] + f64::from(x) * step, p[1] + f64::from(y) * step])
        })
        .filter(|q| inside(*q))
        .collect();
    // How far a change of its distance moves it in each frame; those in which
    // that can be seen, near and far ones alike.
    let gone = |i: usize| -> Option<f64> {
        let [a, b] = [0.8, 1.25].map(|k| shot.seen(scene, i, plus(from, times(own, start * k))));
        let (a, b) = (a?, b?);
        (inside(a) || inside(b)).then(|| crate::geo::far(a, b))
    };
    let mut all: Vec<(usize, f64)> = (0..shot.frames.count)
        .filter(|i| *i != frame)
        .filter_map(|i| Some((i, gone(i)?)))
        .filter(|g| g.1 > 1.5)
        .collect();
    all.sort_by_key(|g| g.0.abs_diff(frame));
    let few: Vec<(usize, f64)> = (0..FRAMES.min(all.len()))
        .map(|k| all[k * (all.len() - 1) / (FRAMES.min(all.len()) - 1).max(1)])
        .collect();
    if few.len() < 3 {
        return None;
    }
    let read = |i: usize| shot.frames.get(i).ok().map(|p| Planes::of(&p));
    let first = read(frame)?;
    let others: Vec<(usize, Planes)> =
        shared(few.len(), |k| Some((few[k].0, read(few[k].0)?))).into_iter().flatten().collect();
    let look: Vec<[f32; 3]> = round.iter().map(|q| first.at(q[0] as f32, q[1] as f32)).collect();
    // Without its mean, so that a change of light does not count.
    let bare = |v: &[[f32; 3]]| -> (Vec<[f32; 3]>, f32) {
        let mean: [f32; 3] =
            std::array::from_fn(|c| v.iter().map(|p| p[c]).sum::<f32>() / v.len() as f32);
        let v: Vec<[f32; 3]> = v.iter().map(|p| std::array::from_fn(|c| p[c] - mean[c])).collect();
        let size = v.iter().flatten().map(|x| x * x).sum::<f32>();
        (v, size)
    };
    let (look, size) = bare(&look);
    if size < 27.0 * look.len() as f32 {
        // Nothing to be seen there.
        return None;
    }
    let sides: Vec<Vec<V>> = [side, eye.r[2]]
        .iter()
        .map(|n| {
            round
                .iter()
                .map(|q| {
                    let v = way(*q);
                    times(v, dot(*n, own) / dot(*n, v))
                })
                .collect()
        })
        .collect();
    let alike = |k: f64| -> f64 {
        let one = |ways: &Vec<V>| -> f64 {
            let mut v: Vec<f64> = others
                .iter()
                .filter_map(|(i, pic)| {
                    let there: Option<Vec<[f32; 3]>> = ways
                        .iter()
                        .map(|v| {
                            shot.seen(scene, *i, plus(from, times(*v, k)))
                                .filter(|q| inside(*q))
                                .map(|q| pic.at(q[0] as f32, q[1] as f32))
                        })
                        .collect();
                    let (there, other) = bare(&there?);
                    let both: f32 =
                        there.iter().flatten().zip(look.iter().flatten()).map(|(a, b)| a * b).sum();
                    Some(f64::from(both / (size * other.max(1.0)).sqrt()))
                })
                .collect();
            // Something may stand in front of it for a while.
            v.sort_by(|a, b| b.total_cmp(a));
            let some = (others.len() * 3).div_ceil(5).max(3);
            if v.len() < some { -1.0 } else { v[..some].iter().sum::<f64>() / some as f64 }
        };
        sides.iter().map(one).fold(-1.0, f64::max)
    };
    // From a fifth to five times as deep, in steps that no frame can miss.
    let most = few.iter().map(|g| g.1).fold(0.0, f64::max);
    let many = ((most * 4.8 / 0.45 / 0.7) as usize).clamp(32, 700);
    let deep = |t: f64| 1.0 / ((1.0 - t) * 5.0 / start + t * 0.2 / start);
    let tried = shared(many + 1, |i| alike(deep(i as f64 / many as f64)));
    let worth = |i: usize| tried[i] - 0.02 * (deep(i as f64 / many as f64) / start).ln().abs();
    let settled = |i: usize| -> (f64, f64) {
        let fine = shared(33, |k| {
            let t = (i as f64 + (k as f64 - 16.0) / 13.0) / many as f64;
            (t, alike(deep(t.clamp(0.0, 1.0))))
        });
        let k = (1..32).max_by(|a, b| fine[*a].1.total_cmp(&fine[*b].1)).unwrap_or(16);
        let [a, m, c] = [fine[k - 1].1, fine[k].1, fine[k + 1].1];
        let off = ((a - c) / (2.0 * (a - 2.0 * m + c)).min(-1e-9)).clamp(-0.5, 0.5);
        (deep(fine[k].0 + off * (fine[k + 1].0 - fine[k].0)), m)
    };
    let best = (0..=many).max_by(|a, b| worth(*a).total_cmp(&worth(*b)))?;
    let (far_one, fits) = settled(best);
    // The best place close to what the points round it say.
    let close = (0..=many)
        .filter(|i| (deep(*i as f64 / many as f64) / start).ln().abs() < 0.04)
        .max_by(|a, b| tried[*a].total_cmp(&tried[*b]));
    let near = close.map(settled).filter(|n| n.1 > 0.6);
    let now = if firm { alike(start) } else { near.map_or(-1.0, |n| n.1) };
    if fits > 0.75 && fits > now + if firm { 0.1 } else { 0.04 } {
        return Some(far_one);
    }
    if firm { None } else { near.map(|n| n.0) }
}

impl Shot<'_> {
    fn middle(&self) -> P {
        self.frames.size.map(|v| (v as f64 - 1.0) / 2.0)
    }

    /// A frame's place in the row, from its number.
    fn at(&self, number: usize, what: &str) -> Result<usize, Problem> {
        number.checked_sub(self.frames.first).filter(|i| *i < self.frames.count).ok_or_else(|| {
            let (a, b) = (self.frames.first, self.frames.first + self.frames.count - 1);
            Problem::new(
                "bad_value",
                format!("`{what}` names frame {number}, but this shot goes from {a} to {b}."),
                "Name a frame of the shot.",
            )
        })
    }

    /// Where a place of the scene is seen; none when it lies behind.
    fn seen(&self, scene: &Scene, frame: usize, x: V) -> Option<P> {
        let (eye, lens) = (scene.eyes.get(frame)?.as_ref()?, scene.lens.get(frame)?);
        let mid = self.middle();
        lens.put(eye.see(x)).map(|p| [p[0] + mid[0], p[1] + mid[1]])
    }

    fn seconds(&self, i: usize) -> Option<f64> {
        self.frames.fps.map(|f| (self.frames.first + i - 1) as f64 / f)
    }
}

/// A picture with its corners in the scene.
struct Laid {
    card: Card,
    corners: [V; 4],
    blend: Blend,
    solid: f32,
    /// What stands in front of it, one mask for each frame or one for all.
    behind: Option<Frames>,
}

fn told(
    a: &Args,
    place: &Place,
    shot: &Shot,
    scene: &Scene,
    said: &Said,
) -> Result<Answer, Problem> {
    let world = World::of(shot, scene, said)?;
    let mut out = Answer::default();
    let f = &shot.frames;
    let number = |i: usize| f.first + i;
    let n = f.count;
    out.fact("frames", json!({ "from": f.first, "to": number(n - 1), "size": f.size, "each_second": f.fps.map(|v| short(v, 3)) }));
    if let Some(next) = shot.next {
        out.fact("next_shot_begins", json!(format!("frame {next}; only the shot before it was worked out. Ask again with from={next} for the next one.")));
    }
    let words = match scene.way {
        Way::Still => "still: the camera stands and does not turn",
        Way::Turning => {
            "turns on the spot: how far away things are cannot be known, but what is pinned sticks"
        }
        Way::Moving => "moves through the scene",
    };
    out.fact("camera", words);
    let mut off = scene.off.clone();
    off.sort_by(f64::total_cmp);
    let usual = off[off.len() / 2];
    let worst = (0..n).max_by(|a, b| scene.off[*a].total_cmp(&scene.off[*b])).unwrap_or(0);
    out.fact(
        "points_miss_px",
        json!({ "usual": short(usual, 3), "worst_frame": number(worst), "there": short(scene.off[worst], 3), "about": "how far the points of the scene lie from where they were seen; under 0.5 is good, over 1.5 will be seen to slide" }),
    );
    out.fact("how_sure", trusted(shot, scene, usual));
    let wide = f.size[0] as f64;
    let lens = |l: &Lens| json!({ "mm": short(l.f / wide * 36.0, 1), "across_degrees": short(2.0 * (wide / 2.0 / l.f).atan().to_degrees(), 1), "px": short(l.f, 1) });
    let (first, last) = (&scene.lens[0], &scene.lens[n - 1]);
    if scene.way == Way::Still {
        out.fact("lens", "cannot be known from a camera that does not move");
    } else {
        let mut l = lens(first);
        if let Some(o) = l.as_object_mut() {
            if a.has("lens_mm") {
                o.insert("given".into(), json!(true));
            } else if a.flag("zooms") {
                o.insert("at_the_end".into(), lens(last));
            } else {
                o.insert("may_be_off_percent".into(), short((200.0 * scene.unsure).min(99.0), 1));
            }
            o.insert("about".into(), json!("mm as on a 36 mm wide film"));
        }
        out.fact("lens", l);
    }
    out.fact(
        "points",
        json!({ "in_the_scene": scene.spots.len(), "moving_by_themselves": scene.others.len() }),
    );
    let stands: Vec<Option<(V, M)>> =
        scene.eyes.iter().map(|e| e.as_ref().map(|e| world.eye(e))).collect();
    if scene.way != Way::Still {
        let known: Vec<(usize, &(V, M))> =
            stands.iter().enumerate().filter_map(|(i, s)| Some((i, s.as_ref()?))).collect();
        let every = known.len().div_ceil(9).max(1);
        let some: Vec<Value> = known
            .iter()
            .step_by(every)
            .chain(known.last().filter(|_| !(known.len() - 1).is_multiple_of(every)))
            .map(|(i, (at, m))| {
                let [pan, tilt, roll] = angles(m);
                json!({ "frame": number(*i), "at": at.map(|v| short(v, 3)), "pan": short(pan, 2), "tilt": short(tilt, 2), "roll": short(roll, 2) })
            })
            .collect();
        out.fact("way", json!(some));
        if scene.way == Way::Moving {
            let path: f64 = known.windows(2).map(|w| long(less(w[1].1.0, w[0].1.0))).sum();
            let scale = if world.real {
                "as given with `real`"
            } else {
                "free: the middle of the scene is 10 away. Give `real` for true lengths"
            };
            out.fact("path_length", short(path, 3));
            out.fact("axes", json!({ "about": "x right, y up, z back toward the viewer, as the camera looked at first; the camera looks along its own -z; degrees; roll is applied first, then tilt, then pan", "scale": scale }));
            let floor = match (&world.floor, world.given) {
                (None, _) => {
                    "not found; give `ground 1: x,y x,y x,y ...` when there is one".to_string()
                }
                (Some(_), true) => {
                    format!("at y = 0, through {} points of the area given", world.on_floor)
                }
                (Some(_), false) => format!(
                    "guessed at y = 0, through {} of {} points; say `ground` if it is another one",
                    world.on_floor,
                    scene.spots.len()
                ),
            };
            out.fact("floor", floor);
        }
    }
    // Places that were asked for.
    let mut pins: Vec<(String, V)> = Vec::new();
    let mut places = Map::new();
    for (name, frame, p) in &said.pins {
        let i = shot.at(*frame, "pin")?;
        let Some(x) = world.pinned(shot, scene, i, *p) else { continue };
        let inside = |p: &P| p[0] >= 0.0 && p[1] >= 0.0 && p[0] < wide && p[1] < f.size[1] as f64;
        let all: Vec<(usize, P)> =
            (0..n).filter_map(|i| shot.seen(scene, i, x).filter(inside).map(|p| (i, p))).collect();
        let some: Vec<Value> = all
            .iter()
            .step_by(all.len().div_ceil(8).max(1))
            .map(|(i, p)| json!({ "frame": number(*i), "at": p.map(|v| short(v, 1)) }))
            .collect();
        places.insert(
            name.clone(),
            json!({ "in_the_scene": world.out(x).map(|v| short(v, 3)), "in_the_picture": some }),
        );
        pins.push((name.clone(), x));
    }
    if !places.is_empty() {
        out.fact("pins", places);
    }
    let (mut laid, mut lies) = (Vec::new(), Vec::new());
    for p in &said.puts {
        let i = shot.at(p.frame, "put")?;
        let card = Card::new(picture(&place.read(&p.file)?)?);
        let (corners, on) = world.square(shot, scene, i, p.corners, card.size()[0] as f64 / card.size()[1].max(1) as f64).ok_or_else(|| Problem::new("not_found", format!("The corners for {} cannot be found in the scene.", p.file), "Give corners on something that stands still, on a frame where it is seen well."))?;
        let behind = p.behind.as_ref().map(|name| masks(place, name, f)).transpose()?;
        lies.push(json!({ "picture": p.file, "lies_on": on }));
        laid.push(Laid { card, corners, blend: p.blend, solid: p.solid, behind });
    }
    if !lies.is_empty() {
        out.fact("put", lies);
    }
    let picture = shown::Shown { shot, scene, world: &world, pins: &pins, laid: &laid };
    let asked: Vec<usize> =
        a.numbers("show").iter().map(|v| shot.at(*v as usize, "show")).collect::<Result<_, _>>()?;
    let list: Vec<usize> = if asked.is_empty() {
        (0..6.min(n)).map(|k| k * (n - 1) / (6.min(n) - 1)).collect()
    } else {
        asked.into_iter().take(6).collect()
    };
    let what = if laid.is_empty() {
        "The grid and the boxes are laid into the scene: look whether they stay on their place from frame to frame. Dots: points of the scene (yellow: they went their own way)"
    } else {
        "The pictures laid into the scene: look whether they stay on their place from frame to frame"
    };
    out.show(what, picture.sheet(&list)?);
    if scene.way == Way::Moving {
        out.show("The scene and the camera's way, from above and from the side, dark to light in time; and by how much the points miss in each frame", picture.map(&stands));
    }
    if let Some(name) = a.text("save") {
        let path = place.write(name, &saved::KINDS, a.flag("replace"))?;
        let text =
            saved::Saved { shot, scene, world: &world, stands: &stands, pins: &pins }.text(name);
        store(&path, text.as_bytes())?;
        out.fact("saved", place.named(&path));
    }
    if let Some(name) = a.text("out") {
        let mut film = Film::begin(place, name, a.flag("replace"), f, shot.video)?;
        for from in (0..n).step_by(6) {
            for p in shared(6.min(n - from), |k| picture.frame(from + k, laid.is_empty())) {
                film.add(&p?)?;
            }
        }
        out.fact("film", film.done()?);
    }
    out.fact("tip", "If the boxes slide: leave out what moves by itself or lies over the film (leave_out), name the floor (ground), or give the lens. A picture is laid in with `put`, a place is followed with `pin`.");
    Ok(out)
}

/// Whether the camera found can be relied on, and what speaks against it.
fn trusted(shot: &Shot, scene: &Scene, usual: f64) -> String {
    if scene.way == Way::Still {
        return "good".into();
    }
    let n = shot.frames.count;
    // Frames in which the scene slides or is hardly seen.
    let mut seen = vec![0usize; n];
    scene
        .spots
        .iter()
        .for_each(|s| shot.points.tracks[s.track].seen().for_each(|(i, _, _)| seen[i] += 1));
    let limit = (3.0 * usual).max(1.0);
    let bad: Vec<usize> = (0..n).filter(|i| scene.off[*i] > limit || seen[*i] < 12).collect();
    let all: usize = scene.spots.len() + scene.others.len();
    let lone = scene.others.len() * 3 > all;
    if usual < 0.45 && bad.is_empty() && !lone {
        return "good: the points fit in every frame".into();
    }
    let mut why = Vec::new();
    if usual >= 0.45 {
        why.push(format!("points usually miss by {usual:.1} px"));
    }
    if !bad.is_empty() {
        why.push(format!("they slide or are few in frames {}", runs(&bad, shot.frames.first)));
    }
    if lone {
        why.push(format!("{} of {all} points go their own way", scene.others.len()));
    }
    format!(
        "{}: {}. Most likely something large moves by itself (a person?) and was taken for the scene: leave it out with leave_out (an outline or its mask from roto), so that only what stands still counts",
        if usual > 1.0 || bad.len() * 5 > n { "bad" } else { "doubtful" },
        why.join("; ")
    )
}

/// Frames as short as they can be said: 4-9, 12.
pub(crate) fn runs(v: &[usize], first: usize) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < v.len() {
        let mut j = i;
        while j + 1 < v.len() && v[j + 1] == v[j] + 1 {
            j += 1;
        }
        out.push(if i == j {
            (v[i] + first).to_string()
        } else {
            format!("{}-{}", v[i] + first, v[j] + first)
        });
        i = j + 1;
    }
    out.join(", ")
}

impl World {
    /// The large flat things of the scene, the one with most points first.
    fn flats(&self, scene: &Scene) -> Vec<(V, f64)> {
        let known: Vec<V> = scene.eyes.iter().flatten().map(Eye::place).collect();
        let mean =
            times(known.iter().fold([0.0; 3], |s, p| plus(s, *p)), 1.0 / known.len().max(1) as f64);
        let mut left: Vec<V> = scene.spots.iter().filter(|s| s.angle > 0.7).map(|s| s.at).collect();
        let mut out = Vec::new();
        while out.len() < 8 && left.len() >= 10 {
            let near: Vec<f64> = left.iter().map(|x| long(less(*x, mean)).max(1e-9)).collect();
            let Some((n, d, some)) =
                flat(&left, &near, &|_| true, 0.004).filter(|f| f.2.len() >= 10)
            else {
                break;
            };
            let on: std::collections::HashSet<usize> = some.into_iter().collect();
            left = left
                .into_iter()
                .enumerate()
                .filter(|(i, _)| !on.contains(i))
                .map(|(_, x)| x)
                .collect();
            out.push((n, d));
        }
        out
    }

    /// Four corners on a frame, as a flat piece of the scene; and what it was
    /// found to lie on. `wide` is how wide the picture is for its height.
    fn square(
        &self,
        shot: &Shot,
        scene: &Scene,
        frame: usize,
        corners: [P; 4],
        wide: f64,
    ) -> Option<([V; 4], String)> {
        if scene.way != Way::Moving {
            let v: Vec<V> =
                corners.iter().filter_map(|c| self.pinned(shot, scene, frame, *c)).collect();
            return Some((v.try_into().ok()?, "the picture as the camera turns".into()));
        }
        let (eye, lens) = (scene.eyes.get(frame)?.as_ref()?, scene.lens.get(frame)?);
        let mid = shot.middle();
        let from = eye.place();
        let ways = corners.map(|p| turn(&over(&eye.r), lens.way([p[0] - mid[0], p[1] - mid[1]])));
        let cut = |n: V, d: f64| -> Option<[V; 4]> {
            let v: Vec<V> = ways
                .iter()
                .filter_map(|way| {
                    Some((d - dot(n, from)) / dot(n, *way))
                        .filter(|k| *k > 0.0 && k.is_finite())
                        .map(|k| plus(from, times(*way, k)))
                })
                .collect();
            v.try_into().ok()
        };
        let all: Vec<(P, V)> = scene
            .spots
            .iter()
            .filter(|s| shot.points.tracks[s.track].on(frame).is_some())
            .filter_map(|s| Some((shot.seen(scene, frame, s.at)?, s.at)))
            .collect();
        let inside: Vec<V> = all.iter().filter(|s| contains(&corners, s.0)).map(|s| s.1).collect();
        let nearest = |c: P| -> Vec<V> {
            let mut v: Vec<(f64, V)> = all.iter().map(|s| (crate::geo::far(s.0, c), s.1)).collect();
            v.sort_by(|a, b| a.0.total_cmp(&b.0));
            v.into_iter().take(5).map(|s| s.1).collect()
        };
        let round = corners.map(nearest);
        let deep = |x: V| dot(eye.r[2], less(x, from));
        let share = |v: &[V], n: V, d: f64| {
            v.iter().filter(|x| (dot(n, **x) - d).abs() < 0.008 * deep(**x).abs()).count() as f64
                / v.len().max(1) as f64
        };
        // What lies inside and at the corners says on which flat part it is;
        // so does its shape: there it should be square and as wide as the
        // picture. Something that only stands on the place counts little.
        let fits = |(n, d): (V, f64)| -> Option<(f64, [V; 4])> {
            let v = cut(n, d)?;
            let side: [V; 4] = std::array::from_fn(|k| less(v[(k + 1) % 4], v[k]));
            let l = side.map(|s| long(s).max(1e-12));
            let bent = (0..4)
                .map(|k| (dot(side[k], side[(k + 1) % 4]) / l[k] / l[(k + 1) % 4]).abs())
                .sum::<f64>()
                / 4.0;
            let even = |a: f64, b: f64| a.min(b) / a.max(b);
            let shape = (1.0 - bent)
                * even(l[0], l[2])
                * even(l[1], l[3])
                * even((l[0] + l[2]) / (l[1] + l[3]), wide).sqrt();
            let at = round.iter().map(|r| share(r, n, d)).sum::<f64>() / 4.0;
            let within = if inside.len() < 3 { at } else { share(&inside, n, d) };
            Some(((0.4 * within + 0.6 * at) * shape.max(0.15), v))
        };
        let floor = self.floor.iter().copied().map(|f| (f, "the floor"));
        let best = floor
            .chain(self.flats(scene).into_iter().map(|f| (f, "a large flat part of the scene")))
            .filter_map(|(f, what)| fits(f).map(|(s, v)| (s, v, f, what)))
            .reduce(|a, b| if b.0 > a.0 { b } else { a });
        if let Some((score, v, (n, d), what)) = best
            && score > 0.22
        {
            let near: usize = round
                .iter()
                .flatten()
                .filter(|x| (dot(n, **x) - d).abs() < 0.008 * deep(**x).abs())
                .count();
            return Some((
                v,
                format!("{what}: {near} of the 20 points nearest to its corners lie there"),
            ));
        }
        let own = inside;
        let near: Vec<f64> = own.iter().map(|x| deep(*x).abs().max(1e-9)).collect();
        if let Some((n, d, some)) = flat(&own, &near, &|_| true, 0.01)
            .filter(|f| f.2.len() >= 5 && f.2.len() * 3 >= own.len() * 2)
            && let Some(v) = cut(n, d)
        {
            return Some((
                v,
                format!(
                    "a small flat part: {} of the {} points inside it lie there",
                    some.len(),
                    own.len()
                ),
            ));
        }
        // Nothing flat: it faces the camera, as deep as what lies there.
        let mut far: Vec<f64> = if own.len() < 3 {
            round.iter().flatten().map(|x| deep(*x)).collect()
        } else {
            own.iter().map(|x| deep(*x)).collect()
        };
        far.sort_by(f64::total_cmp);
        let n = eye.r[2];
        let v = cut(n, dot(n, from) + far.get(far.len() / 2)?)?;
        Some((v, "nothing flat: it faces the camera, as deep as the points there. If it slides, give corners on a flat part".into()))
    }
}

/// How a camera's turn is written for others: from the camera to the scene.
pub(crate) fn table(at: V, m: &M) -> [[f64; 4]; 4] {
    std::array::from_fn(|r| {
        std::array::from_fn(|c| {
            if r == 3 {
                f64::from(u8::from(c == 3))
            } else if c == 3 {
                at[r]
            } else {
                m[r][c]
            }
        })
    })
}

/// Four numbers for a turn: x, y, z, w.
pub(crate) fn quarter(m: &M) -> [f64; 4] {
    let w = (1.0 + m[0][0] + m[1][1] + m[2][2]).max(0.0).sqrt() / 2.0;
    if w > 0.1 {
        return [
            (m[2][1] - m[1][2]) / (4.0 * w),
            (m[0][2] - m[2][0]) / (4.0 * w),
            (m[1][0] - m[0][1]) / (4.0 * w),
            w,
        ];
    }
    // Nearly half round: from the largest of the others.
    let k = (0..3).max_by(|a, b| m[*a][*a].total_cmp(&m[*b][*b])).unwrap_or(0);
    let (i, j) = ((k + 1) % 3, (k + 2) % 3);
    let big = (1.0 + m[k][k] - m[i][i] - m[j][j]).max(1e-12).sqrt() / 2.0;
    let mut q = [0.0; 4];
    q[k] = big;
    q[i] = (m[i][k] + m[k][i]) / (4.0 * big);
    q[j] = (m[j][k] + m[k][j]) / (4.0 * big);
    q[3] = (m[j][i] - m[i][j]) / (4.0 * big);
    q
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::{both, turned};

    #[test]
    fn turns_are_written_as_others_read_them() {
        // Roll first, then tilt, then pan, built from single turns.
        let (pan, tilt, roll) = (0.7f64, -0.3f64, 0.2f64);
        let m = both(
            &both(&turned([0.0, pan, 0.0]), &turned([tilt, 0.0, 0.0])),
            &turned([0.0, 0.0, roll]),
        );
        let got = angles(&m);
        assert!(
            got.iter().zip([pan, tilt, roll]).all(|(a, b)| (a - b.to_degrees()).abs() < 1e-9),
            "{got:?}"
        );
        let half = std::f64::consts::PI - 0.0016;
        for w in [[0.3, -0.2, 0.9], [3.1, 0.05, 0.0], [0.0, half, 0.0], [0.1, 0.0, -3.13]] {
            let (m, a) = (turned(w), long(w));
            let q = quarter(&m);
            let want = times(w, (a / 2.0).sin() / a);
            let side = if q[3] * (a / 2.0).cos() < 0.0 { -1.0 } else { 1.0 };
            assert!(
                (0..3).all(|k| (side * q[k] - want[k]).abs() < 1e-6)
                    && (side * q[3] - (a / 2.0).cos()).abs() < 1e-6,
                "{w:?}: {q:?}"
            );
        }
    }

    #[test]
    fn the_floor_is_found_among_other_points() {
        let mut at = Vec::new();
        for i in 0..60 {
            let (x, z) = (f64::from(i % 10) - 5.0, 3.0 + f64::from(i / 10));
            at.push([x, 1.5 + 0.1 * x + 0.002 * f64::from(i % 3), z]);
            if i % 3 == 0 {
                at.push([x, 0.4 - 0.2 * f64::from(i % 7), z]);
            }
        }
        let (n, _, some) = flat(&at, &vec![5.0; at.len()], &|n| n[1] < 0.0, 0.005).unwrap();
        let want = unit([0.1, -1.0, 0.0]);
        assert!(dot(n, want) > 0.9999, "{n:?}");
        assert!((60..=64).contains(&some.len()), "{}", some.len());
    }

    #[test]
    fn lines_are_read_and_mistakes_named() {
        let s = read("ground 3: 1,2 3,4 5,6; real 1: 10,20 30,40 = 2.5\npin lamp 7: 5.5,6 | put a/b.png 2: 0,0 9,0 9,9 0,9 blend=multiply opacity=0.5").unwrap();
        assert_eq!(s.ground.unwrap().0, 3);
        assert_eq!(s.real.unwrap().2, 2.5);
        assert_eq!(s.pins[0], ("lamp".to_string(), 7, [5.5, 6.0]));
        assert!(
            s.puts[0].blend == Blend::Multiply
                && s.puts[0].solid == 0.5
                && s.puts[0].file == "a/b.png"
        );
        assert!(
            read("put a.png 1: 0,0 9,0 9,9 0,9 behind=out/mask").unwrap().puts[0].behind.as_deref()
                == Some("out/mask")
        );
        for (line, says) in [
            ("floor 1: 1,2", "not known"),
            ("ground 1: 1,2", "at least 3"),
            ("pin a 1: 1", "an x and a y"),
            ("real 1: 1,2 3,4", "how far apart"),
        ] {
            assert!(read(line).err().unwrap().message.contains(says), "{line}");
        }
    }
}
