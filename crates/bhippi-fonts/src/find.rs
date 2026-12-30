//! Finding fonts by words. Google's own people and machines say what each
//! font is like (futuristic 90, vintage 40); the words people use for games
//! and films lead to those.

use crate::{Family, Pack};

/// Words people use, and what the collection calls such fonts.
const MEANT: &[(&str, &[&str])] = &[
    ("racing", &["futuristic", "techno", "active", "superellipse", "loud"]),
    ("speed", &["active", "futuristic", "techno"]),
    ("sport", &["active", "loud", "stiff"]),
    ("scifi", &["futuristic", "techno", "innovative"]),
    ("sci-fi", &["futuristic", "techno", "innovative"]),
    ("space", &["futuristic", "techno"]),
    ("cyberpunk", &["futuristic", "techno", "distressed"]),
    ("tech", &["techno", "futuristic", "innovative"]),
    ("hud", &["techno", "futuristic", "superellipse", "competent"]),
    ("dashboard", &["techno", "superellipse", "competent"]),
    ("horror", &["halloween", "distressed", "awkward"]),
    ("scary", &["halloween", "distressed"]),
    ("spooky", &["halloween", "distressed"]),
    ("zombie", &["distressed", "halloween"]),
    ("grunge", &["distressed", "rugged"]),
    ("war", &["stencil", "rugged", "distressed"]),
    ("military", &["stencil", "rugged"]),
    ("fantasy", &["medieval", "blackletter", "fancy", "vintage"]),
    ("medieval", &["blackletter", "vintage"]),
    ("gothic", &["blackletter", "vintage"]),
    ("western", &["woodtype", "vintage", "rugged"]),
    ("cowboy", &["woodtype", "vintage"]),
    ("retro", &["vintage", "pixel", "woodtype"]),
    ("arcade", &["pixel", "techno"]),
    ("8bit", &["pixel"]),
    ("8-bit", &["pixel"]),
    ("comic", &["childlike", "playful", "informal"]),
    ("cartoon", &["playful", "childlike", "blobby", "cute"]),
    ("kids", &["childlike", "cute", "playful", "happy"]),
    ("fun", &["playful", "happy"]),
    ("cute", &["childlike", "playful", "rounded"]),
    ("elegant", &["sophisticated", "fancy", "formal"]),
    ("luxury", &["sophisticated", "fancy", "modern"]),
    ("fashion", &["sophisticated", "modern"]),
    ("wedding", &["formal", "fancy", "valentine's day"]),
    ("signature", &["handwritten", "informal", "formal"]),
    ("handwriting", &["handwritten", "informal"]),
    ("graffiti", &["brush", "loud", "active"]),
    ("paint", &["brush"]),
    ("deco", &["art deco", "vintage", "sophisticated"]),
    ("clean", &["neo grotesque", "geometric", "business", "calm"]),
    ("modern", &["geometric", "neo grotesque", "innovative"]),
    ("minimal", &["geometric", "calm", "neo grotesque"]),
    ("readable", &["humanist", "competent", "business"]),
    ("subtitle", &["humanist", "neo grotesque", "business"]),
    ("newspaper", &["transitional", "old style garalde", "business"]),
    ("book", &["old style garalde", "humanist venetian", "calm"]),
    ("code", &["monospace"]),
    ("terminal", &["monospace", "techno"]),
    ("round", &["rounded"]),
    ("square", &["superellipse"]),
    ("poster", &["loud", "woodtype"]),
    ("impact", &["loud"]),
];

/// Words that are about weight and width, not about what a font is like.
const HEAVY: &[&str] = &["bold", "heavy", "black", "thick", "fat"];
const LIGHT: &[&str] = &["thin", "light", "hairline"];
const NARROW: &[&str] = &["narrow", "condensed", "tall"];
const WIDE: &[&str] = &["wide", "extended", "expanded"];
/// Has no shapes on purpose: it tells browsers that a font has loaded.
const BLANK: &str = "Adobe Blank";
/// Words that say nothing about a font.
const EMPTY: &[&str] =
    &["font", "fonts", "a", "an", "the", "for", "and", "with", "of", "style", "game", "text"];

/// The weight that the words ask for, if any.
pub fn weight(words: &str) -> Option<u16> {
    let words = words.to_lowercase();
    let has = |all: &[&str]| words.split(|c: char| !c.is_alphanumeric()).any(|w| all.contains(&w));
    if has(HEAVY) {
        Some(800)
    } else if has(LIGHT) {
        Some(300)
    } else {
        None
    }
}

/// How well one word fits, 0 to 1.
fn fits(word: &str, f: &Family) -> f32 {
    let name = f.name.to_lowercase();
    let named = |all: &[&str]| all.iter().any(|w| name.contains(w));
    let sure = |yes: bool, or: f32| if yes { 1.0 } else { or };
    if HEAVY.contains(&word) {
        return match f.weights()[1] {
            800.. => 1.0,
            700.. => 0.8,
            _ => f.tags.get("loud").map_or(0.0, |v| f32::from(*v) / 125.0),
        };
    }
    if LIGHT.contains(&word) {
        return sure(f.weights()[0] <= 300, 0.0);
    }
    let width = f.axes.get("wdth");
    if NARROW.contains(&word) {
        return sure(
            named(&["narrow", "condensed"]),
            sure(width.is_some_and(|w| w[0] < 90.0), 0.0),
        );
    }
    if WIDE.contains(&word) {
        return sure(
            named(&["wide", "expanded", "extended"]),
            sure(width.is_some_and(|w| w[1] > 110.0), 0.0),
        );
    }
    if matches!(word, "italic" | "slanted") {
        return sure(f.has_italic(), 0.0);
    }
    let tag = |t: &str| f.tags.get(t).map_or(0.0, |v| f32::from(*v) / 100.0);
    let mut best = tag(word);
    if name.split_whitespace().any(|n| n == word) {
        best = best.max(0.9);
    }
    if f.category.iter().any(|c| c == word || c.split(' ').any(|p| p == word)) {
        // `sans` is not what "serif" asks for.
        best = best.max(if word == "serif" && f.category.iter().any(|c| c.starts_with("sans")) {
            0.0
        } else {
            0.7
        });
    }
    if f.scripts.iter().any(|s| s == word) {
        best = best.max(1.0);
    }
    if let Some((_, tags)) = MEANT.iter().find(|(w, _)| *w == word) {
        // Several of them together say more than one.
        let sum: f32 = tags.iter().enumerate().map(|(i, t)| tag(t) / (1.0 + i as f32 * 0.5)).sum();
        let all: f32 = (0..tags.len()).map(|i| 1.0 / (1.0 + i as f32 * 0.5)).sum();
        best = best.max(sum / all.min(1.8));
    }
    best
}

/// The families that fit best, best first. Words that no font answers to are
/// given back, so that an agent knows they did nothing.
pub fn find<'a>(pack: &'a Pack, words: &str, most: usize) -> (Vec<&'a Family>, Vec<String>) {
    let words = words.to_lowercase();
    let mut asked: Vec<&str> = words
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '/' | '+'))
        .filter(|w| !w.is_empty() && !EMPTY.contains(w))
        .collect();
    asked.dedup();
    let here: Vec<&Family> =
        pack.families.iter().filter(|f| f.is_here() && f.name != BLANK).collect();
    let mut scores = vec![0.0f32; here.len()];
    let mut nothing = Vec::new();
    let mut used = 0;
    for word in asked {
        let each: Vec<f32> = here.iter().map(|f| fits(word, f)).collect();
        if each.iter().all(|v| *v <= 0.0) {
            nothing.push(word.to_string());
            continue;
        }
        used += 1;
        // Failing one word altogether costs more than fitting another well.
        for (s, v) in scores.iter_mut().zip(each) {
            *s += if v <= 0.05 { -0.5 } else { v };
        }
    }
    if used == 0 {
        return (Vec::new(), nothing);
    }
    let mut order: Vec<usize> = (0..here.len()).filter(|i| scores[*i] > 0.0).collect();
    order.sort_by(|a, b| {
        scores[*b].total_cmp(&scores[*a]).then_with(|| here[*a].name.cmp(&here[*b].name))
    });
    (order.into_iter().take(most).map(|i| here[i]).collect(), nothing)
}
