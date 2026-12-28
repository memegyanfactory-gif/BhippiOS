//! `video_hear`: what a timeline sounds like, for somebody who cannot listen
//! to it. How loud each kind of sound is at every moment, against each other,
//! over the clips that make it; silences, peaks, beats, and what is said.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use bhippi_draw::Pic;
use bhippi_draw::pic::Colour;
use bhippi_draw::shape::text_width;
use bhippi_film::live::Does;
use bhippi_film::sound;
use bhippi_media::args::{Args, Kind, may};
use bhippi_media::canvas::{self, GROUND, LINE, MUTED, RAISED, TEXT, VIOLET, even_step};
use bhippi_media::chart::{AQUA, BLUE, CRITICAL, ORANGE, Plot};
use bhippi_media::hear::{Biquad, Heard, db, lufs};
use bhippi_media::music::Piece;
use bhippi_media::{Answer, Problem, decode, files};
use bhippi_video::doc::{Kind as Layer, Track};
use bhippi_video::{Clip, Num, Place, Prop, Video, What};

use crate::scene::{self, Scene};
use crate::which::{VIDEO, named};
use crate::{Ask, Tool, tool};

pub const TOOL: Tool = tool(
    "video_hear",
    "How it sounds, as a chart and in numbers: loudness of each kind, how far the voice stands above the rest, silences, peaks, bars of the music, what is said when.",
    &[
        VIDEO,
        may("from", Kind::Text, "Time or clip"),
        may("to", Kind::Text, "Time or clip"),
        may("what", Kind::Word(&["all", "voice", "music", "effects", "films"]), "Only this"),
        may("in", Kind::Text, "A comp"),
        may("save", Kind::Text, "Also as a file: out/mix.wav"),
    ],
    run,
);

/// So long is a part at most, in seconds, and so long somebody waits for it.
const LONGEST: f64 = 900.0;
const WITHIN: Duration = Duration::from_secs(50);
/// Below this nothing is heard, in LUFS.
const SILENT: f64 = -60.0;
/// So far a voice stands above the rest, in LU, when it is understood well.
pub const CLEAR: f64 = 6.0;
/// The music's beats are looked for in at most so many seconds of it.
const SONG: f64 = 300.0;
/// So many things of a kind are named.
const NAMED: usize = 10;
const LINES: usize = 60;
const BARS: usize = 24;

/// A kind of sound on a timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Voice,
    Music,
    Effects,
    /// What the films themselves sound like.
    Films,
}

impl Group {
    pub const ALL: [Self; 4] = [Self::Voice, Self::Music, Self::Effects, Self::Films];

    pub fn word(self) -> &'static str {
        match self {
            Self::Voice => "voice",
            Self::Music => "music",
            Self::Effects => "effects",
            Self::Films => "films",
        }
    }

    fn colour(self) -> Colour {
        match self {
            Self::Voice => BLUE,
            Self::Music => AQUA,
            Self::Effects => ORANGE,
            Self::Films => VIOLET,
        }
    }

    fn of(kind: Layer) -> Option<Self> {
        Some(match kind {
            Layer::Voice => Self::Voice,
            Layer::Music => Self::Music,
            Layer::Effects => Self::Effects,
            Layer::Picture | Layer::Overlay => Self::Films,
            Layer::Titles | Layer::Subtitles => return None,
        })
    }

    /// Whether anything of this kind can be heard in a video.
    fn is_in(self, video: &Video) -> bool {
        let tracks = video.places().flat_map(|(_, p)| &p.tracks);
        let own = tracks.filter(|t| Self::of(t.id.kind) == Some(self) && !t.head.muted);
        own.flat_map(|t| &t.clips).any(|c| c.source().is_some() && video.is_heard(c))
    }
}

/// The video with only one kind of sound. The others are there and silent,
/// so that the music still steps back for the voice.
fn only(video: &Arc<Video>, group: Group) -> Arc<Video> {
    let mut v = (**video).clone();
    let quiet = |place: &mut Place| {
        for track in &mut place.tracks {
            if Group::of(track.id.kind).is_none_or(|g| g == group) {
                continue;
            }
            let track = Arc::make_mut(track);
            if track.clips.iter().any(|c| matches!(c.what, What::Comp(_))) {
                // A comp may hold what is wanted, whatever layer it lies on.
                silence(track);
            } else {
                track.head.volume = Some(0.0);
            }
        }
    };
    quiet(&mut v.main);
    for comp in &mut v.comps {
        quiet(&mut Arc::make_mut(comp).place);
    }
    Arc::new(v)
}

fn silence(track: &mut Track) {
    for clip in track.clips.iter_mut().filter(|c| c.source().is_some()) {
        Arc::make_mut(clip).set(Prop::Volume, Num::Still(0.0));
    }
}

/// What a part of a timeline sounds like.
pub struct Sounds {
    /// From when to when, in pictures.
    pub part: [i64; 2],
    pub all: Heard,
    /// How loud each kind is in every tenth of a second, as the ear weighs it.
    pub each: Vec<(Group, Vec<f64>)>,
    pub lost: Option<String>,
}

fn folder() -> Result<tempfile::TempDir, Problem> {
    tempfile::tempdir().map_err(|e| {
        Problem::new("write_failed", format!("Sound cannot be put aside: {e}."), "Try again.")
    })
}

fn mix(ask: &Ask<'_>, scene: &Scene, part: [i64; 2], to: &Path) -> Result<Option<String>, Problem> {
    let part = part.map(|at| scene.rate().seconds(at));
    let heard = ask.tools.glances.hear(scene.as_of(), part, to, WITHIN);
    heard.map_err(|t| Problem::new("no_sound", t.message, t.fix))
}

/// All of it, measured.
pub fn measured(file: &Path) -> Result<Heard, Problem> {
    let mut sound = decode::open(file, 0.0, None)?;
    Ok(Heard::of(&mut sound, 0.0, None, |_| {}))
}

/// Only how loud it is in each tenth of a second. `also` gets the samples.
fn levels(file: &Path, mut also: impl FnMut(sound::Stereo)) -> Result<Vec<f64>, Problem> {
    let rate = f64::from(sound::RATE);
    let mut ears = [Biquad::ear(rate); 2];
    let (each, mut sum, mut n) = (sound::RATE / 10, 0.0, 0);
    let mut out = Vec::new();
    let done = sound::decode(file, |samples, _| {
        for s in samples {
            for (ear, x) in ears.iter_mut().zip(s) {
                let heard = ear.iter_mut().fold(f64::from(*x), |x, f| f.step(x));
                sum += heard * heard;
            }
            also(*s);
            n += 1;
            if n == each {
                out.push(sum / f64::from(n));
                (sum, n) = (0.0, 0);
            }
        }
        true
    });
    done.map_err(|e| Problem::new("no_sound", e.message, e.fix))?;
    Ok(out)
}

/// Listens to all of it together and to each kind there is.
pub fn listen(ask: &Ask<'_>, scene: &Scene, part: [i64; 2]) -> Result<Sounds, Problem> {
    let folder = folder()?;
    let file = folder.path().join("all.wav");
    let lost = mix(ask, scene, part, &file)?;
    let all = measured(&file)?;
    let kinds: Vec<Group> = Group::ALL.into_iter().filter(|g| g.is_in(&scene.video)).collect();
    let mut each = Vec::new();
    if let [one] = kinds[..] {
        each.push((one, all.weighed.clone()));
    } else {
        for group in kinds {
            let one = with(scene, only(&scene.video, group));
            let file = folder.path().join(format!("{}.wav", group.word()));
            mix(ask, &one, part, &file)?;
            each.push((group, levels(&file, |_| {})?));
        }
    }
    Ok(Sounds { part, all, each, lost })
}

/// The same scene with another version of its video.
fn with(scene: &Scene, video: Arc<Video>) -> Scene {
    let of = scene.as_of();
    Scene::of(video, &of.base, &of.copies)
}

/// How loud a stretch is; quiet moments do not count.
fn loudness(tenths: &[f64]) -> Option<f64> {
    let heard: Vec<f64> = tenths.iter().copied().filter(|p| lufs(*p) > SILENT).collect();
    let mean = heard.iter().sum::<f64>() / heard.len().max(1) as f64;
    (!heard.is_empty()).then(|| lufs(mean))
}

impl Sounds {
    fn of(&self, group: Group) -> Option<&[f64]> {
        self.each.iter().find(|(g, _)| *g == group).map(|(_, v)| &v[..])
    }

    /// How far the voice stands above everything else while it speaks, in LU,
    /// between two moments of this part (in tenths of a second).
    fn above(&self, from: usize, to: usize) -> Option<f64> {
        let voice = self.of(Group::Voice)?;
        let (mut own, mut rest) = (0.0, 0.0);
        for (i, loud) in voice.iter().enumerate().take(to).skip(from) {
            if lufs(*loud) < -45.0 {
                continue;
            }
            own += loud;
            let others = self.each.iter().filter(|(g, _)| *g != Group::Voice);
            rest += others.filter_map(|(_, v)| v.get(i)).sum::<f64>();
        }
        (own > 0.0).then(|| if rest > 0.0 { db(own / rest) } else { 60.0 })
    }

    /// Voices that do not stand well above the rest: which clip, and how far.
    pub fn covered(&self, scene: &Scene) -> Vec<(Arc<Clip>, f64)> {
        let place = scene.place();
        let rate = scene.rate();
        let tenth = |at: i64| (rate.seconds(at - self.part[0]) * 10.0).max(0.0) as usize;
        let voices = place.tracks.iter().filter(|t| t.id.kind == Layer::Voice && !t.head.muted);
        let clips = voices.flat_map(|t| &t.clips);
        let inside = clips.filter(|c| c.end() > self.part[0] && c.at < self.part[1]);
        let all = inside.filter_map(|c| {
            let by = self.above(tenth(c.at), tenth(c.end()))?;
            (by < CLEAR).then(|| (c.clone(), by))
        });
        all.collect()
    }

    /// Stretches of at least half a second in which nothing sounds, in
    /// pictures of the timeline.
    pub fn silences(&self, scene: &Scene) -> Vec<[i64; 2]> {
        let heard = self.all.sounding(0.5);
        let ends = heard.iter().map(|s| s[1]);
        let starts = heard.iter().map(|s| s[0]).chain([self.all.seconds]);
        let gaps = std::iter::once(0.0).chain(ends).zip(starts).filter(|(a, b)| b - a >= 0.5);
        let on = |s: f64| self.part[0] + scene.rate().frames(s);
        gaps.map(|(a, b)| [on(a), on(b)]).collect()
    }
}

fn run(ask: &Ask<'_>, args: &Args) -> Result<Answer, Problem> {
    let which = ask.which(args)?;
    let now = ask.now(&which)?;
    let comp = match args.text("in") {
        Some(name) => scene::comp(&now.video, Some(name))?,
        None => ask.known(&which).open,
    };
    let whole = Scene::new(&now, &now.video, comp.as_ref());
    let kind = args.text("what").and_then(|w| Group::ALL.into_iter().find(|g| g.word() == w));
    if whole.place().is_empty() || !Group::ALL.iter().any(|g| g.is_in(&whole.video)) {
        let fix = "clip_add puts a voice, music or effects on it.";
        return Err(Problem::new("silent", "Nothing on this timeline makes a sound.", fix));
    }
    if let Some(kind) = kind.filter(|k| !k.is_in(&whole.video)) {
        let there: Vec<&str> =
            Group::ALL.into_iter().filter(|g| g.is_in(&whole.video)).map(Group::word).collect();
        let message = format!("There is no {} on this timeline.", kind.word());
        return Err(Problem::new("silent", message, format!("There is: {}.", there.join(", "))));
    }
    let scene = match kind {
        Some(kind) => with(&whole, only(&whole.video, kind)),
        None => whole.clone(),
    };
    let rate = scene.rate();
    let [from, to] = scene::part(&scene.video, scene.place(), args.text("from"), args.text("to"))?;
    let end = to.min(from + rate.frames(LONGEST));
    let part = [from, end];
    let saved =
        args.text("save").map(|name| ask.place.write(name, &[".wav"], false)).transpose()?;

    ask.does(&which, Does::Listens { comp: comp.clone(), from, to: end });
    let folder = folder()?;
    let heard = match kind {
        None => listen(ask, &scene, part)?,
        Some(kind) => {
            let file = folder.path().join("one.wav");
            let lost = mix(ask, &scene, part, &file)?;
            let all = measured(&file)?;
            let each = vec![(kind, all.weighed.clone())];
            Sounds { part, all, each, lost }
        }
    };
    if let Some(to) = &saved {
        let file = folder.path().join("save.wav");
        mix(ask, &scene, part, &file)?;
        files::bring(&file, to)?;
    }
    let song = matches!(kind, None | Some(Group::Music)) && Group::Music.is_in(&scene.video);
    let song = song.then(|| beats(ask, &scene, part, folder.path())).transpose()?.flatten();

    let mut answer = Answer::default();
    let out = &mut answer.words;
    out.push_str(&format!(
        "{}, {} to {}{}",
        named(ask.project(), &which.file),
        rate.short(from),
        rate.short(end),
        kind.map_or(String::new(), |k| format!(", only {}", k.word()))
    ));
    if end < to {
        out.push_str(&format!("\nOnly so far; from={} goes on.", rate.short(end)));
    }
    told(out, &scene, &heard, kind, song.as_ref());
    if let Some(to) = &saved {
        out.push_str(&format!("\nSaved: {}", ask.place.named(to)));
    }
    if let Some(lost) = &heard.lost {
        out.push_str(&format!("\nNot heard: {lost}"));
    }
    if ask.sees {
        let bars = song.as_ref().map(|s| &s.bars[..]).unwrap_or_default();
        let caption = "Loudness over time (LUFS), and under it the clips it comes from:";
        answer.show(caption, chart(&scene, &heard, bars));
    }
    Ok(answer)
}

// ------------------------------------------------------------ in words

fn told(out: &mut String, scene: &Scene, s: &Sounds, kind: Option<Group>, song: Option<&Song>) {
    let rate = scene.rate();
    let line = |out: &mut String, text: &str| {
        out.push('\n');
        out.push_str(text);
    };
    let Some(loud) = s.all.loudness() else {
        line(out, "It is silent.");
        return;
    };
    let aim = match scene.video.loudness.filter(|_| kind.is_none()) {
        Some(aim) if (aim - loud).abs() > 1.0 => {
            format!(" (aim {aim}: the export brings it there)")
        }
        Some(aim) => format!(" (aim {aim})"),
        None => String::new(),
    };
    let peak = db(s.all.true_peak * s.all.true_peak);
    let range = s.all.range().map_or(String::new(), |r| format!(", range {r:.0} LU"));
    line(out, &format!("Loudness {loud:.1} LUFS{aim}, highest peak {peak:.1} dB{range}"));
    if s.all.flat_count > 0 {
        let at: Vec<String> = s.all.flat.iter().take(6).map(|t| at(scene, s, *t)).collect();
        line(out, &format!("Too loud, cut off at the top: {}", at.join(", ")));
    }
    if kind.is_none() && s.each.len() > 1 {
        let each =
            s.each.iter().filter_map(|(g, v)| loudness(v).map(|l| format!("{} {l:.1}", g.word())));
        line(out, &format!("Each by itself: {}", each.collect::<Vec<_>>().join(", ")));
        if let Some(by) = s.above(0, usize::MAX) {
            let much =
                if by >= 40.0 { "nothing else sounds".into() } else { format!("{by:.0} LU") };
            line(out, &format!("While the voice speaks it stands above the rest by: {much}"));
        }
        let low: Vec<String> = s
            .covered(scene)
            .iter()
            .take(NAMED)
            .map(|(c, by)| format!("{} at {} ({by:.0} LU)", c.id, rate.short(c.at)))
            .collect();
        if !low.is_empty() {
            line(
                out,
                &format!(
                    "Hard to understand, under {CLEAR} LU: {}. sound_duck lets the music step back.",
                    low.join(", ")
                ),
            );
        }
    }
    let silent: Vec<String> = s
        .silences(scene)
        .iter()
        .take(NAMED)
        .map(|[a, b]| format!("{} to {}", rate.short(*a), rate.short(*b)))
        .collect();
    if !silent.is_empty() {
        line(out, &format!("Silent: {}", silent.join(", ")));
    }
    if let Some(song) = song {
        let bars: Vec<String> = song.bars.iter().take(BARS).map(|b| rate.short(*b)).collect();
        line(
            out,
            &format!(
                "Beat: {:.1} a minute, {} to a bar. Bars begin at {}{}",
                song.bpm,
                song.per_bar,
                bars.join(", "),
                if song.bars.len() > BARS { " …" } else { "" }
            ),
        );
    }
    let said = said(scene, s.part);
    if !said.is_empty() && !matches!(kind, Some(Group::Music | Group::Effects)) {
        line(out, "Said:");
        for (n, one) in said.iter().enumerate() {
            if n == LINES {
                line(out, &format!("  and {} more; from= and to= show them", said.len() - n));
                break;
            }
            line(out, one);
        }
    }
    if kind.is_none() {
        rows(out, scene, s);
    }
}

fn at(scene: &Scene, s: &Sounds, seconds: f64) -> String {
    scene.rate().short(s.part[0] + scene.rate().frames(seconds))
}

/// `  0:02 to 0:04.1  Some nights are made for this`.
fn said(scene: &Scene, [from, to]: [i64; 2]) -> Vec<String> {
    let rate = scene.rate();
    let tracks = scene.place().tracks.iter().filter(|t| t.id.kind == Layer::Subtitles);
    let clips = tracks.flat_map(|t| &t.clips).filter(|c| c.end() > from && c.at < to);
    let mut all: Vec<(i64, String)> = clips
        .filter_map(|c| {
            let text = c.text()?.replace('\n', " ");
            Some((c.at, format!("  {} to {}  {text}", rate.short(c.at), rate.short(c.end()))))
        })
        .collect();
    all.sort_by_key(|(at, _)| *at);
    all.into_iter().map(|(_, l)| l).collect()
}

/// The chart in a few rows of numbers, for whoever does not see it.
fn rows(out: &mut String, scene: &Scene, s: &Sounds) {
    let tenths = s.all.weighed.len();
    if tenths < 20 {
        return;
    }
    let each = (tenths / 24).max(10);
    let names: Vec<&str> = s.each.iter().map(|(g, _)| g.word()).collect();
    out.push_str(&format!("\nOver time (LUFS): all | {}", names.join(" | ")));
    for from in (0..tenths).step_by(each) {
        let mean = |v: &[f64]| {
            let v = v.get(from..(from + each).min(v.len())).unwrap_or_default();
            loudness(v).map_or("-".into(), |l| format!("{l:.0}"))
        };
        let kinds: Vec<String> = s.each.iter().map(|(_, v)| mean(v)).collect();
        out.push_str(&format!(
            "\n  {}  {} | {}",
            at(scene, s, from as f64 / 10.0),
            mean(&s.all.weighed),
            kinds.join(" | ")
        ));
    }
}

// ------------------------------------------------------------ beats

pub struct Song {
    pub bpm: f64,
    pub per_bar: usize,
    /// In pictures of the timeline.
    pub bars: Vec<i64>,
}

/// The beat of the music in a part, when it has one that can be counted.
pub fn beats(
    ask: &Ask<'_>,
    scene: &Scene,
    [from, to]: [i64; 2],
    folder: &Path,
) -> Result<Option<Song>, Problem> {
    let rate = scene.rate();
    let to = to.min(from + rate.frames(SONG));
    let one = with(scene, only(&scene.video, Group::Music));
    let file = folder.join("song.wav");
    mix(ask, &one, [from, to], &file)?;
    song(&file).map(|s| {
        s.map(|p| {
            let on = |s: &f64| from + rate.frames(*s);
            let beats: Vec<i64> = p.pulse.beats.iter().map(on).collect();
            let bars = p.pulse.bars.iter().filter_map(|i| beats.get(*i).copied()).collect();
            Song { bpm: p.pulse.bpm, per_bar: p.pulse.per_bar, bars }
        })
    })
}

/// A piece of music by its file, when it has a beat.
pub fn song(file: &Path) -> Result<Option<Piece>, Problem> {
    // Every other sample is enough for that.
    let (mut middle, mut sides) = (Vec::new(), Vec::new());
    let mut last: Option<sound::Stereo> = None;
    levels(file, |s| match last.take() {
        Some(l) => {
            middle.push((l[0] + l[1] + s[0] + s[1]) / 4.0);
            sides.push((l[0] - l[1] + s[0] - s[1]) / 4.0);
        }
        None => last = Some(s),
    })?;
    let piece = Piece::of(&middle, &sides, f64::from(sound::RATE) / 2.0, None, None);
    Ok(piece.has_beat().then_some(piece))
}

// ------------------------------------------------------------ the chart

const WIDE: usize = 1200;
const HIGH: i32 = 230;
const LEFT: i32 = 74;
const TOP: i32 = 36;
const ROW: i32 = 24;
/// The quietest and the loudest it shows, in LUFS.
const FLOOR: f64 = -50.0;
const ROOF: f64 = -5.0;

fn chart(scene: &Scene, s: &Sounds, bars: &[i64]) -> Pic {
    let place = scene.place();
    let rate = scene.rate();
    let row_of = |kind: Layer| {
        let own = place.tracks.iter().filter(|t| t.id.kind == kind && !t.head.muted);
        let clips: Vec<&Arc<Clip>> = own
            .flat_map(|t| &t.clips)
            .filter(|c| c.end() > s.part[0] && c.at < s.part[1])
            .collect();
        (!clips.is_empty()).then_some((kind, clips))
    };
    let rows: Vec<_> =
        [Layer::Picture, Layer::Subtitles, Layer::Voice, Layer::Music, Layer::Effects]
            .into_iter()
            .filter_map(row_of)
            .collect();
    let ground = TOP + HIGH + 26;
    let tall = ground + rows.len() as i32 * ROW + 10;
    let mut p = canvas::blank(WIDE, tall as usize, GROUND);
    let [from, to] = s.part.map(|at| rate.seconds(at));
    let plot = Plot {
        at: [LEFT, TOP, WIDE as i32 - LEFT - 14, HIGH],
        x: [from, to.max(from + 0.1)],
        y: [FLOOR, ROOF],
        kind: Default::default(),
    };
    let across = |at: f64| plot.put(at, FLOOR)[0].round() as i32;
    plot.up(&mut p, &plot.heights(), true);
    seconds(&mut p, scene, &plot);
    // Cuts of the picture, quietly, and the bars of the music at the bottom.
    let cuts = scene::cuts(place, s.part);
    if cuts.len() < 120 {
        for cut in cuts {
            canvas::bar(&mut p, across(rate.seconds(cut)), TOP, 1, HIGH, [70, 74, 86, 130]);
        }
    }
    for bar in bars {
        canvas::bar(&mut p, across(rate.seconds(*bar)), TOP + HIGH - 9, 2, 9, AQUA);
    }
    if let Some(aim) = scene.video.loudness {
        let y = plot.put(from, aim)[1].round() as i32;
        for x in (LEFT..WIDE as i32 - 14).step_by(12) {
            canvas::bar(&mut p, x, y, 6, 1, MUTED);
        }
    }
    let several = s.each.len() > 1;
    for (group, tenths) in &s.each {
        plot.line(&mut p, &curve(tenths, from), if several { 2.0 } else { 2.4 }, group.colour());
    }
    if several {
        plot.line(&mut p, &curve(&s.all.weighed, from), 1.4, TEXT);
    }
    for t in s.all.flat.iter().take(40) {
        canvas::bar(&mut p, across(from + t), TOP - 6, 3, 6, CRITICAL);
    }
    // What the lines are.
    let mut x = LEFT as f32;
    let all = several.then_some(("all together", TEXT));
    let kinds = s.each.iter().map(|(g, _)| (g.word(), g.colour()));
    for (word, colour) in all.into_iter().chain(kinds) {
        canvas::dot(&mut p, [x + 5.0, 16.0], 4.5, colour);
        canvas::text(&mut p, [x + 14.0, 20.5], 13.0, word, TEXT);
        x += text_width(word, 13.0) + 34.0;
    }
    for (n, (kind, clips)) in rows.iter().enumerate() {
        let y = ground + n as i32 * ROW;
        canvas::text(&mut p, [6.0, y as f32 + 15.0], 12.0, kind.word(), MUTED);
        let ink = Group::of(*kind).filter(|_| kind.is_sound()).map_or(LINE, Group::colour);
        for c in clips {
            let a = across(rate.seconds(c.at.max(s.part[0])));
            let b = across(rate.seconds(c.end().min(s.part[1])));
            let wide = (b - a - 1).max(1);
            canvas::bar(&mut p, a, y, wide, ROW - 4, RAISED);
            canvas::bar(&mut p, a, y, wide, 2, ink);
            let words = if c.is_text() {
                c.text().unwrap_or("").replace('\n', " ")
            } else {
                c.id.to_string()
            };
            if wide > 22 {
                let words = canvas::fitting(&words, wide as f32 - 8.0, 12.0);
                canvas::text(&mut p, [a as f32 + 4.0, y as f32 + 15.0], 12.0, &words, TEXT);
            }
        }
    }
    p
}

/// Loudness in short windows, as points of the chart.
fn curve(tenths: &[f64], from: f64) -> Vec<[f64; 2]> {
    // As the ear takes it, 0.4 s at once; more when there is much of it.
    let window = (tenths.len() / 500).max(4).min(tenths.len().max(1));
    let step = (window / 4).max(1);
    let mut out = Vec::new();
    let mut i = 0;
    while i + window <= tenths.len() {
        let mean = tenths[i..i + window].iter().sum::<f64>() / window as f64;
        let at = from + (i as f64 + window as f64 / 2.0) / 10.0;
        out.push([at, lufs(mean).clamp(FLOOR, ROOF)]);
        i += step;
    }
    out
}

/// The times under it, as they are written everywhere else.
fn seconds(p: &mut Pic, scene: &Scene, plot: &Plot) {
    let [from, to] = plot.x;
    let step = even_step((to - from) * 74.0 / f64::from(plot.at[2]));
    let step = if step < 1.0 { 1.0f64.min((to - from).max(0.2) / 4.0) } else { step };
    let mut at = (from / step).ceil() * step;
    while at <= to + 1e-6 {
        let x = plot.put(at, plot.y[0])[0].round();
        canvas::bar(p, x as i32, TOP + HIGH, 1, 4, MUTED);
        let words = scene.rate().short(scene.rate().frames(at));
        let left = (x - text_width(&words, 12.0) / 2.0).min(p.w as f32 - 36.0);
        canvas::text(p, [left, (TOP + HIGH) as f32 + 17.0], 12.0, &words, MUTED);
        at += step;
    }
}
