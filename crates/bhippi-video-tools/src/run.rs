//! `video_run`: commands, done as one step or not at all, and what became of
//! them: in words, and as small pictures of the places that changed.

use std::collections::HashMap;
use std::sync::Arc;

use bhippi_film::live::{Order, Which};
use bhippi_media::args::{Args, Kind, may};
use bhippi_media::{Answer, Problem};
use bhippi_video::{Done, Id, Rate, StepId, Video, file, names, outline};

use crate::scene::{self, SMALL, Scene, Tile, middle};
use crate::which::{VIDEO, named};
use crate::{Ask, Tool, check, problem, tool};

pub const TOOL: Tool = tool(
    "video_run",
    "Edits the video: commands, one a line, all or none, seen by the user at once. clip_add source=media/lake.mp4 at=0:04 length=3s look=ember | title_add \"DUSK\" at=1s style=rise | clip_set where=\"track=voice\" volume=1.2 | transition_add dissolve after=lake-1. One line can do many clips; video_docs has all of them. Answers with pictures of what changed.",
    &[
        may("commands", Kind::Text, "One a line"),
        VIDEO,
        may("new", Kind::Text, "Begins a video with this name"),
        may("dry_run", Kind::Flag, "Only says what they would do"),
        may("undo", Kind::Whole, "Takes back so many of your own steps"),
        may("look", Kind::Flag, "false: no pictures"),
    ],
    run,
);

/// The folder of a project in which new videos lie.
pub const VIDEOS: &str = "videos";
/// So many pictures of what changed.
const SHOWN: usize = 3;
/// So many lines of one kind.
const LINES: usize = 40;
const WORDS: usize = 6_000;

fn run(ask: &Ask<'_>, args: &Args) -> Result<Answer, Problem> {
    let (dry, look) = (args.flag("dry_run"), !args.has("look") || args.flag("look"));
    if let Some(steps) = args.number("undo") {
        ask.may_change("Nothing is taken back")?;
        return undo(ask, &ask.which(args)?, steps.clamp(1.0, 500.0) as usize, look);
    }
    let commands = args.text("commands").unwrap_or_default();
    let mut answer = Answer::default();
    let which = match args.text("new") {
        Some(name) => {
            if dry {
                let fix = "Send the same without dry_run: one wrong line and none is done, and undo=1 \
                           takes them back.";
                return Err(Problem::new("not_yet", "There is nothing to try them on yet.", fix));
            }
            ask.may_change("No video is begun")?;
            let which = make(ask, name, [1920, 1080], Rate::USUAL)?;
            answer.words = format!("Begun: {}.", named(ask.project(), &which.file));
            if commands.trim().is_empty() {
                answer.words.push_str(" It is empty: 1920x1080, 30 fps.");
                return Ok(answer);
            }
            which
        }
        None => {
            if commands.trim().is_empty() {
                let message = "video_run needs commands.";
                let fix = "One a line, such as clip_add source=media/lake.mp4. video_docs names \
                           them.";
                return Err(Problem::new("missing", message, fix));
            }
            ask.which(args)?
        }
    };
    if !dry {
        ask.may_change("Nothing is changed")?;
    }
    let begun = answer.words.clone();
    serve(ask, &which, commands, dry, look, answer).map_err(|e| {
        if begun.is_empty() {
            return e;
        }
        // The video is there and empty: not to be begun once more.
        let file = named(ask.project(), &which.file);
        Problem { message: format!("{begun} Its first commands were not done. {}", e.message), ..e }
            .with_fix(&format!("Send them again with video=\"{file}\" and without new=."))
    })
}

trait WithFix {
    fn with_fix(self, more: &str) -> Self;
}

impl WithFix for Problem {
    fn with_fix(mut self, more: &str) -> Self {
        self.fix = format!("{} {more}", self.fix).trim_start().to_string();
        self
    }
}

/// A new, empty video in the project's folder for them.
pub fn make(ask: &Ask<'_>, name: &str, size: [u32; 2], rate: Rate) -> Result<Which, Problem> {
    let folder = ask.project().join(VIDEOS);
    let name = names::clean(name);
    let file = ask.videos().make(ask.project(), &folder, &name, size, rate).map_err(problem)?;
    let which = ask.at(&file);
    ask.keep(&which, |known| *known = crate::Known::default());
    ask.now(&which)?;
    Ok(which)
}

/// Does commands as one step and tells what became of them.
pub fn serve(
    ask: &Ask<'_>,
    which: &Which,
    commands: &str,
    dry: bool,
    look: bool,
    mut answer: Answer,
) -> Result<Answer, Problem> {
    let known = ask.known(which);
    let commands = ask.brought(commands, dry)?;
    let order = Order {
        who: ask.who.clone(),
        text: commands,
        knows: known.step,
        open: known.open.clone(),
        dry,
        reach: ask.reach(),
    };
    let ran = match ask.videos().run(which, &order) {
        Ok(ran) => ran,
        Err(e) => {
            if e.code == "changed_meanwhile" {
                // The answer says how it is now, so now it knows.
                ask.now(which)?;
            }
            return Err(problem(e));
        }
    };
    ask.tell(ran.news.clone());
    let changed = ran.done.changed && !dry;
    ask.keep(which, |known| {
        if changed {
            known.before = known.step.or(known.before).filter(|b| *b != ran.step);
        }
        known.step = Some(ran.step);
        if let Some(open) = ran.done.open.clone().filter(|_| !dry) {
            known.open = open;
        }
    });
    if !answer.words.is_empty() {
        answer.words.push('\n');
    }
    if !dry && ran.done.changed {
        answer.words.push_str(&head(ask, which, ran.step));
    }
    answer.words.push_str(&told(&ran.was, &ran.done, dry));
    let worse = check::worse(&ran.was, &ran.done.video);
    if !worse.is_empty() {
        answer.words.push_str(&format!("\nCareful: {}", worse.join(" ")));
    }
    let shows = look && ask.sees && ran.done.changed;
    if shows {
        let now = ask.now(which)?;
        let place = ran.done.said.iter().rev().find_map(|s| s.place.clone());
        let scene = Scene::new(&now, &ran.done.video, place.as_ref());
        let moments = moments(&ran.was, &ran.done, place.as_ref());
        show(ask, &scene, scene::thinned(moments, SHOWN), &mut answer);
    }
    Ok(answer)
}

/// Small pictures in a row. When there are none it is said why, and nothing
/// else is wrong.
fn show(ask: &Ask<'_>, scene: &Scene, at: Vec<i64>, answer: &mut Answer) {
    if at.is_empty() {
        return;
    }
    match scene.look(ask, &at, SMALL) {
        Ok(tiles) => {
            scene::say_lost(answer, &tiles);
            let name = |t: Tile| (scene.caption(t.at), t.pic);
            let tiles: Vec<_> = tiles.into_iter().map(name).collect();
            let columns = tiles.len();
            answer.show("What changed:", scene::sheet(tiles, columns));
        }
        Err(e) => answer.words.push_str(&format!("\nNo pictures of it: {}", e.message)),
    }
}

/// How every answer about one video begins: `videos/Trip.video.json, step 4: `.
/// The chat reads from it which video a step was about.
pub fn head(ask: &Ask<'_>, which: &Which, step: StepId) -> String {
    format!("{}, step {step}: ", named(ask.project(), &which.file))
}

/// So many lines of the video's text are new, so many are gone: ` (+10 -5)`.
/// The chat shows it beside the step, as with any other file.
pub fn lines(was: &Video, now: &Video) -> String {
    let [was, now] = [was, now].map(file::write);
    let mut all: HashMap<&str, i64> = HashMap::new();
    for (text, by) in [(&now, 1), (&was, -1)] {
        // A comma that comes with the next line is no change, nor is the
        // number the next name gets.
        let lines = text.lines().map(|l| l.trim_end_matches(','));
        for line in lines.filter(|l| !l.trim_start().starts_with("\"next_id\"")) {
            *all.entry(line).or_default() += by;
        }
    }
    let sum = |sign: i64| all.values().map(|n| (n * sign).max(0)).sum::<i64>();
    format!(" (+{} -{})", sum(1), sum(-1))
}

/// What the commands did, a line for each.
fn told(was: &Video, done: &Done, dry: bool) -> String {
    let count = done.said.len();
    let what = if count == 1 { "1 command".into() } else { format!("{count} commands") };
    let mut out = match (dry, done.changed) {
        (true, _) => format!("Nothing was changed. This is what {what} would do:"),
        (_, false) => format!("{what}, and nothing is different."),
        _ => format!("{what} done{}.", lines(was, &done.video)),
    };
    for (n, said) in done.said.iter().enumerate() {
        if n == LINES || out.len() > WORDS {
            out.push_str(&format!("\n  and {} more", count - n));
            break;
        }
        let number = if count > 1 { format!("{}. ", said.line) } else { String::new() };
        out.push_str(&format!("\n  {number}{}", said.text));
    }
    if dry && done.changed {
        let differs = outline::compare(was, &done.video);
        if differs.len() < WORDS {
            out.push_str(&differs);
        }
    }
    let rate = done.video.rate;
    let ends = [was, &*done.video].map(|v| v.main.end());
    if ends[0] != ends[1] {
        out.push_str(&format!("\nIt is {} long now.", rate.short(ends[1])));
    }
    out
}

/// Moments at which it can be seen what these commands changed.
fn moments(was: &Arc<Video>, done: &Done, comp: Option<&Id>) -> Vec<i64> {
    let video = &done.video;
    let Some(place) = video.place(comp.map(|c| &**c)) else { return Vec::new() };
    let last = (place.end() - 1).max(0);
    let mut all = Vec::new();
    let mut named = false;
    for said in done.said.iter().filter(|s| s.place.as_ref() == comp) {
        named |= !said.clips.is_empty() || !said.gone.is_empty();
        if said.command.starts_with("transition_") {
            let cut = said.clips.last().and_then(|id| place.clip(id)).map(|c| c.at);
            all.extend(cut);
            continue;
        }
        let seen = said.clips.iter().filter_map(|id| place.clip(id));
        all.extend(seen.filter(|c| scene::is_seen(place, c)).map(|c| middle(c)));
        if said.clips.is_empty() {
            // What is there now that something has gone.
            let gone = said.gone.iter().filter_map(|id| was.clip(id)).map(|(_, c)| c);
            all.extend(gone.filter(|c| c.source().is_some() || c.is_text()).map(|c| middle(c)));
        }
    }
    if !named && place.count() > 0 {
        // The video as a whole: its size, its subtitles' style.
        let differs = was.size != video.size
            || was.subtitles != video.subtitles
            || was.subtitles_at != video.subtitles_at
            || was.background != video.background;
        all.extend(differs.then(|| scene::evenly([0, last + 1], SHOWN)).into_iter().flatten());
    }
    all.retain(|at| (0..=last).contains(at));
    all.sort_unstable();
    all.dedup();
    all
}

/// Takes back this agent's own last steps and nothing of others.
fn undo(ask: &Ask<'_>, which: &Which, steps: usize, look: bool) -> Result<Answer, Problem> {
    let undone = ask.videos().undo(which, &ask.who, steps).map_err(problem)?;
    let mut answer = Answer::default();
    if undone.labels.is_empty() {
        answer.words = "There is no step of yours to take back.".into();
        return Ok(answer);
    }
    ask.keep(which, |known| known.step = Some(undone.step));
    let count = undone.labels.len();
    let what = if count == 1 { "1 step".into() } else { format!("{count} steps") };
    answer.words = format!(
        "{}{what} taken back{}: {}.",
        head(ask, which, undone.step),
        lines(&undone.was, &undone.video),
        undone.labels.join(", ")
    );
    let differs = outline::compare(&undone.was, &undone.video);
    if differs.len() < WORDS {
        answer.words.push_str(&differs);
    }
    if look && ask.sees {
        let now = ask.now(which)?;
        let scene = Scene::new(&now, &undone.video, None);
        let clips = bhippi_video::merge::different(&undone.was, &undone.video);
        let place = scene.place();
        let seen = clips.iter().filter_map(|id| place.clip(id));
        let mut at: Vec<i64> =
            seen.filter(|c| scene::is_seen(place, c)).map(|c| middle(c)).collect();
        at.sort_unstable();
        at.dedup();
        show(ask, &scene, scene::thinned(at, SHOWN), &mut answer);
    }
    Ok(answer)
}
