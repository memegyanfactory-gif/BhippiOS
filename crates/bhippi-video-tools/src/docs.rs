//! `video_docs`: every command with its settings, straight from the tables
//! they are made of, and short pages on the craft.

use std::fmt::Write as _;

use bhippi_geom::command::did_you_mean;
use bhippi_media::args::{Args, Kind, may};
use bhippi_media::{Answer, Problem};
use bhippi_video::args::{Also, SECOND, Spec};
use bhippi_video::commands::COMMANDS;
use bhippi_video::table::{self, Named, on};

use crate::{Ask, Tool, tool};

pub const TOOL: Tool = tool(
    "video_docs",
    "Every command of video_run with its settings, all looks, effects and transitions, and short pages: pacing, sound, titles, subtitles, phone, trailer, tutorial, anime, motion. Alone: what there is.",
    &[may("topic", Kind::Text, "\"clip_add, pacing\"")],
    run,
);

/// The pages: what they are called, other words for them, what they are
/// about, and what stands on them.
const PAGES: [(&str, &[&str], &str, &str); 10] = [
    (
        "writing",
        &["times", "choices", "where", "sums", "formulas", "ties"],
        "how commands are written: times, choices, sums, ties, keyframes",
        include_str!("pages/writing.md"),
    ),
    (
        "pacing",
        &["cutting", "rhythm", "cuts"],
        "how long shots stand, where to cut",
        include_str!("pages/pacing.md"),
    ),
    (
        "sound",
        &["audio", "music", "levels", "loudness", "mix"],
        "voice, music and effects, their levels, cutting on sound",
        include_str!("pages/sound.md"),
    ),
    (
        "titles",
        &["text", "typography", "lower third"],
        "titles that can be read and look good",
        include_str!("pages/titles.md"),
    ),
    ("subtitles", &["captions"], "lines, timing, styles", include_str!("pages/subtitles.md")),
    (
        "phone",
        &["vertical", "shorts", "reels", "tiktok"],
        "tall videos for phones",
        include_str!("pages/phone.md"),
    ),
    ("trailer", &["teaser", "ad", "promo"], "trailers and ads", include_str!("pages/trailer.md")),
    (
        "tutorial",
        &["screen", "screencast", "explainer", "demo"],
        "tutorials, screen recordings, talking heads",
        include_str!("pages/tutorial.md"),
    ),
    (
        "anime",
        &["manga", "stills", "animation"],
        "anime, manga and films made of still pictures",
        include_str!("pages/anime.md"),
    ),
    (
        "motion",
        &["keyframes", "animate", "camera"],
        "movement: camera moves on stills, many small clips, effects over time",
        include_str!("pages/motion.md"),
    ),
];

/// Lists of what a word can be.
const TABLES: [(&str, &[&str], &[Named]); 7] = [
    ("looks", &["look", "colour", "color", "grade"], table::LOOKS),
    ("transitions", &["transition"], table::TRANSITIONS),
    ("title styles", &["style", "styles", "title style"], table::TITLES),
    ("subtitle styles", &["subtitle style"], table::SUBTITLES),
    ("eases", &["ease", "easing"], table::EASES),
    ("blends", &["blend"], table::BLENDS),
    ("fits", &["fit"], table::FITS),
];

fn run(_: &Ask<'_>, args: &Args) -> Result<Answer, Problem> {
    let mut words = String::new();
    let topics = args.text("topic").unwrap_or("");
    let topics: Vec<&str> =
        topics.split([',', ';']).map(str::trim).filter(|t| !t.is_empty()).collect();
    if topics.is_empty() {
        words = index();
    }
    for topic in topics.iter().take(8) {
        if !words.is_empty() {
            words.push_str("\n\n");
        }
        words.push_str(&about(topic)?);
    }
    Ok(Answer { words, ..Answer::default() })
}

fn index() -> String {
    let mut out = String::from(
        "One command a line: name key=value. Its first setting may be written without its name. A \
         list is one step, done as a whole or not at all. `#` begins a remark.\n",
    );
    let mut groups: Vec<&str> = COMMANDS.iter().map(|c| c.spec.group).collect();
    groups.dedup();
    let mut seen: Vec<&str> = Vec::new();
    for group in groups {
        if seen.contains(&group) {
            continue;
        }
        seen.push(group);
        let own = COMMANDS.iter().filter(|c| c.spec.group == group).map(|c| c.spec.name);
        let _ = writeln!(out, "{group}: {}", own.collect::<Vec<_>>().join(", "));
    }
    let tables = TABLES.iter().map(|t| t.0).chain(["effects", "settings", "shapes"]);
    let _ = writeln!(out, "Tables: {}", tables.collect::<Vec<_>>().join(", "));
    let _ = writeln!(out, "Pages, what often works and no rules:");
    for (name, _, about, _) in PAGES {
        let _ = writeln!(out, "  {name}: {about}");
    }
    out.push_str(
        "topic=clip_add,writing shows them; topic=commands every command with its settings.",
    );
    out
}

fn about(topic: &str) -> Result<String, Problem> {
    let low = topic.to_lowercase().replace('-', " ");
    let is = |name: &str, also: &[&str]| name == low || also.contains(&&*low);
    if low == "commands" || low == "all" {
        let all = COMMANDS.iter().map(|c| line(&c.spec));
        return Ok(all.collect::<Vec<_>>().join("\n"));
    }
    if let Some(c) = COMMANDS.iter().find(|c| c.spec.name == low.replace(' ', "_")) {
        return Ok(whole(&c.spec));
    }
    // A page and a group may be called the same: "sound".
    let page = PAGES.iter().find(|p| is(p.0, p.1)).map(|p| page(p.0, p.3));
    let group = COMMANDS.iter().map(|c| &c.spec).filter(|s| s.group.to_lowercase() == low);
    let parts: Vec<String> = page.into_iter().chain(group.map(whole)).collect();
    if !parts.is_empty() {
        return Ok(parts.join("\n\n"));
    }
    if let Some((name, _, rows)) = TABLES.iter().find(|t| is(t.0, t.1)) {
        let rows = rows
            .iter()
            .map(|r| format!("  {}: {}", r.id, if r.about.is_empty() { r.name } else { r.about }));
        return Ok(format!("{name}\n{}", rows.collect::<Vec<_>>().join("\n")));
    }
    match &*low {
        "effects" | "effect" => return Ok(effects()),
        "settings" | "setting" | "numbers" => return Ok(settings()),
        "shapes" | "shape" | "sizes" => {
            let all = table::SHAPES.iter().map(|(n, [w, h])| format!("  {n}: {w}x{h}"));
            return Ok(format!(
                "shapes (any a:b or WxH works too)\n{}",
                all.collect::<Vec<_>>().join("\n")
            ));
        }
        _ => {}
    }
    if let Some(e) = table::EFFECTS.iter().find(|e| e.id == low) {
        return Ok(effect(e));
    }
    let names = COMMANDS.iter().map(|c| c.spec.name);
    let names = names.chain(PAGES.iter().map(|p| p.0)).chain(TABLES.iter().map(|t| t.0));
    let near = did_you_mean(topic, names.chain(["effects", "settings", "shapes"]));
    let fix = match near.first() {
        Some(near) => format!("Did you mean {near}?"),
        None => "Without a topic it says what there is.".into(),
    };
    Err(Problem::new("not_found", format!("There is no page \"{topic}\"."), fix))
}

/// The page as it is given. Whoever cuts may know better than all of them.
fn page(name: &str, text: &str) -> String {
    let text = text.trim();
    match text.split_once('\n').filter(|_| name != "writing") {
        Some((title, rest)) => format!("{title} (what often works, no rules)\n{rest}"),
        None => text.to_string(),
    }
}

/// `clip_trim clip where length start end ripple: Makes clips …`
fn line(s: &Spec) -> String {
    let mut names: Vec<&str> = s.params.iter().map(|p| p.name).collect();
    names.extend(also(s));
    format!("{} {}: {}", s.name, names.join(" "), s.about)
}

fn also(s: &Spec) -> Option<&'static str> {
    Some(match s.also {
        Also::Nothing => return None,
        Also::Settings => "+ any setting",
        Also::Numbers => "+ any number",
        Also::Knobs => "+ its effect's settings",
    })
}

fn whole(s: &Spec) -> String {
    let mut out = format!("{} ({})\n{}", s.name, s.group, s.about);
    for (i, p) in s.params.iter().enumerate() {
        let second = SECOND.iter().any(|(c, name)| *c == s.name && *name == p.name);
        let bare = if i == 0 || second { " (its name may be left out)" } else { "" };
        let _ = write!(out, "\n  {}: {}. Takes {}{bare}", p.name, p.about, p.takes.written());
    }
    match s.also {
        Also::Nothing => {}
        Also::Settings => {
            out.push_str("\n  and any setting of a clip (topic=settings), such as ");
            out.push_str("scale=1.2 volume=0.6 look=ember glow=0.4");
        }
        Also::Numbers => out.push_str("\n  and any number that can move: scale=1.2 x=0.1 blur=0.5"),
        Also::Knobs => out.push_str("\n  and the settings of that effect (topic=effects)"),
    }
    out.push_str("\n  in: a comp by its name, or main");
    out
}

fn effect(e: &table::EffectInfo) -> String {
    let knobs = e
        .knobs
        .iter()
        .map(|k| format!("{} {} to {}, usually {} ({})", k.name, k.min, k.max, k.usual, k.about));
    format!("  {}: {}. {}", e.id, e.about, knobs.collect::<Vec<_>>().join("; "))
}

fn effects() -> String {
    let all = table::EFFECTS.iter().map(effect).collect::<Vec<_>>().join("\n");
    format!(
        "effects: effect_add CLIP KIND knob=…, or for its first knob clip_set CLIP glow=0.4; \
         layer_add KIND at= length= puts one over everything\n{all}"
    )
}

/// What can be set on a clip.
fn settings() -> String {
    let kinds = |on: u8| {
        let all = [
            (on::PICTURE, "pictures"),
            (on::TEXT, "titles"),
            (on::SUBTITLE, "subtitles"),
            (on::SOUND, "sounds"),
            (on::LAYER, "layers"),
        ];
        let some: Vec<&str> = all.iter().filter(|(b, _)| on & b != 0).map(|(_, w)| *w).collect();
        if some.len() == all.len() { "everything".into() } else { some.join(", ") }
    };
    let mut out =
        String::from("Numbers; each can move: scale=[1, 1.2] or scale=[[0, 1], [2s, 1.2, snap]]");
    for p in table::PROPS {
        let _ = write!(out, "\n  {} {} to {}: {} [{}]", p.name, p.min, p.max, p.about, kinds(p.on));
    }
    out.push_str("\nWords");
    for s in table::SAYS {
        let one_of: Vec<&str> = s.one_of.iter().map(|n| n.id).collect();
        let list =
            if one_of.is_empty() { String::new() } else { format!(": {}", one_of.join(", ")) };
        let _ = write!(out, "\n  {}{list}. {} [{}]", s.name, s.about, kinds(s.on));
    }
    out.push_str(
        "\nSimple effects by their name: glow=0.4 blur=0.2 vignette=0.5 grain=0.3 (topic=effects)",
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The owner's rule: tools are suggested, nobody is made to use them.
    #[test]
    fn nothing_reads_like_a_must() {
        let mut all = vec![crate::ONE_LINE.to_string(), crate::GUIDANCE.to_string()];
        all.extend(crate::TOOLS.iter().map(|t| t.form.about.to_string()));
        all.extend(PAGES.iter().filter(|p| p.0 != "writing").map(|p| page(p.0, p.3)));
        all.push(index());
        for text in all {
            let low = text.to_lowercase();
            let words: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).collect();
            for order in ["must", "never", "always", "has to", "have to", "call first"] {
                let order: Vec<&str> = order.split(' ').collect();
                let found = words.windows(order.len()).any(|w| *w == order[..]);
                assert!(!found, "{order:?} in: {text}");
            }
        }
    }

    #[test]
    fn everything_that_is_named_is_there() {
        let index = index();
        for (name, also, _, page) in PAGES {
            assert!(index.contains(name), "{name}");
            assert!(page.len() > 300 && page.len() < 6_000, "{name}: {}", page.len());
            let (title, rest) = page.trim().split_once('\n').unwrap();
            for word in also.iter().chain([&name]) {
                let text = about(word).unwrap();
                assert!(text.starts_with(title) && text.contains(rest), "{word}");
            }
        }
        for (name, also, rows) in TABLES {
            for word in also.iter().chain([&name]) {
                let text = about(word).unwrap();
                assert!(rows.iter().all(|r| text.contains(r.id)), "{word}: {text}");
            }
        }
        for c in COMMANDS {
            assert!(index.contains(c.spec.name), "{}", c.spec.name);
            let text = about(c.spec.name).unwrap();
            assert!(c.spec.params.iter().all(|p| text.contains(p.about)), "{text}");
            assert!(about(c.spec.group).unwrap().contains(c.spec.name));
        }
        for word in ["effects", "settings", "shapes", "commands", "glow"] {
            assert!(about(word).is_ok(), "{word}");
        }
        assert!(about("clip_ad").unwrap_err().fix.contains("clip_add"));
        assert!(index.len() < 4_200, "{}", index.len());
    }

    /// The commands on the pages are commands: whoever copies one gets no
    /// error.
    #[test]
    fn the_pages_name_only_commands_there_are() {
        for (name, _, _, page) in PAGES {
            for word in page.split(|c: char| !(c.is_ascii_lowercase() || c == '_')) {
                let (Some(a), true) = (word.split('_').next(), word.contains('_')) else {
                    continue;
                };
                let groups = ["clip", "track", "title", "source", "comp", "speed", "key", "motion"];
                let more =
                    ["layer", "effect", "transition", "subtitle", "subtitles", "sound", "gap"];
                if !groups.contains(&a) && !more.contains(&a) {
                    continue;
                }
                let known = COMMANDS
                    .iter()
                    .any(|c| c.spec.name == word || c.spec.params.iter().any(|p| p.name == word));
                assert!(known, "{name}: {word}");
            }
        }
    }
}
