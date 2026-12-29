//! Pictures of a timeline: moments of the main one or of a comp, as they are
//! or as they would be, and what is written on them so that they can be read.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use bhippi_draw::Pic;
use bhippi_draw::pic::Blend;
use bhippi_draw::shape::{self, Shape as Brush};
use bhippi_film::glance::{Of, Shot};
use bhippi_film::live::Now;
use bhippi_film::picture::fitted;
use bhippi_media::canvas::{self, GROUND, LINE, MUTED};
use bhippi_media::{Answer, Problem};
use bhippi_video::doc::Kind;
use bhippi_video::find::Look;
use bhippi_video::marks::{HALO, Mark, SHADE, Shape, thick};
use bhippi_video::{Clip, Id, Place, Rate, Video, What, file};

use crate::Ask;

/// So long somebody waits for pictures.
const WITHIN: Duration = Duration::from_secs(40);
/// The long side of a picture that stands alone, and of one in a row.
pub const LARGE: u32 = 960;
pub const SMALL: u32 = 320;
/// Beside a picture with rulers.
const LEFT: usize = 34;
const TOP: usize = 20;
const REST: usize = 8;

/// One timeline of a video, to be looked at.
#[derive(Clone)]
pub struct Scene {
    /// What is looked at is its main timeline.
    pub video: Arc<Video>,
    of: Of,
}

/// A moment of it.
pub struct Tile {
    pub at: i64,
    pub pic: Pic,
    /// Why something is missing in it.
    pub lost: Option<String>,
}

/// The video with a comp in the place of its main timeline.
pub fn alone(video: &Arc<Video>, comp: Option<&Id>) -> Arc<Video> {
    comp.and_then(|id| video.alone(id)).map_or_else(|| video.clone(), Arc::new)
}

impl Scene {
    pub fn new(now: &Now, video: &Arc<Video>, comp: Option<&Id>) -> Self {
        Self::of(alone(video, comp), &now.base, &now.copies)
    }

    /// Of a video whose paths begin at `base`.
    pub fn of(video: Arc<Video>, base: &Path, copies: &Path) -> Self {
        let of = Of { text: file::write(&video), base: base.into(), copies: copies.into() };
        Self { video, of }
    }

    pub fn rate(&self) -> Rate {
        self.video.rate
    }

    pub fn place(&self) -> &Place {
        &self.video.main
    }

    pub fn as_of(&self) -> &Of {
        &self.of
    }

    /// The same without what lies on layers of this kind.
    pub fn without(&self, kind: Kind) -> Scene {
        let mut v = (*self.video).clone();
        for t in v.main.tracks.iter_mut().filter(|t| t.id.kind == kind) {
            Arc::make_mut(t).head.hidden = true;
        }
        Scene::of(Arc::new(v), &self.of.base, &self.of.copies)
    }

    /// The last moment with a picture.
    pub fn last(&self) -> i64 {
        (self.place().end() - 1).max(0)
    }

    /// What is seen at a moment, by name: `c_lake`, or `c_lake > c_canoe` on
    /// the way from one to the other.
    pub fn name_at(&self, at: i64) -> String {
        let place = self.place();
        let on = |kind: Kind| {
            let tracks = place.tracks.iter().filter(move |t| t.id.kind == kind && !t.head.hidden);
            tracks.filter_map(move |t| {
                let here = t.hit(at)?;
                let turns = t.transitions.iter().find(|x| {
                    let cut = place.clip(&x.between[1]).map_or(i64::MIN / 2, |c| c.at);
                    (at - cut).abs() <= x.length / 2
                });
                Some(turns.map_or_else(
                    || here.id.to_string(),
                    |x| format!("{} > {}", x.between[0], x.between[1]),
                ))
            })
        };
        let first = on(Kind::Picture).next().or_else(|| on(Kind::Overlay).next());
        first.or_else(|| on(Kind::Titles).next()).unwrap_or_else(|| "nothing".into())
    }

    /// These moments at a size whose longer side is `long`.
    pub fn look(&self, ask: &Ask<'_>, at: &[i64], long: u32) -> Result<Vec<Tile>, Problem> {
        let size = fitted(self.video.size, long);
        let moments: Vec<f64> = at.iter().map(|at| *at as f64).collect();
        let shots = ask.tools.glances.look(&self.of, &moments, size, WITHIN);
        let shots = shots.map_err(|t| Problem::new("no_pictures", t.message, t.fix))?;
        Ok(shots
            .into_iter()
            .zip(at)
            .map(|(shot, at)| Tile { at: *at, pic: pic(&shot), lost: shot.lost })
            .collect())
    }

    /// `0:04.5 c_lake`.
    pub fn caption(&self, at: i64) -> String {
        format!("{} {}", self.rate().short(at), self.name_at(at))
    }
}

pub fn pic(shot: &Shot) -> Pic {
    let px = shot.bgra.as_chunks::<4>().0.iter().map(|p| [p[2], p[1], p[0], 255]).collect();
    Pic { w: shot.size[0] as usize, h: shot.size[1] as usize, px }
}

/// What could not be shown, once for each reason.
pub fn say_lost(answer: &mut Answer, tiles: &[Tile]) {
    let mut all: Vec<&str> = tiles.iter().filter_map(|t| t.lost.as_deref()).collect();
    all.sort_unstable();
    all.dedup();
    if !all.is_empty() {
        answer.words.push_str(&format!("\nNot in the pictures: {}", all.join(" ")));
    }
}

/// Pictures in rows with their names above them, no wider than a model takes
/// them as they are.
pub fn sheet(tiles: Vec<(String, Pic)>, columns: usize) -> Pic {
    canvas::sheet(&tiles, columns)
}

/// So many tiles of this shape stand side by side.
pub fn columns(size: [u32; 2], tiles: usize) -> usize {
    let most = if size[1] > size[0] { 7 } else { 4 };
    if tiles <= most { tiles.max(1) } else { most }
}

/// A picture with rulers that count its parts from 0 to 1, as the places of
/// titles and marks do.
pub fn with_parts(p: &Pic) -> Pic {
    let mut out = canvas::blank(p.w + LEFT + REST, p.h + TOP + REST, GROUND);
    out.lay(p, [LEFT as i32, TOP as i32], 1.0, Blend::Normal);
    for (side, long) in [p.w, p.h].into_iter().enumerate() {
        for n in 0..=20 {
            let (big, share) = (n % 4 == 0, f64::from(n) / 20.0);
            let x = ((long - 1) as f64 * share).round() as i32;
            let (tall, ink) = if big { (6, MUTED) } else { (3, LINE) };
            if side == 0 {
                canvas::bar(&mut out, LEFT as i32 + x, TOP as i32 - tall, 1, tall, ink);
            } else {
                canvas::bar(&mut out, LEFT as i32 - tall, TOP as i32 + x, tall, 1, ink);
            }
            if !big {
                continue;
            }
            let words = format!("{share}");
            let wide = shape::text_width(&words, 11.0);
            let at = if side == 0 {
                [LEFT as f32 + x as f32 - wide / 2.0, TOP as f32 - 8.0]
            } else {
                [LEFT as f32 - 9.0 - wide, TOP as f32 + x as f32 + 4.0]
            };
            canvas::text(&mut out, at, 11.0, &words, MUTED);
        }
    }
    out
}

/// What somebody drew on the picture, painted onto it.
pub fn draw(p: &mut Pic, marks: &[Mark]) {
    let size = [p.w as f32, p.h as f32];
    let wide = thick(size);
    for mark in marks {
        let c = [(mark.ink >> 16) as u8, (mark.ink >> 8) as u8, mark.ink as u8, 255];
        let shade = [0, 0, 0, (255.0 * SHADE) as u8];
        for shape in mark.shapes(size) {
            match shape {
                Shape::Line(points) => {
                    for (ink, wide) in [(shade, wide * HALO), (c, wide)] {
                        if let Some(path) = shape::polygon(&points, false) {
                            let stroke = Some((ink, wide));
                            let line = Brush { path, fill: None, stroke, pen: None, inside: false };
                            shape::brush(p, &line);
                        }
                    }
                }
                Shape::Dot(at) => {
                    canvas::dot(p, at, wide * HALO, shade);
                    canvas::dot(p, at, wide * 1.2, c);
                }
                Shape::Words(at, tall, words) => {
                    let base = at[1] + tall * 0.35;
                    canvas::text(p, [at[0] + 1.5, base + 1.5], tall, &words, shade);
                    canvas::text(p, [at[0], base], tall, &words, c);
                }
            }
        }
    }
}

/// How bright a picture is on the whole, from 0 to 255.
pub fn light(p: &Pic) -> f64 {
    let sum: u64 = p.px.iter().map(|c| u64::from(luma(*c))).sum();
    sum as f64 / p.px.len().max(1) as f64
}

pub fn luma([r, g, b, _]: [u8; 4]) -> u8 {
    ((u32::from(r) * 54 + u32::from(g) * 183 + u32::from(b) * 19) >> 8) as u8
}

/// How much two pictures of one size differ, from 0 to 255.
pub fn apart(a: &Pic, b: &Pic) -> f64 {
    let one = |(a, b): (&[u8; 4], &[u8; 4])| -> u64 {
        (0..3).map(|i| u64::from(a[i].abs_diff(b[i]))).sum()
    };
    let sum: u64 = a.px.iter().zip(&b.px).map(one).sum();
    sum as f64 / (a.px.len().max(1) * 3) as f64
}

// ------------------------------------------------------------ moments

/// A comp by its name, or the main timeline.
pub fn comp(video: &Video, name: Option<&str>) -> Result<Option<Id>, Problem> {
    let Some(name) = name else { return Ok(None) };
    bhippi_video::find::place(video, name).map_err(|m| {
        let fix = match m.near.first() {
            Some(near) => format!("in=\"{near}\""),
            None => "Leave `in` out for the main timeline; video_read names the comps.".into(),
        };
        Problem::new("not_found", m.message, fix)
    })
}

/// A moment somebody names: a time, a marker, or a clip, whose middle is
/// meant.
pub fn moment(video: &Video, place: &Place, text: &str) -> Result<i64, Problem> {
    match when(video, place, text) {
        Ok(at) => Ok(at.clamp(0, (place.end() - 1).max(0))),
        Err(why) => match (Look { video, place }).clip(text) {
            Ok(id) => Ok(place.clip(&id).map_or(0, |c| middle(c))),
            Err(_) => Err(Problem::new(
                "bad_time",
                format!("\"{text}\" is no moment here. {}.", why.trim_end_matches('.')),
                "Give a time such as 0:04.5 or 12f, end-1s, a clip by its ID, or marker:\"Name\".",
            )),
        },
    }
}

/// A time as commands take it: also `end-1s`, `after:lake`, `marker:\"Drop\"`.
fn when(video: &Video, place: &Place, text: &str) -> Result<i64, String> {
    let look = Look { video, place };
    let time = |t: &str| look.time(t).map_err(|m| m.message);
    let text = text.trim();
    // What is added to a word: `+12f`, `-1s`. An ID may end like that too,
    // so it has to be a time with its unit.
    let more = |t: &str| -> Option<(usize, i64)> {
        let i = t.rfind(['+', '-'])?;
        let by = t[i + 1..].trim();
        let unit = by.ends_with(['s', 'f']) || by.contains(':');
        let by = by.starts_with(|c: char| c.is_ascii_digit()).then(|| look.time(by).ok())??;
        unit.then_some((i, if t[i..].starts_with('-') { -by } else { by }))
    };
    let low = text.to_lowercase();
    for (word, at) in [("start", 0), ("end", place.end())] {
        if low == word {
            return Ok(at);
        }
        if let Some((i, by)) = more(text).filter(|_| low.starts_with(word))
            && text[..i].trim().len() == word.len()
        {
            return Ok(at + by);
        }
    }
    for form in ["after:", "with:", "before:", "marker:", "on:marker:"] {
        if !low.starts_with(form) {
            continue;
        }
        let rest = &text[form.len()..];
        let (name, by) = more(rest).map_or((rest, 0), |(i, by)| (&rest[..i], by));
        let name = name.trim().trim_matches('"');
        let at = if form.ends_with("marker:") {
            let is =
                |m: &&bhippi_video::Marker| &*m.id == name || m.name.eq_ignore_ascii_case(name);
            let marker = place.markers.iter().find(is);
            marker.map(|m| m.at).ok_or_else(|| format!("There is no marker \"{name}\""))?
        } else {
            let id = look.clip(name).map_err(|m| m.message)?;
            let clip = place.clip(&id).ok_or("It is not here")?;
            if form == "after:" { clip.end() } else { clip.at }
        };
        return Ok(at + by);
    }
    time(text)
}

/// Where a clip shows best what it is.
pub fn middle(c: &Clip) -> i64 {
    c.at + c.length / 2
}

/// From where to where: the whole timeline when nothing is said.
pub fn part(
    video: &Video,
    place: &Place,
    from: Option<&str>,
    to: Option<&str>,
) -> Result<[i64; 2], Problem> {
    let end = place.end();
    // A clip's name means all of it.
    let edge = |t: &str, end_of_it: bool| match (Look { video, place }).clip(t) {
        Ok(id) if when(video, place, t).is_err() => {
            Ok(place.clip(&id).map_or(0, |c| if end_of_it { c.end() } else { c.at }))
        }
        _ if end_of_it => match when(video, place, t) {
            Ok(at) => Ok(at.min(end)),
            Err(_) => moment(video, place, t),
        },
        _ => moment(video, place, t),
    };
    let from = from.map_or(Ok(0), |t| edge(t, false))?;
    let to = to.map_or(Ok(end), |t| edge(t, true))?;
    if to <= from {
        let rate = video.rate;
        let message = format!("Nothing lies between {} and {}.", rate.short(from), rate.short(to));
        let fix = format!("The timeline goes from 0:00 to {}.", rate.short(end));
        return Err(Problem::new("bad_part", message, fix));
    }
    Ok([from, to])
}

/// So many moments, evenly apart, each in the middle of its stretch.
pub fn evenly([from, to]: [i64; 2], count: usize) -> Vec<i64> {
    let long = to - from;
    let count = (count as i64).clamp(1, long.max(1));
    (0..count).map(|i| from + (long * (2 * i + 1)) / (2 * count)).collect()
}

/// As many of them as are wanted, evenly taken, the first and the last among
/// them.
pub fn thinned(all: Vec<i64>, most: usize) -> Vec<i64> {
    if all.len() <= most {
        return all;
    }
    if most <= 1 {
        return all.into_iter().take(most).collect();
    }
    let last = all.len() - 1;
    (0..most).map(|i| all[(i * last + (most - 1) / 2) / (most - 1)]).collect()
}

/// The first moments of the clips on the main picture: where one is cut to
/// the next.
pub fn cuts(place: &Place, [from, to]: [i64; 2]) -> Vec<i64> {
    let track = place.tracks.iter().find(|t| t.id.kind == Kind::Picture);
    let clips = track.into_iter().flat_map(|t| &t.clips);
    clips.map(|c| c.at).filter(|at| *at > from && *at < to).collect()
}

/// Whether a clip can be seen where it lies.
pub fn is_seen(place: &Place, c: &Clip) -> bool {
    let Some((t, _)) = place.find(&c.id) else { return false };
    let track = &place.tracks[t];
    !track.id.kind.is_sound() && !track.head.hidden && !matches!(c.what, What::Layer)
}
