//! The colours of the timeline. Each kind of layer has its own, so that one
//! sees at a glance what is what, also where everything is very small.

use bhippi_ui::theme::{Theme, with_alpha};
use bhippi_video::Kind;
use gpui::{Hsla, Rgba, rgb};

/// The colours of one kind of layer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shade {
    /// A clip.
    pub fill: Rgba,
    /// Its bar at the left, and all of it where it is tiny.
    pub edge: Rgba,
    pub text: Rgba,
    pub wave: Rgba,
}

/// All colours for one window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shades {
    pub dark: bool,
    /// White on dark ground, black on light: thin veils are made of it.
    ink: Rgba,
    /// What is chosen.
    pub chosen: Rgba,
    /// Numbers of the ruler, and those after the end.
    pub number: Rgba,
    pub number_after: Rgba,
    pub tick: Rgba,
    pub tick_small: Rgba,
    pub needle: Rgba,
    pub needle_runs: Rgba,
    /// Where something sticks.
    pub snap: Rgba,
    pub marker: Rgba,
    pub marker_text: Rgba,
    /// Under the name of a marker, over the numbers.
    pub under_name: Rgba,
    /// A drawing on the picture.
    pub note: Rgba,
    pub key: Rgba,
    pub beat: Rgba,
    /// Something new comes here.
    pub new: Rgba,
    /// Its film is not there.
    pub missing: Rgba,
    /// What is made in code, and layers over everything.
    pub code: Rgba,
    pub layer: Rgba,
}

impl Shades {
    pub fn new(theme: &Theme) -> Self {
        let dark = theme.is_dark();
        let pick = |on_dark: u32, on_light: u32| rgb(if dark { on_dark } else { on_light });
        Self {
            dark,
            ink: pick(0xffffff, 0x000000),
            chosen: pick(0xf4f4f4, 0x1d1d1d),
            number: pick(0x8d8d8d, 0x666666),
            number_after: pick(0x5d5d5d, 0xa3a3a3),
            tick: pick(0x4c4c4c, 0xb4b4b4),
            tick_small: pick(0x363636, 0xd2d2d2),
            needle: pick(0xf3f3f3, 0x1d1d1d),
            needle_runs: theme.accent_green,
            snap: pick(0xffd98a, 0xb07d00),
            marker: pick(0xe0a458, 0xc07f2c),
            marker_text: pick(0xdcb27c, 0x7d5418),
            under_name: with_alpha(theme.bg, 0.86),
            note: pick(0xffd23f, 0xe0a800),
            key: pick(0xe0a458, 0xc07f2c),
            beat: pick(0x5cbca6, 0x3a9a84),
            new: theme.accent_green,
            missing: pick(0xe0a458, 0xb06f1a),
            code: pick(0x26313c, 0xdde7f0),
            layer: pick(0x2b3036, 0xe3e7ea),
        }
    }

    pub fn of(&self, kind: Kind) -> Shade {
        let [fill, edge, text, wave] = match (kind, self.dark) {
            (Kind::Picture, true) => [0x2d2d30, 0xb9b9c0, 0xffffff, 0xb9b9c0],
            (Kind::Overlay, true) => [0x463325, 0xd59a68, 0xffffff, 0xd59a68],
            (Kind::Titles, true) => [0x3d3756, 0xab9cec, 0xddd7f8, 0xab9cec],
            (Kind::Subtitles, true) => [0x343a47, 0x8fa0c2, 0xd5dbe8, 0x8fa0c2],
            (Kind::Voice, true) => [0x25394e, 0x6ba4d8, 0xcfe3f5, 0x6f9fcb],
            (Kind::Music, true) => [0x1f4039, 0x5cbca6, 0xc4ebe1, 0x5aa895],
            (Kind::Effects, true) => [0x3d361f, 0xc8a95a, 0xeee0b6, 0xa88f4e],
            (Kind::Picture, false) => [0xe4e4e7, 0x6b6b73, 0xffffff, 0x6b6b73],
            (Kind::Overlay, false) => [0xf6e6d6, 0xb8763a, 0xffffff, 0xb8763a],
            (Kind::Titles, false) => [0xe9e4fb, 0x7d68cf, 0x43348a, 0x7d68cf],
            (Kind::Subtitles, false) => [0xe3e9f3, 0x6478a0, 0x33435f, 0x6478a0],
            (Kind::Voice, false) => [0xdcebf8, 0x3f7fb5, 0x1f4a6e, 0x5a93c4],
            (Kind::Music, false) => [0xd9f0ea, 0x3a9a84, 0x1c5a4b, 0x4fa792],
            (Kind::Effects, false) => [0xf4ecd2, 0xa38331, 0x5f4b14, 0xb59646],
        }
        .map(rgb);
        Shade { fill, edge, text, wave }
    }

    /// A thin veil over what is there: white on dark ground, black on light.
    pub fn veil(&self, much: f32) -> Rgba {
        // Black on white is seen sooner than white on black.
        with_alpha(self.ink, if self.dark { much } else { much * 1.25 })
    }

    /// Darkness that a fade lays over a clip.
    pub fn fade(&self, sound: bool) -> Rgba {
        let much = if sound { 0.30 } else { 0.42 };
        with_alpha(rgb(0x000000), if self.dark { much } else { much * 0.6 })
    }
}

/// So much of a colour.
pub fn part(colour: Rgba, much: f32) -> Hsla {
    with_alpha(colour, colour.a * much).into()
}
