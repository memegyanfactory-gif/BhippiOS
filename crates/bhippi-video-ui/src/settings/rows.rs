//! The numbers of a clip that can be changed by hand: which there are, how
//! they are written for people, and the command behind each of them.

use bhippi_video::doc::Num;
use bhippi_video::json::number;
use bhippi_video::table::{self, EffectInfo, Knob, Prop, Say};
use bhippi_video::{Clip, Kind, Rate, What as Is};

/// What a clip is, for the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    /// A film, a still or a comp.
    Picture,
    Title,
    Subtitle,
    Sound,
    /// It changes what lies under it.
    Layer,
    /// Drawn by code.
    Code,
}

pub fn sort(kind: Kind, clip: &Clip) -> Sort {
    match &clip.what {
        _ if kind.is_sound() => Sort::Sound,
        Is::Text(_) if kind == Kind::Subtitles => Sort::Subtitle,
        Is::Text(_) => Sort::Title,
        Is::Layer => Sort::Layer,
        Is::Code(_) => Sort::Code,
        _ => Sort::Picture,
    }
}

/// Which number it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum What {
    Prop(Prop),
    /// Of an effect: which one, and which of its numbers.
    Knob(&'static str, &'static str),
    FadeIn,
    FadeOut,
    /// How long a transition is.
    Way,
}

/// How a number is written for people.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum How {
    /// `120%`
    Percent,
    /// From a middle: `+40`, `−12`.
    Signed,
    /// Light, in stops of a camera: `+0.5`.
    Stops,
    Degrees,
    /// `1.25×`
    Times,
    /// Pictures, written as seconds.
    Seconds(Rate),
    /// In decibels.
    Loud,
    /// A hundred times as much: `26`.
    Hundred,
    /// With at most so many digits after the point.
    Plain(usize),
    /// Each whole number is one of these.
    Word(&'static [&'static str]),
}

/// So quiet is nothing.
const SILENT: f64 = 0.001;

/// At most so many digits after the point, none that say nothing.
fn short(v: f64, digits: usize) -> String {
    let text = format!("{v:.digits$}");
    let text = if digits > 0 { text.trim_end_matches('0').trim_end_matches('.') } else { &text };
    if text == "-0" { "0".into() } else { text.into() }
}

impl How {
    pub fn write(self, v: f64) -> String {
        let signed = |text: String| match text.as_str() {
            "0" => text,
            t if t.starts_with('-') => text,
            t => format!("+{t}"),
        };
        let text = match self {
            Self::Percent => format!("{}%", short(v * 100.0, 0)),
            Self::Signed => signed(short(v * 100.0, 0)),
            Self::Stops => signed(short(v, 2)),
            Self::Degrees => format!("{}\u{b0}", short(v, 1)),
            Self::Times => format!("{}\u{d7}", short(v, 2)),
            Self::Seconds(rate) => format!("{:.1} s", rate.seconds(v as i64)),
            Self::Loud if v <= SILENT => "-\u{221e}".into(),
            Self::Loud => match format!("{:.1}", 20.0 * v.log10()) {
                t if t == "-0.0" => "0.0".into(),
                t => t,
            },
            Self::Hundred => short(v * 100.0, 0),
            Self::Plain(digits) => short(v, digits),
            Self::Word(all) => {
                let i = (v.max(0.0) + 0.5) as usize;
                all.get(i).or(all.last()).map(|w| (*w).into()).unwrap_or_default()
            }
        };
        text.replace('-', "\u{2212}")
    }

    /// What somebody typed: with or without the sign behind it.
    pub fn read(self, text: &str) -> Option<f64> {
        let text = text.trim().to_lowercase().replace('\u{2212}', "-").replace(',', ".");
        if let Self::Word(all) = self {
            let is = |w: &&str| !text.is_empty() && w.to_lowercase().starts_with(&text);
            return all.iter().position(is).map(|i| i as f64);
        }
        let (n, unit) = match text.find(|c: char| !(c.is_ascii_digit() || "+-.".contains(c))) {
            Some(at) => (&text[..at], text[at..].trim()),
            None => (&*text, ""),
        };
        if self == Self::Loud && (n == "-" && matches!(unit, "\u{221e}" | "inf")) {
            return Some(0.0);
        }
        let n = n.trim_start_matches('+').parse::<f64>().ok().filter(|n| n.is_finite())?;
        Some(match (self, unit) {
            (Self::Percent, "x" | "\u{d7}") | (Self::Times, "" | "x" | "\u{d7}") => n,
            (Self::Percent | Self::Times, "%") | (Self::Percent, "") => n / 100.0,
            (Self::Signed | Self::Hundred, "" | "%") => n / 100.0,
            (Self::Stops | Self::Plain(_), "") => n,
            (Self::Degrees, "" | "\u{b0}" | "deg") => n,
            (Self::Seconds(_), "f") => n,
            (Self::Seconds(rate), "ms") => rate.frames(n / 1_000.0) as f64,
            (Self::Seconds(rate), "" | "s") => rate.frames(n) as f64,
            (Self::Loud, "" | "db") => 10f64.powf(n / 20.0),
            (Self::Loud, "%") => n / 100.0,
            _ => return None,
        })
    }
}

/// The keyframes of a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keys {
    None,
    /// It has some, but not where the playhead is.
    Some,
    Here,
}

/// One number with its slider.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub what: What,
    pub label: &'static str,
    pub now: f64,
    pub usual: f64,
    /// As far as the slider goes, and as far as one can type.
    pub ends: [f64; 2],
    pub most: [f64; 2],
    /// It is rounded to this.
    pub step: f64,
    /// Twice as much is the same way on the slider everywhere.
    pub grows: bool,
    pub how: How,
    /// None: it takes no keyframes.
    pub keys: Option<Keys>,
}

/// A slider stays at the usual value for so much of its way.
const STICKS: f64 = 0.012;

impl Row {
    fn new(what: What, label: &'static str, now: f64, usual: f64, ends: [f64; 2]) -> Self {
        Self {
            what,
            label,
            now,
            usual,
            ends,
            most: ends,
            step: 0.01,
            grows: false,
            how: How::Percent,
            keys: None,
        }
    }

    fn how(self, how: How, step: f64) -> Self {
        Self { how, step, ..self }
    }

    /// Where on its slider a value is, from 0 to 1.
    pub fn part(&self, v: f64) -> f32 {
        let [from, to] = self.ends;
        let part = if self.grows {
            (v.max(from) / from).ln() / (to / from).ln()
        } else {
            (v - from) / (to - from)
        };
        part.clamp(0.0, 1.0) as f32
    }

    /// The value at this place of its slider.
    pub fn at(&self, part: f32) -> f64 {
        let part = f64::from(part).clamp(0.0, 1.0);
        if (part - f64::from(self.part(self.usual))).abs() < STICKS {
            return self.usual;
        }
        let [from, to] = self.ends;
        self.round(if self.grows {
            from * (to / from).powf(part)
        } else {
            from + (to - from) * part
        })
    }

    /// The same number as somebody would write it.
    pub fn round(&self, v: f64) -> f64 {
        let v = v.clamp(self.most[0], self.most[1]);
        // Through whole numbers, so there is no 0.30000000000000004.
        let many = (1.0 / self.step).round().max(1.0);
        if self.step < 1.0 {
            (v * many).round() / many
        } else {
            (v / self.step).round() * self.step
        }
    }

    /// A little more or less: by so much of its slider, but by one step at
    /// least.
    pub fn next(&self, v: f64, by: f32) -> f64 {
        let ([from, to], by) = (self.ends, f64::from(by));
        let new = if self.grows { v * (to / from).powf(by) } else { v + (to - from) * by };
        let new = self.round(new);
        let least = self.step.copysign(by);
        if (new - v) * by.signum() < self.step * 0.5 { self.round(v + least) } else { new }
    }

    /// The commands that make it this value for these clips. `at`: where the
    /// playhead is, for what has keyframes.
    pub fn command(&self, clips: &str, v: f64, at: i64) -> String {
        // For letters nothing is as their style has it, so none is a little.
        let some = v == 0.0 && self.what == What::Prop(Prop::Spacing);
        let n = number(if some { 0.0001 } else { v });
        match self.what {
            What::Prop(p) if matches!(self.keys, Some(Keys::Some | Keys::Here)) => {
                format!("key_set clip={clips} at={at}f {}={n}", p.name())
            }
            What::Prop(p) => format!("clip_set clip={clips} {}={n}", p.name()),
            What::Knob(effect, knob) => format!("effect_set clip={clips} kind={effect} {knob}={n}"),
            What::FadeIn => format!("clip_set clip={clips} fade_in={n}f"),
            What::FadeOut => format!("clip_set clip={clips} fade_out={n}f"),
            What::Way => format!("transition_set after={clips} length={n}f"),
        }
    }

    /// What its diamond does: a keyframe with the value that is there, or the
    /// one that is there goes.
    pub fn key_command(&self, clips: &str, at: i64) -> Option<String> {
        let What::Prop(p) = self.what else { return None };
        Some(match self.keys? {
            Keys::Here => format!("key_remove clip={clips} what={} at={at}f", p.name()),
            _ => format!("key_set clip={clips} at={at}f {}={}", p.name(), number(self.now)),
        })
    }

    /// Whether the timeline shows it, so it has to follow the hand too.
    pub fn is_on_the_line(&self) -> bool {
        match self.what {
            What::Prop(p) => matches!(p, Prop::Speed | Prop::Volume),
            What::Knob(..) => false,
            What::FadeIn | What::FadeOut | What::Way => true,
        }
    }
}

// ----------------------------------------------------- what a clip has

/// The numbers of one clip at one moment, counted from its start.
pub struct Numbers<'a> {
    pub clip: &'a Clip,
    pub at: i64,
    pub rate: Rate,
}

impl Numbers<'_> {
    fn keys(&self, p: Prop) -> Keys {
        match self.clip.num(p) {
            Some(Num::Keys(all)) if all.iter().any(|k| k.at == self.at) => Keys::Here,
            Some(Num::Keys(_)) => Keys::Some,
            _ => Keys::None,
        }
    }

    fn prop(&self, p: Prop, label: &'static str, ends: [f64; 2]) -> Row {
        let info = p.info();
        let now = self.clip.value(p, self.at as f64);
        Row {
            most: [info.min, info.max],
            keys: Some(self.keys(p)),
            ..Row::new(What::Prop(p), label, now, self.clip.usual(p), ends)
        }
    }

    pub fn motion(&self) -> Vec<Row> {
        vec![
            Row { grows: true, ..self.prop(Prop::Scale, "Size", [0.1, 4.0]) },
            self.prop(Prop::X, "Left, right", [-1.0, 1.0]).how(How::Percent, 0.005),
            self.prop(Prop::Y, "Up, down", [-1.0, 1.0]).how(How::Percent, 0.005),
            self.prop(Prop::Turn, "Turn", [-180.0, 180.0]).how(How::Degrees, 0.5),
            self.opacity(),
        ]
    }

    pub fn opacity(&self) -> Row {
        self.prop(Prop::Opacity, "Opacity", [0.0, 1.0])
    }

    /// Films, sounds and comps can be faster; a still cannot.
    pub fn speed(&self) -> Row {
        let speed = self.prop(Prop::Speed, "Speed", [0.25, 4.0]).how(How::Times, 0.05);
        // One that is slowed down to a standstill has keyframes for it.
        Row { grows: true, most: [0.05, 100.0], ..speed }
    }

    pub fn volume(&self) -> Row {
        self.prop(Prop::Volume, "Volume", [0.0, 1.5]).how(How::Loud, 0.005)
    }

    pub fn side(&self) -> Row {
        self.prop(Prop::Pan, "Left, right", [-1.0, 1.0]).how(How::Signed, 0.01)
    }

    /// How it comes and goes, at most so long, in pictures.
    pub fn fades(&self, most: i64) -> [Row; 2] {
        let long = (self.clip.length * 9 / 10).max(1) as f64;
        let ends = [0.0, long.min(most.max(1) as f64)];
        let row = |what, label, now: i64| Row {
            most: [0.0, long],
            ..Row::new(what, label, now as f64, 0.0, ends).how(How::Seconds(self.rate), 1.0)
        };
        [
            row(What::FadeIn, "Fade in", self.clip.fade_in),
            row(What::FadeOut, "Fade out", self.clip.fade_out),
        ]
    }

    /// How much of its look, when it has one, and the colours.
    pub fn colour(&self) -> Vec<Row> {
        let looks = self.clip.say(Say::Look).is_some_and(|l| l != "none");
        let much = looks.then(|| self.prop(Prop::Amount, "Amount", [0.0, 1.0]));
        let own = [
            self.prop(Prop::Light, "Light", [-2.0, 2.0]).how(How::Stops, 0.05),
            self.prop(Prop::Contrast, "Contrast", [-0.6, 0.6]).how(How::Signed, 0.01),
            self.prop(Prop::Saturation, "Colour", [-1.0, 1.0]).how(How::Signed, 0.01),
            self.prop(Prop::Warmth, "Warmth", [-1.0, 1.0]).how(How::Signed, 0.01),
            self.prop(Prop::Tint, "Tint", [-1.0, 1.0]).how(How::Signed, 0.01),
        ];
        much.into_iter().chain(own).collect()
    }

    pub fn letters(&self) -> Vec<Row> {
        let style = table::letters(self.clip.say(Say::Style).unwrap_or("fade"));
        // Nothing said: as its style has it.
        let or = |mut row: Row, usual: f64| {
            row.usual = usual;
            row.now = if row.now == 0.0 { usual } else { row.now };
            row
        };
        let weight = self.prop(Prop::Weight, "Weight", [100.0, 900.0]).how(How::Plain(0), 50.0);
        let apart = self.prop(Prop::Spacing, "Spacing", [-0.08, 0.8]).how(How::Hundred, 0.01);
        vec![
            Row {
                grows: true,
                ..self.prop(Prop::Size, "Size", [2.0, 40.0]).how(How::Plain(1), 0.1)
            },
            or(weight, style.weight),
            or(apart, style.spacing),
        ]
    }

    /// Where a title stands in the picture.
    pub fn spot(&self) -> [Row; 2] {
        let row = |p, label| self.prop(p, label, [0.0, 1.0]).how(How::Percent, 0.005);
        [
            Row { usual: 0.5, ..row(Prop::X, "Left, right") },
            Row { usual: 0.5, ..row(Prop::Y, "Up, down") },
        ]
    }

    /// The numbers of an effect it has. The first one bears its name.
    pub fn effect(&self, info: &'static EffectInfo) -> Vec<Row> {
        let Some(own) = self.clip.effect(info.id) else { return Vec::new() };
        let row = |k: &'static Knob| {
            let ends = [k.min, k.max];
            let (how, step) = match (info.id, k.name) {
                (_, "hue") => (How::Degrees, 1.0),
                (_, "speed") => (How::Times, 0.05),
                ("bars", _) => (How::Plain(2), 0.01),
                ("posterise", _) => (How::Plain(0), 1.0),
                ("mirror", _) => (How::Word(&["Left", "Right", "Top", "Bottom"]), 1.0),
                ("flip", _) => (How::Word(&["Sides", "Top", "Both"]), 1.0),
                _ => (How::Percent, 0.01),
            };
            let now = own.value(k.name, self.at as f64);
            Row::new(What::Knob(info.id, k.name), knob_label(k.name), now, k.usual, ends)
                .how(how, step)
        };
        let mut rows: Vec<Row> = info.knobs.iter().map(row).collect();
        if let Some(first) = rows.first_mut() {
            first.label = info.name;
        }
        rows
    }
}

/// What people read beside a number of an effect.
fn knob_label(name: &'static str) -> &'static str {
    match name {
        "x" => "Left, right",
        "y" => "Up, down",
        "radius" => "How wide",
        "size" => "Size",
        "speed" => "Speed",
        "soft" => "Soft edge",
        "spill" => "Green light",
        "hue" => "Which colour",
        "amount" => "Amount",
        other => other,
    }
}

/// How long a transition is, in pictures. At most `room`.
pub fn way(length: i64, room: i64, rate: Rate) -> Row {
    let usual = rate.frames(0.6) as f64;
    let ends = [2.0, room.max(3) as f64];
    let row = Row::new(What::Way, "Length", length as f64, usual.min(ends[1]), ends);
    row.how(How::Seconds(rate), 1.0)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bhippi_video::table::EFFECTS;
    use bhippi_video::{Facts, Id, Video, World, run};

    use super::*;

    struct Files;
    impl World for Files {
        fn file(&self, path: &str) -> Result<(String, Facts), String> {
            let sound = path.ends_with(".wav");
            let picture = (!sound).then_some([1920, 1080]);
            Ok((path.into(), Facts { seconds: Some(60.0), picture, sound }))
        }
    }

    fn video(text: &str) -> Arc<Video> {
        let empty = Arc::new(Video::new("try", [1920, 1080], Rate::USUAL));
        run(&empty, &Files, text).unwrap_or_else(|e| panic!("{}", e.message)).video
    }

    fn then(video: &Arc<Video>, text: &str) -> Arc<Video> {
        run(video, &Files, text).unwrap_or_else(|e| panic!("{text}: {}", e.message)).video
    }

    fn clip(v: &Video, id: &str) -> (Kind, Arc<Clip>) {
        let (track, c) = v.main.clips().find(|(_, c)| &*c.id == id).unwrap();
        (track.kind, c.clone())
    }

    fn numbers(clip: &Clip, at: i64) -> Numbers<'_> {
        Numbers { clip, at, rate: Rate::USUAL }
    }

    #[test]
    fn numbers_are_written_as_people_read_them() {
        let w = |how: How, v: f64| how.write(v);
        assert_eq!([w(How::Percent, 1.204), w(How::Percent, -0.05)], ["120%", "\u{2212}5%"]);
        assert_eq!(
            [w(How::Signed, 0.4), w(How::Signed, -0.12), w(How::Signed, 0.0)],
            ["+40", "\u{2212}12", "0"]
        );
        assert_eq!([w(How::Stops, 0.5), w(How::Stops, -1.25)], ["+0.5", "\u{2212}1.25"]);
        assert_eq!(
            [w(How::Degrees, 12.5), w(How::Degrees, -90.0)],
            ["12.5\u{b0}", "\u{2212}90\u{b0}"]
        );
        assert_eq!([w(How::Times, 1.0), w(How::Times, 0.25)], ["1\u{d7}", "0.25\u{d7}"]);
        assert_eq!(w(How::Seconds(Rate::USUAL), 24.0), "0.8 s");
        assert_eq!(
            [w(How::Loud, 1.0), w(How::Loud, 0.5), w(How::Loud, 0.0)],
            ["0.0", "\u{2212}6.0", "\u{2212}\u{221e}"]
        );
        assert_eq!(
            [w(How::Hundred, 0.26), w(How::Plain(1), 13.0), w(How::Plain(0), 650.0)],
            ["26", "13", "650"]
        );
    }

    #[test]
    fn what_is_typed_is_understood() {
        let r = |how: How, t: &str| how.read(t);
        assert_eq!(
            [r(How::Percent, "120"), r(How::Percent, "120 %"), r(How::Percent, "1.2x")],
            [Some(1.2); 3]
        );
        assert_eq!(
            [r(How::Times, "1,5"), r(How::Times, "150%"), r(How::Times, "1.5\u{d7}")],
            [Some(1.5); 3]
        );
        assert_eq!([r(How::Signed, "+40"), r(How::Signed, "\u{2212}12")], [Some(0.4), Some(-0.12)]);
        let s = How::Seconds(Rate::USUAL);
        assert_eq!([r(s, "0.8"), r(s, "0.8 s"), r(s, "24f"), r(s, "800ms")], [Some(24.0); 4]);
        assert_eq!(
            [r(How::Loud, "0"), r(How::Loud, "-\u{221e}"), r(How::Loud, "-inf")],
            [Some(1.0), Some(0.0), Some(0.0)]
        );
        assert!((r(How::Loud, "\u{2212}6 dB").unwrap() - 0.501).abs() < 0.001);
        for bad in ["", "abc", "1.2.3", "5 apples", "-"] {
            assert_eq!(r(How::Percent, bad), None, "{bad}");
        }
        let sides = How::Word(&["Left", "Right", "Top"]);
        assert_eq!(
            (sides.write(1.0), r(sides, "top"), r(sides, "r")),
            ("Right".into(), Some(2.0), Some(1.0))
        );
        assert_eq!((r(sides, ""), r(sides, "up")), (None, None));
    }

    #[test]
    fn a_slider_and_its_number_belong_together() {
        let v = video(
            "clip_add source=lake.mp4 id=lake length=4s\n\
                       effect_add clip=lake kind=spot\neffect_add clip=lake kind=green_screen",
        );
        let (_, c) = clip(&v, "lake");
        let n = numbers(&c, 0);
        let spot = EFFECTS.iter().find(|e| e.id == "spot").unwrap();
        let rows = [
            n.motion(),
            n.colour(),
            n.effect(spot),
            n.fades(60).to_vec(),
            vec![n.speed(), n.volume(), way(18, 40, Rate::USUAL)],
        ]
        .concat();
        for row in &rows {
            assert_eq!(row.at(0.0), row.round(row.ends[0]), "{row:?}");
            assert_eq!(row.at(1.0), row.round(row.ends[1]), "{row:?}");
            assert!((row.part(row.at(0.3)) - 0.3).abs() < 0.03, "{row:?}");
            // It stays at the usual value for a little.
            let usual = row.part(row.usual);
            assert_eq!(row.at(usual + 0.01), row.usual, "{row:?}");
            // What is written can be typed again.
            let v = row.at(0.7);
            let typed = row.round(row.how.read(&row.how.write(v)).unwrap());
            let off = match row.how {
                // A tenth of a second is three pictures.
                How::Seconds(_) => 1.5,
                _ => 0.06 * (row.ends[1] - row.ends[0]).min(2.0),
            };
            assert!((typed - v).abs() <= off, "{row:?}: {typed}");
        }
        // As large as it is, and as fast as it was, lie in good reach.
        assert!((0.55..0.7).contains(&n.motion()[0].part(1.0)));
        assert_eq!(n.speed().part(1.0), 0.5);
        assert_eq!(n.motion()[0].round(0.1 + 0.2), 0.3);
        // With the keys it goes on by a step at least, and never back.
        let (size, speed) = (&n.motion()[0], n.speed());
        assert_eq!((size.next(1.0, 0.005), size.next(1.0, -0.005)), (1.02, 0.98));
        assert_eq!((size.next(0.1, 0.005), speed.next(1.0, 0.005)), (0.11, 1.05));
        assert_eq!((speed.next(1.0, -0.005), speed.next(0.05, -0.05)), (0.95, 0.05));
    }

    #[test]
    fn every_number_can_be_set_by_its_command() {
        let v = video(
            "clip_add source=lake.mp4 id=lake length=4s look=ember\n\
                       clip_add source=water.wav id=water length=4s\n\
                       title_add text=\"Hello\" id=name at=0 length=4s style=track\n\
                       layer_add light=0 id=layer at=0 length=2s",
        );
        let v =
            EFFECTS.iter().fold(v, |v, e| then(&v, &format!("effect_add clip=lake kind={}", e.id)));
        let mut seen = 0;
        for id in ["lake", "water", "name", "layer"] {
            let all = |v: &Video| -> Vec<Row> {
                let (kind, c) = clip(v, id);
                let n = numbers(&c, 30);
                let mut rows = match sort(kind, &c) {
                    Sort::Picture => [n.motion(), n.colour(), vec![n.speed(), n.volume()]].concat(),
                    Sort::Sound => vec![n.volume(), n.side(), n.speed()],
                    Sort::Title => [n.letters(), n.spot().to_vec(), vec![n.opacity()]].concat(),
                    Sort::Layer => [n.colour(), vec![n.opacity()]].concat(),
                    other => panic!("{other:?}"),
                };
                rows.extend(n.fades(60));
                rows.extend(EFFECTS.iter().flat_map(|e| n.effect(e)));
                rows
            };
            for row in all(&v) {
                // Sounds and layers have no effects here, pictures have all.
                let new = row.at(0.8);
                let after = then(&v, &row.command(id, new, 30));
                let now = all(&after).into_iter().find(|r| r.what == row.what).unwrap();
                assert!((now.now - new).abs() < 1e-9, "{id} {row:?}: {}", now.now);
                seen += 1;
                if row.keys.is_none() {
                    continue;
                }
                // A keyframe comes, is moved by the slider, and goes.
                let one = then(&v, &row.key_command(id, 30).unwrap());
                let there = all(&one).into_iter().find(|r| r.what == row.what).unwrap();
                assert_eq!((there.keys, there.now), (Some(Keys::Here), row.now), "{id} {row:?}");
                let moved = then(&one, &there.command(id, new, 30));
                let now = all(&moved).into_iter().find(|r| r.what == row.what).unwrap();
                assert_eq!(now.keys, Some(Keys::Here), "{id} {row:?}");
                assert!((now.now - new).abs() < 1e-9, "{id} {row:?}: {}", now.now);
                let gone = then(&moved, &now.key_command(id, 30).unwrap());
                let now = all(&gone).into_iter().find(|r| r.what == row.what).unwrap();
                assert_eq!(now.keys, Some(Keys::None), "{id} {row:?}");
            }
        }
        assert_eq!(seen, 60);
    }

    #[test]
    fn a_title_starts_with_what_its_style_has() {
        let v = video("title_add text=\"Hello\" id=name at=0 length=4s style=track");
        let (_, c) = clip(&v, "name");
        let rows = numbers(&c, 0).letters();
        assert_eq!((rows[1].now, rows[2].now), (300.0, 0.26));
        // No room at all is something else than what the style has.
        let tight = then(&v, &rows[2].command("name", rows[2].at(0.09), 0));
        let row = numbers(&clip(&tight, "name").1, 0).letters()[2].clone();
        assert_eq!((rows[2].at(0.09), row.how.write(row.now)), (0.0, "0".into()));
        let bold = then(&v, "clip_set clip=name weight=800");
        assert_eq!(numbers(&clip(&bold, "name").1, 0).letters()[1].now, 800.0);
    }

    #[test]
    fn a_transition_gets_longer() {
        let v = video("clip_add [a.mp4, b.mp4] length=4s\ntransition_add at=4s kind=push");
        let main = v.main.track(bhippi_video::TrackId::PICTURE).unwrap();
        let first: Id = main.clips[0].id.clone();
        let row = way(main.transitions[0].length, 60, v.rate);
        assert_eq!((row.now, row.how.write(row.now)), (18.0, "0.6 s".into()));
        let after = then(&v, &row.command(&first, 30.0, 0));
        assert_eq!(
            after.main.track(bhippi_video::TrackId::PICTURE).unwrap().transitions[0].length,
            30
        );
    }
}
