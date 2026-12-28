//! Many takes on one sheet: the same seconds and the same scales for all, and
//! their numbers side by side, so that the one that fits is found by eye and
//! by number.

use bhippi_draw::Pic;
use bhippi_draw::pic::{Blend, Colour};
use serde_json::{Value, json};

use super::graphs::{Span, paint};
use super::{Own, Want, named, said};
use crate::canvas::{self, GROUND, MUTED, TEXT, bar, text};
use crate::chart::{self, AQUA, Axis, BLUE, CRITICAL, Plot};
use crate::files::{png, store};
use crate::hear::{db, lufs, note_name, note_of};
use crate::planes::shared;
use crate::shades::Sharp;
use crate::short;
use crate::voice::{self, Hill, Pitch};
use crate::{Answer, Args, Place, Problem};

/// Most takes on one sheet.
pub const MOST: usize = 24;
const WIDE: i32 = 1200;
/// Space at the left, for the numbers of the scale.
const LEFT: i32 = 34;
const GAP: i32 = 14;
/// The two lines above a take, the count of its syllables, the seconds under
/// it.
const HEAD: i32 = 34;
const COUNT: i32 = 14;
const UNDER: i32 = 20;
const SMALL: f32 = 12.0;
const HAIR: Colour = [255, 255, 255, 40];
/// How far under its loudest a take is shown, and the loudness of the strip.
const DEEP: f32 = 60.0;
const LOUD: [f64; 2] = [-50.0, 0.0];

struct Take {
    own: Own,
    name: String,
    line: Pitch,
    hills: Vec<Hill>,
}

impl Take {
    fn read(place: &Place, name: &str, from: f64, to: Option<f64>) -> Result<Self, Problem> {
        let own = Own::read(place, name, from, to, Want { voice: true, music: None })?;
        let line = voice::pitch(&own.low, own.low_rate, 60.0, 900.0);
        let hills = voice::hills(&voice::levels(&own.low, own.low_rate), &line);
        Ok(Self { name: own.name.clone(), own, line, hills })
    }

    /// How loud each hundredth of a second is, in dBFS.
    fn levels(&self) -> Vec<f64> {
        let mean = |f: &[[f32; 4]]| f.iter().map(|v| f64::from(v[2])).sum::<f64>() / f.len() as f64;
        self.own.heard.fine.chunks(10).map(|f| db(mean(f)).max(-120.0)).collect()
    }

    /// From where the first of its syllables begins to where the last one
    /// ends, in hundredths of a second.
    fn voice(&self, level: &[f64]) -> Option<[usize; 2]> {
        // A syllable has ended where it is hardly heard, or where something
        // else begins: a breath, the next word of a cut line.
        const QUIET: f64 = 25.0;
        const RISES: f64 = 4.0;
        let edge = |h: &Hill, back: bool| {
            let top = ((h.at * 100.0) as usize).min(level.len().checked_sub(1)?);
            let own = level[top];
            let (mut low, mut at) = (own, top);
            let way: Vec<usize> =
                if back { (0..top).rev().collect() } else { (top + 1..level.len()).collect() };
            for i in way {
                if level[i] > low + RISES {
                    break;
                }
                if level[i] < low {
                    (low, at) = (level[i], i);
                }
                if level[i] < own - QUIET {
                    break;
                }
            }
            Some(at)
        };
        Some([edge(self.hills.first()?, true)?, edge(self.hills.last()?, false)? + 1])
    }

    /// Whether most of its hills are sung or spoken.
    fn spoken(&self) -> bool {
        self.hills.iter().filter(|h| h.voiced).count() * 2 > self.hills.len()
    }

    /// `cut`: it was asked for only up to a moment.
    fn facts(&self, cut: bool) -> Value {
        let h = &self.own.heard;
        let at = |t: f64| short(h.from + t, 2);
        let mut v = json!({ "name": self.name, "seconds": short(h.seconds, 2) });
        let Some(whole) = h.loudness() else {
            v["note"] = "silent".into();
            return v;
        };
        let level = self.levels();
        if let Some([a, b]) = self.voice(&level) {
            let at = |i: usize| at(i as f64 / 100.0);
            v["from_to"] = json!([at(a), at(b)]);
            // The loudest three hundredths: a click is as long.
            let loudest = |part: &[f64]| {
                let power = |w: &[f64]| w.iter().map(|l| 10f64.powf(l / 10.0)).sum::<f64>() / 3.0;
                part.windows(3).map(power).reduce(f64::max).map(db)
            };
            for (name, part) in [("before", &level[..a]), ("after", &level[b.min(level.len())..])] {
                if let Some(l) = loudest(part) {
                    v[name] = json!({ "seconds": short(part.len() as f64 / 100.0, 2), "loudest_dbfs": short(l, 0) });
                }
            }
        }
        let many = if self.spoken() { "syllables" } else { "strokes" };
        v[many] = self.hills.len().into();
        v["at"] = self.hills.iter().take(24).map(|h| at(h.at)).collect::<Vec<_>>().into();
        let mut apart: Vec<f64> = self.hills.windows(2).map(|w| w[1].at - w[0].at).collect();
        apart.sort_by(f64::total_cmp);
        if let [first, .., last] = apart[..] {
            let usual = apart[apart.len() / 2];
            v["apart_s"] =
                json!({ "usual": short(usual, 2), "from": short(first, 2), "to": short(last, 2) });
        }
        if let Some(([middle, low, high], _)) = self.line.said() {
            v["pitch"] = json!({
                "usual_hz": short(middle, 0),
                "note": note_name(middle),
                "from_hz": short(low, 0),
                "to_hz": short(high, 0),
                "range_half_tones": short(note_of(high) - note_of(low), 1),
                "moves_half_tones_a_second": short(self.moves(), 0),
            });
        }
        v["loudness_lufs"] = short(whole, 1);
        v["peak_dbfs"] = short(20.0 * h.peak.max(1e-7).log10(), 1);
        let mut quiet = level.clone();
        quiet.sort_by(f64::total_cmp);
        v["quietest_dbfs"] = short(quiet[quiet.len() / 20], 0);
        v["faults"] = said::faults(h, h.from > 0.0, cut);
        v
    }

    /// How much the pitch goes up and down, in half tones a second.
    fn moves(&self) -> f64 {
        let l = &self.line;
        // Over three hundredths of a second: no trembling from step to step.
        let step = 3;
        let (mut sum, mut n) = (0.0, 0);
        for w in l.hz.windows(step + 1).filter(|w| w.iter().all(|v| *v > 0.0)) {
            sum += (note_of(w[step]) - note_of(w[0])).abs();
            n += 1;
        }
        sum / (f64::from(n.max(1)) * step as f64 * l.hop)
    }

    /// The same in one line, for the picture.
    fn words(&self) -> String {
        let h = &self.own.heard;
        let Some(whole) = h.loudness() else { return "silent".into() };
        let n = self.hills.len();
        let what = match (self.spoken(), n) {
            (true, 1) => "syllable",
            (true, _) => "syllables",
            (false, 1) => "stroke",
            _ => "strokes",
        };
        let long = self.voice(&self.levels()).map_or(0.0, |v| (v[1] - v[0]) as f64 / 100.0);
        let pitch = self.line.said().map_or(String::new(), |s| format!("  {:.0} Hz", s.0[0]));
        format!("{n} {what} in {long:.2} s{pitch}  {whole:.0} LUFS")
    }
}

/// Which names the takes have: their own, or where two are alike the paths.
fn names(all: &mut [Take], given: &[String]) {
    let own: Vec<String> = all.iter().map(|t| t.own.name.clone()).collect();
    let stem = |n: &str| n.rsplit_once('.').map_or(n, |n| n.0).to_string();
    for (i, t) in all.iter_mut().enumerate() {
        let alike =
            |of: &dyn Fn(&str) -> String| own.iter().filter(|o| of(o) == of(&own[i])).count() > 1;
        t.name = if alike(&|n| n.to_string()) {
            given[i].clone()
        } else if alike(&stem) {
            own[i].clone()
        } else {
            stem(&own[i])
        };
    }
}

/// How the sheet is parted.
struct Sheet {
    columns: usize,
    /// Of one take: how wide, how tall the graph above and the strip below.
    wide: i32,
    upper: i32,
    strip: i32,
    time: [f64; 2],
}

impl Sheet {
    fn new(n: usize, time: [f64; 2], strip_only: bool) -> Self {
        let columns = match n {
            ..=3 => 1,
            4..=8 => 2,
            9..=18 => 3,
            _ => 4,
        };
        let rows = n.div_ceil(columns) as i32;
        let wide = (WIDE - LEFT) / columns as i32 - GAP;
        let tall = (1440 / rows).min(if columns == 1 { 300 } else { 230 }) - HEAD - COUNT - UNDER;
        let strip = if strip_only { tall } else { (tall / 4).clamp(30, 60) };
        Self { columns, wide, upper: tall - strip, strip, time }
    }

    fn row(&self) -> i32 {
        HEAD + self.upper + COUNT + self.strip + UNDER
    }

    /// Where the graph of take `i` stands.
    fn at(&self, i: usize) -> [i32; 2] {
        let c = (i % self.columns) as i32;
        let r = (i / self.columns) as i32;
        [LEFT + c * (self.wide + GAP), 6 + r * self.row() + HEAD]
    }

    /// The part across that a take fills, and the seconds of it.
    fn own(&self, seconds: f64) -> (i32, [f64; 2]) {
        let long = self.time[1] - self.time[0];
        let w = ((seconds / long * f64::from(self.wide)).ceil() as i32).clamp(1, self.wide);
        (w, [self.time[0], self.time[0] + long * f64::from(w) / f64::from(self.wide)])
    }
}

pub fn sheet(
    a: &Args,
    place: &Place,
    given: &[String],
    from: f64,
    to: Option<f64>,
) -> Result<Answer, Problem> {
    for other in ["with", "voice", "spans", "notes", "bpm", "beats", "row", "channels", "fps"] {
        if a.has(other) {
            return Err(a.wrong(
                other,
                "It is for one sound, not for a sheet of takes.",
                "Leave it out, or give one sound as `file`.",
            ));
        }
    }
    let view = a.text("view").unwrap_or("all");
    if matches!(view, "made_of" | "music") {
        return Err(a.wrong(
            "view",
            format!("{view} is shown of one sound."),
            "For takes use all, frequencies, wave, loudness or pitch; or give one sound.",
        ));
    }
    if given.len() > MOST {
        return Err(Problem::new(
            "bad_value",
            format!("{} sounds are too many for one sheet.", given.len()),
            format!("Give up to {MOST}: a list, or a pattern such as takes/line1-*.wav."),
        ));
    }
    let marks = named(a, "marks")?;
    if a.texts("marks").iter().any(|m| m.trim() == "cuts") {
        return Err(a.wrong("marks", "`cuts` needs one film.", "Write the moments."));
    }
    let mut all = shared(given.len(), |i| Take::read(place, &given[i], from, to))
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    names(&mut all, given);

    let long = all.iter().map(|t| t.own.heard.seconds).fold(0.05, f64::max);
    let s = Sheet::new(all.len(), [from, from + long], view == "loudness");
    let rows = all.len().div_ceil(s.columns) as i32;
    let mut p = canvas::blank(WIDE as usize, (6 + rows * s.row()) as usize, GROUND);
    let hz = shown(a, view, &all)?;
    let up = if a.text("scale") == Some("ratio") { Axis::Octaves } else { Axis::Hertz };
    let sharp = match a.text("sharp") {
        Some("time") => Sharp::Time,
        Some("tones") => Sharp::Tones,
        _ => Sharp::Both,
    };
    let floor = a.number("floor").map(|f| f.clamp(-140.0, -10.0) as f32);
    let mut drawn = Vec::new();
    if matches!(view, "all" | "frequencies" | "pitch") {
        for t in &mut all {
            drawn.push(t.own.shades([s.wide, s.upper], long, hz, up, sharp)?.both());
        }
    }
    let most = drawn.iter().flatten().copied().fold(-130.0, f32::max);
    for (i, t) in all.iter().enumerate() {
        let [x, y] = s.at(i);
        head(&mut p, &s, [x, y], t);
        let (w, time) = s.own(t.own.heard.seconds);
        let plot = |y: i32, tall: i32, w: i32, time: [f64; 2], v: [f64; 2], kind: Axis| Plot {
            at: [x, y, w, tall],
            x: time,
            y: v,
            kind: [Axis::Even, kind],
        };
        if let Some(v) = drawn.get(i) {
            let top = v.iter().copied().fold(-130.0, f32::max);
            let levels = floor.map_or([top - DEEP, top], |f| [f, most.max(f + 10.0)]);
            paint(&mut p, &plot(y, s.upper, w, time, hz, up), v, levels);
            let whole = plot(y, s.upper, s.wide, s.time, hz, up);
            if view == "pitch" {
                pitch(&mut p, &whole, t);
            }
            if i % s.columns == 0 {
                numbers(&mut p, &whole);
            }
        } else if s.upper > 0 {
            wave(&mut p, &plot(y, s.upper, w, time, [-1.0, 1.0], Axis::Even), t);
        }
        let low = y + s.upper + COUNT;
        count(&mut p, &s, [x, y + s.upper], t);
        let strip = plot(low, s.strip, s.wide, s.time, LOUD, Axis::Even);
        loud(&mut p, &strip, t);
        if i % s.columns == 0 {
            numbers(&mut p, &strip);
        }
        let whole = plot(y, s.upper + COUNT + s.strip, s.wide, s.time, LOUD, Axis::Even);
        seconds(&mut p, &whole, &marks);
    }
    if !drawn.is_empty() {
        p = legend(&p, floor, most);
    }

    let mut out = Answer::default();
    out.fact("takes", all.iter().map(|t| t.facts(to.is_some())).collect::<Vec<_>>());
    out.fact(
        "how",
        "syllables: hills of loudness with a pitch, such as the ha's of a laugh (strokes: without one); in quick speech a few run together. from_to: from the first to the end of the last. before, after: what is left outside them, loud where there is a breath, a click or another word.",
    );
    if let Some(save) = a.text("save") {
        let path = place.write(save, &[".png"], a.flag("replace"))?;
        store(&path, &png(&p)?)?;
        out.fact("saved", place.named(&path));
    }
    let what = match view {
        "wave" => "their waves",
        "loudness" => "how loud the ear hears them",
        "pitch" => "their pitch on their frequencies",
        _ => "their frequencies over time",
    };
    out.show(
        format!(
            "{} takes on one scale of seconds: {what}; the count of their syllables; below, how loud the ear hears them, from {} to {} LUFS.",
            all.len(),
            LOUD[0],
            LOUD[1]
        ),
        p,
    );
    Ok(out)
}

/// Which frequencies are shown.
fn shown(a: &Args, view: &str, all: &[Take]) -> Result<[f64; 2], Problem> {
    let half = all.iter().map(|t| t.own.heard.rate / 2.0).fold(f64::MAX, f64::min);
    let least = if a.text("scale") == Some("ratio") { 50.0 } else { 0.0 };
    match a.numbers("hz")[..] {
        [] if view == "pitch" => {
            let top =
                all.iter().filter_map(|t| t.line.said()).map(|s| s.0[2]).fold(150.0, f64::max);
            Ok([least, (top * 4.0).clamp(600.0, 3000.0).min(half)])
        }
        // What tells one voice from another lies below five thousand.
        [] if all.iter().all(Take::spoken) => Ok([least, 5000f64.min(half)]),
        [] => Ok([least, all.iter().map(|t| t.own.highest()).fold(0.0, f64::max).min(half)]),
        [lo, hi] if lo >= 0.0 && hi > lo + 1.0 && lo < half => Ok([lo.max(least), hi.min(half)]),
        _ => Err(a.wrong(
            "hz",
            "It takes two frequencies.",
            "Write [lowest, highest], such as [0, 8000].",
        )),
    }
}

fn head(p: &mut Pic, s: &Sheet, [x, y]: [i32; 2], t: &Take) {
    let wide = s.wide as f32;
    let at = |line: i32| [x as f32, (y - HEAD + line) as f32];
    text(p, at(13), 13.5, &canvas::fitting(&t.name, wide, 13.5), TEXT);
    text(p, at(28), SMALL, &canvas::fitting(&t.words(), wide, SMALL), MUTED);
}

/// The numbers of a scale left of it, small.
fn numbers(p: &mut Pic, plot: &Plot) {
    let [l, t, _, h] = plot.at;
    let mut free = t + h + 13;
    for (v, words) in plot.heights() {
        let y = plot.put(plot.x[0], v)[1].round() as i32;
        if y + 12 > free {
            continue;
        }
        free = y;
        bar(p, l - 4, y.min(t + h - 1), 4, 1, MUTED);
        let wide = bhippi_draw::shape::text_width(&words, SMALL - 1.0);
        text(p, [l as f32 - 6.0 - wide, y as f32 + 4.0], SMALL - 1.0, &words, MUTED);
    }
}

/// Quiet lines at even seconds through both graphs, their numbers under them,
/// and the marked moments.
fn seconds(p: &mut Pic, plot: &Plot, marks: &[Span]) {
    let [_, t, w, h] = plot.at;
    let long = plot.x[1] - plot.x[0];
    let step = canvas::even_step(long * 44.0 / f64::from(w) * 100.0) / 100.0;
    let first = (plot.x[0] / step - 1e-6).ceil() as i64;
    for k in first..=((plot.x[1] / step + 1e-6).floor() as i64) {
        let v = k as f64 * step;
        let x = plot.put(v, 0.0)[0].round() as i32;
        bar(p, x, t, 1, h, HAIR);
        let words = chart::said(v);
        let wide = bhippi_draw::shape::text_width(&words, SMALL - 1.0);
        let at = (x as f32 - wide / 2.0).min(p.w as f32 - wide - 1.0);
        text(p, [at, (t + h) as f32 + 13.0], SMALL - 1.0, &words, MUTED);
    }
    for m in marks.iter().filter(|m| (plot.x[0]..=plot.x[1]).contains(&m.from)) {
        plot.moment(p, m.from, &m.name, CRITICAL);
    }
}

/// Its syllables, counted where they are loudest.
fn count(p: &mut Pic, s: &Sheet, [x, y]: [i32; 2], t: &Take) {
    let from = t.own.heard.from;
    let mut free = f32::MIN;
    for (k, h) in t.hills.iter().enumerate() {
        let share = (from + h.at - s.time[0]) / (s.time[1] - s.time[0]);
        let mid = x as f32 + (share * f64::from(s.wide)) as f32;
        bar(p, mid.round() as i32, y, 1, 3, AQUA);
        let words = format!("{}", k + 1);
        let wide = bhippi_draw::shape::text_width(&words, SMALL - 1.5);
        let at = mid - wide / 2.0;
        if at > free {
            text(p, [at, y as f32 + 12.0], SMALL - 1.5, &words, TEXT);
            free = at + wide + 2.0;
        }
    }
}

/// How loud the ear hears it, one bar for each pixel.
fn loud(p: &mut Pic, plot: &Plot, t: &Take) {
    let [l, top, w, h] = plot.at;
    let each = (plot.x[1] - plot.x[0]) / f64::from(w);
    let close = &t.own.heard.close;
    bar(p, l, top + h - 1, w, 1, HAIR);
    for x in 0..w {
        let at = |x: i32| (f64::from(x) * each * 100.0) as usize;
        let own = close.get(at(x)..at(x + 1).max(at(x) + 1).min(close.len())).unwrap_or(&[]);
        if own.is_empty() {
            break;
        }
        let power = own.iter().map(|v| f64::from(*v)).sum::<f64>() / own.len() as f64;
        let y = plot.put(plot.x[0], lufs(power).clamp(LOUD[0], LOUD[1]))[1].round() as i32;
        bar(p, l + x, y, 1, top + h - y, BLUE);
    }
}

fn wave(p: &mut Pic, plot: &Plot, t: &Take) {
    let [l, _, w, _] = plot.at;
    let each = (plot.x[1] - plot.x[0]) * 1000.0 / f64::from(w);
    let fine = &t.own.heard.fine;
    for x in 0..w {
        let at = |x: i32| (f64::from(x) * each) as usize;
        let own = fine.get(at(x)..at(x + 1).max(at(x) + 1).min(fine.len())).unwrap_or(&[]);
        let (lo, hi) = own.iter().fold((0f32, 0f32), |(l, h), f| (l.min(f[0]), h.max(f[1])));
        let y = |v: f32| plot.put(plot.x[0], f64::from(v))[1].round() as i32;
        bar(p, l + x, y(hi), 1, (y(lo) - y(hi)).max(1), BLUE);
    }
}

/// The pitch as a line on the frequencies.
fn pitch(p: &mut Pic, plot: &Plot, t: &Take) {
    let from = t.own.heard.from;
    let l = &t.line;
    let mut run: Vec<[f64; 2]> = Vec::new();
    for (i, hz) in l.hz.iter().chain([&0.0]).enumerate() {
        if *hz > 0.0 {
            run.push([from + i as f64 * l.hop, *hz]);
        } else if !run.is_empty() {
            plot.line(p, &run, 2.0, AQUA);
            run.clear();
        }
    }
}

/// What the colours mean, once for all.
fn legend(p: &Pic, floor: Option<f32>, most: f32) -> Pic {
    let at = |share: f64| match floor {
        Some(f) => format!("{} dBFS", (f64::from(f) + share * f64::from(most - f)).round()),
        None if share < 1.0 => format!("{} dB", (share - 1.0) * f64::from(DEEP)),
        None => "its loudest".into(),
    };
    let marks = [0.0, 0.5, 1.0].map(|s| (s, at(s)));
    let mut out = canvas::blank(p.w, p.h, GROUND);
    out.lay(p, [0, 0], 1.0, Blend::Normal);
    chart::scaled(&out, ["quiet", "loud"], &marks)
}
