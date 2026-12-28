//! The layers an agent says it works on have a faint tint in its colour
//! (`docs/video-plan.md` §13.5), so that nobody has to ask who does what.
//! It says so in its own words.

use bhippi_ui::theme::{Theme, with_alpha};
use bhippi_video::{Id, Kind, Who};
use gpui::{Context, Rgba};

use super::Line;
use crate::who::colour;

/// So much of its colour lies on a layer.
const TINT: f32 = 0.085;

#[derive(Debug, Clone, PartialEq)]
pub struct Area {
    pub who: Who,
    /// The comp it works in. None: the main timeline.
    pub comp: Option<Id>,
    pub kinds: Vec<Kind>,
}

/// The layers that are meant by such words: `the music`, `titles and
/// subtitles`, `the colour of the picture`.
pub fn kinds(on: &str) -> Vec<Kind> {
    let on = on.to_lowercase();
    let words: Vec<&str> = on.split(|c: char| !c.is_alphanumeric()).collect();
    let any = |starts: &[&str]| words.iter().any(|w| starts.iter().any(|s| w.starts_with(s)));
    let mut all = Vec::new();
    let mut put = |kind, starts: &[&str]| {
        if any(starts) {
            all.push(kind);
        }
    };
    put(Kind::Subtitles, &["subtitle", "caption"]);
    put(Kind::Titles, &["title", "text", "credit", "words", "lettering"]);
    put(Kind::Overlay, &["overlay", "ember", "particle", "grain"]);
    const PICTURE: [&str; 12] = [
        "picture",
        "shot",
        "cut",
        "footage",
        "scene",
        "colour",
        "color",
        "grade",
        "grading",
        "look",
        "transition",
        "film",
    ];
    put(Kind::Picture, &PICTURE);
    put(Kind::Voice, &["voice", "narrat", "speech", "dialog"]);
    put(Kind::Music, &["music", "song", "score", "soundtrack"]);
    put(Kind::Effects, &["effect", "sfx", "foley", "ambien", "atmo"]);
    let sound = |k: &Kind| k.is_sound();
    // Effects are sounds, unless somebody speaks of the picture.
    if any(&["visual", "glow", "blur"]) {
        all.retain(|k| *k != Kind::Effects);
        if !all.contains(&Kind::Picture) {
            all.push(Kind::Picture);
        }
    }
    if any(&["sound", "audio", "mix"]) && !all.iter().any(sound) {
        all.extend([Kind::Voice, Kind::Music, Kind::Effects]);
    }
    all
}

impl Area {
    pub(super) fn tint(&self, theme: &Theme) -> Rgba {
        with_alpha(colour(&self.who, theme), TINT)
    }
}

impl Line {
    pub(crate) fn set_areas(&mut self, areas: Vec<Area>, cx: &mut Context<Self>) {
        if self.areas != areas {
            self.areas = areas;
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_words_name_layers() {
        use Kind::*;
        for (on, want) in [
            ("the music", vec![Music]),
            ("titles and subtitles", vec![Subtitles, Titles]),
            ("Subtitles", vec![Subtitles]),
            ("sound effects", vec![Effects]),
            ("the sound", vec![Voice, Music, Effects]),
            ("Colour grade of all shots", vec![Picture]),
            ("narration", vec![Voice]),
            ("visual effects", vec![Picture]),
            ("the first cut", vec![Picture]),
            ("everything", vec![]),
            ("", vec![]),
        ] {
            assert_eq!(kinds(on), want, "{on}");
        }
    }
}
