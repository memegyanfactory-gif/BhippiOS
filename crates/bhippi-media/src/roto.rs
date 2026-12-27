//! `roto`: a thing cut out of moving pictures. A rough outline on one frame is
//! laid onto the thing and followed to all others; further outlines and short
//! strokes say it again where it went wrong. Single hairs are found, followed
//! and drawn as strands of their own.

use std::collections::{BTreeMap, HashMap};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use bhippi_draw::Pic;
use serde_json::{Value, json};

use crate::args::{Args, Kind, Tool, may, must};
use crate::canvas::{self, View};
use crate::clip::Frames;
use crate::field::Field;
use crate::files::{frame, store};
use crate::follow::{self, Key, Way, blended, enlarged};
use crate::geo::{P, add, from_line};
use crate::layer::{Drift, Sizes};
use crate::matte::{self, Edge, Look, Matte, Sides};
use crate::motion::shots;
use crate::planes::{HANDS, Planes, depth, shared};
use crate::strand::{self, Lines, Mix, Strand, Zone};
use crate::{Answer, Place, Problem, short};

pub const TOOL: Tool = Tool {
    name: "roto",
    family: "film",
    about: "Cuts a thing out of a film or a row of pictures. Draw it roughly on one frame: the line is laid onto the thing and followed through all frames, with soft edges, clean colours and single hairs. Shows picture, mask and result side by side and says which frames to look at. Correct any frame with a new outline or a short stroke. Long shots go on with the next call.",
    params: &[
        must("list", Kind::Text, "The text list kept for this cut, such as hair.roto.txt"),
        may(
            "commands",
            Kind::Text,
            "Lines for the list, one each; the same word and frame again takes the old one's place. film clip.mp4 | key 1: x,y x,y ... (rough outline on frame 1) | add 1: ... (one more piece) | hole 1: ... | in 60: x,y x,y / out 60: x,y (a stroke over what is or is not part of it, on any frame) | fine 1: x,y x,y ... (a line along loose hair, to find each strand; reach=60) | edge 2.5 (softness) | shape hand minus (starts another shape; minus: taken away) | drop key 60 | clear",
        ),
        may("from", Kind::Whole, "First frame, counted from 1"),
        may("to", Kind::Whole, "Last frame"),
        may("show", Kind::Numbers, "Frames to show, up to 6; else those most in doubt"),
        may("area", Kind::Numbers, "Show only this part: [left, top, width, height]"),
        may(
            "out",
            Kind::Text,
            "Folder for the result: mask/0001.png and cut/0001.png for each frame",
        ),
        may("replace", Kind::Flag, "Files that are there may be written over"),
    ],
    run,
};

/// How long one call works before it answers.
const TIME: Duration = Duration::from_secs(35);
/// Frames by which two ways between key frames overlap to either side.
const OVER: usize = 2;
const MOST: usize = 400;

// The list

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Word {
    Key,
    Add,
    Hole,
    In,
    Out,
    Fine,
}

const WORDS: [(&str, Word); 6] = [
    ("key", Word::Key),
    ("add", Word::Add),
    ("hole", Word::Hole),
    ("in", Word::In),
    ("out", Word::Out),
    ("fine", Word::Fine),
];

impl Word {
    fn name(self) -> &'static str {
        WORDS.iter().find(|w| w.1 == self).map_or("", |w| w.0)
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Drawn {
    word: Word,
    frame: usize,
    line: Vec<P>,
    /// How far strands reach (fine), or how far the outline may be off (key).
    reach: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
struct Shape {
    name: String,
    minus: bool,
    edge: Option<f64>,
    drawn: Vec<Drawn>,
}

#[derive(Debug, Clone, Default, PartialEq)]
struct List {
    film: String,
    shapes: Vec<Shape>,
}

fn wrong(line: &str, why: &str) -> Problem {
    let line: String = line.chars().take(60).collect();
    Problem::new(
        "bad_command",
        format!("`{line}`: {why}"),
        "Write lines such as `key 1: 120,80 200,60 260,180` (frame, then x,y pairs in the picture's own pixels).",
    )
}

impl List {
    /// Takes lines in. In one text the same word and frame may stand more than
    /// once; together they take the place of what the list had.
    fn take(&mut self, text: &str) -> Result<(), Problem> {
        let mut at = self.shapes.first().map(|s| s.name.clone()).unwrap_or_else(|| "main".into());
        let mut new: Vec<(String, Word, usize)> = Vec::new();
        let said = text
            .lines()
            .filter(|l| !l.trim_start().starts_with('#'))
            .flat_map(|l| l.split([';', '|']));
        for line in said.map(str::trim).filter(|l| !l.is_empty()) {
            let (first, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
            let rest = rest.trim();
            match first.to_lowercase().as_str() {
                "film" => self.film = rest.trim_matches('"').into(),
                "clear" => self.shapes.clear(),
                "shape" => {
                    let mut words = rest.split_whitespace();
                    at = words
                        .next()
                        .ok_or_else(|| wrong(line, "a shape needs a name."))?
                        .to_string();
                    let own = self.shape(&at);
                    // Named again to say more about it, it stays what it was.
                    match words.next() {
                        Some("minus") => own.minus = true,
                        Some("plus") => own.minus = false,
                        _ => {}
                    }
                }
                "edge" => {
                    let n: f64 =
                        rest.parse().map_err(|_| wrong(line, "edge needs a number of pixels."))?;
                    self.shape(&at).edge = Some(n.clamp(0.5, 40.0));
                }
                "drop" => self
                    .drop(&at, rest)
                    .ok_or_else(|| wrong(line, "there is no such line in the list."))?,
                word => {
                    let Some(word) = WORDS.iter().find(|w| w.0 == word).map(|w| w.1) else {
                        return Err(wrong(
                            line,
                            "this word is not known. Words: film, key, add, hole, in, out, fine, edge, shape, drop, clear.",
                        ));
                    };
                    let drawn = Self::drawn(line, word, rest)?;
                    let own = (at.clone(), word, drawn.frame);
                    let shape = self.shape(&at);
                    if !new.contains(&own) {
                        shape.drawn.retain(|d| (d.word, d.frame) != (word, drawn.frame));
                        new.push(own);
                    }
                    shape.drawn.push(drawn);
                }
            }
        }
        self.shapes.iter_mut().for_each(|s| s.drawn.sort_by_key(|d| (d.frame, d.word)));
        Ok(())
    }

    fn drawn(line: &str, word: Word, rest: &str) -> Result<Drawn, Problem> {
        let (frame, points) = rest
            .split_once(':')
            .ok_or_else(|| wrong(line, "after the frame number a colon and points are missing."))?;
        let frame: usize = frame
            .trim()
            .parse()
            .ok()
            .filter(|f| *f > 0)
            .ok_or_else(|| wrong(line, "the frame must be a number from 1 on."))?;
        let mut reach = None;
        let mut n = Vec::new();
        for part in points.split([',', ' ', '\t', '[', ']', '(', ')']).filter(|p| !p.is_empty()) {
            if let Some((name, value)) = part.split_once('=') {
                let known =
                    matches!((name, word), ("reach" | "width", Word::Fine) | ("rough", Word::Key));
                match value.parse::<f64>() {
                    Ok(v) if known && v > 0.0 => reach = Some(v),
                    _ => {
                        return Err(wrong(
                            line,
                            "only reach=60 (fine) and rough=20 (key) can be set here.",
                        ));
                    }
                }
            } else {
                n.push(
                    part.parse::<f64>()
                        .ok()
                        .filter(|v| v.is_finite())
                        .ok_or_else(|| wrong(line, "points must be numbers: x,y x,y."))?,
                );
            }
        }
        let least = match word {
            Word::Key | Word::Add | Word::Hole => 3,
            Word::Fine => 2,
            Word::In | Word::Out => 1,
        };
        if n.len() % 2 == 1 || n.len() / 2 < least {
            return Err(wrong(
                line,
                &format!("{} needs at least {least} points, each an x and a y.", word.name()),
            ));
        }
        Ok(Drawn { word, frame, line: n.chunks(2).map(|c| [c[0], c[1]]).collect(), reach })
    }

    fn shape(&mut self, name: &str) -> &mut Shape {
        let i = self.shapes.iter().position(|s| s.name == name).unwrap_or_else(|| {
            self.shapes.push(Shape {
                name: name.into(),
                minus: false,
                edge: None,
                drawn: Vec::new(),
            });
            self.shapes.len() - 1
        });
        &mut self.shapes[i]
    }

    fn drop(&mut self, at: &str, what: &str) -> Option<()> {
        let (word, rest) = what.split_once(char::is_whitespace).unwrap_or((what, ""));
        if word == "shape" {
            let n = self.shapes.len();
            self.shapes.retain(|s| s.name != rest.trim());
            return (self.shapes.len() < n).then_some(());
        }
        let word = WORDS.iter().find(|w| w.0 == word)?.1;
        let frame: usize = rest.trim().parse().ok()?;
        let s = self.shapes.iter_mut().find(|s| s.name == at)?;
        let n = s.drawn.len();
        s.drawn.retain(|d| (d.word, d.frame) != (word, frame));
        (s.drawn.len() < n).then_some(())
    }

    fn text(&self) -> String {
        let mut out = format!(
            "# made by the roto tool; frames count from 1, points are x,y in the picture's own pixels\nfilm {}\n",
            self.film
        );
        for s in &self.shapes {
            out += &format!("shape {}{}\n", s.name, if s.minus { " minus" } else { "" });
            if let Some(e) = s.edge {
                out += &format!("edge {}\n", short(e, 2));
            }
            for d in &s.drawn {
                let points: Vec<String> = d
                    .line
                    .iter()
                    .map(|p| format!("{},{}", short(p[0], 1), short(p[1], 1)))
                    .collect();
                let set = d.reach.map_or(String::new(), |r| {
                    format!(
                        " {}={}",
                        if d.word == Word::Fine { "reach" } else { "rough" },
                        short(r, 1)
                    )
                });
                out += &format!("{} {}: {}{set}\n", d.word.name(), d.frame, points.join(" "));
            }
        }
        out
    }
}

// The work, kept between calls

/// One shape through the frames.
#[derive(Default)]
struct Followed {
    /// Frames in which it is known, in their order.
    keys: Vec<Key>,
    marks: Vec<u64>,
    /// The ways between key frames, by the frames they join and their direction.
    ways: BTreeMap<(usize, Option<usize>, bool), (u64, Way)>,
    /// Strands in each frame, and what they were made from.
    hairs: Hairs,
}

#[derive(Default)]
struct Hairs {
    mark: u64,
    mix: Option<Mix>,
    /// How many strands each way of looking showed on the first frame.
    looked: Vec<(&'static str, usize)>,
    all: BTreeMap<usize, Vec<Strand>>,
    missed: HashMap<usize, usize>,
    next: usize,
}

struct Job {
    film: u64,
    frames: Frames,
    /// The first frame of each shot.
    shots: Vec<usize>,
    shapes: Shapes,
    /// Frames already written, and what they were made from.
    written: (u64, usize),
}

static KEPT: Mutex<Vec<Job>> = Mutex::new(Vec::new());

fn mark(of: impl std::fmt::Debug) -> u64 {
    let mut h = DefaultHasher::new();
    format!("{of:?}").hash(&mut h);
    h.finish()
}

/// What is known of a shape in one frame, in the small picture.
struct Seen {
    on: Vec<bool>,
    sure: f32,
    odd: Option<([f32; 2], f32)>,
    /// How far two ways from both sides disagree, as a share of the shape.
    apart: f32,
}

/// The frames of a film, large and small.
struct Reel<'a> {
    frames: &'a Frames,
    from: usize,
    to: usize,
    times: usize,
    shots: &'a [usize],
}

impl Reel<'_> {
    /// The first and the last frame of the shot a frame lies in.
    fn shot(&self, f: usize) -> [usize; 2] {
        let i = self.shots.partition_point(|s| *s <= f);
        [
            i.checked_sub(1).map_or(self.from, |i| self.shots[i]),
            self.shots.get(i).map_or(self.to, |n| n - 1),
        ]
    }
    fn large(&self, f: usize) -> Result<Pic, Problem> {
        self.frames.get(f - self.frames.first)
    }
    fn small(&self, f: usize) -> Planes {
        let p =
            self.large(f).unwrap_or_else(|_| Pic::new(self.frames.size[0], self.frames.size[1]));
        let ([w, h], p) = (self.size().map(|v| v * self.times), Planes::of(&p));
        if [p.w, p.h] == [w, h] {
            p.smaller(self.times)
        } else {
            p.carried_on(w, h).smaller(self.times)
        }
    }
    fn size(&self) -> [usize; 2] {
        self.frames.size.map(|v| v.div_ceil(self.times))
    }
    /// How much larger than a usual film picture these are.
    fn scale(&self) -> f32 {
        (self.frames.size[0].max(self.frames.size[1]) as f32 / 1280.0).clamp(0.5, 3.0)
    }
}

impl Followed {
    /// The shot of a frame has a key frame.
    fn known(&self, f: usize, reel: &Reel) -> bool {
        let [from, to] = reel.shot(f);
        self.keys.iter().any(|k| (from..=to).contains(&k.frame))
    }

    /// Which ways are there: the key each begins at, those it knows of, its
    /// direction and where it ends. None leaves its shot.
    fn plan(&self, reel: &Reel) -> Vec<(usize, std::ops::Range<usize>, bool, usize)> {
        let n = self.keys.len();
        let at = |i: usize| self.keys[i].frame;
        let mut out = Vec::new();
        for i in 0..n {
            let [from, to] = reel.shot(at(i));
            let (onward, end) =
                match (i + 1 < n && at(i + 1) <= to).then(|| (at(i) + at(i + 1)) / 2 + OVER) {
                    Some(m) => (i..i + 2, m.min(at(i + 1) - 1)),
                    None => (i..i + 1, to),
                };
            if end > at(i) {
                out.push((i, onward, true, end));
            }
            let (back, end) = match (i > 0 && at(i - 1) >= from)
                .then(|| (at(i - 1) + at(i)) / 2 + 1 - OVER.min((at(i - 1) + at(i)) / 2))
            {
                Some(m) => (i - 1..i + 1, m.max(at(i - 1) + 1)),
                None => (i..i + 1, from),
            };
            if end < at(i) {
                out.push((i, back, false, end));
            }
        }
        out
    }

    fn name(
        &self,
        i: usize,
        near: &std::ops::Range<usize>,
        onward: bool,
    ) -> (usize, Option<usize>, bool) {
        let other = if onward { near.end - 1 } else { near.start };
        (self.keys[i].frame, (other != i).then(|| self.keys[other].frame), onward)
    }

    /// Follows the shape as far as time allows. Says whether it is through.
    fn follow(&mut self, reel: &Reel, until: Instant) -> bool {
        let get = |f: usize| Sizes::of(reel.small(f));
        let plan = self.plan(reel);
        let names: Vec<_> =
            plan.iter().map(|(i, near, onward, _)| self.name(*i, near, *onward)).collect();
        self.ways.retain(|n, _| names.contains(n));
        for ((i, near, _, end), name) in plan.into_iter().zip(names) {
            let own = mark((&self.marks[near.clone()], name));
            let way = self.ways.entry(name).or_default();
            if way.0 != own {
                *way = (own, Way::default());
            }
            if !way.1.go(&get, &self.keys[near.clone()], i - near.start, end, until) {
                return false;
            }
        }
        true
    }

    fn at(&self, f: usize, reel: &Reel) -> Option<Seen> {
        if let Some(k) = self.keys.iter().find(|k| k.frame == f) {
            return Some(Seen { on: k.on.clone(), sure: 1.0, odd: None, apart: 0.0 });
        }
        let [w, h] = reel.size();
        if !self.keys.is_empty() && !self.known(f, reel) {
            return Some(Seen { on: vec![false; w * h], sure: 1.0, odd: None, apart: 0.0 });
        }
        let mut found = Vec::new();
        for (i, near, onward, end) in self.plan(reel) {
            let Some(s) = self.ways.get(&self.name(i, &near, onward)).and_then(|w| w.1.0.get(&f))
            else {
                continue;
            };
            if (onward && f <= end) || (!onward && f >= end) {
                // How much it counts: less where the other way takes over.
                let left = if near.len() == 1 { 9 } else { f.abs_diff(end) };
                found.push((s, (left as f32 + 0.5).min(2.0 * OVER as f32 + 1.5)));
            }
        }
        match found[..] {
            [] => None,
            [(s, _)] => Some(Seen { on: s.on.clone(), sure: s.sure, odd: s.odd, apart: 0.0 }),
            [(a, ka), (b, kb), ..] => {
                let off = a.on.iter().zip(&b.on).filter(|(a, b)| a != b).count() as f32;
                let all = a.on.iter().filter(|a| **a).count().max(1) as f32;
                let on = blended(&a.on, &b.on, w, h, kb / (ka + kb));
                Some(Seen { on, sure: a.sure.min(b.sure), odd: a.odd.or(b.odd), apart: off / all })
            }
        }
    }

    /// Where a place of one frame lies in the next (or the one before), as the
    /// thing itself moves, in the small picture.
    fn carry(&self, f: usize, g: usize, p: [f32; 2]) -> Option<[f32; 2]> {
        let (a, b) = (f.min(g), f.max(g));
        let own = |d: &Option<[Drift; 2]>, same: bool| match d {
            None => p,
            Some([d, _]) => {
                let v = if same { d.at(p[0], p[1]) } else { d.back(p[0], p[1]).map(|v| -v) };
                [p[0] + v[0], p[1] + v[1]]
            }
        };
        self.ways.iter().find_map(|((_, _, onward), (_, way))| {
            let (s, _) = (
                way.0.get(if *onward { &b } else { &a })?,
                way.0.get(if *onward { &a } else { &b })?,
            );
            // The step into a frame says how it came there.
            Some(own(&s.drift, *onward == (g > f)))
        })
    }

    /// What strands are made from: when it changes they are looked for anew.
    fn said(&self, shape: &Shape, reel: &Reel) -> u64 {
        mark((&shape.drawn, &self.marks, reel.from, reel.to))
    }

    /// The line along loose hair in each frame.
    fn fine(&self, shape: &Shape, reel: &Reel) -> Fine {
        let said: Vec<&Drawn> = shape.drawn.iter().filter(|d| d.word == Word::Fine).collect();
        let mut out = Fine::new();
        let k = reel.times as f32;
        for d in &said {
            let [from, to] = reel.shot(d.frame);
            let next = said
                .iter()
                .map(|o| o.frame)
                .filter(|f| *f > d.frame)
                .min()
                .unwrap_or(to + 1)
                .min(to + 1);
            let first = said.iter().all(|o| o.frame >= d.frame || o.frame < from);
            let reach = d.reach.unwrap_or(f64::from(85.0 * reel.scale()));
            let mut go = |to: usize| {
                let mut line = d.line.clone();
                let mut f = d.frame;
                loop {
                    out.entry(f).or_default().push((line.clone(), reach));
                    if f == to {
                        return;
                    }
                    let g = if to > f { f + 1 } else { f - 1 };
                    for p in &mut line {
                        let small = p.map(|v| v as f32 / k - 0.5);
                        if let Some(q) = self.carry(f, g, small) {
                            *p = q.map(|v| f64::from((v + 0.5) * k));
                        }
                    }
                    f = g;
                }
            };
            go((next - 1).max(d.frame));
            if first && d.frame > from {
                // The frame of the line itself is there already.
                let mut line = d.line.clone();
                for g in (from..d.frame).rev() {
                    for p in &mut line {
                        let small = p.map(|v| v as f32 / k - 0.5);
                        if let Some(q) = self.carry(g + 1, g, small) {
                            *p = q.map(|v| f64::from((v + 0.5) * k));
                        }
                    }
                    out.entry(g).or_default().push((line.clone(), reach));
                }
            }
        }
        out
    }
}

/// For each frame the lines along which single hairs are looked for, and how
/// far from them.
type Fine = BTreeMap<usize, Vec<(Vec<P>, f64)>>;

/// One frame at its full size with all that strands and soft edges need.
struct Scene {
    is: Planes,
    deep: Field,
    /// How much each pixel lies in a place with fine hair, 0 to 1.
    fine: Option<Vec<f32>>,
    /// How far outside strands reach.
    reach: f32,
}

/// One frame as strands are looked for in it.
struct Looked {
    only: Vec<bool>,
    sides: Sides,
    mix: Mix,
    /// How many strands each colour shows, when that was asked here.
    shown: Vec<(&'static str, usize)>,
    look: Look,
}

impl Scene {
    fn of(
        reel: &Reel,
        f: usize,
        on: &[bool],
        fine: Option<&Vec<(Vec<P>, f64)>>,
    ) -> Result<Self, Problem> {
        let is = Planes::of(&reel.large(f)?);
        let [w, h] = reel.size();
        let deep = enlarged(&depth(on, w, h), [w, h], reel.times, [is.w, is.h]);
        let reach = fine.map_or(0.0, |l| l.iter().map(|l| l.1).fold(0.0, f64::max)) as f32;
        let fine = fine.map(|lines| {
            let one = |i: usize| {
                if deep.v[i] > 20.0 || deep.v[i] < -reach - 14.0 {
                    return 0.0;
                }
                let p = [(i % is.w) as f64 + 0.5, (i / is.w) as f64 + 0.5];
                lines
                    .iter()
                    .map(|(l, r)| {
                        ((r * 1.15 - from_line(p, l, false).0) / (r * 0.3)).clamp(0.0, 1.0) as f32
                    })
                    .fold(0.0, f32::max)
            };
            (0..is.w * is.h).map(one).collect()
        });
        Ok(Self { is, deep, fine, reach })
    }

    /// What strands of this frame are looked for in. `hairs` says in which mix
    /// of the colours; the first frame finds that out.
    fn looked(&self, mix: Option<Mix>) -> Option<Looked> {
        let only: Vec<bool> = self.fine.as_ref()?.iter().map(|f| *f > 0.0).collect();
        let sides = Sides::of(&self.is, &self.deep, 3.0, 3.0);
        let (mix, shown) = match mix {
            Some(m) => (m, Vec::new()),
            None => {
                self.best(&Zone { deep: &self.deep, reach: self.reach, only: Some(&only) }, &sides)
            }
        };
        let look = Look::of(&self.is, &self.deep, &sides, mix.of, self.reach);
        Some(Looked { only, sides, mix, shown, look })
    }

    /// Strands of this frame: those of the frame before, laid on again, and
    /// new ones.
    fn strands(
        &self,
        l: &Looked,
        hairs: &mut Hairs,
        known: &[Strand],
        to: &(dyn Fn(P) -> P + Sync),
        scale: f32,
    ) -> Vec<Strand> {
        let Looked { sides, look, .. } = l;
        let zone = Zone { deep: &self.deep, reach: self.reach, only: Some(&l.only) };
        let first = hairs.mix.is_none();
        if first {
            (hairs.mix, hairs.looked) = (Some(l.mix), l.shown.clone());
        }
        let mut stay = Vec::new();
        if !known.is_empty() {
            let lines = Lines::of(&look.seen, &zone);
            for (s, new) in known.iter().zip(shared(known.len(), |i| lines.carried(&known[i], to)))
            {
                let gone = hairs.missed.entry(s.id).or_default();
                *gone = if new.clear > strand::LEAST[0] { 0 } else { *gone + 1 };
                let out = new.line.iter().filter(|p| self.deep.at(p[0], p[1]) < -1.0).count() * 3
                    > new.line.len();
                if *gone <= 2 && out {
                    stay.push(new);
                }
            }
            stay = strand::apart(stay, self.is.w, self.is.h);
        }
        let rounds = if first { 3 } else { 1 };
        let mut all = Lines::every(&look.seen, &zone, stay, rounds, 3.0 * scale.max(1.0));
        for s in all.iter_mut().filter(|s| s.id == 0) {
            s.id = hairs.next;
            hairs.next += 1;
        }
        matte::coloured(&mut all, &self.is, sides, look, &self.deep);
        all
    }

    /// Looks in red, green, blue, light and their best mix, and says in which
    /// one the most strands show.
    fn best(&self, zone: &Zone, sides: &Sides) -> (Mix, Vec<(&'static str, usize)>) {
        let grain = strand::grain(&self.is, |i| self.deep.v[i] < -4.0);
        let near: Vec<usize> =
            (0..self.is.w * self.is.h).filter(|i| zone.has(*i)).step_by(7).collect();
        let mean = |side: usize| {
            let mut m = [0f32; 3];
            for i in &near {
                let c = sides.colour(side, i % self.is.w, i / self.is.w);
                (0..3).for_each(|k| m[k] += c[k] / near.len() as f32);
            }
            m
        };
        let all = strand::mixes(mean(0), mean(1), &grain);
        let long = shared(all.len(), |i| {
            let m = &all[i];
            let look = Look::of(&self.is, &self.deep, sides, m.of, self.reach);
            let s = Lines::of(&look.seen, zone).strands(zone, &[], strand::LEAST[1]);
            (s.len(), s.iter().filter(|s| s.rooted).map(Strand::long).sum::<f64>())
        });
        let best = (0..all.len()).max_by(|a, b| long[*a].1.total_cmp(&long[*b].1)).unwrap_or(4);
        (all[best], all.iter().zip(&long).map(|(m, l)| (m.name, l.0)).collect())
    }

    fn cut(&self, edge: f32, scale: f32, strands: &[Strand]) -> Matte {
        let near = |i: usize| self.fine.as_ref().map_or(0.0, |f| f[i]);
        let (inner, outer) = (5.0 * scale, 13.0 * scale);
        let at = |i: usize| {
            let k = near(i);
            [edge + (inner - edge).max(0.0) * k, edge + (outer - edge).max(0.0) * k, edge]
        };
        let sides = Sides::of(
            &self.is,
            &self.deep,
            3.0,
            if self.fine.is_some() { outer } else { edge + 1.0 },
        );
        matte::matte(&self.is, &self.deep, &sides, Edge { at: &at, grain: 9.0 }, strands)
    }
}

impl Hairs {
    /// Strands as they are drawn: those seen only for a moment are left out,
    /// thickness is calm over time, and they come and go softly.
    fn drawn(&self, f: usize, from: usize, to: usize) -> Vec<Strand> {
        let Some(now) = self.all.get(&f) else { return Vec::new() };
        let has =
            |g: usize, id: usize| self.all.get(&g).and_then(|v| v.iter().find(|s| s.id == id));
        let whole = to - from >= 5;
        now.iter()
            .filter_map(|s| {
                let run = |back: bool| {
                    let mut n = 0;
                    while n < 3 {
                        let g = if back { f.checked_sub(n + 1) } else { Some(f + n + 1) };
                        match g {
                            Some(g) if (from..=to).contains(&g) => {
                                if has(g, s.id).is_none() {
                                    break;
                                }
                                n += 1;
                            }
                            _ => return 3,
                        }
                    }
                    n
                };
                let (before, after) = (run(true), run(false));
                if whole && before + after < 2 {
                    return None;
                }
                let k = if whole { [0.4, 0.75, 1.0, 1.0][before.min(after)] } else { 1.0 };
                let mut out = s.clone();
                let n = s.line.len();
                let sides: Vec<&Strand> = [f.checked_sub(1), Some(f + 1)]
                    .into_iter()
                    .flatten()
                    .filter_map(|g| has(g, s.id))
                    .collect();
                for (i, w) in out.wide.iter_mut().enumerate() {
                    let t = i as f64 / (n - 1) as f64;
                    let sum = *w * 2.0 + sides.iter().map(|o| o.at(t).2).sum::<f32>();
                    *w = sum / (2.0 + sides.len() as f32) * k;
                }
                Some(out)
            })
            .collect()
    }
}

/// A frame cut out by all shapes together.
struct Cut {
    on: Vec<f32>,
    colour: Planes,
    /// Each strand's line.
    strands: Vec<Vec<P>>,
    /// How many strands each colour showed, when that was asked here.
    looked: Vec<(&'static str, usize)>,
}

/// All shapes through all frames.
type Shapes = HashMap<String, Followed>;

/// Cuts out one frame; `None` while it is not followed that far.
fn cut(
    shapes: &Shapes,
    list: &List,
    reel: &Reel,
    f: usize,
    fine: &[Fine],
) -> Result<Option<Cut>, Problem> {
    let mut out: Option<Cut> = None;
    let mut order: Vec<usize> = (0..list.shapes.len()).collect();
    order.sort_by_key(|i| list.shapes[*i].minus);
    for i in order {
        let (shape, fine) = (&list.shapes[i], &fine[i]);
        let Some(own) = shapes.get(&shape.name) else { return Ok(None) };
        let Some(seen) = own.at(f, reel) else { return Ok(None) };
        if !seen.on.contains(&true) {
            // It is not in this frame.
            continue;
        }
        let scene = Scene::of(reel, f, &seen.on, fine.get(&f))?;
        let known = own.hairs.mark == own.said(shape, reel);
        let last = own.hairs.all.keys().next_back().copied().filter(|l| known && f <= *l);
        let mut looked = Vec::new();
        let strands = if let Some(last) = last {
            let [from, to] = reel.shot(f);
            own.hairs.drawn(f, from, to.min(last))
        } else if scene.fine.is_some() {
            // Only looked at: found in this frame alone.
            let mut once = Hairs { next: 1, ..Hairs::default() };
            let all =
                scene.looked(None).map(|l| scene.strands(&l, &mut once, &[], &|p| p, reel.scale()));
            looked = once.looked;
            all.unwrap_or_default()
        } else {
            Vec::new()
        };
        let edge = shape.edge.map_or(2.5 * reel.scale(), |e| e as f32);
        let m = scene.cut(edge, reel.scale(), &strands);
        let lines = strands.into_iter().map(|s| s.line);
        match &mut out {
            None if shape.minus => {}
            None => {
                out = Some(Cut { on: m.on, colour: m.colour, strands: lines.collect(), looked })
            }
            Some(o) if shape.minus => o.on.iter_mut().zip(&m.on).for_each(|(a, b)| *a *= 1.0 - b),
            Some(o) => {
                for i in 0..o.on.len() {
                    let (a, b) = (o.on[i], m.on[i] * (1.0 - o.on[i]));
                    if b > 0.0 {
                        let (c, d) = (o.colour.px(i), m.colour.px(i));
                        o.colour.put(i, std::array::from_fn(|k| (c[k] * a + d[k] * b) / (a + b)));
                        o.on[i] = a + b;
                    }
                }
                o.strands.extend(lines);
            }
        }
    }
    let [w, h] = reel.frames.size;
    let nothing = || Cut {
        on: vec![0.0; w * h],
        colour: Planes::new(w, h),
        strands: Vec::new(),
        looked: Vec::new(),
    };
    Ok(Some(out.unwrap_or_else(nothing)))
}

/// The key frames that are drawn, and those that strokes make out of what was
/// followed so far.
fn keys(own: &mut Followed, shape: &Shape, reel: &Reel, until: Instant) -> Result<bool, Problem> {
    let [w, h] = reel.size();
    let k = reel.times as f64;
    let at = |l: &[P]| l.iter().map(|p| [p[0] / k, p[1] / k]).collect::<Vec<P>>();
    let on_frame =
        |f: usize, word: Word| shape.drawn.iter().filter(move |d| d.frame == f && d.word == word);
    let strokes = |f: usize| -> Vec<(usize, bool)> {
        let one = |word: Word, yes: bool| {
            on_frame(f, word)
                .flat_map(|d| follow::stroke(&at(&d.line), w, h))
                .map(move |i| (i, yes))
                .collect::<Vec<_>>()
        };
        let mut all = one(Word::In, true);
        all.extend(one(Word::Out, false));
        all
    };
    let mut frames: Vec<usize> =
        shape.drawn.iter().filter(|d| d.word == Word::Key).map(|d| d.frame).collect();
    frames.dedup();
    let place =
        |own: &mut Followed, f: usize, said: u64, make: &mut dyn FnMut(&Sizes) -> Vec<bool>| {
            let i = own.keys.partition_point(|k| k.frame < f);
            let there = own.keys.get(i).is_some_and(|k| k.frame == f);
            if there && own.marks[i] == said {
                return;
            }
            if there {
                own.keys.remove(i);
                own.marks.remove(i);
            }
            let is = Sizes::of(reel.small(f));
            let on = make(&is);
            own.keys.insert(i, Key::new(f, is, on));
            own.marks.insert(i, said);
        };
    // The frames that show what goes along with a thing: some just after and
    // some just before.
    let round = |f: usize| -> Vec<Sizes> {
        let [from, to] = reel.shot(f);
        [f + 1, f + 3, f.wrapping_sub(1), f.wrapping_sub(3)]
            .into_iter()
            .filter(|k| (from..=to).contains(k))
            .map(|k| Sizes::of(reel.small(k)))
            .collect()
    };
    let mended: Vec<usize> = {
        let mut m: Vec<usize> = shape
            .drawn
            .iter()
            .filter(|d| matches!(d.word, Word::In | Word::Out))
            .map(|d| d.frame)
            .filter(|f| !frames.contains(f))
            .collect();
        m.dedup();
        m
    };
    // Keys that are no longer in the list go.
    let mut i = 0;
    while i < own.keys.len() {
        let f = own.keys[i].frame;
        if frames.contains(&f) || mended.contains(&f) {
            i += 1;
        } else {
            own.keys.remove(i);
            own.marks.remove(i);
        }
    }
    for f in &frames {
        let said: Vec<&Drawn> =
            shape.drawn.iter().filter(|d| d.frame == *f && d.word != Word::Fine).collect();
        let rough = on_frame(*f, Word::Key)
            .find_map(|d| d.reach)
            .unwrap_or(0.0155 * reel.frames.size[0].max(reel.frames.size[1]) as f64);
        place(own, *f, mark(&said), &mut |is| {
            let mut on = vec![false; w * h];
            for (word, yes) in [(Word::Key, true), (Word::Add, true), (Word::Hole, false)] {
                for d in on_frame(*f, word) {
                    follow::held(&at(&d.line), w, h)
                        .iter()
                        .zip(&mut on)
                        .filter(|(i, _)| **i)
                        .for_each(|(_, o)| *o = yes);
                }
            }
            follow::keyed(is, &on, (rough / k).max(2.0) as f32, &strokes(*f), &|| round(*f))
        });
    }
    for f in &mended {
        let said: Vec<&Drawn> =
            shape.drawn.iter().filter(|d| d.frame == *f && d.word != Word::Fine).collect();
        // It rests on what the other keys say, so it changes with them.
        let others: Vec<u64> = own
            .keys
            .iter()
            .zip(&own.marks)
            .filter(|(k, _)| k.frame != *f && !mended.contains(&k.frame))
            .map(|k| *k.1)
            .collect();
        let said = mark((&said, &others));
        if own.keys.iter().zip(&own.marks).any(|(k, m)| k.frame == *f && *m == said) {
            continue;
        }
        if let Some(i) = own.keys.iter().position(|k| k.frame == *f) {
            own.keys.remove(i);
            own.marks.remove(i);
        }
        if !own.known(*f, reel) {
            let why =
                "this frame lies in another shot than every outline; give it a key of its own.";
            return Err(wrong(&format!("in or out {f}"), why));
        }
        if !own.follow(reel, until) {
            return Ok(false);
        }
        let Some(seen) = own.at(*f, reel) else {
            return Err(wrong(
                &format!("frame {f}"),
                "strokes lie outside the frames that are looked at.",
            ));
        };
        place(own, *f, said, &mut |is| {
            follow::keyed(is, &seen.on, 2.5, &strokes(*f), &|| round(*f))
        });
    }
    Ok(true)
}

/// Strands through all frames, as far as time allows.
fn hairs(
    own: &mut Followed,
    shape: &Shape,
    reel: &Reel,
    fine: &Fine,
    until: Instant,
) -> Result<bool, Problem> {
    let own_mark = own.said(shape, reel);
    let mut state = std::mem::take(&mut own.hairs);
    if state.mark != own_mark {
        state = Hairs { mark: own_mark, next: 1, ..Hairs::default() };
    }
    let mut next = state.all.keys().next_back().map_or(reel.from, |f| f + 1);
    while next <= reel.to && Instant::now() < until {
        let shot = reel.shot(next);
        if shot[0] == next {
            state.mix = None;
        }
        // A few frames are made ready side by side; strands go from one to the
        // next.
        let many = if state.mix.is_none() { 1 } else { HANDS.min(shot[1] + 1 - next) };
        let mix = state.mix;
        let ready = shared(many, |i| -> Result<Option<(Scene, Looked)>, Problem> {
            let Some(seen) = own.at(next + i, reel) else { return Ok(None) };
            let scene = Scene::of(reel, next + i, &seen.on, fine.get(&(next + i)))?;
            Ok(scene.looked(mix).map(|l| (scene, l)))
        });
        for r in ready {
            let f = next;
            let now = if let Some((scene, looked)) = r? {
                let known =
                    state.all.get(&(f - 1)).filter(|_| f > shot[0]).cloned().unwrap_or_default();
                let k = reel.times as f32;
                let to = |p: P| {
                    let small = p.map(|v| v as f32 / k - 0.5);
                    own.carry(f - 1, f, small)
                        .map_or(p, |q| add(p, [0, 1].map(|n| f64::from((q[n] - small[n]) * k))))
                };
                scene.strands(&looked, &mut state, &known, &to, reel.scale())
            } else {
                Vec::new()
            };
            state.all.insert(f, now);
            next += 1;
        }
    }
    own.hairs = state;
    Ok(next > reel.to)
}

// What is shown

/// A plain colour that is far from both the thing and its ground.
fn apart_from(cut: &Cut, is: &Pic) -> [f32; 3] {
    let mut mean = [[0f32; 4]; 2];
    for (i, a) in cut.on.iter().enumerate().step_by(7) {
        let c = is.px[i];
        let m = &mut mean[usize::from(*a < 0.5)];
        (0..3).for_each(|k| m[k] += f32::from(c[k]));
        m[3] += 1.0;
    }
    let mean = mean.map(|m| [0, 1, 2].map(|k| m[k] / m[3].max(1.0)));
    let far = |c: &[f32; 3]| {
        mean.iter()
            .map(|m| (0..3).map(|k| (m[k] - c[k]).powi(2)).sum::<f32>())
            .fold(f32::MAX, f32::min)
    };
    let all =
        [[70.0, 150.0, 90.0], [190.0, 80.0, 170.0], [70.0, 110.0, 200.0], [225.0, 150.0, 60.0]];
    all.into_iter().max_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(all[0])
}

/// Picture, mask and result of one frame: the mask as a green veil with its
/// edge and each strand as a line.
fn three(is: &Pic, cut: &Cut, ground: [f32; 3], view: &View) -> [Pic; 3] {
    const EDGE: [u8; 4] = [255, 60, 200, 255];
    let (w, h) = (is.w, is.h);
    let (mut veil, mut alone) = (is.clone(), is.clone());
    for i in 0..w * h {
        let (x, y, a) = (i % w, i / w, cut.on[i]);
        let own = cut.colour.px(i);
        let (v, c) = (&mut veil.px[i], &mut alone.px[i]);
        let green = [40.0, 225.0, 110.0];
        for k in 0..3 {
            v[k] = (f32::from(v[k]) * (1.0 - 0.45 * a) + green[k] * 0.45 * a) as u8;
            c[k] = (own[k] * a + ground[k] * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
        }
        c[3] = 255;
        let other = |j: usize| cut.on[j] < 0.5;
        if a >= 0.5
            && ((x > 0 && other(i - 1))
                || (x + 1 < w && other(i + 1))
                || (y > 0 && other(i - w))
                || (y + 1 < h && other(i + w)))
        {
            *v = EDGE;
        }
    }
    let mut veil = view.of(&veil);
    for s in &cut.strands {
        let line: Vec<[f32; 2]> = s.iter().map(|p| view.put(*p)).collect();
        canvas::line(&mut veil, &line, false, 1.0, EDGE);
    }
    [view.of(is), veil, view.of(&alone)]
}

/// Which frames deserve a look, and why, the worst first.
fn doubtful(own: &Followed, reel: &Reel) -> Vec<(usize, f32, String)> {
    let k = reel.times as f32;
    let seen: Vec<(usize, Seen)> =
        (reel.from..=reel.to).filter_map(|f| own.at(f, reel).map(|s| (f, s))).collect();
    let mut sure: Vec<f32> = seen.iter().filter(|s| s.1.sure < 1.0).map(|s| s.1.sure).collect();
    sure.sort_by(f32::total_cmp);
    let usual = sure.get(sure.len() / 2).copied().unwrap_or(1.0);
    let many = |s: &Seen| s.on.iter().filter(|o| **o).count() as f32;
    let mut out: Vec<(usize, f32, String)> = Vec::new();
    for (i, (f, s)) in seen.iter().enumerate() {
        let before = if i > 0 && *f > reel.shot(*f)[0] { many(&seen[i - 1].1) } else { many(s) };
        let grown = many(s) / before.max(1.0) - 1.0;
        let mut why = Vec::new();
        if let Some((at, share)) = s.odd.filter(|o| o.1 > 0.006) {
            why.push((
                1.0 + share * 20.0,
                format!(
                    "something new came in at {:.0},{:.0}",
                    (at[0] + 0.5) * k,
                    (at[1] + 0.5) * k
                ),
            ));
        }
        if grown.abs() > 0.10 {
            why.push((
                grown.abs() * 8.0,
                format!(
                    "the shape {} by {:.0} % at once",
                    if grown > 0.0 { "grows" } else { "shrinks" },
                    grown.abs() * 100.0
                ),
            ));
        }
        if s.apart > 0.05 {
            why.push((
                s.apart * 12.0,
                format!("the ways from the two keys differ by {:.0} %", s.apart * 100.0),
            ));
        }
        if s.sure < usual * 0.7 {
            why.push(((usual - s.sure) * 3.0, "the edge is hard to tell here".into()));
        }
        if let Some(worst) = why.iter().map(|w| w.0).reduce(f32::max) {
            out.push((*f, worst, why.into_iter().map(|w| w.1).collect::<Vec<_>>().join("; ")));
        }
    }
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    // One for each place in time.
    let mut few: Vec<(usize, f32, String)> = Vec::new();
    for o in out {
        if few.iter().all(|f| f.0.abs_diff(o.0) > 4) && few.len() < 6 {
            few.push(o);
        }
    }
    few
}

fn run(a: &Args, place: &Place) -> Result<Answer, Problem> {
    let until = Instant::now() + TIME;
    let name = a.text("list").unwrap_or_default();
    let path = place.write(name, &[".roto.txt"], true)?;
    let mut list = List::default();
    if let Ok(old) = std::fs::read_to_string(&path) {
        list.take(&old)?;
    }
    if let Some(new) = a.text("commands") {
        list.take(new)?;
    }
    if list.film.is_empty() {
        return Err(Problem::new(
            "bad_command",
            "The list does not name a film yet.",
            "Add a line `film clip.mp4`, or a folder or pattern of pictures.",
        ));
    }
    list.shapes.retain(|s| !s.drawn.is_empty());
    let bare = list.shapes.iter().find(|s| !s.drawn.iter().any(|d| d.word == Word::Key));
    if list.shapes.is_empty() || bare.is_some() {
        let which =
            bare.map_or("There is no shape yet: it".into(), |s| format!("Shape {}", s.name));
        return Err(Problem::new(
            "bad_command",
            format!("{which} needs a rough outline on one frame."),
            "Look at a frame with motion_look or picture_look and its rulers, then add `key 1: x,y x,y ...`.",
        ));
    }
    // The film, kept open from the last call.
    let whole = |n: &str| a.number(n).map(|v| v.max(1.0) as usize);
    let (from, to) = (whole("from").unwrap_or(1), whole("to"));
    let film = {
        let age = place
            .read(&list.film)
            .ok()
            .and_then(|p| std::fs::metadata(p).ok())
            .map(|m| (m.len(), m.modified().ok()));
        mark((&place.folder, name, &list.film, from, to, age))
    };
    let kept = {
        let mut all = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        all.iter().position(|j| j.film == film).map(|i| all.remove(i))
    };
    let mut job = match kept {
        Some(j) => j,
        None => {
            let frames = Frames::open(place, &[&list.film], Some(from), to)?;
            too_many(&frames)?;
            let shots = shots(&frames)?;
            Job { film, frames, shots, shapes: Shapes::new(), written: (0, 0) }
        }
    };
    let answer = work(a, place, &list, &path, &mut job, until);
    let mut all = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    all.push(job);
    while all.len() > 2 {
        all.remove(0);
    }
    answer
}

fn too_many(frames: &Frames) -> Result<(), Problem> {
    if frames.count <= MOST {
        return Ok(());
    }
    let m = format!("{} frames are too many at once.", frames.count);
    Err(Problem::new(
        "too_long",
        m,
        format!("Give from and to: at most {MOST} frames, best one shot without a cut."),
    ))
}

fn work(
    a: &Args,
    place: &Place,
    list: &List,
    path: &Path,
    job: &mut Job,
    until: Instant,
) -> Result<Answer, Problem> {
    let size = job.frames.size;
    let (from, to) = (job.frames.first, job.frames.first + job.frames.count - 1);
    let drawn = || list.shapes.iter().flat_map(|s| &s.drawn);
    if let Some(d) = drawn().find(|d| !(from..=to).contains(&d.frame)) {
        let m = format!("`{} {}` lies outside the frames {from} to {to}.", d.word.name(), d.frame);
        return Err(Problem::new(
            "bad_value",
            m,
            "Give from and to so that every line of the list lies within, or drop it.",
        ));
    }
    let outside =
        |p: &&P| (0..2).any(|k| p[k] < -0.2 * size[k] as f64 || p[k] > 1.2 * size[k] as f64);
    if let Some(p) = drawn().flat_map(|d| &d.line).find(outside) {
        let m = format!(
            "{},{} lies far outside the picture of {} by {}.",
            short(p[0], 0),
            short(p[1], 0),
            size[0],
            size[1]
        );
        return Err(Problem::new(
            "bad_value",
            m,
            "Points are in the picture's own pixels, as the rulers show them.",
        ));
    }
    store(path, list.text().as_bytes())?;
    let Job { frames, shapes, written, shots, .. } = job;
    let reel = Reel { frames, from, to, times: follow::times(size), shots };
    shapes.retain(|n, _| list.shapes.iter().any(|s| s.name == *n));
    let mut through = true;
    for s in &list.shapes {
        let own = shapes.entry(s.name.clone()).or_default();
        through = through && keys(own, s, &reel, until)? && own.follow(&reel, until);
    }
    let fine: Vec<Fine> = list
        .shapes
        .iter()
        .map(|s| shapes.get(&s.name).map(|o| o.fine(s, &reel)).unwrap_or_default())
        .collect();
    let out = a.text("out").map(|o| o.trim().trim_end_matches(['/', '\\']).to_string());
    let mut hairy = true;
    if out.is_some() && through {
        for (s, fine) in list.shapes.iter().zip(&fine).filter(|(_, f)| !f.is_empty()) {
            if let Some(own) = shapes.get_mut(&s.name) {
                hairy = hairy && hairs(own, s, &reel, fine, until)?;
            }
        }
    }
    let shapes = &*shapes;
    let mut answer = shown(a, list, &reel, shapes, &fine)?;
    answer.fact("frames", format!("{from} to {to} of {}", reel.frames.all));
    if let [_, more @ ..] = reel.shots
        && !more.is_empty()
    {
        answer.fact("other_shots_begin_at", json!(more));
        let bare: Vec<usize> = reel
            .shots
            .iter()
            .copied()
            .filter(|f| !shapes.values().any(|o| o.known(*f, &reel)))
            .collect();
        if !bare.is_empty() && through {
            let m = format!(
                "Nothing is cut out in the shot from frame {}: it has no outline. Give it a key of its own, or leave it out with from and to.",
                bare[0]
            );
            answer.say("note", &m);
        }
    }
    let all = to + 1 - from;
    let so_far = |answer: &mut Answer, what: &str, n: usize| {
        answer.fact("so_far", format!("{what} {n} of {all} frames"));
        answer.fact(
            "go_on",
            "Not finished: call roto again with the same values but without commands to go on.",
        );
    };
    if !through {
        let n = (from..=to)
            .filter(|f| {
                list.shapes
                    .iter()
                    .all(|s| shapes.get(&s.name).is_some_and(|o| o.at(*f, &reel).is_some()))
            })
            .count();
        so_far(&mut answer, "followed through", n);
    } else if !hairy {
        let n = shapes.values().map(|o| o.hairs.all.len()).filter(|n| *n > 0).min().unwrap_or(0);
        so_far(&mut answer, "each hair followed through", n);
    } else if let Some(out) = out {
        let what = mark((list.text(), &out, from, to));
        if written.0 != what {
            *written = (what, 0);
        }
        // Whatever time is left, some are written at every call.
        let until = until.max(Instant::now() + Duration::from_secs(10));
        while written.1 < all && Instant::now() < until {
            let some = (all - written.1).min(HANDS * 2);
            let done = shared(some, |i| {
                saved(a, place, list, &reel, shapes, from + written.1 + i, &fine, &out)
            });
            done.into_iter().collect::<Result<Vec<_>, _>>()?;
            written.1 += some;
        }
        let name = |n: usize| format!("{n:04}.png");
        answer.fact("files", json!({ "mask": format!("{out}/mask/{} to {}", name(from), name(from + written.1 - 1)), "cut": format!("{out}/cut/{} to {}", name(from), name(from + written.1 - 1)) }));
        if written.1 < all {
            so_far(&mut answer, "written", written.1);
        }
    }
    Ok(answer)
}

/// Writes one frame's mask and cut-out.
#[allow(clippy::too_many_arguments)]
fn saved(
    a: &Args,
    place: &Place,
    list: &List,
    reel: &Reel,
    shapes: &Shapes,
    f: usize,
    fine: &[Fine],
    out: &str,
) -> Result<(), Problem> {
    let Some(cut) = cut(shapes, list, reel, f, fine)? else { return Ok(()) };
    let [w, h] = reel.frames.size;
    let solid = |i: usize| (cut.on[i] * 255.0).round() as u8;
    let mask = (0..w * h).map(|i| [solid(i), solid(i), solid(i), 255]).collect();
    let alone = (0..w * h).map(|i| {
        let c = cut.colour.px(i).map(|v| v.round().clamp(0.0, 255.0) as u8);
        if solid(i) == 0 { [0; 4] } else { [c[0], c[1], c[2], solid(i)] }
    });
    for (what, px) in [("mask", mask), ("cut", alone.collect::<Vec<_>>())] {
        let to = place.write(&format!("{out}/{what}/{f:04}.png"), &[".png"], a.flag("replace"))?;
        store(&to, &frame(&Pic { w, h, px })?)?;
    }
    Ok(())
}

/// The frames that were asked for, or those most in doubt, side by side.
fn shown(
    a: &Args,
    list: &List,
    reel: &Reel,
    shapes: &Shapes,
    fine: &[Fine],
) -> Result<Answer, Problem> {
    let mut answer = Answer::default();
    // While hairs are followed only what is through is shown.
    let done = |s: &Shape, f: usize| {
        let last = shapes
            .get(&s.name)
            .filter(|o| o.hairs.mark == o.said(s, reel))
            .and_then(|o| o.hairs.all.keys().next_back().copied());
        last.is_none_or(|l| f <= l)
    };
    let there: Vec<usize> = (reel.from..=reel.to)
        .filter(|f| {
            list.shapes.iter().all(|s| {
                done(s, *f) && shapes.get(&s.name).is_some_and(|o| o.at(*f, reel).is_some())
            })
        })
        .collect();
    // Shots without an outline are only shown when they are asked for.
    let with: Vec<usize> =
        there.iter().copied().filter(|f| shapes.values().any(|o| o.known(*f, reel))).collect();
    let mut doubt: Vec<(usize, f32, String)> = Vec::new();
    for s in &list.shapes {
        for (f, much, why) in shapes.get(&s.name).map(|o| doubtful(o, reel)).unwrap_or_default() {
            let why = if list.shapes.len() > 1 { format!("{}: {why}", s.name) } else { why };
            match doubt.iter_mut().find(|d| d.0 == f) {
                Some(d) => (d.1, d.2) = (d.1.max(much), format!("{}; {why}", d.2)),
                None => doubt.push((f, much, why)),
            }
        }
    }
    doubt.sort_by(|a, b| b.1.total_cmp(&a.1));
    doubt.truncate(8);
    let mut frames: Vec<usize> = a.numbers("show").iter().map(|v| v.max(0.0) as usize).collect();
    if let Some(f) = frames.iter().find(|f| !(reel.from..=reel.to).contains(f)) {
        return Err(a.wrong(
            "show",
            format!("Frame {f} is not among {} to {}.", reel.from, reel.to),
            "Name frames within from and to.",
        ));
    }
    let asked = !frames.is_empty();
    if !asked {
        frames = doubt.iter().take(3).map(|d| d.0).collect();
        // And some spread evenly over all.
        let last = with.len().saturating_sub(1);
        for k in [last, 0, last / 2, last / 4, last * 3 / 4] {
            let Some(f) = with.get(k) else { break };
            if frames.len() < 4 && frames.iter().all(|g| g.abs_diff(*f) > 2) {
                frames.push(*f);
            }
        }
    }
    frames.retain(|f| there.contains(f));
    frames.sort_unstable();
    frames.dedup();
    frames.truncate(6);
    let mut cuts = Vec::new();
    for f in &frames {
        if let Some(c) = cut(shapes, list, reel, *f, fine)? {
            cuts.push((*f, reel.large(*f)?, c));
        }
    }
    if cuts.is_empty() {
        answer.say("note", "None of the frames to show is followed yet.");
        return Ok(answer);
    }
    let size = reel.frames.size;
    let area = match a.area("area", size)? {
        Some(a) => a,
        None => round_all(&cuts, size),
    };
    let rows: Vec<(String, Pic)> = {
        let view = fitting(area, cuts.len());
        cuts.iter()
            .map(|(f, is, c)| {
                let why = doubt
                    .iter()
                    .find(|d| d.0 == *f)
                    .map_or(String::new(), |d| format!(": {}", d.2));
                (
                    format!("frame {f}{why}"),
                    canvas::beside(&three(is, c, apart_from(c, is), &view), &view, None),
                )
            })
            .collect()
    };
    let columns = columns(area, cuts.len());
    let share: f32 =
        cuts.iter().map(|c| c.2.on.iter().sum::<f32>() / c.2.on.len() as f32).sum::<f32>()
            / cuts.len() as f32;
    answer.fact("share_of_picture_percent", short(f64::from(share) * 100.0, 1));
    if cuts.iter().any(|c| !c.2.strands.is_empty()) {
        answer.fact(
            "hairs",
            cuts.iter()
                .map(|c| (c.0.to_string(), Value::from(c.2.strands.len())))
                .collect::<serde_json::Map<_, _>>(),
        );
    }
    if let Some(c) = cuts.iter().find(|c| !c.2.looked.is_empty()) {
        let all: serde_json::Map<_, _> =
            c.2.looked.iter().map(|(n, many)| (n.to_string(), Value::from(*many))).collect();
        answer.fact("hairs_seen_in", all);
    }
    let named = |d: &(usize, f32, String)| json!({ "frame": d.0, "why": d.2 });
    if !doubt.is_empty() {
        answer.fact("check_these", doubt.iter().map(named).collect::<Vec<_>>());
    }
    answer.show("Each frame three times: the picture, what was found (green, its edge and each hair pink), and cut out on a plain colour.", canvas::sheet(&rows, columns));
    Ok(answer)
}

/// A box round what was cut out in all of these frames.
fn round_all(cuts: &[(usize, Pic, Cut)], [w, h]: [usize; 2]) -> [f64; 4] {
    let (mut lo, mut hi) = ([w, h], [0, 0]);
    for (_, _, c) in cuts {
        for (i, _) in c.on.iter().enumerate().filter(|(_, v)| **v > 0.3) {
            let p = [i % w, i / w];
            (0..2).for_each(|k| (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k] + 1)));
        }
    }
    if hi[0] <= lo[0] {
        return [0.0, 0.0, w as f64, h as f64];
    }
    let more = [0, 1].map(|k| ((hi[k] - lo[k]) / 14).max(16));
    let a = [0, 1].map(|k| lo[k].saturating_sub(more[k]));
    let b = [(hi[0] + more[0]).min(w), (hi[1] + more[1]).min(h)];
    [a[0] as f64, a[1] as f64, (b[0] - a[0]) as f64, (b[1] - a[1]) as f64]
}

/// How large `n` strips of three can be when so many stand side by side.
fn room([_, _, w, h]: [f64; 4], n: usize, across: usize) -> f64 {
    let wide = 1400.0 / across as f64 - 12.0 - canvas::BESIDE_WIDE as f64;
    let tall = 1250.0 / n.div_ceil(across) as f64 - 36.0 - canvas::BESIDE_TALL as f64;
    (wide / (3.0 * w)).min(tall / h)
}

fn columns(area: [f64; 4], n: usize) -> usize {
    (1..=n)
        .max_by(|a, b| room(area, n, *a).total_cmp(&room(area, n, *b)).then(b.cmp(a)))
        .unwrap_or(1)
}

fn fitting(area: [f64; 4], n: usize) -> View {
    let k = room(area, n, columns(area, n)).clamp(0.05, 12.0);
    View::new([0, 0], Some(area), Some(k * area[2].max(area[3])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_is_kept_as_text_and_changed_line_by_line() {
        let mut l = List::default();
        l.take("film clip.mp4\nkey 1: 10,20 30,20 30,40\nadd 1: 50,20 60,20 60,30\nedge 3")
            .unwrap();
        l.take("shape hand minus; key 3: [1, 1] [9, 1] [9, 9] rough=20 | in 4: 5,5\nfine 3: 1,1 9,9 reach=60").unwrap();
        let mut again = List::default();
        again.take(&l.text()).unwrap();
        assert_eq!(l, again, "{}", l.text());
        assert_eq!(
            (l.shapes[0].edge, l.shapes[1].drawn[0].reach, l.shapes[1].drawn[1].reach),
            (Some(3.0), Some(20.0), Some(60.0))
        );

        // The same word and frame again takes the old one's place, and a shape
        // that is only named stays what it was.
        l.take("key 1: 0,0 5,0 5,5\nshape hand\nin 4: 6,6 7,7\ndrop key 3").unwrap();
        assert_eq!(l.shapes[0].drawn.len(), 2);
        assert_eq!(l.shapes[0].drawn[0].line, [[0.0, 0.0], [5.0, 0.0], [5.0, 5.0]]);
        assert!(l.shapes[1].minus);
        assert_eq!(
            l.shapes[1].drawn.iter().map(|d| (d.word, d.frame, d.line.len())).collect::<Vec<_>>(),
            [(Word::Fine, 3, 2), (Word::In, 4, 2)]
        );
        l.take("shape hand plus\nclear").unwrap();
        assert_eq!((l.film.as_str(), l.shapes.len()), ("clip.mp4", 0));

        for (line, why) in [
            ("key 1 10,20 30,20 30,40", "colon"),
            ("key 0: 1,1 2,2 3,3", "from 1 on"),
            ("key 1: 1,1 2,2", "at least 3"),
            ("key 1: 1,1 2,2 3", "at least 3"),
            ("key 1: a,b", "numbers"),
            ("in 1: 4,4 reach=3", "reach"),
            ("paint 1: 1,1", "not known"),
            ("drop key 9", "no such line"),
        ] {
            let e = List::default().take(line).unwrap_err();
            assert!(e.message.contains(why) && e.message.contains(line), "{line}: {}", e.message);
        }
    }
}
