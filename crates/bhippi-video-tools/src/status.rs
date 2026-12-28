//! `video_status`, called first: which videos there are, how the one stands
//! that is worked on, what the user has before them, who else is there, and
//! what is to be done next.

use std::fmt::Write as _;

use bhippi_film::export::{Export, State};
use bhippi_film::live::{Now, Which};
use bhippi_media::args::{Args, Kind, may};
use bhippi_media::{Answer, Problem};
use bhippi_video::doc::Kind as Layer;
use bhippi_video::{Video, marks};

use crate::scene::{Scene, say_lost};
use crate::which::{self, VIDEO, last_name, listed, named};
use crate::{Ask, Tool, check, find, problem, tool};

pub const TOOL: Tool = tool(
    "video_status",
    "Where things stand: the videos here, what the user looks at and has chosen (\"this\"), their notes, who works where, exports, what may come next.",
    &[
        VIDEO,
        may("working_on", Kind::Text, "What you do now, for the others to see: \"the music\""),
    ],
    run,
);

/// The user's picture, for whoever asks what they mean.
const LONG: u32 = 640;
/// So many things of a kind are named.
const NAMED: usize = 8;
const FOOTAGE: usize = 24;

fn run(ask: &Ask<'_>, args: &Args) -> Result<Answer, Problem> {
    let all = which::all(ask.project());
    if all.is_empty() && !args.has("video") && ask.last().is_none() {
        return Ok(first(ask));
    }
    let which = match ask.which(args) {
        Err(e) if e.code == "which_video" => {
            let words = format!("{} {}", e.message, e.fix);
            return Ok(Answer { words, ..Answer::default() });
        }
        other => other?,
    };
    if let Some(on) = args.text("working_on") {
        ask.videos().works(&which, &ask.who, Some(on)).map_err(problem)?;
    }
    let now = ask.now(&which)?;
    let mut answer = Answer::default();
    let out = &mut answer.words;
    let _ = writeln!(out, "{}, step {}", named(ask.project(), &which.file), now.step);
    about(out, &now.video);
    screen(out, &now);
    notes(out, &now.video);
    troubles(out, &now);
    others(out, ask, &now);
    exports(out, ask, &ask.videos().exports(&which));
    let rest: Vec<_> = all.into_iter().filter(|f| *f != which.file).collect();
    if !rest.is_empty() {
        let _ = writeln!(out, "Other videos here: {}", listed(ask.project(), &rest));
    }
    let _ = write!(out, "Perhaps next: {}", next(ask, &which, &now));
    picture(ask, &now, &mut answer);
    Ok(answer)
}

/// A project without a video: what there is to make one of.
fn first(ask: &Ask<'_>) -> Answer {
    let project = ask.project();
    let found = find::footage(project);
    let mut words = String::from("This project has no video yet.\n");
    if found.is_empty() {
        words.push_str("There are no films, sounds or pictures in it either.\n");
    } else {
        let _ = writeln!(words, "Footage in it:");
        for f in found.iter().take(FOOTAGE) {
            let _ = writeln!(words, "  {}", named(project, &f.path));
        }
        if found.len() > FOOTAGE {
            let _ = writeln!(words, "  and {} more", found.len() - FOOTAGE);
        }
    }
    words.push_str(
        "Next: video_find looks into the footage and shows its shots. Then video_build name=\"…\" \
         makes a whole first cut from a list of shots, lines and music, or video_run new=\"…\" \
         commands=… does it step by step. video_docs has the commands and short pages on the craft.",
    );
    Answer { words, ..Answer::default() }
}

/// `Dusk Camp: 1920x1080, 30 fps, 0:36` and what is on its layers.
fn about(out: &mut String, v: &Video) {
    let fps = (v.rate.per_second() * 1000.0).round() / 1000.0;
    let end = v.rate.short(v.main.end());
    let _ = writeln!(out, "{}: {}x{}, {fps} fps, {end} long", v.name, v.size[0], v.size[1]);
    let of = |kind: Layer| {
        let tracks = v.main.tracks.iter().filter(|t| t.id.kind == kind);
        let clips: usize = tracks.map(|t| t.clips.len()).sum();
        (clips > 0).then(|| format!("{} {clips}", kind.word()))
    };
    let layers: Vec<String> = Layer::ALL.into_iter().filter_map(of).collect();
    if !layers.is_empty() {
        let _ = writeln!(out, "Clips: {}", layers.join(", "));
    }
    if !v.comps.is_empty() {
        let names: Vec<&str> = v.comps.iter().take(NAMED).map(|c| c.name.as_str()).collect();
        let _ = writeln!(out, "Comps: {}", names.join(", "));
    }
}

/// What the user has before them.
fn screen(out: &mut String, now: &Now) {
    let Some(user) = &now.user else {
        out.push_str("The user does not have it open right now.\n");
        return;
    };
    let v = &now.video;
    let place = v.place(user.comp.as_deref()).unwrap_or(&v.main);
    let comp = user.comp.as_ref().and_then(|c| v.comp(c));
    let of = comp.map_or(String::new(), |c| format!(" of the comp \"{}\"", c.name));
    let plays = if user.plays { ", playing" } else { "" };
    let _ = write!(out, "The user looks at {}{of}{plays}", v.rate.short(user.at));
    let name = |id: &bhippi_video::Id| place.clip(id).map(|c| format!("{} ({id})", v.label(c)));
    let mut chosen: Vec<String> = user.chosen.iter().take(NAMED).filter_map(name).collect();
    if user.chosen.len() > NAMED {
        chosen.push(format!("{} more", user.chosen.len() - NAMED));
    }
    if chosen.is_empty() {
        out.push_str(" and has chosen nothing.\n");
    } else {
        let _ =
            writeln!(out, " and has chosen {}: that is what \"this\" means.", chosen.join(", "));
    }
}

/// What the user has written and drawn on the picture.
fn notes(out: &mut String, v: &Video) {
    let open = v.places().flat_map(|(id, p)| p.notes.iter().map(move |n| (id, p, n)));
    let open: Vec<_> = open.filter(|(_, _, n)| !n.done).collect();
    if open.is_empty() {
        return;
    }
    let _ = writeln!(out, "Notes to work on:");
    for (comp, place, n) in open.iter().take(NAMED) {
        let _ = write!(out, "  {} at {}", n.id, v.rate.short(place.when(n)));
        if let Some(c) = comp.and_then(|c| v.comp(c)) {
            let _ = write!(out, " in \"{}\"", c.name);
        }
        if let Some(clip) = &n.clip {
            let _ = write!(out, " on {clip}");
        }
        let drawn = marks::said(&marks::all(&n.marks));
        if !drawn.is_empty() {
            let _ = write!(out, ", {drawn}");
        }
        let say = n.say.trim();
        let _ = writeln!(out, ": {}", if say.is_empty() { "(only drawn)" } else { say });
    }
    if open.len() > NAMED {
        let _ = writeln!(out, "  and {} more", open.len() - NAMED);
    }
}

fn troubles(out: &mut String, now: &Now) {
    if let Some(trouble) = &now.trouble {
        let _ = writeln!(out, "Its file: {trouble}");
    }
    for (id, why) in now.lost.iter().take(NAMED) {
        let _ = writeln!(out, "Missing, {id}: {why}");
    }
    if now.copying > 0 {
        let files = if now.copying == 1 {
            "1 file is".into()
        } else {
            format!("{} files are", now.copying)
        };
        let _ = writeln!(out, "{files} still being prepared; looking works meanwhile.");
    }
}

fn others(out: &mut String, ask: &Ask<'_>, now: &Now) {
    for w in &now.works {
        let who = if w.who.key == ask.who.key { "You" } else { &w.who.name };
        let verb = if who == "You" { "work" } else { "works" };
        let _ = writeln!(out, "{who} {verb} on {}.", w.on);
    }
}

fn exports(out: &mut String, ask: &Ask<'_>, all: &[Export]) {
    for one in all.iter().rev().take(3) {
        for (n, file) in one.order.files.iter().enumerate() {
            let _ = writeln!(out, "Export {}", far(ask, one, n, last_name(&file.to)));
        }
    }
}

/// How far a file of an export is.
pub fn far(ask: &Ask<'_>, one: &Export, n: usize, name: String) -> String {
    if let Some(Some(over)) = one.files.get(n) {
        return match over {
            Ok(done) => {
                let megabytes = done.bytes as f64 / 1e6;
                let digits = usize::from(megabytes < 100.0);
                format!(
                    "{}: ready, {}x{}, {megabytes:.digits$} MB",
                    named(ask.project(), &done.path),
                    done.size[0],
                    done.size[1]
                )
            }
            Err(why) => format!("{name}: failed. {} {}", why.message, why.fix),
        };
    }
    match &one.state {
        State::Waiting => format!("{name}: waits for others."),
        State::Working(now) | State::Paused(now) => {
            let part = now.each.get(n).copied().unwrap_or(now.part) * 100.0;
            let left = match now.left {
                Some(left) if left >= 1.0 => format!(", about {left:.0} s left"),
                _ => String::new(),
            };
            let paused = if matches!(one.state, State::Paused(_)) { ", paused" } else { "" };
            format!("{name}: {part:.0} % made{left}{paused}")
        }
        State::Failed(why) => format!("{name}: failed. {} {}", why.message, why.fix),
        State::Stopped => format!("{name}: stopped."),
        State::Done => format!("{name}: over."),
    }
}

/// What may come next: a hint, no order.
fn next(ask: &Ask<'_>, which: &Which, now: &Now) -> String {
    let v = &now.video;
    if v.main.is_empty() && v.comps.is_empty() {
        return "it is empty. video_build makes a first cut from a list, video_run adds clips one \
                by one."
            .into();
    }
    if !now.lost.is_empty() {
        return "files are missing. source_relink SOURCE file=… points to where one lies now."
            .into();
    }
    if v.places().any(|(_, p)| p.notes.iter().any(|n| !n.done)) {
        return "the user's notes (video_look what=notes shows them); note_done ID answer=\"…\" \
                ticks one off."
            .into();
    }
    let wrong = check::on_paper(v, &now.lost);
    if let Some(first) = wrong.iter().find(|f| f.hard) {
        return format!("something looks wrong. {} video_check has more on it.", first.say);
    }
    if ask.known(which).fine == Some(now.step) {
        return "video_check found nothing at this step. video_export makes the files.".into();
    }
    "video_read shows the timeline; video_look, video_hear and video_check show how changes came \
     out."
        .into()
}

/// What stands on the user's screen.
fn picture(ask: &Ask<'_>, now: &Now, answer: &mut Answer) {
    let Some(user) = now.user.as_ref().filter(|_| ask.sees) else { return };
    let scene = Scene::new(now, &now.video, user.comp.as_ref());
    if scene.place().is_empty() {
        return;
    }
    let at = user.at.clamp(0, scene.last());
    if let Ok(tiles) = scene.look(ask, &[at], LONG) {
        say_lost(answer, &tiles);
        for t in tiles {
            answer.show(format!("On the user's screen, {}:", scene.caption(t.at)), t.pic);
        }
    }
}
