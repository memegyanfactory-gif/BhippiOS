//! `sound_look`: a sound as a sound studio shows it: its wave, its
//! frequencies over time with hertz, seconds and dBFS beside them, how loud
//! the ear hears it, the tones it is made of, a voice's pitch, the bars of
//! music. With the numbers behind it, so that an agent, who cannot hear, can
//! judge a sound, find what is wrong in it, compare two of them, and choose
//! one of many takes.

mod graphs;
mod said;
mod takes;

use serde_json::{Value, json};

use crate::args::{Args, Kind, Tool, may, must};
use crate::chart::Axis;
use crate::clip::{self, Row, is_video};
use crate::decode::{self, Sound};
use crate::files::{png, store};
use crate::hear::Heard;
use crate::motion::Moves;
use crate::music::{self, Piece};
use crate::shades::{Shader, Shades, Sharp, rows};
use crate::voice::{self, Lower, Pitch};
use crate::{Answer, Place, Problem, short};

use graphs::{ACROSS, Board, Span};

const VIEWS: &[&str] = &["all", "frequencies", "wave", "loudness", "made_of", "pitch", "music"];

pub const TOOL: Tool = Tool {
    name: "sound_look",
    family: "sound",
    about: "Shows a sound, or the sound of a film, as graphs and numbers: wave, frequencies over time (Hz, seconds, dBFS), loudness, the tones it is made of, a voice's pitch, the bars, chords and tune of music. Finds clicks, gaps, clipping, silences, beginnings, tempo and key. Compares two sounds, or a voice with the mix round it.",
    params: &[
        must(
            "file",
            Kind::Text,
            "WAV, OGG, MP3, FLAC, or a film; a folder or takes/*.wav shows up to 24 takes on one sheet, with numbers to choose one by",
        ),
        may("takes", Kind::Texts, "More sounds for that sheet"),
        may("from", Kind::Number, "Second to begin at"),
        may("to", Kind::Number, "Second to end at; a short part shows finer things"),
        may(
            "view",
            Kind::Word(VIEWS),
            "all; frequencies (large); wave (under 0.1 s one wave is measured); loudness (in rows, for whole scenes); made_of (its tones); pitch (of a voice); music (bars, chords, tune)",
        ),
        may("with", Kind::Text, "A second sound: the same graphs of both, and how they differ"),
        may(
            "voice",
            Kind::Text,
            "The voice alone, as long as `file` or one line that lies somewhere in it: where it lies, and how far each line stands above the rest",
        ),
        may(
            "marks",
            Kind::Texts,
            "Moments to mark: \"12.5 the door opens\"; \"cuts\" marks the cuts of a film",
        ),
        may("spans", Kind::Texts, "Stretches to mark: \"12.5-14 line 3\""),
        may(
            "fps",
            Kind::Number,
            "For a voice: how far a mouth is open in every frame of a film with so many a second, 0 shut, 1 wide",
        ),
        may("hz", Kind::Numbers, "Frequencies to show: [lowest, highest]"),
        may(
            "scale",
            Kind::Word(&["even", "ratio"]),
            "Frequencies in even steps (default) or as the ear hears them",
        ),
        may("floor", Kind::Number, "The quietest level shown, in dBFS"),
        may(
            "sharp",
            Kind::Word(&["both", "time", "tones"]),
            "What is kept sharpest: both, moments, or single tones",
        ),
        may(
            "channels",
            Kind::Word(&["both", "apart", "left", "right"]),
            "Left and right as one, or each by itself",
        ),
        may("row", Kind::Number, "loudness, music: seconds in one row"),
        may("bpm", Kind::Number, "music: its beats a minute, when known"),
        may("beats", Kind::Whole, "music: beats in a bar, when known"),
        may(
            "notes",
            Kind::Text,
            "music: write beats, bars, chords, tune, bass and parts to this .json or .mid",
        ),
        may("save", Kind::Text, "Also keep the picture as this .png"),
        may("replace", Kind::Flag, "The file may take the place of another"),
    ],
    run: look,
};

/// Samples that are kept as they are: ten seconds.
const KEPT: usize = 480_000;
/// Longest part in seconds in which a voice or the notes are followed.
const FOLLOWED: f64 = 1200.0;
/// A voice nearer than this above the rest is hard to understand.
const CLEAR: f64 = 9.0;

/// A sound, read for its graphs.
struct Own {
    name: String,
    /// How long the whole file is, in seconds.
    whole: f64,
    sound: Sound,
    heard: Heard,
    /// All samples of a short part, left and right.
    raw: Vec<[f32; 2]>,
    /// About 16,000 samples a second, for what a voice does.
    low: Vec<f32>,
    low_rate: f64,
    /// What a musician hears in it, where that was asked for or it is quick
    /// to tell.
    piece: Option<Piece>,
}

/// What is wanted of a sound besides its measurements.
#[derive(Clone, Copy)]
struct Want {
    voice: bool,
    /// Its music, or None for not at all.
    music: Option<Asked>,
}

#[derive(Clone, Copy)]
struct Asked {
    bpm: Option<f64>,
    beats: Option<usize>,
    /// Whatever the length: a part that is too long is a mistake.
    must: bool,
}

fn pair(f: &[f32]) -> [f32; 2] {
    [f[0], f[f.len().min(2) - 1]]
}

/// Opens a sound, and says how long the whole of it is.
fn opened(place: &Place, name: &str, from: f64, to: Option<f64>) -> Result<(Sound, f64), Problem> {
    let mut sound = decode::open(&place.read(name)?, from, to)?;
    if sound.reader.said.is_none() {
        let n = sound.reader.count();
        sound.again()?;
        sound.reader.said = Some(n);
    }
    let ends = sound.begins + sound.reader.said.unwrap_or(0) as f64 / f64::from(sound.reader.rate);
    Ok((sound, ends))
}

impl Own {
    /// A voice alone: the same part of a file as long as the mix, else all of
    /// it, as it may be one line that lies somewhere in the mix.
    fn alone(place: &Place, name: &str, mix: &Self, to: Option<f64>) -> Result<Self, Problem> {
        let want = Want { voice: true, music: None };
        let same = opened(place, name, 0.0, None)?.1 > 0.9 * mix.whole;
        let (from, to) = if same { (mix.heard.from, to) } else { (0.0, None) };
        Self::read(place, name, from, to, want)
    }

    fn read(
        place: &Place,
        name: &str,
        from: f64,
        to: Option<f64>,
        want: Want,
    ) -> Result<Self, Problem> {
        let (mut sound, ends) = opened(place, name, from, to)?;
        let rate = f64::from(sound.reader.rate);
        let seconds = to.map_or(ends, |t| t.min(ends)) - from;
        if seconds * rate < 1.0 {
            let words = format!(
                "{name} is {} seconds long; from {from} there is nothing.",
                crate::chart::said(ends)
            );
            return Err(Problem::new(
                "bad_value",
                words,
                "Give from and to in seconds, inside the sound.",
            ));
        }
        if seconds > FOLLOWED && (want.voice || want.music.is_some_and(|m| m.must)) {
            let words = format!(
                "A voice or notes are followed in up to {} minutes at once.",
                FOLLOWED / 60.0
            );
            return Err(Problem::new("too_long", words, "Give a part with from and to."));
        }
        // A short sound and a very long one are not read as music unasked.
        let asked = want.music.filter(|m| m.must || (6.0..=FOLLOWED / 2.0).contains(&seconds));
        let mut lower = Lower::new(rate, voice::SPOKEN);
        let (mut middle, mut sides) =
            (Lower::new(rate, music::RATE), Lower::new(rate, music::RATE));
        let (low_rate, half_rate) = (lower.rate, middle.rate);
        let keep = seconds * rate < KEPT as f64;
        let mut raw = Vec::new();
        let heard = Heard::of(&mut sound, from, to, |f| {
            let [l, r] = pair(f);
            if want.voice {
                lower.hear((l + r) / 2.0);
            }
            if asked.is_some() {
                middle.hear((l + r) / 2.0);
                sides.hear((l - r) / 2.0);
            }
            if keep {
                raw.push([l, r]);
            }
        });
        if heard.seconds <= 0.0 {
            return Err(Problem::new(
                "bad_sound",
                format!("{name} holds no sound that can be read."),
                "Use another file.",
            ));
        }
        let low = if want.voice { lower.done() } else { Vec::new() };
        let piece = asked
            .filter(|_| heard.loudness().is_some())
            .map(|m| Piece::of(&middle.done(), &sides.done(), half_rate, m.bpm, m.beats));
        Ok(Self {
            name: name.rsplit(['/', '\\']).next().unwrap_or(name).into(),
            whole: ends,
            sound,
            heard,
            raw,
            low,
            low_rate,
            piece,
        })
    }

    /// Its frequencies over time, one column for each pixel across.
    fn shades(
        &mut self,
        [wide, tall]: [i32; 2],
        long: f64,
        hz: [f64; 2],
        up: Axis,
        sharp: Sharp,
    ) -> Result<Shades, Problem> {
        let h = &self.heard;
        let rows = rows(hz[0], hz[1], tall as usize, up == Axis::Octaves);
        let mut s = Shader::new(h.rate, long, wide as usize, &rows, sharp);
        if self.raw.is_empty() {
            self.sound.again()?;
            self.sound.each(h.from, Some(h.from + h.seconds), |f| {
                let [l, r] = pair(f);
                s.hear(l, r);
            });
        } else {
            self.raw.iter().for_each(|f| s.hear(f[0], f[1]));
        }
        Ok(s.finish())
    }

    /// Up to where there is something to see, as a number that reads well.
    fn highest(&self) -> f64 {
        let h = &self.heard;
        let all: f64 = h.even.iter().skip(1).map(|p| p.sqrt()).sum();
        let mut sum = 0.0;
        let last = h.even.iter().skip(1).position(|p| {
            sum += p.sqrt();
            sum > all * 0.97
        });
        let hz = (last.unwrap_or(0) + 1) as f64 * h.each * 1.15;
        let good = [2.0, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0, 12.0, 16.0, 20.0, 24.0].map(|k| k * 1000.0);
        good.into_iter().find(|g| *g >= hz).unwrap_or(24_000.0).min(h.rate / 2.0)
    }
}

/// `12.5`, `1:12.5` or `0:01:12.5` as seconds.
fn seconds(s: &str) -> Option<f64> {
    let parts: Option<Vec<f64>> =
        s.trim().split(':').map(|p| p.trim().parse::<f64>().ok().filter(|v| *v >= 0.0)).collect();
    parts.filter(|p| p.len() <= 3).map(|p| p.into_iter().fold(0.0, |a, v| a * 60.0 + v))
}

/// A moment or a stretch and its name.
fn named(a: &Args, key: &str) -> Result<Vec<Span>, Problem> {
    let example = if key == "spans" {
        "Write \"12.5-14 line 3\"."
    } else {
        "Write \"12.5 the door opens\", or \"cuts\"."
    };
    let mut out = Vec::new();
    for s in a.texts(key).into_iter().filter(|s| key == "spans" || s.trim() != "cuts") {
        let (time, name) = s.trim().split_once(char::is_whitespace).unwrap_or((s.trim(), ""));
        let read = if key == "spans" {
            time.split_once('-').and_then(|(a, b)| Some((seconds(a)?, seconds(b)?)))
        } else {
            seconds(time).map(|t| (t, t))
        };
        let Some((from, to)) = read.filter(|(a, b)| a <= b) else {
            return Err(a.wrong(key, format!("`{s}` does not begin with a time."), example));
        };
        out.push(Span { from, to, name: name.trim().into(), db: None });
    }
    Ok(out)
}

/// The cuts of a film as marks.
fn cuts(a: &Args, place: &Place, name: &str, from: f64, to: f64) -> Result<Vec<Span>, Problem> {
    if !is_video(name) {
        return Err(a.wrong(
            "marks",
            "`cuts` needs a film.",
            "Give the film as `file`, or write the moments.",
        ));
    }
    let want = clip::Want { from: Some(from), to: Some(to), most: 4000, moments: 1, long: 160.0 };
    let row = Row::read(place, &[name], want)?;
    if row.moments || row.every > 1 {
        return Err(a.wrong(
            "marks",
            "Cuts are looked for in up to 40 seconds of full HD at once.",
            "Give a shorter part with from and to.",
        ));
    }
    let frames: Vec<_> = row.frames.iter().map(|f| f.1.clone()).collect();
    let fps = row.fps.unwrap_or(24.0);
    let at = |c: usize| from + (c + 1) as f64 / fps;
    Ok(Moves::of(&frames, true)
        .cuts
        .into_iter()
        .map(|c| Span { from: at(c), to: at(c), name: "cut".into(), db: None })
        .collect())
}

fn look(a: &Args, place: &Place) -> Result<Answer, Problem> {
    let view = a.text("view").unwrap_or("all");
    let from = a.within("from", 0.0, 1e6, 0.0)?;
    let to = a.number("to");
    if to.is_some_and(|t| t <= from) {
        return Err(a.wrong("to", "It is not after `from`.", "Give both in seconds."));
    }
    let mut names = Vec::new();
    for n in a.text("file").into_iter().chain(a.texts("takes")) {
        for one in place.sounds(n)?.iter().map(|p| place.named(p)) {
            if !names.contains(&one) {
                names.push(one);
            }
        }
    }
    if names.len() > 1 {
        return takes::sheet(a, place, &names, from, to);
    }
    let name = names.first().map_or("", String::as_str);
    let bpm = match a.number("bpm") {
        Some(v) if !(20.0..=400.0).contains(&v) => {
            return Err(a.wrong(
                "bpm",
                "It is outside 20 to 400.",
                "Leave it out to have it found.",
            ));
        }
        v => v,
    };
    let beats = if a.has("beats") { Some(a.whole("beats", 2, 12, 4)?) } else { None };
    let must = view == "music" || a.has("notes");
    let asked = (must || view == "all").then_some(Asked { bpm, beats, must });
    let voice = view == "pitch" || ["voice", "with", "fps"].iter().any(|k| a.has(k));
    let want = Want { voice, music: asked };
    let mut all = vec![Own::read(place, name, from, to, want)?];
    if let Some(other) = a.text("with") {
        all.push(Own::read(place, other, from, to, want)?);
    }
    let ends = from + all.iter().map(|o| o.heard.seconds).fold(0.0, f64::max);
    let mut marks = named(a, "marks")?;
    if a.texts("marks").iter().any(|m| m.trim() == "cuts") {
        marks.extend(cuts(a, place, name, from, ends)?);
        marks.sort_by(|a, b| a.from.total_cmp(&b.from));
    }
    let mut spans = named(a, "spans")?;
    let mut out = Answer::default();
    for (k, v) in said::facts(&all[0], view, from > 0.0, to.is_some_and(|t| t < ends + 1e-6)) {
        out.fact(&k, v);
    }
    if let Some(voice) = a.text("voice") {
        let own = Own::alone(place, voice, &all[0], to)?;
        spans = above(&all[0], &own, spans, &mut out)?;
    }
    if let [one, two] = &all[..] {
        out.fact("with", said::apart(one, two));
    }

    if let Some(notes) = a.text("notes") {
        let Some(p) = &all[0].piece else {
            return Err(Problem::new(
                "silent",
                format!("{name} is silent here."),
                "Give another part.",
            ));
        };
        let path = place.write(notes, &[".json", ".mid"], a.flag("replace"))?;
        let midi = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mid"));
        let bytes = if midi { p.midi(from) } else { format!("{:#}\n", p.json(from)).into_bytes() };
        store(&path, &bytes)?;
        out.fact("notes_saved", place.named(&path));
    }

    let mut board = Board { time: [from, ends], marks, spans, pics: Vec::new() };
    let caption = draw(a, view, &mut all, &mut board, &mut out)?;
    if a.has("fps") && view != "pitch" {
        let line = voice::pitch(&all[0].low, all[0].low_rate, 60.0, 900.0);
        syllables(a, &all[0], &line, &mut out)?;
    }
    let pic = board.whole();
    if let Some(save) = a.text("save") {
        let path = place.write(save, &[".png"], a.flag("replace"))?;
        store(&path, &png(&pic)?)?;
        out.fact("saved", place.named(&path));
    }
    out.show(caption, pic);
    Ok(out)
}

/// Where a voice lies in a mix, and how far it stands above the rest: in the
/// stretches asked for, or in those in which it sounds.
fn above(mix: &Own, own: &Own, asked: Vec<Span>, out: &mut Answer) -> Result<Vec<Span>, Problem> {
    let (from, rate) = (mix.heard.from, mix.low_rate);
    let same = voice::at_rate(&own.low, own.low_rate, rate);
    let lag = voice::laid(&mix.low, &same, rate);
    // The second of the mix at which the voice begins.
    let begins = from + lag.unwrap_or(0) as f64 / rate;
    let mut spans = if asked.is_empty() {
        let line = |s: [f64; 2]| Span {
            from: begins + s[0],
            to: begins + s[1],
            name: String::new(),
            db: None,
        };
        own.heard.sounding(0.35).into_iter().filter(|s| s[1] - s[0] > 0.12).map(line).collect()
    } else {
        asked
    };
    let ends = from + mix.heard.seconds;
    let inside = |s: &Span| s.from < ends && s.to > from;
    let parts: Vec<[f64; 2]> = spans
        .iter()
        .filter(|s| inside(s))
        .map(|s| [s.from.max(from), s.to.min(ends)].map(|t| (t - begins).max(0.0)))
        .collect();
    let found = voice::above(&mix.low, &same, rate, lag, &parts);
    for (s, db) in spans.iter_mut().filter(|s| inside(s)).zip(&found.db) {
        s.db = *db;
    }
    if spans.iter().all(|s| s.db.is_none()) {
        return Err(Problem::new(
            "bad_value",
            format!("{} is silent here.", own.name),
            "Give the voice alone, or another part.",
        ));
    }
    let line = |s: &Span| -> Option<Value> {
        let mut v = json!({ "from": short(s.from, 2), "to": short(s.to, 2), "above_db": short(s.db?, 1), "clear": s.db? >= CLEAR });
        if !s.name.is_empty() {
            v["name"] = s.name.clone().into();
        }
        Some(v)
    };
    let mut said = json!({
        "is_in_this_sound": lag.is_some(),
        "lines": spans.iter().filter_map(line).take(60).collect::<Vec<_>>(),
        "note": format!("Against everything else from 300 to 4000 Hz. Under {CLEAR} dB words are hard to understand."),
    });
    if let Some(db) = found.laid_in {
        // For a part of a long file: where that file itself begins.
        said["its_file_begins_at"] = short(begins + found.part / rate - own.heard.from, 4);
        said["laid_in_by_db"] = short(db, 1);
    }
    out.fact("voice", said);
    Ok(spans)
}

/// The syllables of a voice, and with `fps` a mouth that goes with them.
fn syllables(a: &Args, own: &Own, line: &Pitch, out: &mut Answer) -> Result<(), Problem> {
    let level = voice::levels(&own.low, own.low_rate);
    let hills = voice::hills(&level, line);
    out.fact("syllables", said::syllables(&hills, own.heard.from));
    if a.has("fps") {
        let fps = a.within("fps", 1.0, 240.0, 24.0)?;
        out.fact("mouth", said::mouth(&voice::mouth(&level, &hills, fps), fps));
    }
    Ok(())
}

/// Draws the graphs of a view; the words under them.
fn draw(
    a: &Args,
    view: &str,
    all: &mut [Own],
    b: &mut Board,
    out: &mut Answer,
) -> Result<String, Problem> {
    let many = all.len() as i32;
    let up = if a.text("scale") == Some("ratio") { Axis::Octaves } else { Axis::Hertz };
    let sharp = match a.text("sharp") {
        Some("time") => Sharp::Time,
        Some("tones") => Sharp::Tones,
        _ => Sharp::Both,
    };
    let half = all.iter().map(|o| o.heard.rate / 2.0).fold(f64::MAX, f64::min);
    let least = if up == Axis::Octaves { 30.0 } else { 0.0 };
    let given = match a.numbers("hz")[..] {
        [] => None,
        [lo, hi] if lo >= 0.0 && hi > lo + 1.0 && lo < half => {
            Some([lo.max(if up == Axis::Octaves { 10.0 } else { 0.0 }), hi.min(half)])
        }
        _ => {
            return Err(a.wrong(
                "hz",
                "It takes two frequencies.",
                "Write [lowest, highest], such as [0, 8000].",
            ));
        }
    };
    let highest = all.iter().map(Own::highest).fold(0.0, f64::max).min(half);
    let sides: &[Option<usize>] = match a.text("channels").unwrap_or("both") {
        "apart" => &[Some(0), Some(1)],
        "left" => &[Some(0)],
        "right" => &[Some(1)],
        _ => &[None],
    };
    let floor = a.number("floor").map(|f| f.clamp(-140.0, -10.0) as f32);
    let frequencies =
        |b: &mut Board, all: &mut [Own], hz: [f64; 2], tall: i32| -> Result<(), Problem> {
            let long = b.time[1] - b.time[0];
            let drawn = all
                .iter_mut()
                .map(|o| o.shades([ACROSS, tall], long, hz, up, sharp))
                .collect::<Result<Vec<_>, _>>()?;
            b.frequencies(all, &drawn, sides, hz, up, floor);
            Ok(())
        };
    let seconds = b.time[1] - b.time[0];
    Ok(match view {
        "frequencies" => {
            let tall = (780 / (many * sides.len() as i32)).clamp(150, 620);
            frequencies(b, all, given.unwrap_or([least, highest]), tall)?;
            "Frequencies over time: the brighter, the louder.".into()
        }
        "wave" => {
            let one = all
                .iter()
                .map(|o| b.wave(o, (520 / many).clamp(150, 360), true))
                .collect::<Vec<_>>();
            if let Some(w) = one.into_iter().next().flatten() {
                out.fact("one_wave", w);
            }
            "The wave: how the air moves, over time.".into()
        }
        "loudness" => {
            let row = match a.number("row") {
                Some(r) if r >= 0.5 => r.max(seconds / 12.0),
                Some(_) => {
                    return Err(a.wrong("row", "It is too short.", "Give at least half a second."));
                }
                None => graphs::rows_of(seconds, 8 / many as usize),
            };
            b.loudness(all, row);
            "How loud the ear hears it, in LUFS.".into()
        }
        "made_of" => {
            let hz = given.map_or([20.0, highest.max(4000.0)], |h| [h[0].max(10.0), h[1]]);
            for o in all.iter() {
                b.tones(o, hz, (560 / many).clamp(180, 420));
            }
            "How loud each frequency is over the whole part; its strongest tones by name.".into()
        }
        "pitch" => {
            let hz = given.unwrap_or([55.0, 1000.0]);
            let mut lines = Vec::new();
            for o in all.iter() {
                lines.push(voice::pitch(
                    &o.low,
                    o.low_rate,
                    hz[0].max(40.0),
                    hz[1].min(o.low_rate / 4.0),
                ));
            }
            out.fact("pitch", said::pitch(&lines[0], b.time[0]));
            syllables(a, &all[0], &lines[0], out)?;
            if let (Some(two), Some(w)) = (lines.get(1), out.facts.get_mut("with")) {
                w["pitch"] = said::pitch(two, b.time[0]);
            }
            let top = lines.iter().filter_map(|l| l.said()).map(|s| s.0[2]).fold(150.0, f64::max);
            let shown = [0.0, (top * 6.0).clamp(1200.0, 5000.0).min(half)];
            let drawn = all
                .iter_mut()
                .map(|o| o.shades([ACROSS, 300 / many], seconds, shown, Axis::Hertz, sharp))
                .collect::<Result<Vec<_>, _>>()?;
            for ((o, s), l) in all.iter().zip(&drawn).zip(&lines) {
                b.pitch(o, s, shown, l, 260 / many);
            }
            "Above: the pitch drawn on the frequencies. Below: the same as notes.".into()
        }
        "music" => {
            let row = match a.number("row") {
                Some(r) if r >= 2.0 => r.max(seconds / 8.0),
                Some(_) => {
                    return Err(a.wrong("row", "It is too short.", "Give at least two seconds."));
                }
                None => graphs::staves_of(seconds, 4 / many as usize),
            };
            for (i, o) in all.iter().enumerate() {
                let Some(p) = &o.piece else { continue };
                b.music(o, p, row);
                let words = said::music(p, &o.heard);
                match (i, out.facts.get_mut("with")) {
                    (0, _) => out.fact("music", words),
                    (_, Some(w)) => w["music"] = words,
                    _ => {}
                }
            }
            if b.pics.is_empty() {
                b.loudness(all, seconds);
            }
            "Which notes sound when, the brighter, the stronger. Blue: the tune; orange: the bass. Above: the parts (the same letter: alike) and the chords; lines: the bars, with their numbers below.".into()
        }
        _ => {
            let panels = many * sides.len() as i32;
            for o in all.iter() {
                b.wave(o, (130 / many).max(80), false);
            }
            frequencies(b, all, given.unwrap_or([least, highest]), (440 / panels).max(140))?;
            b.loudness(all, seconds);
            "Its wave, its frequencies over time (the brighter, the louder) and how loud the ear hears it.".into()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read_as_people_write_them() {
        assert_eq!(
            ["12.5", "1:12.5", "0:01:02", "x", "1:-2"].map(seconds),
            [Some(12.5), Some(72.5), Some(62.0), None, None]
        );
    }
}
