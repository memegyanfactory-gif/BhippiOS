//! What is known of the files of a project. Each is gone through once, in the
//! process that looks; what was found, and what somebody saw in it, is kept
//! with the project, so that no chat has to begin anew.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bhippi_film::found::since_1970;
use bhippi_film::glance::Studied;
use bhippi_film::reader::Kind;
use bhippi_film::study::{Shot, Study};
use bhippi_film::ticks;
use bhippi_media::Problem;
use bhippi_media::hear::db;
use bhippi_video::commands::sound_layer;
use bhippi_video::doc::Kind as Layer;
use serde::{Deserialize, Serialize};

use crate::Ask;
use crate::hear;
use crate::which::{last_name, named, plain};

/// Beside the project's other notes of ours.
const FACTS: &str = ".bhippi/video/facts";
/// A newer way of looking makes older notes worthless, except for the words.
const FORMAT: u32 = 1;
/// So long one call looks through files.
pub const TIME: Duration = Duration::from_secs(22);
/// Longer sounds are not listened to as a whole.
const LONG: f64 = 900.0;
/// So many stretches of a sound, and so many beats, are kept.
const PARTS: usize = 80;
const BEATS: usize = 2_000;

/// What is known of one file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Known {
    format: u32,
    /// The file as it was then.
    weight: u64,
    changed: i64,
    pub film: Option<Study>,
    pub sound: Option<Sound>,
    /// Why nothing is known.
    pub trouble: Option<String>,
    /// What it is, in somebody's words.
    pub says: String,
    /// The same for its shots, each with a moment inside it.
    pub shots: Vec<(f64, String)>,
}

/// What it sounds like.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Sound {
    /// In LUFS; none when it is silent.
    pub loud: Option<f64>,
    /// In dB.
    pub peak: f64,
    /// Where something is heard, in seconds.
    pub parts: Vec<[f64; 2]>,
    pub song: Option<Song>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Song {
    pub bpm: f64,
    pub per_bar: usize,
    /// In seconds.
    pub beats: Vec<f64>,
    pub bars: Vec<f64>,
}

impl Known {
    pub fn seconds(&self) -> f64 {
        self.film.as_ref().map_or(0.0, |f| ticks::seconds(f.facts.end))
    }

    pub fn kind(&self) -> Option<Kind> {
        self.film.as_ref().map(|f| f.facts.kind)
    }

    /// Nothing is left to be found out.
    fn is_whole(&self) -> bool {
        self.trouble.is_some()
            || self.film.as_ref().is_some_and(|f| {
                f.is_whole() && (f.facts.kind != Kind::Sound || self.sound.is_some())
            })
    }

    /// What somebody said of the shot that lies around this moment.
    pub fn said(&self, shot: &Shot) -> Option<&str> {
        let inside = |(at, _): &&(f64, String)| (shot.from..shot.to).contains(at);
        self.shots.iter().find(inside).map(|(_, s)| s.as_str())
    }

    /// Writes down what somebody saw: in the whole of it, or in one shot.
    pub fn tell(&mut self, shot: Option<usize>, words: &str) -> bool {
        let words = words.trim().to_string();
        let Some(shot) = shot else {
            self.says = words;
            return true;
        };
        let all = self.film.as_ref().map(|f| &f.shots[..]).unwrap_or_default();
        let Some(shot) = shot.checked_sub(1).and_then(|n| all.get(n)) else { return false };
        let ([from, to], middle) = ([shot.from, shot.to], (shot.from + shot.to) / 2.0);
        self.shots.retain(|(at, _)| !(from..to).contains(at));
        self.shots.push((middle, words));
        self.shots.sort_by(|a, b| a.0.total_cmp(&b.0));
        true
    }
}

/// Where what is known of this file is written.
fn note(project: &Path, file: &Path) -> PathBuf {
    let name = named(project, &plain(file)).to_lowercase();
    // FNV: short, and the same on every computer.
    let mark = name
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    let plain: String = last_name(file)
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .take(40)
        .collect();
    project.join(FACTS).join(format!("{plain}-{:08x}.json", mark as u32 ^ (mark >> 32) as u32))
}

fn stamp(file: &Path) -> Option<(u64, i64)> {
    let about = fs::metadata(file).ok()?;
    Some((about.len(), since_1970(&about)))
}

/// What was found out before, as far as it is still true.
pub fn read(project: &Path, file: &Path) -> Known {
    let text = fs::read_to_string(note(project, file)).unwrap_or_default();
    let mut known: Known = serde_json::from_str(&text).unwrap_or_default();
    let (weight, changed) = stamp(file).unwrap_or_default();
    if known.format != FORMAT || (known.weight, known.changed) != (weight, changed) {
        // Words about it are worth keeping: mostly it was only made again.
        let (says, shots) = (known.says, known.shots);
        known = Known { format: FORMAT, weight, changed, says, shots, ..Known::default() };
    }
    known
}

pub fn write(project: &Path, file: &Path, known: &Known) -> Result<(), Problem> {
    let to = note(project, file);
    let put = || -> std::io::Result<()> {
        fs::create_dir_all(to.parent().unwrap_or(project))?;
        // Whoever reads it meanwhile finds the old one or the new one.
        let part = to.with_extension(format!("{}.part", std::process::id()));
        fs::write(&part, serde_json::to_string(known).unwrap_or_default())?;
        fs::rename(&part, &to)
    };
    put().map_err(|e| {
        let message = format!("What was found out cannot be written down: {e}.");
        Problem::new("write_failed", message, "Look whether the disk is full.")
    })
}

/// Everything known of these files. What is not known yet is looked at now,
/// as far as there is time; the rest says so by [`Known::seconds`] being 0
/// or by a study that is not whole.
pub fn all(ask: &Ask<'_>, files: &[PathBuf]) -> Vec<Known> {
    let project = ask.project();
    let mut known: Vec<Known> = files.iter().map(|f| read(project, f)).collect();
    let open: Vec<usize> = (0..files.len()).filter(|i| !known[*i].is_whole()).collect();
    if open.is_empty() {
        return known;
    }
    let from = |i: usize| known[i].film.as_ref().map_or(0.0, |f| f.to);
    let wanted: Vec<(PathBuf, f64)> = open.iter().map(|i| (files[*i].clone(), from(*i))).collect();
    let found = ask.tools.glances.study(&wanted, &copies(project), TIME);
    // Without an answer nothing is known, and it is asked again next time.
    for (i, found) in open.into_iter().zip(found.unwrap_or_default()) {
        let one = &mut known[i];
        match found {
            None => continue,
            Some(Studied::Not(why)) => one.trouble = Some(why.message),
            Some(Studied::Shots(study, cut)) => match &mut one.film {
                Some(film) => film.add(*study, cut),
                None => one.film = Some(*study),
            },
        }
        if one.kind() == Some(Kind::Sound) && one.sound.is_none() {
            one.sound = Some(listened(&files[i], one.seconds()));
        }
        // It is found out again when it cannot be kept.
        let _ = write(project, &files[i], one);
    }
    known
}

/// Where the editing copies of a project's films are, for those there are.
pub fn copies(project: &Path) -> PathBuf {
    project.join(".bhippi").join("cache").join("video")
}

fn listened(file: &Path, seconds: f64) -> Sound {
    if seconds > LONG {
        return Sound::default();
    }
    let Ok(heard) = hear::measured(file) else { return Sound::default() };
    let round = |s: f64| (s * 1000.0).round() / 1000.0;
    let mut parts: Vec<[f64; 2]> = heard.sounding(0.35).iter().map(|p| p.map(round)).collect();
    parts.truncate(PARTS);
    // A beat is only looked for in what may be music.
    let song = (seconds > 6.0 && !is_voice(file, seconds)).then(|| hear::song(file));
    let song = song.and_then(Result::ok).flatten().map(|p| {
        let mut beats: Vec<f64> = p.pulse.beats.iter().map(|s| round(*s)).collect();
        beats.truncate(BEATS);
        let bars = p.pulse.bars.iter().filter_map(|i| beats.get(*i).copied()).collect();
        Song { bpm: p.pulse.bpm, per_bar: p.pulse.per_bar, beats, bars }
    });
    Sound { loud: heard.loudness(), peak: db(heard.true_peak * heard.true_peak), parts, song }
}

fn is_voice(file: &Path, seconds: f64) -> bool {
    sound_layer(&last_name(file), Some(seconds)) == Layer::Voice
}

// ------------------------------------------------------------ in words

/// `0:04.5`, as agents write times of a file.
pub fn time(seconds: f64) -> String {
    let tenths = (seconds * 10.0).round() as i64;
    let (minutes, rest) = (tenths / 600, tenths % 600);
    format!("{minutes}:{:02}.{}", rest / 10, rest % 10)
}

/// `calm, camera pushes in, dark`.
pub fn looks(s: &Shot) -> String {
    let mut out: Vec<&str> = Vec::new();
    let [right, down, closer] = s.camera;
    out.push(match s.moves {
        m if m < 0.0015 => "still",
        m if m < 0.012 => "calm",
        m if m < 0.035 => "lively",
        _ => "fast",
    });
    if s.shake > 0.004 {
        out.push("shaky");
    }
    if closer > 1.03 {
        out.push("camera pushes in");
    } else if closer < 0.97 {
        out.push("camera pulls back");
    }
    if right.abs() > 0.06 || down.abs() > 0.06 {
        out.push(match right.abs() >= down.abs() {
            true if right > 0.0 => "pans right",
            true => "pans left",
            false if down > 0.0 => "tilts down",
            false => "tilts up",
        });
    }
    if s.light < 0.03 {
        out.push("nearly black");
    } else if s.light < 0.13 {
        out.push("dark");
    } else if s.light > 0.7 {
        out.push("very bright");
    }
    if s.warm > 0.1 {
        out.push("warm");
    } else if s.warm < -0.1 {
        out.push("cold");
    }
    if s.sharp < 0.07 {
        out.push("soft");
    }
    out.join(", ")
}

/// ` 2  0:02.1-0:09.2  calm, camera pushes in  best 0:02.6-0:07.4  lake at dusk`.
pub fn line(n: usize, s: &Shot, says: Option<&str>) -> String {
    let mut out = format!("{n:>3}  {}-{}  {}", time(s.from), time(s.to), looks(s));
    let [a, b] = s.best;
    if s.to - s.from > 1.5 && (a - s.from > 0.05 || s.to - b > 0.05) {
        out.push_str(&format!("  best {}-{}", time(a), time(b)));
    }
    if let Some(says) = says {
        out.push_str(&format!("  \"{says}\""));
    }
    out
}

/// A file in one line, without its shots.
pub fn about(project: &Path, file: &Path, known: &Known) -> String {
    let name = named(project, file);
    let Some(film) = &known.film else {
        let why = known.trouble.as_deref().unwrap_or("Not looked at yet.");
        return format!("{name}: {why}");
    };
    let f = &film.facts;
    let mut out = match f.kind {
        Kind::Still => format!("{name}  still  {}x{}", f.size[0], f.size[1]),
        Kind::Sound => format!("{name}  {}", time(known.seconds())),
        Kind::Film => {
            let fps = (f.rate * 100.0).round() / 100.0;
            let sound = if f.sound.is_some() { "sound" } else { "no sound" };
            let long = time(known.seconds());
            format!("{name}  {long}  {}x{}  {fps} fps, {sound}", f.size[0], f.size[1])
        }
    };
    if let Some(s) = &known.sound {
        match s.loud {
            Some(loud) => out.push_str(&format!("  {loud:.0} LUFS, peak {:.0} dB", s.peak)),
            None if known.seconds() > LONG => out.push_str("  (too long to be listened to)"),
            None => out.push_str("  silent"),
        }
        if let Some(song) = &s.song {
            out.push_str(&format!("  {:.0} BPM, {} beats a bar", song.bpm, song.per_bar));
        }
    }
    if f.kind == Kind::Film {
        out.push_str(&match &film.shots[..] {
            [one] => {
                let [a, b] = one.best;
                format!("  1 shot: {}, best {}-{}", looks(one), time(a), time(b))
            }
            all => format!("  {} shots", all.len()),
        });
        if !film.is_whole() {
            out.push_str(&format!(" (looked at up to {}; ask again to go on)", time(film.to)));
        }
    }
    if !known.says.is_empty() {
        out.push_str(&format!("  \"{}\"", known.says));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shot(from: f64, to: f64) -> Shot {
        let camera = [0.0, 0.0, 1.0];
        Shot { from, to, best: [from, to], camera, light: 0.3, sharp: 0.2, ..Shot::default() }
    }

    #[test]
    fn a_shot_is_told_in_a_few_words() {
        let mut s = shot(2.1, 9.2);
        (s.best, s.moves, s.camera) = ([2.6, 7.4], 0.004, [0.0, 0.0, 1.08]);
        let words = line(2, &s, Some("lake at dusk"));
        let want =
            "  2  0:02.1-0:09.2  calm, camera pushes in  best 0:02.6-0:07.4  \"lake at dusk\"";
        assert_eq!(words, want);
        (s.moves, s.camera, s.light) = (0.05, [-0.3, 0.1, 1.0], 0.05);
        s.sharp = 0.05;
        assert_eq!(looks(&s), "fast, pans left, dark, soft");
        assert_eq!(time(61.96), "1:02.0");
    }

    #[test]
    fn what_was_seen_stays_with_the_shot() {
        let facts = bhippi_film::reader::Facts {
            kind: Kind::Film,
            size: [96, 54],
            rate: 30.0,
            uneven: false,
            pictures: None,
            end: ticks::from_seconds(6.0),
            codec: "H.264".into(),
            bits: 8,
            sound: None,
            by: bhippi_film::reader::By::Windows,
        };
        let film = Study { facts, shots: vec![shot(0.0, 2.0), shot(2.0, 6.0)], to: 6.0 };
        let mut known = Known { film: Some(film), ..Known::default() };
        assert!(known.is_whole());
        assert!(known.tell(Some(2), "canoe") && known.tell(None, "a lake"));
        assert!(known.tell(Some(2), " canoe from behind ") && !known.tell(Some(3), "?"));
        let shots = &known.film.as_ref().unwrap().shots;
        assert_eq!(
            (known.said(&shots[0]), known.said(&shots[1])),
            (None, Some("canoe from behind"))
        );

        let project = tempfile::tempdir().unwrap();
        let file = project.path().join("lake.mp4");
        fs::write(&file, "x").unwrap();
        let (weight, changed) = stamp(&file).unwrap();
        (known.format, known.weight, known.changed) = (FORMAT, weight, changed);
        write(project.path(), &file, &known).unwrap();
        assert_eq!(read(project.path(), &file), known);
        // Made again: only the words are kept.
        fs::write(&file, "another one").unwrap();
        let again = read(project.path(), &file);
        assert_eq!((again.film.is_none(), again.says.as_str()), (true, "a lake"));
        assert_eq!(again.shots, known.shots);
    }
}
