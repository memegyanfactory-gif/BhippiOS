//! `video_look`: a timeline in pictures, made for somebody who cannot watch
//! it play. Single moments with rulers, sheets, both sides of every cut, how
//! a stretch moves, before and after a change, and what the user has drawn.

use std::path::PathBuf;

use bhippi_draw::Pic;
use bhippi_film::live::{Does, Now, Which};
use bhippi_media::args::{Args, Kind, may};
use bhippi_media::{Answer, Place as Files, Problem, files};
use bhippi_video::doc::Kind as Layer;
use bhippi_video::{StepId, Video, marks};
use serde_json::json;

use crate::scene::{self, LARGE, SMALL, Scene, Tile};
use crate::which::{VIDEO, named};
use crate::{Ask, Tool, problem, tool};

pub const TOOL: Tool = tool(
    "video_look",
    "Pictures of the timeline, without rendering it. frames: moments, a single one large with rulers; sheet: one a clip; cuts: both sides of each; movement: a stretch with arrows; before: beside how it was; notes: what the user drew.",
    &[
        VIDEO,
        may(
            "what",
            Kind::Word(&["frames", "sheet", "cuts", "movement", "before", "notes"]),
            "Usual: a sheet; with at: frames",
        ),
        may("at", Kind::Texts, "Times (0:04.5), clip IDs, marker:\"Drop\""),
        may("from", Kind::Text, "Time or clip"),
        may("to", Kind::Text, "Time or clip"),
        may("count", Kind::Whole, "So many, evenly apart"),
        may("in", Kind::Text, "A comp"),
        may("beside", Kind::Text, "A film to compare with"),
        may("step", Kind::Whole, "before: how it was at this step"),
    ],
    run,
);

/// So many pictures at most in one answer.
const MOST: usize = 30;
/// Cuts come in pairs.
const CUTS: usize = 12;
const NOTES: usize = 6;
/// So many frames of a movement, and how long it is when nothing is said.
const STEPS: usize = 12;
const STRETCH: f64 = 1.5;

fn run(ask: &Ask<'_>, args: &Args) -> Result<Answer, Problem> {
    let which = ask.which(args)?;
    let now = ask.now(&which)?;
    let mut answer = seen(ask, args, &which, &now)?;
    let head = format!("{}, step {}", named(ask.project(), &which.file), now.step);
    answer.words = format!("{head}\n{}", answer.words).trim_end().to_string();
    Ok(answer)
}

fn seen(ask: &Ask<'_>, args: &Args, which: &Which, now: &Now) -> Result<Answer, Problem> {
    if !ask.sees {
        let fix = "video_read, video_check and video_hear say in words and numbers what is there.";
        return Err(Problem::new("no_eyes", "This model cannot see pictures.", fix));
    }
    let open = ask.known(which).open;
    let comp = match args.text("in") {
        Some(name) => scene::comp(&now.video, Some(name))?,
        None => open,
    };
    let at = args.texts("at");
    let what = args.text("what").unwrap_or(if at.is_empty() { "sheet" } else { "frames" });
    if what == "notes" {
        return notes(ask, now, &at);
    }
    let scene = Scene::new(now, &now.video, comp.as_ref());
    if scene.place().is_empty() {
        let fix = "Put clips on it first: video_build or video_run.";
        return Err(Problem::new("empty", "Nothing is on this timeline yet.", fix));
    }
    let part = scene::part(&scene.video, scene.place(), args.text("from"), args.text("to"))?;
    let mut moments = at
        .iter()
        .map(|t| scene::moment(&scene.video, scene.place(), t))
        .collect::<Result<Vec<i64>, _>>()?;
    let count = args.number("count").map(|_| args.whole("count", 1, MOST, 9)).transpose()?;
    let mut answer = Answer::default();
    let looks = |at: Vec<i64>| ask.does(which, Does::Looks { comp: comp.clone(), at });
    match what {
        "cuts" => {
            looks(vec![part[0], part[1] - 1]);
            cuts(ask, &scene, part, &mut answer)?;
        }
        "movement" => {
            let part = match (moments.first(), args.has("from") || args.has("to")) {
                // Around a moment, or all of a clip that is named.
                (Some(at_first), false) => stretch(&scene, *at_first, at[0]),
                (None, false) => stretch(&scene, scene.last() / 2, ""),
                _ => part,
            };
            looks(vec![part[0], part[1] - 1]);
            movement(ask, &scene, part, count.unwrap_or(STEPS), &mut answer)?;
        }
        _ => {
            if moments.is_empty() {
                moments = match count {
                    Some(count) => scene::evenly(part, count),
                    None if what == "frames" => scene::evenly(part, 4),
                    None => one_a_clip(&scene, part),
                };
            }
            moments = scene::thinned(moments, MOST);
            let mut others: Vec<(String, Scene)> = Vec::new();
            if what == "before" {
                let (step, was) = before(ask, which, args)?;
                let was = Scene::new(now, &was, comp.as_ref());
                if !args.has("at") && !args.has("count") {
                    moments = differs(&was, &scene, &moments);
                }
                others.push((format!("step {step}"), was));
            }
            if let Some(film) = args.text("beside") {
                others.push((name(film), beside(ask, now, film)?));
            }
            looks(moments.clone());
            frames(ask, &scene, &others, &moments, &mut answer)?;
        }
    }
    Ok(answer)
}

fn name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

/// One picture alone, or several in rows; with others each beside them.
fn frames(
    ask: &Ask<'_>,
    scene: &Scene,
    others: &[(String, Scene)],
    at: &[i64],
    answer: &mut Answer,
) -> Result<(), Problem> {
    let alone = at.len() == 1 && others.is_empty();
    let tall = scene.video.size[1] > scene.video.size[0];
    let long = match (alone, others.is_empty()) {
        (true, _) => LARGE,
        (_, false) if tall => 400,
        (_, false) => 480,
        _ if at.len() <= 4 && !tall => 480,
        _ => SMALL,
    };
    let tiles = scene.look(ask, at, long)?;
    scene::say_lost(answer, &tiles);
    if alone {
        for t in tiles {
            let caption = format!(
                "{}. The rulers count parts of the picture, as x and y of titles do; pictures \
                 count from the middle, so 0.5 less.",
                scene.caption(t.at)
            );
            answer.show(caption, scene::with_parts(&t.pic));
        }
        return Ok(());
    }
    if others.is_empty() {
        let columns = match (tiles.len(), long) {
            (2..=4, 480) => 2,
            (n, _) => scene::columns(scene.video.size, n),
        };
        let tiles: Vec<_> = tiles.into_iter().map(|t| (scene.caption(t.at), t.pic)).collect();
        answer.show(format!("{} moments:", tiles.len()), scene::sheet(tiles, columns));
        return Ok(());
    }
    // Every moment is a row: how it is now, then the others.
    let mut rows: Vec<Vec<(String, Pic)>> =
        tiles.into_iter().map(|t| vec![(scene.caption(t.at), t.pic)]).collect();
    for (name, other) in others {
        let there: Vec<i64> = at.iter().map(|at| same(scene, other, *at)).collect();
        let seen = other.look(ask, &there, long)?;
        scene::say_lost(answer, &seen);
        for (row, t) in rows.iter_mut().zip(seen) {
            let first =
                if other.place().count() == 1 { String::new() } else { other.name_at(t.at) };
            let title = format!("{name}: {} {first}", other.rate().short(t.at));
            row.push((title.trim_end().to_string(), t.pic));
        }
    }
    let columns = others.len() + 1;
    let names: Vec<&str> = others.iter().map(|o| o.0.as_str()).collect();
    let caption = format!("Left as it is now, beside it {}:", names.join(", "));
    answer.show(caption, scene::sheet(rows.into_iter().flatten().collect(), columns));
    Ok(())
}

/// The same second of another timeline.
fn same(here: &Scene, there: &Scene, at: i64) -> i64 {
    there.rate().frames(here.rate().seconds(at)).clamp(0, there.last())
}

/// The middle of each clip on the main picture; without any, of the others
/// that can be seen.
fn one_a_clip(scene: &Scene, [from, to]: [i64; 2]) -> Vec<i64> {
    let place = scene.place();
    let of = |main: bool| -> Vec<i64> {
        let tracks = place.tracks.iter().filter(|t| !t.head.hidden);
        let tracks = tracks.filter(|t| match t.id.kind {
            Layer::Picture => main,
            Layer::Overlay | Layer::Titles => !main,
            _ => false,
        });
        let clips = tracks.flat_map(|t| &t.clips).filter(|c| c.end() > from && c.at < to);
        let mut all: Vec<i64> =
            clips.map(|c| i64::midpoint(c.at.max(from), c.end().min(to))).collect();
        all.sort_unstable();
        all.dedup();
        all
    };
    let main = of(true);
    match (main.len(), of(false)) {
        (0, others) if others.is_empty() => scene::evenly([from, to], 6),
        (0, others) => others,
        // One long shot is more than its middle.
        (1..=2, _) => scene::evenly([from, to], 6),
        _ => main,
    }
}

// ------------------------------------------------------------ cuts

/// The last picture before each cut and the first one after it; of a
/// transition its middle as well.
fn cuts(ask: &Ask<'_>, scene: &Scene, part: [i64; 2], answer: &mut Answer) -> Result<(), Problem> {
    let place = scene.place();
    let all = scene::cuts(place, part);
    if all.is_empty() {
        let fix = "video_look what=frames shows moments of it.";
        return Err(Problem::new("no_cuts", "There is no cut in this part.", fix));
    }
    let shown: Vec<i64> = all.iter().copied().take(CUTS).collect();
    let track = place.tracks.iter().find(|t| t.id.kind == Layer::Picture);
    let turn = |cut: i64| {
        let after = track?.clips.iter().find(|c| c.at == cut)?;
        track?.transitions.iter().find(|x| x.between[1] == after.id)
    };
    let mut at = Vec::new();
    let mut names = Vec::new();
    for cut in &shown {
        let half = turn(*cut).map_or(0, |x| x.length / 2 + 1);
        let sides = [cut - 1 - half, cut + half].map(|f| f.clamp(0, scene.last()));
        let kind = turn(*cut).map_or(String::new(), |x| format!(" {}", x.kind));
        names.push(format!("{} before{kind}", scene.rate().short(*cut)));
        names.push(format!("after: {}", scene.name_at(sides[1])));
        at.extend(sides);
    }
    let tiles = scene.look(ask, &at, SMALL)?;
    scene::say_lost(answer, &tiles);
    let mut same = Vec::new();
    for (pair, cut) in tiles.as_chunks::<2>().0.iter().zip(&shown) {
        let [a, b] = pair;
        let far = scene::apart(&a.pic, &b.pic);
        if far < 6.0 && turn(*cut).is_none() {
            same.push(scene.rate().short(*cut));
        }
    }
    if !same.is_empty() {
        answer.words = format!(
            "Hardly anything changes at {}: a cut there looks like a mistake.",
            same.join(", ")
        );
    }
    if all.len() > shown.len() {
        let next = scene.rate().short(shown[shown.len() - 1] + 1);
        answer.words.push_str(&format!(
            "\n{} of {} cuts; from={next} shows more.",
            shown.len(),
            all.len()
        ));
    }
    let tiles: Vec<_> = names.into_iter().zip(tiles.into_iter().map(|t| t.pic)).collect();
    let columns = if scene.video.size[1] > scene.video.size[0] { 6 } else { 4 };
    let columns = columns.min(tiles.len());
    answer.show("Both sides of each cut, two pictures for one:", scene::sheet(tiles, columns));
    Ok(())
}

// ------------------------------------------------------------ movement

/// All of a clip when it is named and short, else a stretch around a moment.
fn stretch(scene: &Scene, at: i64, name: &str) -> [i64; 2] {
    let half = scene.rate().frames(STRETCH / 2.0).max(2);
    let around = [(at - half).max(0), (at + half).min(scene.place().end())];
    match scene.place().clip(name.trim()) {
        Some(c) if c.length < half * 4 => [c.at, c.end()],
        Some(c) => [around[0].max(c.at), around[1].min(c.end())],
        None => around,
    }
}

/// Where it moves and how evenly: the pictures go to the tool that measures
/// movement.
fn movement(
    ask: &Ask<'_>,
    scene: &Scene,
    [from, to]: [i64; 2],
    count: usize,
    answer: &mut Answer,
) -> Result<(), Problem> {
    let many = (to - from).clamp(2, 60) as usize;
    let at = scene::thinned((from..to).collect(), many);
    // Subtitles come and go without moving.
    let bare = scene.without(bhippi_video::Kind::Subtitles);
    let tiles = bare.look(ask, &at, 480)?;
    scene::say_lost(answer, &tiles);
    let folder = tempfile::tempdir().map_err(cannot)?;
    for (i, t) in tiles.iter().enumerate() {
        let file = folder.path().join(format!("{i:03}.png"));
        std::fs::write(file, files::png(&t.pic)?).map_err(cannot)?;
    }
    let place = Files::new(folder.path());
    let rate = scene.rate();
    let step = rate.seconds(at.get(1).map_or(1, |b| b - at[0]));
    let words = format!(
        "{} to {}, {} pictures, {:.3} s from one to the next, counted from 1.",
        rate.short(from),
        rate.short(to),
        at.len(),
        step
    );
    answer.words = format!("{words}{}", answer.words);
    for view in ["motion", "sheet"] {
        let wish = json!({ "files": ["."], "view": view, "frames": count.min(tiles.len()) });
        let Some(done) = bhippi_media::call("motion_look", &wish, &place) else { continue };
        let done = done?;
        if view == "sheet" {
            // Of a slow one every tremble is a jump, and no part of a video
            // is meant to begin again where it ends.
            let slow = done.facts.get("usual_change_percent").and_then(|u| u.as_f64());
            let slow = slow.is_some_and(|u| u < 0.5);
            let own = |k: &str| k != "loop_seam" && !(slow && k == "jumps_at_frames");
            answer.facts.extend(done.facts.into_iter().filter(|(k, _)| own(k)));
        }
        answer.shown.extend(done.shown);
    }
    Ok(())
}

fn cannot(e: std::io::Error) -> Problem {
    Problem::new("write_failed", format!("Pictures cannot be put aside: {e}."), "Try again.")
}

// ------------------------------------------------------------ before

/// How it was: at the step that is named, or before this chat's last change.
fn before(
    ask: &Ask<'_>,
    which: &Which,
    args: &Args,
) -> Result<(StepId, std::sync::Arc<Video>), Problem> {
    let step = match args.number("step") {
        Some(step) => Some(StepId::try_from(step.max(0.0) as u64).unwrap_or(StepId::MAX)),
        None => ask.known(which).before,
    };
    let Some(step) = step else {
        let message = "You have not changed this video yet.";
        let fix = "step=… compares with any step; video_read since=… names them.";
        return Err(Problem::new("no_step", message, fix));
    };
    Ok((step, ask.videos().at(which, step).map_err(problem)?))
}

/// Those of the moments at which something is different, and the first of the
/// clips that are.
fn differs(was: &Scene, now: &Scene, usual: &[i64]) -> Vec<i64> {
    let clips = bhippi_video::merge::different(&was.video, &now.video);
    let place = now.place();
    let seen = clips.iter().filter_map(|id| place.clip(id)).filter(|c| scene::is_seen(place, c));
    let mut at: Vec<i64> = seen.map(|c| scene::middle(c)).collect();
    at.sort_unstable();
    at.dedup();
    if at.is_empty() { scene::thinned(usual.to_vec(), 4) } else { scene::thinned(at, 5) }
}

/// Another film as a timeline of its own, so that its pictures come the same
/// way.
fn beside(ask: &Ask<'_>, now: &Now, film: &str) -> Result<Scene, Problem> {
    let path: PathBuf = ask.file(film)?;
    film_alone(ask, &path, now)
}

fn film_alone(ask: &Ask<'_>, path: &std::path::Path, now: &Now) -> Result<Scene, Problem> {
    let facts = ask.tools.glances.facts(path, &now.copies);
    let facts = facts.map_err(|e| Problem::new("broken_file", e.message, e.fix))?;
    let folder = path.parent().unwrap_or(path);
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let rate = bhippi_video::Rate::near(facts.rate).unwrap_or(now.video.rate);
    let size = facts.size.map(|n| n.max(2));
    let video = std::sync::Arc::new(Video::new("film", size, rate));
    let known = bhippi_video::Facts {
        seconds: Some(bhippi_film::ticks::seconds(facts.end)),
        picture: Some(facts.size),
        sound: facts.sound.is_some(),
    };
    let world = Just { name: &name, known };
    let mut text = String::from("clip_add source=");
    bhippi_video::json::quote(&mut text, &name);
    text.push_str(" at=0");
    let done = bhippi_video::run(&video, &world, &text).map_err(problem)?;
    Ok(Scene::of(done.video, folder, &now.copies))
}

/// The one file of a timeline that only shows it.
struct Just<'a> {
    name: &'a str,
    known: bhippi_video::Facts,
}

impl bhippi_video::World for Just<'_> {
    fn file(&self, _: &str) -> Result<(String, bhippi_video::Facts), String> {
        Ok((self.name.into(), self.known))
    }
}

// ------------------------------------------------------------ notes

/// Each note with the picture it is about and what was drawn on it.
fn notes(ask: &Ask<'_>, now: &Now, ids: &[&str]) -> Result<Answer, Problem> {
    let v = &now.video;
    let all = v.places().flat_map(|(id, p)| p.notes.iter().map(move |n| (id, p, n)));
    let wanted = |n: &bhippi_video::Note| match ids {
        [] => !n.done,
        ids => ids.iter().any(|id| id.trim() == &*n.id),
    };
    let all: Vec<_> = all.filter(|(_, _, n)| wanted(n)).collect();
    if all.is_empty() {
        let message = if ids.is_empty() { "No note is waiting." } else { "There is no such note." };
        return Err(Problem::new("no_notes", message, "video_status names those that wait."));
    }
    let mut answer = Answer::default();
    for (comp, place, n) in all.iter().take(NOTES) {
        let scene = Scene::new(now, v, *comp);
        let at = place.when(n).clamp(0, scene.last());
        let tiles = scene.look(ask, &[at], if all.len() == 1 { LARGE } else { 640 })?;
        scene::say_lost(&mut answer, &tiles);
        for Tile { mut pic, .. } in tiles {
            scene::draw(&mut pic, &marks::all(&n.marks));
            let on = n.clip.as_ref().map_or(String::new(), |c| format!(" on {c}"));
            let say = if n.say.trim().is_empty() { "(only drawn)" } else { n.say.trim() };
            let caption = format!("{} at {}{on}, {}: {say}", n.id, scene.caption(at), n.by);
            answer.show(caption, scene::with_parts(&pic));
        }
    }
    if all.len() > NOTES {
        answer.words = format!("{} more wait; at=[\"note-…\"] shows them.", all.len() - NOTES);
    }
    Ok(answer)
}
