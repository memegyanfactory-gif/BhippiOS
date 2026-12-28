//! `video_try`: several versions of one idea, made side by side without a
//! change to the video. One of them may be kept.

use bhippi_draw::Pic;
use bhippi_film::live::Order;
use bhippi_media::args::{Args, Kind, may};
use bhippi_media::{Answer, Problem};

use crate::scene::{self, Scene};
use crate::which::VIDEO;
use crate::{Ask, Tool, problem, run, tool};

pub const TOOL: Tool = tool(
    "video_try",
    "Up to 4 versions of an idea side by side; the video stays as it is. keep=2 then does the second.",
    &[
        may("versions", Kind::Texts, "Each as commands for video_run"),
        VIDEO,
        may("at", Kind::Texts, "Times or clips to compare"),
        may("keep", Kind::Whole, "Does this one"),
    ],
    run_,
);

const MOST: usize = 4;
/// So many moments of each.
const MOMENTS: usize = 3;

fn run_(ask: &Ask<'_>, args: &Args) -> Result<Answer, Problem> {
    let which = ask.which(args)?;
    if args.has("keep") {
        ask.may_change("Nothing is changed")?;
        let tries = ask.known(&which).tries;
        if tries.is_empty() {
            let fix = "Give versions=[…] first.";
            return Err(Problem::new("no_versions", "Nothing was tried yet.", fix));
        }
        let n = args.whole("keep", 1, tries.len(), 1)?;
        let answer = run::serve(ask, &which, &tries[n - 1], false, true, Answer::default())?;
        ask.keep(&which, |known| known.tries.clear());
        return Ok(answer);
    }
    let versions = args.texts("versions");
    if versions.is_empty() || versions.len() > MOST {
        let fix = "versions=[\"clip_set lake look=ember\", \"clip_set lake look=moonlit\"]";
        let message = format!("video_try takes 1 to {MOST} versions, not {}.", versions.len());
        return Err(Problem::new("missing", message, fix));
    }
    let now = ask.now(&which)?;
    let known = ask.known(&which);
    let mut answer = Answer::default();
    let mut scenes = vec![("now".to_string(), Scene::new(&now, &now.video, known.open.as_ref()))];
    let mut differ: Vec<i64> = Vec::new();
    for (n, text) in versions.iter().enumerate() {
        let order = Order {
            who: ask.who.clone(),
            text: ask.brought(text, true)?,
            knows: known.step,
            open: known.open.clone(),
            dry: true,
            reach: ask.reach(),
        };
        // One that does not work must not take the others with it.
        let line = match ask.videos().run(&which, &order) {
            Ok(ran) => {
                let scene = Scene::new(&now, &ran.done.video, known.open.as_ref());
                differ.extend(changed(&scenes[0].1, &scene));
                scenes.push((format!("{}", n + 1), scene));
                let said: Vec<&str> = ran.done.said.iter().map(|s| s.text.as_str()).collect();
                format!("{}: {}", n + 1, said.join("; "))
            }
            Err(e) => {
                let e = problem(e);
                let why = e.message.trim_end_matches('.');
                format!("{}: does not work. {why}. {}", n + 1, e.fix)
            }
        };
        let line: String = line.chars().take(600).collect();
        answer.words.push_str(&line);
        answer.words.push('\n');
    }
    if scenes.len() == 1 {
        return Err(Problem::new("bad_versions", answer.words.trim().to_string(), ""));
    }
    let tries = versions.iter().map(|v| (*v).to_string()).collect();
    ask.keep(&which, |known| known.tries = tries);
    answer.words.push_str("Nothing is changed yet; keep=1 does the first one.");
    if !ask.sees {
        return Ok(answer);
    }

    let first = &scenes[0].1;
    let mut at = Vec::new();
    for text in args.texts("at") {
        // A clip that only one version has is found in that one.
        let found = scenes.iter().find_map(|(_, s)| scene::moment(&s.video, s.place(), text).ok());
        at.push(found.map_or_else(|| scene::moment(&first.video, first.place(), text), Ok)?);
    }
    if at.is_empty() {
        differ.sort_unstable();
        differ.dedup();
        at = if differ.is_empty() { vec![first.last() / 2] } else { differ };
    }
    let at = scene::thinned(at, MOMENTS);
    let mut tiles: Vec<(String, Pic)> = Vec::new();
    for (name, scene) in &scenes {
        let at: Vec<i64> = at.iter().map(|at| (*at).min(scene.last())).collect();
        let seen = scene.look(ask, &at, 400)?;
        scene::say_lost(&mut answer, &seen);
        for t in seen {
            tiles.push((format!("{name}: {}", scene.caption(t.at)), t.pic));
        }
    }
    let rows = if at.len() == 1 { scenes.len().min(3) } else { at.len() };
    answer.show("As it is now, then each version:", scene::sheet(tiles, rows));
    Ok(answer)
}

/// Where one version looks different from how it is now.
fn changed(now: &Scene, then: &Scene) -> Vec<i64> {
    let clips = bhippi_video::merge::different(&now.video, &then.video);
    let place = then.place();
    let seen = clips.iter().filter_map(|id| place.clip(id)).filter(|c| scene::is_seen(place, c));
    let mut out: Vec<i64> = seen.map(|c| scene::middle(c)).collect();
    // What only one of them has a cut at, such as a new transition.
    let turns = |s: &Scene| -> Vec<(i64, String)> {
        let tracks = s.place().tracks.iter();
        let all = tracks.flat_map(|t| t.transitions.iter());
        all.filter_map(|x| Some((s.place().clip(&x.between[1])?.at, format!("{x:?}")))).collect()
    };
    let old = turns(now);
    out.extend(turns(then).into_iter().filter(|t| !old.contains(t)).map(|t| t.0));
    out
}
