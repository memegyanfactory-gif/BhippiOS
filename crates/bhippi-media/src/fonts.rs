//! `font_find`: the font library for every agent. Words lead to families, a
//! sheet shows each one writing the agent's own words, and the chosen ones go
//! into the project with their licence.

use bhippi_draw::Pic;
use bhippi_fonts::{Family, Pack, draw, find};
use serde_json::{Map, Value, json};

use crate::args::{Args, Kind, Tool, may};
use crate::canvas::{GROUND, LINE, MUTED, TEXT, YELLOW, bar, blank, fitting, text};
use crate::files::store;
use crate::{Answer, Place, Problem};

pub const TOOL: Tool = Tool {
    name: "font_find",
    family: "pictures",
    about: "The font library: about 1,950 open font families, free for any use, for games, films and pages. Finds them by what they are like, shows each writing your words, and puts the chosen ones into the project with their licence.",
    params: &[
        may(
            "words",
            Kind::Text,
            "What it should be like: bold racing, horror, elegant serif, pixel, condensed, handwriting, japanese",
        ),
        may("names", Kind::Texts, "Families by name instead, such as [\"Orbitron\"]"),
        may("show", Kind::Text, "The words to write in each, such as the title or 0123 KM/H"),
        may("weight", Kind::Whole, "100 thin to 900 black; else as `words` say, or 400"),
        may("count", Kind::Whole, "How many to show, 1 to 24; 10 when not given"),
        may(
            "save",
            Kind::Text,
            "With `names`: the folder to put their files and licence in, such as assets/fonts",
        ),
        may("replace", Kind::Flag, "`save` may write over files that are there"),
    ],
    run: fonts,
};

/// A sample's size, and the room for its name above it.
const WIDE: usize = 476;
const TALL: usize = 76;
const HEAD: usize = 24;
const GAP: usize = 12;

fn library() -> Result<&'static Pack, Problem> {
    Pack::own().ok_or_else(|| {
        Problem::new(
            "no_library",
            "The font library is not on this PC.",
            "Use a font the project has, or one of the system's.",
        )
    })
}

fn fonts(args: &Args, place: &Place) -> Result<Answer, Problem> {
    answer(library()?, args, place)
}

fn facts(f: &Family) -> Value {
    let mut tags: Vec<_> = f.tags.iter().collect();
    tags.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    let [low, high] = f.weights();
    let mut out = Map::new();
    out.insert("name".into(), f.name.clone().into());
    out.insert("kind".into(), f.category.join(", ").into());
    out.insert(
        "like".into(),
        tags.iter().take(4).map(|t| t.0.as_str()).collect::<Vec<_>>().join(", ").into(),
    );
    out.insert(
        "weights".into(),
        if low == high { json!(low) } else { format!("{low} to {high}").into() },
    );
    if f.has_italic() {
        out.insert("italic".into(), true.into());
    }
    Value::Object(out)
}

fn answer(pack: &Pack, args: &Args, place: &Place) -> Result<Answer, Problem> {
    let asked = args.text("words").and_then(find::weight).unwrap_or(400);
    let weight = args.whole("weight", 100, 900, usize::from(asked))? as u16;
    let count = args.whole("count", 1, 24, 10)?;
    let names = args.texts("names");
    let mut out = Answer::default();
    let found: Vec<&Family> = if !names.is_empty() {
        let mut all = Vec::new();
        for name in names.iter().take(24) {
            all.push(pack.family(name).ok_or_else(|| unknown(pack, name))?);
        }
        all
    } else if let Some(words) = args.text("words") {
        let (all, nothing) = find::find(pack, words, count);
        if !nothing.is_empty() {
            out.fact("said_nothing", nothing.join(", "));
        }
        if all.is_empty() {
            return Err(Problem::new(
                "none_found",
                format!("No font answers to \"{words}\"."),
                "Try words such as racing, futuristic, horror, medieval, pixel, stencil, brush, elegant, rounded, condensed, serif, monospace.",
            ));
        }
        all
    } else {
        return Err(Problem::new(
            "nothing_asked",
            "Say what the font should be like, or name one.",
            "Send {\"words\": \"bold racing\"} or {\"names\": [\"Orbitron\"]}.",
        ));
    };
    if let Some(folder) = args.text("save") {
        if names.is_empty() {
            return Err(args.wrong(
                "save",
                "goes with `names`",
                "Look first, then send the names of those you want.",
            ));
        }
        let mut saved = Vec::new();
        for f in &found {
            saved.extend(save(pack, f, folder, args.flag("replace"), place)?);
        }
        out.fact("saved", saved);
        out.fact("use", "In a game's HUD: \"font\": the family's folder, \"font_weight\": 100 to 900. In a video: the family's name. In a page: @font-face.");
        out.fact("licence", "Free for games, films and sale; keep the licence file with the font.");
    }
    out.fact("fonts", found.iter().map(|f| facts(f)).collect::<Vec<_>>());
    let pic = sheet(pack, &found, args.text("show"), weight, &mut out);
    out.show("Each font writing the words", pic);
    Ok(out)
}

fn unknown(pack: &Pack, name: &str) -> Problem {
    let all: Vec<&str> = pack.families.iter().map(|f| f.name.as_str()).collect();
    let near = bhippi_geom::command::did_you_mean(name, all);
    let near = if near.is_empty() { String::new() } else { format!(" Near: {}.", near.join(", ")) };
    let fix = "Or send `words` for what it should be like.";
    Problem::new("no_such_font", format!("The library has no font {name}.{near}"), fix)
}

/// `Orbitron[wght]` as `orbitron-wght`: how games name their files.
fn tidy(name: &str) -> String {
    let plain = |c: char| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { ' ' };
    let words: String = name.chars().map(plain).collect();
    words.split_whitespace().collect::<Vec<_>>().join("-")
}

/// The family's files and its licence, in a folder of their own.
fn save(
    pack: &Pack,
    f: &Family,
    folder: &str,
    replace: bool,
    place: &Place,
) -> Result<Vec<String>, Problem> {
    let taken = pack.take(f).map_err(|e| {
        Problem::new("not_here", format!("{}: {e}.", f.name), "Choose another one with `words`.")
    })?;
    let own = tidy(&f.name);
    let folder = folder.trim().trim_end_matches(['/', '\\']);
    let all = taken.files.iter().chain(std::iter::once(&taken.licence));
    // All places first: half a family helps nobody.
    let to = all
        .map(|(name, data)| {
            let (stem, ending) = name.rsplit_once('.').unwrap_or((name, "ttf"));
            let name = format!("{}.{}", tidy(stem), ending.to_lowercase());
            let path = place.write(
                &format!("{folder}/{own}/{name}"),
                &[".ttf", ".otf", ".txt"],
                replace,
            )?;
            Ok((path, data))
        })
        .collect::<Result<Vec<_>, Problem>>()?;
    to.iter()
        .map(|(path, data)| {
            store(path, data)?;
            Ok(place.named(path))
        })
        .collect()
}

fn sheet(pack: &Pack, found: &[&Family], show: Option<&str>, weight: u16, out: &mut Answer) -> Pic {
    let columns = if found.len() == 1 { 1 } else { 2 };
    let rows = found.len().div_ceil(columns);
    let cell = HEAD + TALL + GAP;
    let mut p = blank(GAP + (WIDE + GAP) * columns, GAP + cell * rows, GROUND);
    let mut lacking = Vec::new();
    for (i, f) in found.iter().enumerate() {
        let (x, y) = (GAP + (i % columns) * (WIDE + GAP), GAP + (i / columns) * cell);
        if i >= columns {
            bar(&mut p, x as i32, y as i32 - 7, WIDE as i32, 1, LINE);
        }
        let kind = f.category.join(", ");
        let name = fitting(&f.name, WIDE as f32 * 0.6, 14.0);
        text(&mut p, [x as f32, y as f32 + 13.0], 14.0, &name, YELLOW);
        let right = bhippi_draw::shape::text_width(&kind, 12.0);
        text(&mut p, [(x + WIDE) as f32 - right, y as f32 + 13.0], 12.0, &kind, MUTED);
        let words = show.map(str::trim).filter(|s| !s.is_empty()).unwrap_or("Speed 0123 Aa");
        let taken = pack.take(f).ok();
        let file = taken.as_ref().and_then(|t| t.files.get(f.nearest(weight)));
        let Some(w) = file.and_then(|(_, data)| draw::line(data, weight, words, [WIDE, TALL]))
        else {
            text(
                &mut p,
                [x as f32, (y + HEAD + 40) as f32],
                13.0,
                "Only named, not in the library",
                MUTED,
            );
            continue;
        };
        if w.missing > 0 {
            lacking.push(f.name.clone());
        }
        for (j, ink) in w.ink.iter().enumerate().filter(|(_, v)| **v > 0) {
            let at = (y + HEAD + j / w.w) * p.w + x + j % w.w;
            for c in 0..3 {
                let (low, high) = (f32::from(p.px[at][c]), f32::from(TEXT[c]));
                p.px[at][c] = (low + (high - low) * f32::from(*ink) / 255.0).round() as u8;
            }
        }
    }
    if !lacking.is_empty() {
        out.fact("without_some_of_the_letters", lacking);
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::png;

    fn asked(v: Value) -> Args {
        Args::read(&TOOL, &v).unwrap()
    }

    #[test]
    fn files_get_tidy_names() {
        assert_eq!(tidy("Orbitron[wght]"), "orbitron-wght");
        assert_eq!(tidy("Press Start 2P"), "press-start-2p");
    }

    #[test]
    fn it_says_what_is_missing() {
        let Some(pack) = Pack::own() else { return };
        let place = Place::default();
        assert_eq!(answer(pack, &asked(json!({})), &place).unwrap_err().code, "nothing_asked");
        let wrong = answer(pack, &asked(json!({ "names": ["Orbitronn"] })), &place).unwrap_err();
        assert!(wrong.message.contains("Orbitron"), "{wrong}");
    }

    /// With the built pack (`BHIPPI_FONTS`): found, shown, saved.
    #[test]
    #[ignore = "needs the built pack: BHIPPI_FONTS"]
    fn a_font_is_found_shown_and_put_into_the_project() {
        let pack = Pack::own().expect("BHIPPI_FONTS names the pack");
        let dir = tempfile::tempdir().unwrap();
        let place = Place::new(dir.path());
        for words in [
            "bold racing",
            "horror",
            "elegant serif",
            "pixel",
            "medieval",
            "handwriting",
            "clean hud",
            "japanese",
        ] {
            let got =
                answer(pack, &asked(json!({ "words": words, "show": "KM/H 0123 Nitro" })), &place)
                    .unwrap();
            println!("{words}: {}", Value::Object(got.facts.clone()));
            if let Ok(to) = std::env::var("FONT_SHEETS") {
                let path =
                    std::path::Path::new(&to).join(format!("{}.png", words.replace(' ', "-")));
                std::fs::write(path, png(&got.shown[0].pic).unwrap()).unwrap();
            }
        }
        let send = json!({ "names": ["Orbitron"], "save": "assets/fonts" });
        let got = answer(pack, &asked(send), &place).unwrap();
        let saved = got.facts["saved"].as_array().unwrap();
        assert!(saved.len() >= 2, "{saved:?}");
        assert!(saved.iter().all(|f| dir.path().join(f.as_str().unwrap()).is_file()));
        assert!(saved.iter().any(|f| f.as_str().unwrap().ends_with(".txt")), "the licence");
    }
}
