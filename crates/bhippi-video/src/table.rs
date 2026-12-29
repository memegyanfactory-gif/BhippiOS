//! Every setting, effect, look, title style and transition by name. The
//! file, the commands, the settings panel and the docs all read these lists,
//! so a word means the same everywhere and nothing is written down twice.

/// What a clip is, for the question "may this be set on it?".
pub mod on {
    pub const PICTURE: u8 = 1;
    pub const TEXT: u8 = 2;
    pub const SOUND: u8 = 4;
    pub const LAYER: u8 = 8;
    pub const SUBTITLE: u8 = 16;
}
use on::{LAYER, PICTURE, SOUND, SUBTITLE, TEXT};

/// A number of a clip that can be set, and that can move over time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Prop {
    X,
    Y,
    Scale,
    Turn,
    Opacity,
    Speed,
    Volume,
    Pan,
    Size,
    Weight,
    Spacing,
    Light,
    Contrast,
    Saturation,
    Warmth,
    Tint,
    Amount,
    CropLeft,
    CropRight,
    CropTop,
    CropBottom,
    FocusX,
    FocusY,
}

#[derive(Debug, Clone, Copy)]
pub struct PropInfo {
    pub prop: Prop,
    pub name: &'static str,
    /// What users read beside it.
    pub label: &'static str,
    pub about: &'static str,
    pub min: f64,
    pub max: f64,
    pub usual: f64,
    pub on: u8,
}

const fn prop(
    prop: Prop,
    name: &'static str,
    label: &'static str,
    (min, max, usual): (f64, f64, f64),
    on: u8,
    about: &'static str,
) -> PropInfo {
    PropInfo { prop, name, label, about, min, max, usual, on }
}

const SEEN: u8 = PICTURE | TEXT;

/// In the order they are written in the file and shown in the settings.
pub const PROPS: &[PropInfo] = &[
    prop(
        Prop::X,
        "x",
        "Left, right",
        (-4.0, 4.0, 0.0),
        SEEN,
        "Pictures: how far right of the middle, in widths of the video (0). Titles: where their middle is, 0 left to 1 right (0.5)",
    ),
    prop(
        Prop::Y,
        "y",
        "Up, down",
        (-4.0, 4.0, 0.0),
        SEEN,
        "Pictures: how far below the middle, in heights of the video (0). Titles: 0 top to 1 bottom (0.45)",
    ),
    prop(
        Prop::Scale,
        "scale",
        "Size",
        (0.001, 40.0, 1.0),
        PICTURE,
        "1 fills the video, 0.5 is half as large",
    ),
    prop(Prop::Turn, "turn", "Turn", (-7200.0, 7200.0, 0.0), SEEN, "Degrees to the right"),
    prop(
        Prop::Opacity,
        "opacity",
        "Opacity",
        (0.0, 1.0, 1.0),
        SEEN | LAYER | SUBTITLE,
        "0 cannot be seen, 1 is solid",
    ),
    prop(
        Prop::Speed,
        "speed",
        "Speed",
        (0.0, 100.0, 1.0),
        PICTURE | SOUND,
        "2 is twice as fast, 0.5 is slow motion, 0 stands still",
    ),
    prop(
        Prop::Volume,
        "volume",
        "Volume",
        (0.0, 4.0, 1.0),
        PICTURE | SOUND,
        "1 is as recorded, 0 is silent",
    ),
    prop(Prop::Pan, "pan", "Left and right", (-1.0, 1.0, 0.0), PICTURE | SOUND, "-1 left, 1 right"),
    prop(
        Prop::Size,
        "size",
        "Letter size",
        (0.2, 100.0, 8.0),
        TEXT,
        "Height of the letters, in percent of the video's height",
    ),
    prop(
        Prop::Weight,
        "weight",
        "Weight",
        (0.0, 900.0, 0.0),
        TEXT,
        "100 thin to 900 black, 0 as its style has it",
    ),
    prop(
        Prop::Spacing,
        "spacing",
        "Spacing",
        (-0.3, 3.0, 0.0),
        TEXT,
        "Room between letters, in letter heights",
    ),
    prop(
        Prop::Light,
        "light",
        "Light",
        (-4.0, 4.0, 0.0),
        PICTURE | LAYER,
        "Brighter or darker, in stops of a camera",
    ),
    prop(
        Prop::Contrast,
        "contrast",
        "Contrast",
        (-1.0, 1.0, 0.0),
        PICTURE | LAYER,
        "-1 flat, 1 hard",
    ),
    prop(
        Prop::Saturation,
        "saturation",
        "Colour",
        (-1.0, 1.0, 0.0),
        PICTURE | LAYER,
        "-1 is black and white",
    ),
    prop(
        Prop::Warmth,
        "warmth",
        "Warmth",
        (-1.0, 1.0, 0.0),
        PICTURE | LAYER,
        "Below 0 colder, above 0 warmer",
    ),
    prop(
        Prop::Tint,
        "tint",
        "Tint",
        (-1.0, 1.0, 0.0),
        PICTURE | LAYER,
        "Below 0 greener, above 0 pinker",
    ),
    prop(Prop::Amount, "amount", "Look", (0.0, 1.0, 0.8), PICTURE | LAYER, "How much of its look"),
    prop(
        Prop::CropLeft,
        "crop_left",
        "Cut left",
        (0.0, 1.0, 0.0),
        PICTURE,
        "Part of the picture cut off on the left",
    ),
    prop(
        Prop::CropRight,
        "crop_right",
        "Cut right",
        (0.0, 1.0, 0.0),
        PICTURE,
        "Part cut off on the right",
    ),
    prop(Prop::CropTop, "crop_top", "Cut top", (0.0, 1.0, 0.0), PICTURE, "Part cut off at the top"),
    prop(
        Prop::CropBottom,
        "crop_bottom",
        "Cut bottom",
        (0.0, 1.0, 0.0),
        PICTURE,
        "Part cut off at the bottom",
    ),
    prop(
        Prop::FocusX,
        "focus_x",
        "Focus across",
        (0.0, 1.0, 0.5),
        PICTURE,
        "The point that stays in view when the shape does not fit, 0 left to 1 right",
    ),
    prop(
        Prop::FocusY,
        "focus_y",
        "Focus down",
        (0.0, 1.0, 0.5),
        PICTURE,
        "The same, 0 top to 1 bottom",
    ),
];

impl Prop {
    pub fn info(self) -> &'static PropInfo {
        PROPS.iter().find(|p| p.prop == self).unwrap_or(&PROPS[0])
    }
    pub fn name(self) -> &'static str {
        self.info().name
    }
    pub fn read(name: &str) -> Option<Prop> {
        PROPS.iter().find(|p| p.name.eq_ignore_ascii_case(name)).map(|p| p.prop)
    }
}

/// A word or colour of a clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Say {
    Name,
    Sub,
    Style,
    Colour,
    Accent,
    Font,
    Align,
    Look,
    Blend,
    Fit,
}

#[derive(Debug, Clone, Copy)]
pub struct SayInfo {
    pub say: Say,
    pub name: &'static str,
    pub on: u8,
    /// What it may be; empty: anything.
    pub one_of: &'static [Named],
    pub about: &'static str,
}

/// Something that has an id for the file and a name for people.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Named {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
}
const fn named(id: &'static str, name: &'static str, about: &'static str) -> Named {
    Named { id, name, about }
}

const ANY: u8 = PICTURE | TEXT | SOUND | LAYER | SUBTITLE;

pub const SAYS: &[SayInfo] = &[
    SayInfo {
        say: Say::Name,
        name: "name",
        on: ANY,
        one_of: &[],
        about: "What it is called on the timeline",
    },
    SayInfo { say: Say::Sub, name: "sub", on: TEXT, one_of: &[], about: "A second, smaller line" },
    SayInfo {
        say: Say::Style,
        name: "style",
        on: TEXT,
        one_of: TITLES,
        about: "How it moves in and looks",
    },
    SayInfo {
        say: Say::Colour,
        name: "colour",
        on: TEXT | SUBTITLE,
        one_of: &[],
        about: "Such as #ffffff",
    },
    SayInfo {
        say: Say::Accent,
        name: "accent",
        on: TEXT,
        one_of: &[],
        about: "The colour of its line or plate",
    },
    SayInfo {
        say: Say::Font,
        name: "font",
        on: TEXT,
        one_of: &[],
        about: "A font of this PC or of font_find",
    },
    SayInfo {
        say: Say::Align,
        name: "align",
        on: TEXT,
        one_of: ALIGNS,
        about: "Which side its lines keep to",
    },
    SayInfo {
        say: Say::Look,
        name: "look",
        on: PICTURE | LAYER,
        one_of: LOOKS,
        about: "A look for the colours",
    },
    SayInfo {
        say: Say::Blend,
        name: "blend",
        on: SEEN | LAYER,
        one_of: BLENDS,
        about: "How it mixes with what is under it",
    },
    SayInfo {
        say: Say::Fit,
        name: "fit",
        on: PICTURE,
        one_of: FITS,
        about: "When its shape is another one than the video's",
    },
];

impl Say {
    pub fn info(self) -> &'static SayInfo {
        SAYS.iter().find(|p| p.say == self).unwrap_or(&SAYS[0])
    }
    pub fn name(self) -> &'static str {
        self.info().name
    }
    pub fn read(name: &str) -> Option<Say> {
        let name = if name.eq_ignore_ascii_case("color") { "colour" } else { name };
        SAYS.iter().find(|p| p.name.eq_ignore_ascii_case(name)).map(|p| p.say)
    }
}

/// How a title comes in and looks.
pub const TITLES: &[Named] = &[
    named("fade", "Fade", "Appears and goes softly"),
    named("rise", "Rise", "Letter by letter from below"),
    named("track", "Track in", "Wide letters that come together, for film titles"),
    named("type", "Typewriter", "One letter after another, with a cursor"),
    named("lower", "Lower third", "A name with a coloured line, kept left"),
    named("pop", "Pop", "Bouncy, for phones"),
    named("still", "Still", "Simply there"),
];

/// How a style of titles writes when nothing else is said.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Letters {
    /// 100 thin to 900 black.
    pub weight: f64,
    /// Room between letters, in letter heights.
    pub spacing: f64,
    /// All letters are equally wide.
    pub mono: bool,
}

pub fn letters(style: &str) -> Letters {
    let (weight, spacing, mono) = match style {
        "rise" => (700.0, 0.03, false),
        "track" => (300.0, 0.26, false),
        "type" => (600.0, 0.0, true),
        "lower" => (700.0, 0.0, false),
        "pop" => (800.0, -0.01, false),
        "still" => (600.0, 0.0, false),
        _ => (400.0, 0.01, false),
    };
    Letters { weight, spacing, mono }
}

pub const SUBTITLES: &[Named] = &[
    named("clean", "Clean", "White with a soft shadow"),
    named("plate", "Plate", "On a dark plate"),
    named("word", "Word by word", "The spoken word lights up"),
    named("big", "Big, for phones", "A few large words at a time"),
];

pub const ALIGNS: &[Named] =
    &[named("center", "Centre", ""), named("left", "Left", ""), named("right", "Right", "")];

pub const LOOKS: &[Named] = &[
    named("none", "None", "As filmed"),
    named("ember", "Ember", "Warm light, deep shadows"),
    named("moonlit", "Moonlit", "Cold blue night"),
    named("faded", "Faded", "Soft, washed out film"),
    named("mono", "Mono", "Black and white"),
    named("teal", "Teal and dusk", "Teal shadows, orange skin"),
    named("clear", "Clear day", "Fresh and bright"),
];

pub const BLENDS: &[Named] = &[
    named("normal", "Normal", "Lies on top"),
    named("add", "Add", "Light on light: fire, sparks, flares"),
    named("screen", "Screen", "Brightens softly"),
    named("multiply", "Multiply", "Darkens: shadows, paper"),
    named("overlay", "Overlay", "More contrast"),
];

pub const FITS: &[Named] = &[
    named("fill", "Fill", "Fills the video, what is too much is cut off"),
    named("whole", "Whole", "All of it is seen, with room beside it"),
];

pub const TRANSITIONS: &[Named] = &[
    named("dissolve", "Dissolve", "One picture melts into the next"),
    named("dip", "Dip to black", "Dark for a moment"),
    named("push", "Push", "The next picture pushes the last one out"),
    named("slide", "Slide", "The next picture slides over"),
    named("wipe", "Wipe", "A soft edge moves across"),
    named("zoom", "Zoom", "Through the picture"),
    named("iris", "Iris", "A circle opens"),
    named("glitch", "Glitch", "Broken signal"),
    named("burn", "Film burn", "Burns through the film"),
    named("whip", "Whip", "A very fast pan"),
];

/// How a number goes from one keyframe to the next.
pub const EASES: &[Named] = &[
    named("smooth", "Smooth", "Slow, fast, slow"),
    named("steady", "Steady", "The same speed all the way"),
    named("in", "In", "Starts slowly"),
    named("out", "Out", "Ends slowly"),
    named("strong", "Strong", "Hardly moves, then all at once, then hardly"),
    named("snap", "Snap", "There almost at once, settles gently"),
    named("spring", "Spring", "Goes a little too far and comes back"),
    named("hold", "Hold", "Stays, then jumps"),
];

/// A number of an effect.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Knob {
    pub name: &'static str,
    pub min: f64,
    pub max: f64,
    pub usual: f64,
    pub about: &'static str,
}
const fn knob(name: &'static str, (min, max, usual): (f64, f64, f64), about: &'static str) -> Knob {
    Knob { name, min, max, usual, about }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EffectInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    /// The first one is what `clip_set glow=0.4` sets.
    pub knobs: &'static [Knob],
}

pub const EFFECTS: &[EffectInfo] = &[
    EffectInfo {
        id: "glow",
        name: "Glow",
        about: "Bright places shine",
        knobs: &[knob("amount", (0.0, 1.0, 0.4), "How strong")],
    },
    EffectInfo {
        id: "blur",
        name: "Blur",
        about: "Out of focus",
        knobs: &[knob("amount", (0.0, 1.0, 0.3), "How soft")],
    },
    EffectInfo {
        id: "sharpen",
        name: "Sharpen",
        about: "Clearer edges",
        knobs: &[knob("amount", (0.0, 1.0, 0.3), "How strong")],
    },
    EffectInfo {
        id: "grain",
        name: "Film grain",
        about: "The noise of film",
        knobs: &[knob("amount", (0.0, 1.0, 0.3), "How strong")],
    },
    EffectInfo {
        id: "vignette",
        name: "Vignette",
        about: "Darker corners",
        knobs: &[knob("amount", (0.0, 1.0, 0.4), "How dark")],
    },
    EffectInfo {
        id: "split",
        name: "Colour split",
        about: "Red and blue come apart",
        knobs: &[knob("amount", (0.0, 1.0, 0.4), "How far")],
    },
    EffectInfo {
        id: "pixelate",
        name: "Pixelate",
        about: "Large squares",
        knobs: &[knob("amount", (0.0, 1.0, 0.4), "How large")],
    },
    EffectInfo {
        id: "leak",
        name: "Light leak",
        about: "Warm light at the edge, as in an old camera",
        knobs: &[knob("amount", (0.0, 1.0, 0.5), "How strong")],
    },
    EffectInfo {
        id: "shake",
        name: "Camera shake",
        about: "As if held in the hand",
        knobs: &[knob("amount", (0.0, 1.0, 0.35), "How strong")],
    },
    EffectInfo {
        id: "spot",
        name: "Light spot",
        about: "Makes one place brighter or darker",
        knobs: &[
            knob("amount", (-1.0, 1.0, 0.5), "Brighter above 0, darker below"),
            knob("x", (0.0, 1.0, 0.5), "Where, 0 left to 1 right"),
            knob("y", (0.0, 1.0, 0.5), "Where, 0 top to 1 bottom"),
            knob("radius", (0.02, 2.0, 0.3), "How large, in heights of the picture"),
        ],
    },
    EffectInfo {
        id: "mirror",
        name: "Mirror",
        about: "One half is the other half's mirror",
        knobs: &[knob("side", (0.0, 3.0, 0.0), "0 left, 1 right, 2 top, 3 bottom is kept")],
    },
    EffectInfo {
        id: "flip",
        name: "Flip",
        about: "Left and right, or up and down, change places",
        knobs: &[knob("way", (0.0, 2.0, 0.0), "0 left and right, 1 up and down, 2 both")],
    },
    EffectInfo {
        id: "bars",
        name: "Film bars",
        about: "Black bars for a wider picture",
        knobs: &[knob("ratio", (1.0, 4.0, 2.39), "Width by height that stays")],
    },
    EffectInfo {
        id: "posterise",
        name: "Posterise",
        about: "Only a few steps of light",
        knobs: &[knob("steps", (2.0, 32.0, 5.0), "How many")],
    },
    EffectInfo {
        id: "wave",
        name: "Wave",
        about: "The picture swims",
        knobs: &[
            knob("amount", (0.0, 1.0, 0.3), "How far"),
            knob("size", (0.02, 1.0, 0.2), "From one wave to the next, in heights"),
            knob("speed", (0.0, 10.0, 1.0), "Waves a second"),
        ],
    },
    EffectInfo {
        id: "green_screen",
        name: "Green screen",
        about: "Takes one colour away",
        knobs: &[
            knob("amount", (0.0, 1.0, 0.4), "How much of it goes"),
            knob("soft", (0.0, 1.0, 0.2), "How soft the edge is"),
            knob("spill", (0.0, 1.0, 0.6), "Takes its shine off what stays"),
            knob("hue", (0.0, 360.0, 120.0), "The colour as an angle: 120 green, 240 blue"),
        ],
    },
];

pub fn effect(id: &str) -> Option<&'static EffectInfo> {
    EFFECTS.iter().find(|e| e.id.eq_ignore_ascii_case(id))
}

/// The one with this id or name.
pub fn by_name(list: &'static [Named], word: &str) -> Option<&'static Named> {
    list.iter().find(|n| n.id.eq_ignore_ascii_case(word) || n.name.eq_ignore_ascii_case(word))
}

/// Shapes people ask for by name.
pub const SHAPES: &[(&str, [u32; 2])] = &[
    ("wide", [1920, 1080]),
    ("16:9", [1920, 1080]),
    ("phone", [1080, 1920]),
    ("9:16", [1080, 1920]),
    ("square", [1080, 1080]),
    ("1:1", [1080, 1080]),
    ("feed", [1080, 1350]),
    ("4:5", [1080, 1350]),
    ("4:3", [1440, 1080]),
    ("cinema", [2560, 1080]),
    ("21:9", [2560, 1080]),
    ("4k", [3840, 2160]),
];

/// `9:16`, `19:6`, `2.39:1`, `phone`, `1080x1350`. A ratio nobody has a size
/// for keeps the short side at 1080.
pub fn shape(text: &str) -> Option<[u32; 2]> {
    let t = text.trim().to_ascii_lowercase();
    if let Some((_, s)) = SHAPES.iter().find(|(n, _)| *n == t) {
        return Some(*s);
    }
    let even = |v: f64| ((v / 2.0).round() * 2.0).clamp(16.0, 8192.0) as u32;
    if let Some((a, b)) = t.split_once(':') {
        let (a, b): (f64, f64) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
        let r = a / b;
        if !r.is_finite() || !(0.1..=10.0).contains(&r) {
            return None;
        }
        return Some(if r >= 1.0 { [even(1080.0 * r), 1080] } else { [1080, even(1080.0 / r)] });
    }
    let (a, b) = t.split_once(['x', '×', '*'])?;
    let (a, b): (u32, u32) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
    ((16..=8192).contains(&a) && (16..=8192).contains(&b)).then_some([a, b])
}

/// Colours people say by name.
const COLOURS: &[(&str, &str)] = &[
    ("white", "#ffffff"),
    ("black", "#000000"),
    ("grey", "#8a8a8a"),
    ("gray", "#8a8a8a"),
    ("red", "#e5484d"),
    ("orange", "#f2994a"),
    ("gold", "#e8b84a"),
    ("yellow", "#f5d90a"),
    ("green", "#46a758"),
    ("teal", "#12a594"),
    ("blue", "#3e8bff"),
    ("purple", "#8e4ec6"),
    ("pink", "#e93d82"),
];

/// `#fff`, `#ffcc00`, `ffcc00` or `gold`, always written the same way.
pub fn colour(text: &str) -> Option<String> {
    let t = text.trim().to_ascii_lowercase();
    if let Some((_, c)) = COLOURS.iter().find(|(n, _)| *n == t) {
        return Some((*c).to_string());
    }
    let h = t.strip_prefix('#').unwrap_or(&t);
    if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match h.len() {
        3 => Some(h.chars().fold(String::from("#"), |mut s, c| {
            s.push(c);
            s.push(c);
            s
        })),
        6 | 8 => Some(format!("#{h}")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_is_there_once() {
        let mut all: Vec<&str> = PROPS.iter().map(|p| p.name).collect();
        all.extend(SAYS.iter().map(|s| s.name));
        all.extend(EFFECTS.iter().map(|e| e.id));
        let n = all.len();
        all.sort_unstable();
        all.dedup();
        // `clip_set` takes all of them, so no word may mean two things.
        assert_eq!(all.len(), n);
        for p in PROPS {
            assert_eq!(p.prop.info().name, p.name);
            assert!(p.min < p.max, "{}", p.name);
        }
        for s in SAYS {
            assert_eq!(s.say.info().name, s.name);
        }
        for e in EFFECTS {
            assert!(!e.knobs.is_empty(), "{}", e.id);
            for k in e.knobs {
                assert!((k.min..=k.max).contains(&k.usual), "{} {}", e.id, k.name);
            }
        }
    }

    #[test]
    fn colours_by_name_and_number() {
        assert_eq!(colour("White").as_deref(), Some("#ffffff"));
        assert_eq!(colour("#Fa0").as_deref(), Some("#ffaa00"));
        assert_eq!(colour("12345678").as_deref(), Some("#12345678"));
        assert_eq!((colour("#12"), colour("sky"), colour("")), (None, None, None));
    }

    #[test]
    fn shapes_by_name_ratio_and_size() {
        assert_eq!(shape("9:16"), Some([1080, 1920]));
        assert_eq!(shape("Phone"), Some([1080, 1920]));
        assert_eq!(shape("19:6"), Some([3420, 1080]));
        assert_eq!(shape("2.39:1"), Some([2582, 1080]));
        assert_eq!(shape("1080x1350"), Some([1080, 1350]));
        for bad in ["", "9:0", "0:9", "90000x2", "wide:tall", "15x15"] {
            assert_eq!(shape(bad), None, "{bad}");
        }
    }
}
