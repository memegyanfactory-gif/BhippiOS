//! `video_build`: a whole first cut from a short list. It chooses the best
//! part of every shot, times the cuts to the voice or to the music, sets the
//! levels, and writes subtitles and titles. What it makes are ordinary
//! commands, and it says which ones.

use std::fmt::Write as _;
use std::path::PathBuf;

use bhippi_draw::Pic;
use bhippi_film::reader::Kind;
use bhippi_media::args::{Args, Kind as Takes, may};
use bhippi_media::{Answer, Problem};
use bhippi_video::args::read_lines;
use bhippi_video::find::Look;
use bhippi_video::{Rate, Video, json, table};

use crate::scene::{self, Scene};
use crate::study::{self, Known, Song, time};
use crate::which::{last_name, named};
use crate::{Ask, Tool, problem, run as edit, tool};

pub const TOOL: Tool = tool(
    "video_build",
    "A whole first cut in one call: the best part of each shot, cut to the voice or the music, with subtitles, titles and levels. Answers with the commands it used; go on with video_run.",
    &[
        may("name", Takes::Text, "Of the new video"),
        may(
            "shots",
            Takes::Texts,
            "Files in order, with settings of clip_add if wanted: \"media/lake.mp4 from=2.6 length=3\"",
        ),
        may("voice", Takes::Texts, "Spoken files in order"),
        may("lines", Takes::Texts, "What each says, for subtitles"),
        may("music", Takes::Text, "A file"),
        may("beat", Takes::Flag, "Cut on its bars"),
        may("titles", Takes::Texts, "As for title_add: \"\\\"DUSK\\\" at=end-4s style=track\""),
        may("size", Takes::Text, "16:9, 9:16, 1080x1350"),
        may("length", Takes::Text, "30s"),
        may("like", Takes::Text, "A film whose rhythm it takes over"),
    ],
    run,
);

/// The first line begins so late, and so much lies between two, in seconds.
const BEFORE: f64 = 0.4;
const BETWEEN: f64 = 0.35;
/// So much silence stays before and after what is said in a recording.
const BREATH: f64 = 0.3;
/// So long the last picture stands after the last word.
const TAIL: f64 = 1.4;
/// No shot is shorter than this, and none longer unless it is asked for.
const LEAST: f64 = 0.7;
const USUAL: [f64; 2] = [1.5, 4.0];
/// A shot begins so long before the line it belongs to.
const EARLY: f64 = 0.2;
/// How loud voices, music alone and music with a voice should be, in LUFS.
const VOICE: f64 = -16.0;
const MUSIC: [f64; 2] = [-16.0, -19.0];
/// Subtitles get at most so many letters.
const LETTERS: usize = 78;
const SHOWN: usize = 24;

/// A shot as it was asked for, and what is known of its file.
struct Wanted {
    path: PathBuf,
    /// What stands behind the file, for `clip_add`.
    more: String,
    from: Option<f64>,
    length: Option<f64>,
}

/// A shot as it will be, in seconds.
struct Shot {
    from: f64,
    /// So long it can go on at most.
    can: f64,
    length: f64,
    fixed: bool,
}

fn run(ask: &Ask<'_>, args: &Args) -> Result<Answer, Problem> {
    ask.may_change("No video is made")?;
    let shape = args.text("size").unwrap_or("16:9");
    let size = table::shape(shape).ok_or_else(|| {
        args.wrong("size", format!("\"{shape}\" is no size."), "Such as 16:9, 9:16 or 1080x1350.")
    })?;
    let rate = Rate::USUAL;
    let paper = Video::new("paper", size, rate);
    let seconds = |text: &str| {
        let look = Look { video: &paper, place: &paper.main };
        look.time(text).ok().map(|f| rate.seconds(f)).filter(|s| *s > 0.0)
    };
    let shots = args.texts("shots");
    if shots.is_empty() {
        let fix = "video_find shows the footage. Then shots=[\"media/a.mp4\", \"media/b.mp4\"].";
        return Err(Problem::new("missing", "video_build needs shots.", fix));
    }
    let shots: Vec<Wanted> =
        shots.iter().map(|text| wanted(ask, text, &seconds)).collect::<Result<_, _>>()?;
    let voices: Vec<PathBuf> =
        args.texts("voice").iter().map(|v| ask.material(v)).collect::<Result<_, _>>()?;
    let music = args.text("music").map(|m| ask.material(m)).transpose()?;
    let like = args.text("like").map(|m| ask.file(m)).transpose()?;
    let length = match args.text("length") {
        None => None,
        Some(t) => Some(seconds(t).ok_or_else(|| {
            args.wrong("length", format!("\"{t}\" is no length."), "Such as 30s or 1:10.")
        })?),
    };

    // Everything about the files at once.
    let mut files: Vec<PathBuf> = Vec::new();
    let all = shots.iter().map(|s| &s.path).chain(&voices).chain(&music).chain(&like);
    for file in all {
        if !files.contains(file) {
            files.push(file.clone());
        }
    }
    let known = study::all(ask, &files);
    let of = |path: &PathBuf| &known[files.iter().position(|f| f == path).unwrap_or(0)];
    for (file, known) in files.iter().zip(&known) {
        if let Some(why) = &known.trouble {
            let message = format!("{}: {why}", named(ask.project(), file));
            return Err(Problem::new("broken_file", message, "Leave it out, or save it anew."));
        }
    }

    let mut plan = Plan { rate, notes: Vec::new(), lines: String::new() };
    let spoken = plan.voices(ask, &voices, &args.texts("lines"), &of);
    let pace: Vec<f64> = like.as_ref().map(|l| paces(of(l))).unwrap_or_default();
    let cut = plan.cut(&shots, &of, &spoken, length, &pace);
    let song = plan.song(ask, music.as_ref(), &of, args.flag("beat"));
    let ends = ends(&cut, &spoken, song.as_ref(), rate);
    plan.shots(ask, &shots, &cut, &ends);
    let total = *ends.last().unwrap_or(&0);
    plan.under(ask, music.as_ref(), &of, total, !spoken.is_empty());
    for title in args.texts("titles") {
        let title = title.trim();
        if title.starts_with('"') || title.contains('=') {
            let _ = writeln!(plan.lines, "title_add {title}");
        } else {
            let _ = writeln!(plan.lines, "title_add {}", quoted(title));
        }
    }
    let _ = writeln!(plan.lines, "video_set loudness=-14");
    made(ask, args, plan, (size, rate))
}

/// Runs the commands on a new or an empty video, and shows what came out.
fn made(
    ask: &Ask<'_>,
    args: &Args,
    plan: Plan,
    (size, rate): ([u32; 2], Rate),
) -> Result<Answer, Problem> {
    let commands = plan.lines.trim_end().to_string();
    let which = edit::make(ask, args.text("name").unwrap_or("First cut"), size, rate)?;
    let file = named(ask.project(), &which.file);
    let empty = ask.now(&which)?.video;
    if let Err(e) = edit::serve(ask, &which, &commands, false, false, Answer::default()) {
        let message = format!("{file} is there and empty. {}", e.message);
        let fix =
            format!("{} These were the commands, to be sent with video_run:\n{commands}", e.fix);
        return Err(Problem { message, fix, ..e });
    }
    let now = ask.now(&which)?;
    let end = rate.short(now.video.main.end());
    let mut answer = Answer::default();
    let out = &mut answer.words;
    let _ = writeln!(
        out,
        "{}a first cut, {end} long{}. These commands made it:",
        edit::head(ask, &which, now.step),
        edit::lines(&empty, &now.video)
    );
    out.push_str(&commands);
    for note in &plan.notes {
        let _ = write!(out, "\n{note}");
    }
    out.push_str(
        "\nA start to work from: video_look what=cuts and video_hear show how it came out, \
         video_run or your own way changes it.",
    );
    let worse = crate::check::on_paper(&now.video, &now.lost);
    for f in worse.iter().filter(|f| f.hard).take(4) {
        let _ = write!(answer.words, "\nCareful: {} {}", rate.short(f.at), f.say);
    }
    if ask.sees {
        let scene = Scene::new(&now, &now.video, None);
        let clips = scene.place().tracks.iter().filter(|t| t.id == bhippi_video::TrackId::PICTURE);
        let at = clips.flat_map(|t| &t.clips).map(|c| scene::middle(c)).collect();
        let tiles = scene.look(ask, &scene::thinned(at, SHOWN), scene::SMALL)?;
        scene::say_lost(&mut answer, &tiles);
        let tiles: Vec<(String, Pic)> =
            tiles.into_iter().map(|t| (scene.caption(t.at), t.pic)).collect();
        let columns = scene::columns(now.video.size, tiles.len());
        answer.show("Shot by shot:", scene::sheet(tiles, columns));
    }
    Ok(answer)
}

// ------------------------------------------------------------ what is asked

/// `media/lake.mp4 from=2.6 length=3`: the file and what stands behind it.
/// Names with spaces may stand in quotes or not.
fn wanted(
    ask: &Ask<'_>,
    text: &str,
    seconds: &dyn Fn(&str) -> Option<f64>,
) -> Result<Wanted, Problem> {
    let text = text.trim();
    let (path, more) = if let Some(rest) = text.strip_prefix('"') {
        let (name, more) = rest.split_once('"').unwrap_or((rest, ""));
        (ask.material(name)?, more)
    } else {
        // The longest beginning that is a file.
        let ends = text.char_indices().filter(|(_, c)| c.is_whitespace()).map(|(i, _)| i);
        let mut ends: Vec<usize> = ends.collect();
        ends.push(text.len());
        let found = ends.iter().rev().find_map(|i| Some((ask.material(&text[..*i]).ok()?, *i)));
        match found {
            Some((path, i)) => (path, &text[i..]),
            // Says why it is none.
            None => (ask.material(text.split(" from=").next().unwrap_or(text))?, ""),
        }
    };
    let more = more.trim();
    let read = read_lines(&format!("clip_add x {more}")).map_err(problem)?;
    let said = |name: &str| {
        let set = read.first()?.set.iter().find(|(n, _)| n == name)?;
        seconds(&set.1.text())
    };
    // Where it goes is worked out here.
    if let Some(line) = read.first()
        && let Some((name, _)) = line.set.iter().find(|(n, _)| n == "at" || n == "track")
    {
        let message = format!("A shot takes no {name}: \"{text}\".");
        let fix = "Shots follow each other. Lay other clips over them with video_run afterwards.";
        return Err(Problem::new("unknown_setting", message, fix));
    }
    Ok(Wanted { path, from: said("from"), length: said("length"), more: more.to_string() })
}

fn quoted(text: &str) -> String {
    let mut out = String::new();
    json::quote(&mut out, text);
    out
}

/// How long the shots of a film are.
fn paces(known: &Known) -> Vec<f64> {
    let shots = known.film.as_ref().map(|f| &f.shots[..]).unwrap_or_default();
    shots.iter().map(|s| s.to - s.from).filter(|l| *l > 0.2).collect()
}

// ------------------------------------------------------------ the plan

struct Plan {
    rate: Rate,
    notes: Vec<String>,
    lines: String,
}

type Of<'a> = &'a dyn Fn(&PathBuf) -> &'a Known;

impl Plan {
    fn frames(&self, seconds: f64) -> i64 {
        self.rate.frames(seconds)
    }

    fn add(&mut self, line: &str) {
        self.lines.push_str(line);
        self.lines.push('\n');
    }

    /// The voices one after the other, with what they say. Gives back from
    /// when to when each is heard.
    fn voices(
        &mut self,
        ask: &Ask<'_>,
        voices: &[PathBuf],
        said: &[&str],
        of: Of<'_>,
    ) -> Vec<[f64; 2]> {
        let mut out = Vec::new();
        let mut at = BEFORE;
        for (i, file) in voices.iter().enumerate() {
            let known = of(file);
            let long = known.seconds();
            let sound = known.sound.as_ref();
            let parts = sound.map(|s| &s.parts[..]).unwrap_or_default();
            let [start, end] = kept(parts, long);
            let (first, last) = match parts {
                [] => (0.0, long),
                all => (all[0][0] - start, all[all.len() - 1][1].min(long) - start),
            };
            let volume = sound
                .and_then(|s| s.loud)
                .map(|l| level(l, VOICE))
                .filter(|v| (v - 1.0).abs() > 0.2);
            let volume = volume.map_or(String::new(), |v| format!(" volume={v}"));
            let (path, from) = (quoted(&named(ask.project(), file)), self.frames(at));
            let mut line = format!("clip_add source={path} track=voice at={from}f id=vo{}", i + 1);
            if start > 0.0 {
                let _ = write!(line, " from={}f", self.frames(start));
            }
            if end < long {
                let _ = write!(line, " length={}f", self.frames(end - start));
            }
            self.add(&format!("{line}{volume}"));
            if let Some(line) = said.get(i).map(|l| l.trim()).filter(|l| !l.is_empty()) {
                self.spoken(line, at + first, last - first);
            }
            out.push([at + first, at + last]);
            at += end - start + BETWEEN;
        }
        if said.len() > voices.len() {
            let (more, there) = (said.len(), voices.len());
            self.notes
                .push(format!("There are {more} lines and {there} voices: the rest was left out."));
        }
        out
    }

    /// A line as subtitles, each as long as its part of the letters.
    fn spoken(&mut self, line: &str, at: f64, long: f64) {
        let parts = parts(line);
        let all: usize = parts.iter().map(|p| p.chars().count()).sum();
        let mut from = at;
        for part in &parts {
            let share = long * part.chars().count() as f64 / all.max(1) as f64;
            let (a, b) = (self.frames(from), self.frames(from + share) - 2);
            self.add(&format!("subtitle_add {} at={a}f length={}f", quoted(part), (b - a).max(8)));
            from += share;
        }
    }

    /// Which part of each shot is taken, and how long it is.
    fn cut(
        &mut self,
        shots: &[Wanted],
        of: Of<'_>,
        spoken: &[[f64; 2]],
        length: Option<f64>,
        pace: &[f64],
    ) -> Vec<Shot> {
        let mut out: Vec<Shot> = Vec::new();
        for (i, w) in shots.iter().enumerate() {
            let known = of(&w.path);
            // Used several times it shows something else each time.
            let nth = shots[..i].iter().filter(|o| o.path == w.path && o.from.is_none()).count();
            let uses = shots.iter().filter(|o| o.path == w.path && o.from.is_none()).count();
            let (from, can, best) = part(known, w.from, nth, uses);
            let usual = match pace {
                [] => best.clamp(USUAL[0], USUAL[1]),
                pace => pace[i % pace.len()].clamp(LEAST, 12.0),
            };
            let length = w.length.unwrap_or(usual);
            out.push(Shot { from, can, length: length.min(can), fixed: w.length.is_some() });
        }
        let total = length.or(spoken.last().map(|l| l[1] + TAIL));
        if let Some(total) = total {
            spread(&mut out, total);
            let is: f64 = out.iter().map(|s| s.length).sum();
            if is + 0.5 < total {
                self.notes.push(format!(
                    "The shots only reach to {} of {}: add {} more, or let some of them stand \
                     longer.",
                    time(is),
                    time(total),
                    ((total - is) / 3.0).ceil()
                ));
            }
        }
        out
    }

    /// The beat of the music on the timeline, when it is cut on it.
    fn song(
        &mut self,
        ask: &Ask<'_>,
        music: Option<&PathBuf>,
        of: Of<'_>,
        beat: bool,
    ) -> Option<Song> {
        let Some(file) = music.filter(|_| beat) else {
            if beat {
                self.notes.push("beat=true needs music=….".into());
            }
            return None;
        };
        let known = of(file);
        let Some(song) = known.sound.as_ref().and_then(|s| s.song.as_ref()) else {
            let name = named(ask.project(), file);
            self.notes.push(format!("{name} has no beat that can be counted: not cut on it."));
            return None;
        };
        let first = lead(known);
        let here = |all: &[f64]| all.iter().map(|t| t - first).filter(|t| *t >= 0.0).collect();
        Some(Song { beats: here(&song.beats), bars: here(&song.bars), ..song.clone() })
    }

    fn shots(&mut self, ask: &Ask<'_>, shots: &[Wanted], cut: &[Shot], ends: &[i64]) {
        let mut at = 0;
        for (i, ((w, s), end)) in shots.iter().zip(cut).zip(ends).enumerate() {
            let path = quoted(&named(ask.project(), &w.path));
            let mut line =
                format!("clip_add source={path} at={at}f length={}f id=s{}", end - at, i + 1);
            if s.from > 0.0 {
                let _ = write!(line, " from={}f", self.frames(s.from));
            }
            // What was asked for stands as it was written, without what is
            // worked out here.
            for set in settings(&w.more) {
                let _ = write!(line, " {set}");
            }
            self.add(&line);
            at = *end;
        }
    }

    /// The music under everything.
    fn under(
        &mut self,
        ask: &Ask<'_>,
        music: Option<&PathBuf>,
        of: Of<'_>,
        total: i64,
        voice: bool,
    ) {
        let Some(file) = music else { return };
        let known = of(file);
        let from = self.frames(lead(known));
        let left = self.frames(known.seconds()) - from;
        let (path, long) = (quoted(&named(ask.project(), file)), left.min(total));
        let loud = known.sound.as_ref().and_then(|s| s.loud);
        let volume = loud.map_or(0.5, |l| level(l, MUSIC[usize::from(voice)]));
        let fade = self.frames(1.6).min(long / 3);
        self.add(&format!(
            "clip_add source={path} track=music at=0 length={long}f from={from}f volume={volume} \
             fade_out={fade}f id=music"
        ));
        if voice {
            self.add("sound_duck track=music by=8");
        }
        if left + self.frames(0.5) < total {
            let name = last_name(file);
            let end = self.rate.short(left);
            self.notes
                .push(format!("{name} is over at {end}: add another piece, or use it again."));
        }
    }
}

/// From when to when a recording is taken. What is silent before the first
/// word and after the last one stays out, or the video would end in black.
fn kept(parts: &[[f64; 2]], long: f64) -> [f64; 2] {
    let (Some(first), Some(last)) = (parts.first(), parts.last()) else { return [0.0, long] };
    let (from, to) = (first[0] - BREATH, last[1] + BREATH);
    [if from > BREATH { from } else { 0.0 }, if long - to > BREATH { to } else { long }]
}

/// How far music is played before its first bar: that lies at the beginning.
fn lead(known: &Known) -> f64 {
    let song = known.sound.as_ref().and_then(|s| s.song.as_ref());
    song.and_then(|s| s.bars.first().copied()).filter(|b| *b < 4.0).unwrap_or(0.0)
}

/// The volume that brings something from one loudness to another.
fn level(is: f64, want: f64) -> f64 {
    let volume = 10_f64.powf((want - is) / 20.0).clamp(0.05, 4.0);
    (volume * 100.0).round() / 100.0
}

/// Which part of a file is taken: from when, how long it may be, and how
/// long it is best.
fn part(known: &Known, from: Option<f64>, nth: usize, uses: usize) -> (f64, f64, f64) {
    let film = known.film.as_ref().filter(|f| f.facts.kind == Kind::Film);
    let Some(film) = film else { return (0.0, f64::MAX, 3.0) };
    let long = known.seconds();
    if let Some(from) = from {
        // As far as the shot goes in which that lies.
        let end = film.shots.iter().find(|s| from >= s.from && from < s.to - 0.2);
        let end = end.map_or(long, |s| s.to);
        return (from, (end - from).max(0.2), (end - from).min(USUAL[1]));
    }
    let shots: Vec<_> = film.shots.iter().filter(|s| s.to - s.from >= LEAST).collect();
    let Some(s) = (!shots.is_empty()).then(|| shots[nth % shots.len()]) else {
        return (0.0, long.max(0.2), long);
    };
    // Shots that are used more than once are shared out.
    let (turn, turns) = (nth / shots.len(), uses.div_ceil(shots.len()));
    if turns > 1 {
        let each = (s.to - s.from) / turns as f64;
        let from = s.from + each * turn as f64;
        return (from, each, each * 0.9);
    }
    (s.best[0], s.to - s.best[0], s.best[1] - s.best[0])
}

/// How well a cut lies at a moment, in seconds: 0 is best.
fn lies(t: f64, spoken: &[[f64; 2]], song: Option<&Song>) -> f64 {
    if let Some(song) = song {
        let on = |all: &[f64]| all.iter().any(|b| (b - t).abs() < 0.02);
        return if on(&song.bars) {
            0.0
        } else if on(&song.beats) {
            0.5
        } else {
            4.0
        };
    }
    let Some(next) = spoken.iter().find(|l| l[1] > t) else { return 0.0 };
    match next[0] - EARLY - t {
        // Right before a line, in a pause, in the middle of a line.
        far if far.abs() < 0.04 => 0.0,
        far if far > 0.0 || next[0] > t => 0.08,
        _ => 0.6,
    }
}

/// When each shot is over, in pictures. All cuts are weighed together: every
/// shot should be about as long as planned, and the cuts should lie where a
/// line begins, or on a bar.
fn ends(cut: &[Shot], spoken: &[[f64; 2]], song: Option<&Song>, rate: Rate) -> Vec<i64> {
    let fps = rate.per_second();
    let mut sum = 0.0;
    let plain: Vec<i64> = cut
        .iter()
        .map(|s| {
            sum += s.length;
            rate.frames(sum)
        })
        .collect();
    let long = |s: &Shot| s.length * fps;
    // The moments at which each may be over.
    let choices: Vec<Vec<i64>> = (0..cut.len())
        .map(|i| {
            let far = match cut.get(i + 1) {
                Some(next) => long(&cut[i]).min(long(next)) * 0.6 + 0.4 * fps,
                None if song.is_some() => fps,
                None => 0.0,
            };
            let far = far as i64;
            (plain[i] - far..=plain[i] + far).filter(|t| *t > 0).collect()
        })
        .collect();
    let costs = |s: &Shot, frames: i64| {
        let is = frames as f64 / fps;
        if s.fixed && (is - s.length).abs() > 0.6 / fps {
            return f64::INFINITY;
        }
        if is < LEAST.min(s.length) - 1e-6 || is > s.can + 0.5 / fps {
            return f64::INFINITY;
        }
        2.0 * ((is - s.length) / s.length).powi(2)
    };
    // The cheapest way to each moment, and from which one it came.
    let mut ways: Vec<Vec<(f64, usize)>> = Vec::new();
    for (i, s) in cut.iter().enumerate() {
        let last = i + 1 == cut.len();
        let way = |t: &i64| {
            let own = match last && song.is_none() {
                true => 0.0,
                false => lies(*t as f64 / fps, spoken, song),
            };
            let before: Box<dyn Iterator<Item = (f64, i64)>> = match i {
                0 => Box::new(std::iter::once((0.0, 0))),
                _ => Box::new(ways[i - 1].iter().map(|w| w.0).zip(choices[i - 1].iter().copied())),
            };
            let all = before.map(|(cost, from)| cost + costs(s, t - from) + own).enumerate();
            let best = all.min_by(|a, b| a.1.total_cmp(&b.1));
            best.map_or((f64::INFINITY, 0), |(from, cost)| (cost, from))
        };
        let row = choices[i].iter().map(way).collect();
        ways.push(row);
    }
    let ends = ways.last().and_then(|row| {
        let (at, best) = row.iter().enumerate().min_by(|a, b| a.1.0.total_cmp(&b.1.0))?;
        best.0.is_finite().then_some(at)
    });
    // Without any way that fits they stay as they were planned.
    let Some(mut at) = ends else { return plain };
    let mut out = vec![0; cut.len()];
    for i in (0..cut.len()).rev() {
        out[i] = choices[i][at];
        at = ways[i][at].1;
    }
    out
}

/// Makes shots longer or shorter until they are as long as wanted together:
/// each by its share, none longer than there is of it.
fn spread(shots: &mut [Shot], total: f64) {
    for _ in 0..8 {
        let is: f64 = shots.iter().map(|s| s.length).sum();
        let free = |s: &Shot| !s.fixed && (is > total || s.length + 0.01 < s.can);
        let some: f64 = shots.iter().filter(|s| free(s)).map(|s| s.length).sum();
        if some <= 0.0 || (total - is).abs() < 0.02 {
            break;
        }
        let k = ((some + total - is) / some).max(0.1);
        for s in shots.iter_mut().filter(|s| free(s)) {
            s.length = (s.length * k).clamp(LEAST.min(s.can), s.can.max(0.2));
        }
    }
    // The best part stays in the middle of what is shown.
    for s in shots.iter_mut().filter(|s| !s.fixed && s.can < f64::MAX) {
        s.length = s.length.min(s.can);
    }
}

/// The settings behind a file, one by one, without its times.
fn settings(more: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut from, mut deep, mut quote) = (0, 0, false);
    for (i, c) in more.char_indices() {
        match c {
            '"' => quote = !quote,
            '[' | '{' | '(' if !quote => deep += 1,
            ']' | '}' | ')' if !quote => deep -= 1,
            c if c.is_whitespace() && !quote && deep == 0 => {
                out.push(&more[from..i]);
                from = i + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push(&more[from..]);
    let own = |s: &&str| !["from=", "length="].iter().any(|own| s.starts_with(own));
    out.into_iter().map(str::trim).filter(|s| !s.is_empty()).filter(own).collect()
}

/// A line in parts that can be read at once, cut where it breathes.
fn parts(line: &str) -> Vec<String> {
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = Vec::new();
    let mut rest = line.as_str();
    while rest.chars().count() > LETTERS {
        let far: usize = rest.char_indices().nth(LETTERS).map_or(rest.len(), |(i, _)| i);
        let head = &rest[..far];
        let after = |marks: &[char]| {
            let ends = head
                .char_indices()
                .filter(|(i, c)| marks.contains(c) && rest[i + c.len_utf8()..].starts_with(' '));
            ends.map(|(i, c)| i + c.len_utf8()).rfind(|i| *i > far / 4)
        };
        let cut = after(&['.', '!', '?', '…'])
            .or_else(|| after(&[',', ';', ':']))
            .or_else(|| head.rfind(' '))
            .unwrap_or(far);
        out.push(rest[..cut].trim().to_string());
        rest = rest[cut..].trim_start();
    }
    if !rest.is_empty() {
        out.push(rest.to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shots_share_the_time_there_is() {
        let shot = |length: f64, can: f64, fixed: bool| Shot { from: 0.0, can, length, fixed };
        let mut all = [shot(2.0, 9.0, false), shot(3.0, 3.5, false), shot(1.0, 9.0, true)];
        spread(&mut all, 12.0);
        let sum: f64 = all.iter().map(|s| s.length).sum();
        assert!((sum - 12.0).abs() < 0.05, "{sum}");
        assert_eq!((all[1].length, all[2].length), (3.5, 1.0));
        spread(&mut all, 5.0);
        let sum: f64 = all.iter().map(|s| s.length).sum();
        assert!((sum - 5.0).abs() < 0.05 && all[2].length == 1.0, "{sum}");
        // More than there is of them.
        spread(&mut all, 90.0);
        assert_eq!(all.iter().map(|s| s.length).sum::<f64>(), 13.5);
    }

    #[test]
    fn cuts_lie_between_the_lines_and_on_the_bars() {
        let shot = |length: f64| Shot { from: 0.0, can: 9.0, length, fixed: false };
        let cut = [shot(2.2), shot(2.2), shot(2.2), shot(2.2)];
        let spoken = [[0.5, 2.5], [3.0, 5.2], [5.8, 8.0]];
        let ends = ends(&cut, &spoken, None, Rate::USUAL);
        assert_eq!(ends.len(), 4);
        // The first two are in the pauses, and one of them right before a line.
        let at: Vec<f64> = ends.iter().map(|f| *f as f64 / 30.0).collect();
        assert!((at[0] - 2.8).abs() < 0.05, "{at:?}");
        assert!(lies(at[1], &spoken, None) < 0.1, "{at:?}");
        assert_eq!(ends[3], 264, "as long as planned");

        let bars: Vec<f64> = (0..20).map(|i| f64::from(i) * 1.6).collect();
        let beats: Vec<f64> = (0..80).map(|i| f64::from(i) * 0.4).collect();
        let song = Song { bpm: 150.0, per_bar: 4, beats, bars };
        let ends = super::ends(&cut, &[], Some(&song), Rate::USUAL);
        let on = |f: &i64| lies(*f as f64 / 30.0, &[], Some(&song)) < 1.0;
        assert!(ends.iter().all(on), "{ends:?}");
        // One that was asked for stays as long as it was asked for.
        let fixed = Shot { fixed: true, ..shot(2.0) };
        let ends = super::ends(&[shot(3.0), fixed, shot(3.0)], &spoken, None, Rate::USUAL);
        assert_eq!(ends[1] - ends[0], 60);
    }

    #[test]
    fn silence_around_a_recording_stays_out() {
        assert_eq!(kept(&[[1.0, 4.0], [5.0, 9.0]], 12.0), [0.7, 9.3]);
        assert_eq!(kept(&[[0.4, 4.0]], 4.5), [0.0, 4.5]);
        assert_eq!(kept(&[], 5.0), [0.0, 5.0]);
    }

    #[test]
    fn long_lines_are_cut_where_they_breathe() {
        let line = "Some nights are made for this: a lake, a fire, and nobody who asks. The rest \
                    of the year is only the way back here, one day after the other.";
        let parts = parts(line);
        assert_eq!(parts.len(), 2, "{parts:?}");
        assert!(parts[0].ends_with("who asks."), "{parts:?}");
        assert_eq!(parts.join(" "), line);
        assert_eq!(super::parts("Short."), ["Short."]);
    }

    #[test]
    fn only_the_times_are_taken_out_of_the_settings() {
        let more = "from=2.6 length=3s scale=[1, 1.07] name=\"At the lake\" look=ember";
        assert_eq!(settings(more), ["scale=[1, 1.07]", "name=\"At the lake\"", "look=ember"]);
        assert!(settings("").is_empty());
    }

    #[test]
    fn levels_are_brought_to_each_other() {
        assert_eq!(level(-16.0, -16.0), 1.0);
        assert_eq!(level(-22.0, -16.0), 2.0);
        assert_eq!(level(-60.0, -16.0), 4.0);
    }
}
