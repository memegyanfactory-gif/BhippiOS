//! The depth of a film. Each frame is looked at on its own; its map is brought
//! to the scale of the one before it, carried along the movement, and laid
//! into it where both agree. The same goes once more from the last frame to
//! the first, so that nothing lags behind. After a cut it begins anew.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use bhippi_draw::Pic;
use serde_json::{Value, json};

use super::lens::{self, gray, hot};
use super::near::{even, lifted, made};
use super::{
    asked, fits, haze, here, map_of, ranged, short_side, turned, unsaved, widest, written,
};
use crate::canvas::{View, resized, sheet};
use crate::clip::{Frames, is_video, small};
use crate::field::Field;
use crate::files::store;
use crate::film::{FILMS, Film};
use crate::flow::{Flow, Ready};
use crate::guess::{Net, fitted, half, halved};
use crate::motion::shots;
use crate::planes::{HANDS, Planes, shared};
use crate::{Answer, Args, Place, Problem, short};

/// How long one call works before it answers.
const TIME: Duration = Duration::from_secs(35);
const MOST: usize = 400;
/// Frames that are shown.
const SHOWN: usize = 6;

/// Where the maps come from.
enum From {
    Guess,
    Files(Vec<PathBuf>),
    Film(Frames),
}

/// A film that is being worked at, over several calls.
struct Job {
    key: u64,
    frames: Frames,
    /// Which frames begin a shot, counted from 0.
    cuts: Vec<usize>,
    maps: Reel,
    writing: Option<Writing>,
}

/// The maps so far.
struct Reel {
    size: [usize; 2],
    /// Numbers of 16 bits: a few hundred maps have to be kept.
    maps: Vec<Vec<u16>>,
    last: Option<Seen>,
    /// From here on the maps were also steadied from behind.
    back: usize,
    /// How much a place changes from frame to frame though nothing moves:
    /// before it is steadied, after it, and how often that was asked.
    change: [f64; 3],
}

/// A frame at the size of the maps.
struct Seen {
    pic: Pic,
    colours: Planes,
    ready: Ready,
}

struct Writing {
    key: u64,
    /// From which value to which each shot goes.
    spans: Vec<[f32; 2]>,
    map: Option<Film>,
    made: Option<Film>,
    done: usize,
}

static KEPT: Mutex<Vec<Job>> = Mutex::new(Vec::new());

fn mark(of: impl std::fmt::Debug) -> u64 {
    use std::hash::{DefaultHasher, Hash as _, Hasher as _};
    let mut h = DefaultHasher::new();
    format!("{of:?}").hash(&mut h);
    h.finish()
}

pub fn run(a: &Args, place: &Place, names: &[&str]) -> Result<Answer, Problem> {
    let until = Instant::now() + TIME;
    if let Some(make @ ("layers" | "move")) = a.text("make") {
        return Err(a.wrong(
            "make",
            format!("{make} takes one picture."),
            "Give a single picture, such as one frame written with motion_look or picture_look.",
        ));
    }
    if a.has("known") {
        return Err(a.wrong(
            "known",
            "Metres are given for one picture.",
            "Give a single frame as a picture.",
        ));
    }
    let whole = |n: &str| a.number(n).map(|v| v.max(1.0) as usize);
    let (from, to) = (whole("from"), whole("to"));
    if a.text("save").is_none() && a.text("out").is_none() {
        let frames = Frames::open(place, names, from, to)?;
        return glance(a, place, &frames);
    }
    let age = |n: &str| {
        let m = place.read(n).ok().and_then(|p| std::fs::metadata(p).ok())?;
        Some((m.len(), m.modified().ok()))
    };
    let ages: Vec<_> = names.iter().map(|n| age(n)).collect();
    let how = (short_side(a, "quick"), a.text("depth"), a.flag("far_is_white"));
    let key = mark((&place.folder, names, ages, from, to, how));
    let kept = {
        let mut all = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        all.iter().position(|j| j.key == key).map(|i| all.remove(i))
    };
    let mut job = match kept {
        Some(j) => j,
        None => {
            let frames = Frames::open(place, names, from, to)?;
            // Said now, not after minutes of work.
            for name in [a.text("save"), a.text("out")].into_iter().flatten() {
                free(place, name, a.flag("replace"), &frames)?;
            }
            Make::of(a, frames.size, |_| Some((Pic::new(2, 2), Field::new(2, 2))))?;
            source(a, place, &frames)?;
            if frames.count > MOST {
                return Err(Problem::new(
                    "too_long",
                    format!("{} frames are too many at once.", frames.count),
                    format!("Give from and to: at most {MOST} frames, best whole shots."),
                ));
            }
            let cuts = shots(&frames)?.into_iter().map(|f| f - frames.first).collect();
            let size = fitted(frames.size[0], frames.size[1], how.0);
            let maps =
                Reel { size, maps: Vec::new(), last: None, back: usize::MAX, change: [0.0; 3] };
            Job { key, frames, cuts, maps, writing: None }
        }
    };
    let answer = work(a, place, names, &mut job, until);
    if answer.as_ref().is_ok_and(|a| a.facts.contains_key("go_on")) {
        let mut all = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        all.push(job);
        if all.len() > 2 {
            all.remove(0);
        }
    }
    answer
}

/// Whether a film or a folder of pictures may be written there.
fn free(place: &Place, name: &str, replace: bool, frames: &Frames) -> Result<(), Problem> {
    if FILMS.iter().any(|e| name.to_lowercase().ends_with(e)) {
        return place.write(name, &FILMS, replace).map(drop);
    }
    [frames.first, frames.first + frames.count - 1]
        .into_iter()
        .try_for_each(|n| place.write(&numbered(name, n), &[".png"], replace).map(drop))
}

/// The picture of a frame in a folder.
fn numbered(folder: &str, frame: usize) -> String {
    format!("{}/{frame:04}.png", folder.trim_end_matches(['/', '\\']))
}

/// Maps of another program, if they were given.
fn source(a: &Args, place: &Place, frames: &Frames) -> Result<From, Problem> {
    let Some(name) = a.text("depth") else { return Ok(From::Guess) };
    let few = |n: usize| {
        let m = format!("{name} has {n} maps for {} frames.", frames.count);
        Problem::new(
            "bad_value",
            m,
            "Give one map for each frame that is asked for, in their order.",
        )
    };
    if is_video(name) {
        let maps = Frames::open(
            place,
            &[name],
            Some(frames.first),
            Some(frames.first + frames.count - 1),
        )?;
        return if maps.count < frames.count { Err(few(maps.count)) } else { Ok(From::Film(maps)) };
    }
    let all = place.row(name)?;
    // As many as the film has, or just those of the part that is asked for.
    let from = if all.len() >= frames.first + frames.count - 1 { frames.first - 1 } else { 0 };
    if all.len() < from + frames.count {
        return Err(few(all.len()));
    }
    Ok(From::Files(all[from..from + frames.count].to_vec()))
}

impl From {
    /// The map of a frame as the other program wrote it, at the frame's size.
    fn read(&self, a: &Args, i: usize, p: &Pic) -> Result<Field, Problem> {
        let name = a.text("depth").unwrap_or_default();
        let far = a.flag("far_is_white");
        let own = match self {
            Self::Guess => return Ok(Field::new(p.w, p.h)),
            Self::Files(all) => map_of(&all[i.min(all.len() - 1)], name, far)?,
            Self::Film(all) => turned(Field::of(&all.get(i)?, |c| f32::from(c[1]) / 255.0), far),
        };
        fits(&own, [p.w, p.h], name)?;
        Ok(if [own.w, own.h] == [p.w, p.h] { own } else { lifted(&own, p) })
    }
}

/// A few frames of the film, each on its own.
fn glance(a: &Args, place: &Place, frames: &Frames) -> Result<Answer, Problem> {
    let mut answer = Answer::default();
    let from = source(a, place, frames)?;
    let net = matches!(from, From::Guess).then(Net::own).transpose()?;
    let n = frames.count.min(SHOWN);
    let which: Vec<usize> = (0..n).map(|k| k * (frames.count - 1) / (n - 1).max(1)).collect();
    let mut all = Vec::new();
    for i in which {
        let p = frames.get(i)?;
        let map = match &net {
            Some(net) => {
                let own = net.near(&p, short_side(a, "quick"));
                let (lo, hi) = (own.part(0.002), own.part(0.998));
                lifted(&ranged(&own, lo, hi), &p)
            }
            None => from.read(a, i, &p)?,
        };
        all.push((i, p, map));
    }
    let make = Make::of(a, frames.size, |last| {
        let (_, p, map) = if last { all.last()? } else { all.first()? };
        Some((p.clone(), map.clone()))
    })?;
    let made = |(i, p, map): &(usize, Pic, Field)| {
        (*i, p.clone(), map.clone(), make.run(p, map, *i, frames.count))
    };
    show(a, frames, &all.iter().map(made).collect::<Vec<_>>(), &mut answer)?;
    answer.fact("frames", format!("{} to {}", frames.first, frames.first + frames.count - 1));
    answer.fact("note", "Only looked at, each frame on its own. With save or out every frame is worked out and the maps are steadied against flicker.");
    Ok(answer)
}

/// What is made of each frame.
enum Make {
    None,
    Blur { from: f32, to: f32, widest: f32 },
    Haze { much: f32, colour: [f32; 3] },
}

impl Make {
    /// `seen` gives the first frame, or the last, and its map in one size.
    fn of(
        a: &Args,
        size: [usize; 2],
        seen: impl Fn(bool) -> Option<(Pic, Field)>,
    ) -> Result<Self, Problem> {
        match a.text("make") {
            Some("blur") => {
                let focus = asked(a, "focus", size)?;
                let near = |p: Option<&[f64; 2]>, last: bool| {
                    let (_, map) = seen(last)?;
                    let k = [map.w as f64 / size[0] as f64, map.h as f64 / size[1] as f64];
                    p.map(|p| here(&map, [p[0] * k[0], p[1] * k[1]]) as f32)
                };
                let Some(from) = near(focus.first(), false) else {
                    return Err(a.wrong(
                        "focus",
                        "blur needs to know what stays sharp.",
                        "Give [x, y] of a place in the first frame.",
                    ));
                };
                let to = near(focus.get(1), true).unwrap_or(from);
                Ok(Self::Blur { from, to, widest: widest(a, size)? })
            }
            Some(_) => {
                let none = || (Pic::new(1, 1), Field::new(1, 1));
                let (p, map) = seen(false).unwrap_or_else(none);
                let (much, colour) = haze(a, &p, &map)?;
                Ok(Self::Haze { much, colour })
            }
            None => Ok(Self::None),
        }
    }

    fn run(&self, p: &Pic, map: &Field, i: usize, count: usize) -> Option<Pic> {
        match self {
            Self::None => None,
            Self::Blur { from, to, widest } => {
                let t = i as f32 / (count - 1).max(1) as f32;
                let focus = from + (to - from) * even(0.0, 1.0, t);
                Some(lens::blurred(p, map, focus, *widest))
            }
            Self::Haze { much, colour } => Some(lens::hazed(p, map, *much, *colour, 0.08)),
        }
    }
}

type Tile = (usize, Pic, Field, Option<Pic>);

/// Frames above their maps, and above what was made of them.
fn show(a: &Args, frames: &Frames, all: &[Tile], answer: &mut Answer) -> Result<(), Problem> {
    let long = if frames.size[0] >= frames.size[1] { 420.0 } else { 320.0 };
    let view = View::new(frames.size, None, Some(long));
    let columns = all.len().min(3);
    let mut tiles = Vec::new();
    for row in all.chunks(columns.max(1)) {
        let blank = |n: usize| (n..columns).map(|_| (String::new(), Pic::new(1, 1)));
        tiles.extend(row.iter().map(|t| (format!("frame {}", frames.first + t.0), view.of(&t.1))));
        tiles.extend(blank(row.len()));
        tiles.extend(row.iter().map(|t| ("how near".to_string(), view.of(&hot(&t.2)))));
        tiles.extend(blank(row.len()));
        if row.iter().any(|t| t.3.is_some()) {
            let make = a.text("make").unwrap_or_default();
            tiles.extend(row.iter().map(|t| {
                (
                    format!("with {make}"),
                    t.3.as_ref().map_or_else(|| Pic::new(1, 1), |p| view.of(p)),
                )
            }));
            tiles.extend(blank(row.len()));
        }
    }
    let places = asked(a, "places", frames.size)?;
    if !places.is_empty() {
        let one = |at: &[f64; 2]| {
            let near: Vec<Value> = all.iter().map(|t| short(100.0 * here(&t.2, *at), 1)).collect();
            json!({ "x": short(at[0], 1), "y": short(at[1], 1), "near": near })
        };
        answer.fact("places", places.iter().map(one).collect::<Vec<_>>());
    }
    answer.fact("shown", all.iter().map(|t| frames.first + t.0).collect::<Vec<_>>());
    let made = if a.text("make").is_some() { unsaved(a.text("out")) } else { "" };
    answer.show(
        format!("Frames and how near each place is: bright is near{made}"),
        sheet(&tiles, columns),
    );
    Ok(())
}

fn work(
    a: &Args,
    place: &Place,
    names: &[&str],
    job: &mut Job,
    until: Instant,
) -> Result<Answer, Problem> {
    let mut answer = Answer::default();
    let from = source(a, place, &job.frames)?;
    let count = job.frames.count;
    let guessed = matches!(from, From::Guess);
    let go_on = |mut answer: Answer, what: &str, n: usize| {
        answer.fact("so_far", format!("{what} {n} of {count} frames"));
        answer.fact("go_on", "Not finished: call depth_map again with the same values to go on.");
        Ok(answer)
    };
    if guessed && job.maps.maps.len() < count {
        let net = Net::own()?;
        while job.maps.maps.len() < count {
            let i = job.maps.maps.len();
            job.maps.next(&net, &job.frames.get(i)?, short_side(a, "quick"), job.cuts.contains(&i));
            if Instant::now() > until {
                break;
            }
        }
        if job.maps.maps.len() < count {
            return go_on(answer, "looked at", job.maps.maps.len());
        }
    }
    if guessed && job.maps.back > 0 {
        if job.maps.back > count {
            (job.maps.back, job.maps.last) = (count, None);
        }
        while job.maps.back > 0 && Instant::now() < until {
            let i = job.maps.back - 1;
            job.maps.behind(i, &job.frames.get(i)?, job.cuts.contains(&(i + 1)));
        }
        if job.maps.back > 0 {
            return go_on(answer, "steadied", count - job.maps.back);
        }
    }

    let (save, out, replace) = (a.text("save"), a.text("out"), a.flag("replace"));
    let film = |name: &str| FILMS.iter().any(|e| name.to_lowercase().ends_with(e));
    let key = mark((
        save,
        out,
        a.text("make"),
        a.numbers("focus"),
        a.number("strength"),
        a.text("colour"),
        a.number("bits"),
    ));
    if job.writing.as_ref().is_none_or(|w| w.key != key) {
        let f = &job.frames;
        let map = save
            .filter(|s| film(s))
            .map(|s| Film::silent(place, s, replace, f.size, f.fps.unwrap_or(24.0)));
        let made = out.map(|o| Film::begin(place, o, replace, f, names[0]));
        let spans = if guessed { job.maps.spans(&job.cuts) } else { Vec::new() };
        job.writing =
            Some(Writing { key, spans, map: map.transpose()?, made: made.transpose()?, done: 0 });
    }
    let Job { frames, cuts, maps, writing, .. } = job;
    let Some(w) = writing.as_mut() else { return Ok(answer) };
    let shot = |i: usize| cuts.iter().filter(|c| **c <= i).count().max(1) - 1;
    let small_map = |w: &Writing, i: usize| {
        let [lo, hi] = w.spans.get(shot(i)).copied().unwrap_or([0.0, 1.0]);
        ranged(&maps.map(i), lo, hi)
    };
    let full = |w: &Writing, i: usize, p: &Pic| {
        if guessed { Ok(lifted(&small_map(w, i), p)) } else { from.read(a, i, p) }
    };
    let make = Make::of(a, frames.size, |last| {
        let i = if last { count - 1 } else { 0 };
        let p = frames.get(i).ok()?;
        if guessed {
            let map = small_map(w, i);
            let p = resized(&p, [0.0, 0.0, p.w as f64, p.h as f64], map.w, map.h);
            return Some((p, map));
        }
        let map = full(w, i, &p).ok()?;
        Some((p, map))
    })?;
    // Whatever time is left, some are written at every call.
    let until = until.max(Instant::now() + Duration::from_secs(10));
    let bits = super::bits(a)?;
    let as_film = w.map.is_some();
    while w.done < count && Instant::now() < until {
        // A few at once; they go into their files in their order.
        let some = (count - w.done).min(HANDS);
        let done = shared(some, |k| {
            let i = w.done + k;
            let p = frames.get(i)?;
            let map = full(w, i, &p)?;
            let made = out.is_some().then(|| make.run(&p, &map, i, count).unwrap_or(p));
            if let Some(save) = save.filter(|_| !as_film) {
                let to = place.write(&numbered(save, frames.first + i), &[".png"], replace)?;
                store(&to, &written(&map, bits)?)?;
            }
            Ok((as_film.then(|| gray(&map)), made))
        });
        for one in done {
            let (map, made) = one?;
            if let (Some(f), Some(p)) = (&mut w.map, map) {
                f.add(&p)?;
            }
            if let (Some(f), Some(p)) = (&mut w.made, made) {
                f.add(&p)?;
            }
            w.done += 1;
        }
    }
    if w.done < count {
        let done = w.done;
        return go_on(answer, "written", done);
    }
    let name = |s: &str| format!("{}/ ({count} pictures)", s.trim_end_matches(['/', '\\']));
    let saved = w.map.take().map(Film::done).transpose()?.or(save.map(name));
    if let Some(saved) = saved {
        answer.fact("saved", saved);
    }
    if let Some(made) = w.made.take().map(Film::done).transpose()? {
        answer.fact("made", made);
    }
    let n = count.min(SHOWN);
    let tiles = shared(n, |k| {
        let i = k * (count - 1) / (n - 1).max(1);
        let p = frames.get(i)?;
        let map = full(w, i, &p)?;
        let made = make.run(&p, &map, i, count);
        Ok((i, p, map, made))
    });
    let tiles = tiles.into_iter().collect::<Result<Vec<Tile>, Problem>>()?;
    show(a, frames, &tiles, &mut answer)?;
    answer.fact("frames", format!("{} to {}", frames.first, frames.first + count - 1));
    if cuts.len() > 1 {
        let all: Vec<usize> = cuts.iter().map(|c| c + frames.first).collect();
        answer.fact("shots_begin_at", json!(all));
        if a.text("make") == Some("blur") {
            answer.fact("focus", "Each shot has distances of its own: after a cut something else is sharp. For a focus in every shot give them one by one, with from and to.");
        }
    }
    if guessed && maps.change[2] > 0.0 {
        let of = |k: usize| format!("{} %", short(100.0 * maps.change[k] / maps.change[2], 2));
        answer.fact(
            "change_from_frame_to_frame",
            json!({ "as_guessed": of(0), "as_written": of(1) }),
        );
    }
    Ok(answer)
}

impl Seen {
    fn new(p: &Pic, [w, h]: [usize; 2]) -> Self {
        let pic = resized(p, [0.0, 0.0, p.w as f64, p.h as f64], w, h);
        Self { colours: Planes::of(&pic).calmed(), ready: Ready::new(&pic), pic }
    }

    /// Whether it is the same picture still: drawn films hold them.
    fn same(&self, other: &Self) -> bool {
        const TILE: usize = 16;
        let (a, b) = (
            small(&self.pic, (self.pic.w / TILE) as f64),
            small(&other.pic, (self.pic.w / TILE) as f64),
        );
        a.px.iter().zip(&b.px).all(|(a, b)| (0..3).all(|k| a[k].abs_diff(b[k]) <= 1))
    }
}

impl Reel {
    fn map(&self, i: usize) -> Field {
        let v = self.maps[i].iter().map(|v| halved(*v)).collect();
        Field { w: self.size[0], h: self.size[1], v }
    }

    /// Takes the next frame in.
    fn next(&mut self, net: &Net, p: &Pic, short: usize, begins: bool) {
        let seen = Seen::new(p, self.size);
        let before = self.last.take().filter(|_| !begins);
        let map = match &before {
            Some(b) if seen.same(b) => {
                self.maps.push(self.maps[self.maps.len() - 1].clone());
                self.last = before;
                return;
            }
            Some(b) => {
                let mut own = net.near(p, short);
                let c = Carried::new(&self.map(self.maps.len() - 1), &seen, b);
                let [k, add] = matched(&own.v, &c.map.v, &c.sure.v, c.range);
                // Small errors would add up over a long shot: a tenth of it
                // goes back to the frame's own scale each time.
                let (k, add) = (k.powf(0.9), add * 0.9);
                own.v.iter_mut().for_each(|v| *v = (*v * k + add).max(0.0));
                let (map, change) = c.laid_into(own);
                self.change[0] += change[0];
                self.change[2] += 1.0;
                map
            }
            None => net.near(p, short),
        };
        self.maps.push(map.v.iter().map(|v| half(*v)).collect());
        self.last = Some(seen);
    }

    /// The same from the last frame to the first: frame `i`, whose map is laid
    /// into the one after it.
    fn behind(&mut self, i: usize, p: &Pic, ends: bool) {
        let seen = Seen::new(p, self.size);
        if let Some(after) = self.last.take().filter(|_| !ends && i + 1 < self.maps.len()) {
            if seen.same(&after) {
                self.maps[i] = self.maps[i + 1].clone();
            } else {
                let c = Carried::new(&self.map(i + 1), &seen, &after);
                let (map, change) = c.laid_into(self.map(i));
                self.change[1] += change[1];
                self.maps[i] = map.v.iter().map(|v| half(*v)).collect();
            }
        }
        self.last = Some(seen);
        self.back = i;
    }

    /// From which value to which the maps of each shot go.
    fn spans(&self, cuts: &[usize]) -> Vec<[f32; 2]> {
        let ends = cuts.iter().skip(1).copied().chain([self.maps.len()]);
        cuts.iter()
            .zip(ends)
            .map(|(a, b)| {
                let step = ((b - a) * self.size[0] * self.size[1] / 400_000).max(1) | 1;
                let v: Vec<f32> = self.maps[*a..b]
                    .iter()
                    .flat_map(|m| m.iter().step_by(step))
                    .map(|v| halved(*v))
                    .collect();
                let f = Field { w: v.len(), h: 1, v };
                [f.part(0.002), f.part(0.998)]
            })
            .collect()
    }
}

/// The map of the frame beside this one, carried along the movement.
struct Carried {
    map: Field,
    /// How sure it is that the same thing is seen there, 0 to 1.
    sure: Field,
    range: f32,
}

impl Carried {
    fn new(old: &Field, seen: &Seen, beside: &Seen) -> Self {
        let (w, h) = (old.w, old.h);
        let flow = Flow::between(&seen.ready, &beside.ready);
        let from = |i: usize| ((i % w) as f32 + flow.x[i], (i / w) as f32 + flow.y[i]);
        let map = made(w, h, |x, y| {
            let (u, v) = from(y * w + x);
            old.at(f64::from(u) + 0.5, f64::from(v) + 0.5)
        });
        let sure = made(w, h, |x, y| {
            let i = y * w + x;
            let (u, v) = from(i);
            if u < 0.0 || v < 0.0 || u > (w - 1) as f32 || v > (h - 1) as f32 {
                return 0.0;
            }
            let (a, b) = (seen.colours.px(i), beside.colours.at(u, v));
            let d = (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max) / 14.0;
            (-d * d).exp()
        });
        Self { map, sure, range: (old.part(0.98) - old.part(0.02)).max(1e-3) }
    }

    /// Lays it into the frame's own map where both agree; and by how much
    /// places changed, in parts of the range, before that and after it.
    fn laid_into(&self, mut own: Field) -> (Field, [f64; 2]) {
        let (mut change, mut much) = ([0f64; 2], 0f64);
        for (i, o) in own.v.iter_mut().enumerate() {
            let (d, sure) = (self.map.v[i] - *o, self.sure.v[i]);
            let apart = d / (0.06 * self.range);
            let trust = 0.75 * sure * (-apart * apart).exp();
            *o += d * trust;
            if sure > 0.6 {
                change[0] += f64::from((d / self.range).abs());
                change[1] += f64::from((d / self.range).abs() * (1.0 - trust));
                much += 1.0;
            }
        }
        (own, change.map(|c| c / much.max(1.0)))
    }
}

/// Scale and shift that bring `own` onto `old`: the spreads are made equal,
/// which neither shrinks nor stretches a map a little more with every frame;
/// what does not fit counts less and less.
fn matched(own: &[f32], old: &[f32], sure: &[f32], range: f32) -> [f32; 2] {
    const STEP: usize = 7;
    let mut by = [1f64, 0.0];
    let mut wide = f64::from(range);
    for round in 0..8 {
        let (mut n, mut s) = (0f64, [0f64; 2]);
        let mut q = [0f64; 2];
        let mut off = 0f64;
        for i in (0..own.len()).step_by(STEP) {
            let (x, y) = (f64::from(own[i]), f64::from(old[i]));
            let r = if round == 0 { 0.0 } else { (by[0] * x + by[1] - y) / wide };
            let k = f64::from(sure[i]) / (1.0 + r * r).powi(2);
            n += k;
            s = [s[0] + k * x, s[1] + k * y];
            q = [q[0] + k * x * x, q[1] + k * y * y];
            off += k * r.abs();
        }
        if n < 20.0 {
            return [by[0] as f32, by[1] as f32];
        }
        let mean = s.map(|v| v / n);
        let spread = [0, 1].map(|j| (q[j] / n - mean[j] * mean[j]).max(1e-9).sqrt());
        let k = (spread[1] / spread[0]).clamp(0.4, 2.5);
        by = [k, mean[1] - k * mean[0]];
        wide = match round {
            0 => f64::from(range) * 0.2,
            _ => (off / n * wide * 2.0).clamp(0.004 * f64::from(range), 0.2 * f64::from(range)),
        };
    }
    [by[0] as f32, by[1] as f32]
}
