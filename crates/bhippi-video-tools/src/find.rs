//! `video_find`: footage by what is in it. Every film is known by its shots
//! ([`study`]); what is seen in them somebody has to say once, and from then
//! on it is found by words.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bhippi_draw::Pic;
use bhippi_film::found::{EXPORTS, Found, gather_within, named as is_film};
use bhippi_film::reader::{Facts, Kind, is_picture, is_sound};
use bhippi_media::args::{Args, Kind as Takes, may};
use bhippi_media::{Answer, Problem};
use bhippi_video::doc::{Origin, Source};
use bhippi_video::find::Look;
use bhippi_video::{Clip, Id, Rate, Say, Video, What, outline};

use crate::scene::{self, Scene};
use crate::study::{self, Known, time};
use crate::which::{VIDEO, named};
use crate::{Ask, Tool, tool};

pub const TOOL: Tool = tool(
    "video_find",
    "The footage: alone every file, with file= its shots, how they move and their best part, with pictures. query searches what was said of them and the clips on the timeline.",
    &[
        may("query", Takes::Text, "\"canoe, no people\""),
        may("file", Takes::Texts, "Files"),
        may(
            "describe",
            Takes::Texts,
            "Write down what you see, once for every chat: \"media/lake.mp4 2: a canoe\" (2: its second shot)",
        ),
        may("in", Takes::Word(&["all", "footage", "timeline"]), "Usual: all"),
        VIDEO,
    ],
    run,
);

/// A large project is not gone through to its end.
const WITHIN: Duration = Duration::from_millis(1_500);
const MOST: usize = 600;
/// Smaller pictures are icons and buttons.
const LEAST: u64 = 30_000;
/// So many files are looked at in one call, and so many are listed.
const FILES: usize = 48;
const LISTED: usize = 120;
/// So many pictures in one answer.
const SHOWN: usize = 24;
const LINES: usize = 80;

/// Films, sounds and pictures of a project, the newest first, without what
/// was exported from it.
pub fn footage(project: &Path) -> Vec<Found> {
    let mut all = gather_within(project, MOST, WITHIN, |path, weight| {
        is_film(path, || weight) || is_sound(path) || is_picture(path) && weight >= LEAST
    });
    all.retain(|f| !f.place.split('/').any(|p| p == EXPORTS));
    all
}

fn run(ask: &Ask<'_>, args: &Args) -> Result<Answer, Problem> {
    let mut answer = Answer::default();
    let describe = args.texts("describe");
    if !describe.is_empty() {
        answer.words = described(ask, &describe)?;
    }
    let files = args.texts("file");
    if !files.is_empty() {
        let files: Vec<PathBuf> = files.iter().map(|f| ask.file(f)).collect::<Result<_, _>>()?;
        begin(&mut answer);
        shots(ask, &files, &mut answer)?;
        return Ok(answer);
    }
    if let Some(query) = args.text("query") {
        begin(&mut answer);
        search(ask, args, query, &mut answer)?;
        return Ok(answer);
    }
    if describe.is_empty() {
        overview(ask, &mut answer)?;
    }
    Ok(answer)
}

fn begin(answer: &mut Answer) {
    if !answer.words.is_empty() {
        answer.words.push_str("\n\n");
    }
}

// ------------------------------------------------------------ everything

fn overview(ask: &Ask<'_>, answer: &mut Answer) -> Result<(), Problem> {
    let project = ask.project();
    let found = footage(project);
    if found.is_empty() {
        answer.words = "There are no films, sounds or pictures in this project. Copy them into \
                        it, or ask the user to attach some."
            .into();
        return Ok(());
    }
    let files: Vec<PathBuf> = found.iter().take(FILES).map(|f| f.path.clone()).collect();
    let known = study::all(ask, &files);
    let count = if found.len() == 1 { "1 file".into() } else { format!("{} files", found.len()) };
    answer.words = format!("{count}, the newest first:");
    for (file, known) in files.iter().zip(&known) {
        answer.words.push_str(&format!("\n  {}", study::about(project, file, known)));
    }
    for f in found.iter().skip(FILES).take(LISTED) {
        answer.words.push_str(&format!("\n  {}", named(project, &f.path)));
    }
    if found.len() > FILES + LISTED {
        answer.words.push_str(&format!("\n  and {} more", found.len() - FILES - LISTED));
    }
    let seen: Vec<usize> =
        (0..files.len()).filter(|i| known[*i].film.as_ref().is_some_and(is_seen)).collect();
    if seen.iter().any(|i| known[*i].says.is_empty() && known[*i].shots.is_empty()) {
        answer.words.push_str(&wish(project, &files[seen[0]]));
    }
    // One picture each, from the best part of its longest shot.
    let moments: Vec<Moment> = seen
        .into_iter()
        .take(SHOWN)
        .map(|i| {
            let at = longest(&known[i]);
            let name = format!("{} {}", crate::which::last_name(&files[i]), time(at));
            Moment { file: files[i].clone(), facts: facts(&known[i]), at, name }
        })
        .collect();
    show(ask, moments, "One picture of each:", answer)
}

fn wish(project: &Path, file: &Path) -> String {
    format!(
        "\nWhat is in them is not written down yet. Say it once, for every chat: \
         describe=[\"{}: …\", …], for a single shot \"{} 2: …\".",
        named(project, file),
        named(project, file)
    )
}

fn is_seen(s: &bhippi_film::study::Study) -> bool {
    s.facts.kind != Kind::Sound
}

fn facts(known: &Known) -> Facts {
    known.film.as_ref().expect("only what was looked at is shown").facts.clone()
}

/// The middle of the best part of the longest shot.
fn longest(known: &Known) -> f64 {
    let shots = known.film.as_ref().map(|f| &f.shots[..]).unwrap_or_default();
    let long = shots.iter().max_by(|a, b| (a.to - a.from).total_cmp(&(b.to - b.from)));
    long.map_or(0.0, |s| (s.best[0] + s.best[1]) / 2.0)
}

// ------------------------------------------------------------ one file

fn shots(ask: &Ask<'_>, files: &[PathBuf], answer: &mut Answer) -> Result<(), Problem> {
    let project = ask.project();
    let known = study::all(ask, files);
    let mut moments = Vec::new();
    let mut unsaid = None;
    for (file, known) in files.iter().zip(&known) {
        answer.words.push_str(&study::about(project, file, known));
        answer.words.push('\n');
        let Some(film) = known.film.as_ref().filter(|f| is_seen(f)) else {
            heard(known, answer);
            continue;
        };
        let several = film.shots.len() > 1;
        for (n, s) in film.shots.iter().enumerate() {
            let says = known.said(s);
            if several && n < LINES {
                answer.words.push_str(&study::line(n + 1, s, says));
                answer.words.push('\n');
            }
            if says.is_none() && known.says.is_empty() {
                unsaid = unsaid.or(Some(file));
            }
            let at = (s.best[0] + s.best[1]) / 2.0;
            let of =
                if files.len() > 1 { crate::which::last_name(file) + " " } else { String::new() };
            let name = format!("{of}{}  {}", n + 1, time(at));
            moments.push(Moment { file: file.clone(), facts: film.facts.clone(), at, name });
        }
        if film.shots.len() > LINES {
            answer.words.push_str(&format!("     and {} more\n", film.shots.len() - LINES));
        }
    }
    answer.words.truncate(answer.words.trim_end().len());
    if let Some(file) = unsaid {
        answer.words.push_str(&wish(project, file));
    }
    // Of many shots the first ones, and all of a film that was cut finely
    // can still be asked for in parts.
    let more = moments.len().saturating_sub(SHOWN);
    moments.truncate(SHOWN);
    let what = if more > 0 {
        format!("The first {SHOWN} shots, from the best part of each:")
    } else {
        "From the best part of each shot:".into()
    };
    show(ask, moments, &what, answer)
}

/// When something is heard in a sound, and its beat.
fn heard(known: &Known, answer: &mut Answer) {
    let Some(sound) = &known.sound else { return };
    let round = |s: f64| (s * 100.0).round() / 100.0;
    if (2..=40).contains(&sound.parts.len()) {
        let parts = sound.parts.iter().map(|[a, b]| format!("{}-{}", round(*a), round(*b)));
        let parts: Vec<String> = parts.collect();
        answer.words.push_str(&format!("  Heard (s): {}\n", parts.join(" ")));
    }
    if let Some(song) = &sound.song {
        let bars: Vec<String> = song.bars.iter().take(64).map(|b| round(*b).to_string()).collect();
        answer.words.push_str(&format!("  Bars begin at (s): {}\n", bars.join(" ")));
    }
}

// ------------------------------------------------------------ words

/// What is wanted, and what is not.
struct Wanted {
    all: Vec<String>,
    not: Vec<String>,
}

impl Wanted {
    fn of(query: &str) -> Self {
        let (mut all, mut not, mut no) = (Vec::new(), Vec::new(), false);
        for word in query.to_lowercase().split(|c: char| !c.is_alphanumeric()) {
            match word {
                "no" | "not" | "without" => no = true,
                "" | "a" | "an" | "the" | "of" | "with" | "and" | "or" | "in" | "on" | "at" => {}
                word => {
                    let word = stem(word);
                    if std::mem::take(&mut no) { not.push(word) } else { all.push(word) }
                }
            }
        }
        Self { all, not }
    }

    /// How much of it is said here; 0 when something is that is not wanted.
    fn fits(&self, text: &str) -> usize {
        let text = text.to_lowercase();
        if self.not.iter().any(|w| text.contains(w.as_str())) {
            return 0;
        }
        self.all.iter().filter(|w| text.contains(w.as_str())).count()
    }
}

/// `canoes` is a `canoe`.
fn stem(word: &str) -> String {
    let short = word.strip_suffix('s').filter(|w| w.chars().count() > 3 && !w.ends_with('s'));
    short.unwrap_or(word).to_string()
}

fn search(ask: &Ask<'_>, args: &Args, query: &str, answer: &mut Answer) -> Result<(), Problem> {
    let wanted = Wanted::of(query);
    if wanted.all.is_empty() {
        return Err(args.wrong("query", "It has no word to look for.", "Such as \"canoe\"."));
    }
    let place = args.text("in").unwrap_or("all");
    let before = answer.words.len();
    if place != "footage" {
        on_timeline(ask, args, &wanted, place == "timeline", answer)?;
    }
    if place != "timeline" {
        in_footage(ask, &wanted, answer)?;
    }
    if answer.words.len() == before {
        answer.words.push_str(&format!("Nothing here is called \"{query}\"."));
        if place != "timeline" {
            answer.words.push_str(
                " What is in the footage is only found once somebody has said it: video_find \
                 without a query shows all of it.",
            );
        }
    }
    Ok(())
}

/// Clips of the video by all there is to read about them.
fn on_timeline(
    ask: &Ask<'_>,
    args: &Args,
    wanted: &Wanted,
    must: bool,
    answer: &mut Answer,
) -> Result<(), Problem> {
    let which = match ask.which(args) {
        Ok(which) => which,
        Err(e) if must => return Err(e),
        Err(_) => return Ok(()),
    };
    let now = ask.now(&which)?;
    let v = &now.video;
    let mut known: HashMap<Id, Known> = HashMap::new();
    let mut found: Vec<(usize, String)> = Vec::new();
    for (comp, place) in v.places() {
        let look = Look { video: v, place };
        for (_, clip) in place.clips() {
            let mut words = look.words(clip);
            // What was said of the part of the film that it shows.
            if let Some(source) = clip.source().and_then(|s| v.source(s)) {
                let known = known.entry(source.id.clone()).or_insert_with(|| {
                    study::read(ask.project(), &now.base.join(source.origin.path()))
                });
                words.push_str(&format!(" {}", said(known, clip, v.rate)));
            }
            let fits = wanted.fits(&words);
            if fits > 0 {
                let line = outline::clip(v, &clip.id).unwrap_or_default();
                let name = comp.and_then(|c| v.comp(c)).map(|c| format!("in \"{}\" ", c.name));
                found.push((fits, format!("{}{line}", name.unwrap_or_default())));
            }
        }
    }
    listed(found, &format!("On the timeline of {}", named(ask.project(), &which.file)), answer);
    Ok(())
}

/// What is said of the shots a clip shows.
fn said(known: &Known, clip: &Clip, rate: Rate) -> String {
    let second = |l: i64| clip.source_at(l as f64) / rate.per_second();
    let (a, b) = (second(0), second(clip.length));
    let part = a.min(b)..=a.max(b);
    let shots = known.shots.iter().filter(|(at, _)| part.contains(at)).map(|(_, s)| s.as_str());
    let mut out: Vec<&str> = shots.collect();
    out.push(&known.says);
    out.join(" ")
}

fn in_footage(ask: &Ask<'_>, wanted: &Wanted, answer: &mut Answer) -> Result<(), Problem> {
    let project = ask.project();
    let mut found: Vec<(usize, String)> = Vec::new();
    let mut moments: Vec<(usize, Moment)> = Vec::new();
    for f in footage(project) {
        let known = study::read(project, &f.path);
        let name = named(project, &f.path);
        let whole = format!("{name} {}", known.says);
        let shots = known.film.as_ref().filter(|s| is_seen(s)).map(|s| (&s.shots[..], &s.facts));
        let mut inside = false;
        for (n, s) in shots.iter().flat_map(|(shots, _)| shots.iter().enumerate()) {
            let Some(says) = known.said(s) else { continue };
            let fits = wanted.fits(says).max(wanted.fits(&format!("{whole} {says}")));
            if wanted.fits(says) == 0 {
                continue;
            }
            inside = true;
            found.push((
                fits,
                format!("{name}  {}", study::line(n + 1, s, Some(says)).trim_start()),
            ));
            let at = (s.best[0] + s.best[1]) / 2.0;
            if let Some((_, facts)) = shots {
                let label = format!("{} {}", crate::which::last_name(&f.path), n + 1);
                moments.push((fits, moment(&f.path, facts, at, label)));
            }
        }
        let fits = wanted.fits(&whole);
        if fits > 0 && !inside {
            found.push((fits, study::about(project, &f.path, &known)));
            if let Some((_, facts)) = shots {
                let label = crate::which::last_name(&f.path);
                moments.push((fits, moment(&f.path, facts, longest(&known), label)));
            }
        }
    }
    listed(found, "In the footage", answer);
    moments.sort_by_key(|(fits, _)| std::cmp::Reverse(*fits));
    let moments = moments.into_iter().take(12).map(|(_, m)| m).collect();
    show(ask, moments, "Found in the footage:", answer)
}

/// The best first.
fn listed(mut found: Vec<(usize, String)>, what: &str, answer: &mut Answer) {
    if found.is_empty() {
        return;
    }
    begin(answer);
    found.sort_by_key(|(fits, _)| std::cmp::Reverse(*fits));
    let (count, most) = (found.len(), found[0].0);
    // Something that has all of the words makes the others uninteresting.
    if most > 1 && found.iter().filter(|f| f.0 == most).count() >= 3 {
        found.retain(|f| f.0 == most);
    }
    answer.words.push_str(&format!("{what}, {count} found:"));
    for (_, line) in found.iter().take(LINES) {
        answer.words.push_str(&format!("\n  {line}"));
    }
    if count > found.len().min(LINES) {
        let more = count - found.len().min(LINES);
        answer.words.push_str(&format!("\n  and {more} more that fit less well"));
    }
}

// ------------------------------------------------------------ what is seen

/// `media/lake.mp4 2: canoe from behind`.
fn described(ask: &Ask<'_>, all: &[&str]) -> Result<String, Problem> {
    let project = ask.project();
    ask.may_change("Nothing is written down")?;
    let mut files = 0;
    for text in all {
        let bad = |why: String| {
            let fix = "Write \"media/lake.mp4: a lake at dusk\", or for its second shot \
                       \"media/lake.mp4 2: canoe from behind\".";
            Problem::new("bad_description", why, fix)
        };
        // A drive's letter has a colon as well.
        let from = if text.as_bytes().get(1) == Some(&b':') { 2 } else { 0 };
        let Some(end) = text[from..].find(':').map(|i| i + from) else {
            return Err(bad(format!("\"{text}\" has no colon after the file.")));
        };
        let (name, words) = (text[..end].trim(), text[end + 1..].trim());
        let split = name.rsplit_once(char::is_whitespace);
        let shot =
            split.and_then(|(file, n)| Some((file, n.trim_start_matches('#').parse().ok()?)));
        // A file may be called "Take 2".
        let whole = ask.file(name);
        let (path, shot) = match (whole, shot) {
            (Ok(path), _) => (path, None),
            (Err(_), Some((file, shot))) => (ask.file(file.trim())?, Some(shot)),
            (Err(e), None) => return Err(e),
        };
        let mut known = study::read(project, &path);
        if shot.is_some() && known.film.is_none() {
            known = study::all(ask, std::slice::from_ref(&path)).remove(0);
        }
        if !known.tell(shot, words) {
            let count = known.film.as_ref().map_or(0, |f| f.shots.len());
            return Err(bad(format!("{name}: it has {count} shots.")));
        }
        study::write(project, &path, &known)?;
        files += 1;
    }
    let what = if files == 1 { "1 description".into() } else { format!("{files} descriptions") };
    Ok(format!("Written down, {what}. Every chat of this project finds them with query=…"))
}

// ------------------------------------------------------------ pictures

/// A moment of a file, and what stands above its picture.
pub struct Moment {
    file: PathBuf,
    facts: Facts,
    at: f64,
    name: String,
}

pub fn moment(file: &Path, facts: &Facts, at: f64, name: String) -> Moment {
    Moment { file: file.into(), facts: facts.clone(), at, name }
}

fn show(
    ask: &Ask<'_>,
    moments: Vec<Moment>,
    what: &str,
    answer: &mut Answer,
) -> Result<(), Problem> {
    if moments.is_empty() || !ask.sees {
        return Ok(());
    }
    let (scene, at) = laid(ask.project(), &moments);
    let tiles = scene.look(ask, &at, scene::SMALL)?;
    scene::say_lost(answer, &tiles);
    let tiles: Vec<(String, Pic)> =
        moments.into_iter().zip(tiles).map(|(m, t)| (m.name, t.pic)).collect();
    let columns = scene::columns(scene.video.size, tiles.len());
    answer.show(what, scene::sheet(tiles, columns));
    Ok(())
}

/// Moments of several files as one timeline with a picture for each, so that
/// they are all made in one go.
fn laid(project: &Path, moments: &[Moment]) -> (Scene, Vec<i64>) {
    // As most of them are shaped.
    let tall = moments.iter().filter(|m| m.facts.size[1] > m.facts.size[0]).count();
    let size = match moments {
        [one] => one.facts.size.map(|n| n.max(16)),
        _ if tall * 2 > moments.len() => [1080, 1920],
        _ => [1920, 1080],
    };
    let rate = Rate::USUAL;
    let mut video = Video::new("footage", size, rate);
    video.background = "#141414".into();
    let mut clips = Vec::new();
    for (n, m) in moments.iter().enumerate() {
        let id: Id = format!("f{n}").into();
        let path = m.file.strip_prefix(project).unwrap_or(&m.file);
        video.sources.push(Arc::new(Source {
            id: id.clone(),
            origin: Origin::File(path.to_string_lossy().replace('\\', "/")),
            facts: bhippi_video::Facts {
                seconds: Some(bhippi_film::ticks::seconds(m.facts.end)),
                picture: Some(m.facts.size),
                sound: m.facts.sound.is_some(),
            },
            notes: String::new(),
            name: None,
            extra: Vec::new(),
        }));
        let mut clip = Clip::new(format!("c{n}").into(), What::Source(id), n as i64, 1);
        clip.from = m.at * rate.per_second();
        clip.set_say(Say::Fit, "whole");
        clips.push(Arc::new(clip));
    }
    let at = (0..clips.len() as i64).collect();
    for t in &mut video.main.tracks {
        if t.id == bhippi_video::TrackId::PICTURE {
            Arc::make_mut(t).clips = std::mem::take(&mut clips);
        }
    }
    (Scene::of(Arc::new(video), project, &study::copies(project)), at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_found_and_unwanted_ones_leave_out() {
        let w = Wanted::of("Canoes at the lake, no people");
        assert_eq!(
            (&w.all[..], &w.not[..]),
            (&["canoe".into(), "lake".into()][..], &["people".into()][..])
        );
        assert_eq!(w.fits("A canoe on a lake"), 2);
        assert_eq!(w.fits("People in a canoe"), 0);
        assert_eq!(w.fits("stars"), 0);
        assert_eq!(stem("grass"), "grass");
        assert_eq!(stem("fires"), "fire");
    }
}
