//! The graphs of `sound_look`: all on one time axis, each with its title and
//! its numbers, levels with their scale of colours beside them.

use bhippi_draw::pic::{Blend, Colour};
use bhippi_draw::{Pic, shape};
use serde_json::{Value, json};

use super::{CLEAR, Own, said};
use crate::canvas::{self, CYAN, GROUND, MUTED, TEXT, bar, text};
use crate::chart::{ABOVE, AQUA, Axis, BLUE, CRITICAL, ORANGE, Plot, UNDER, WARNING, heat};
use crate::hear::{db, lufs, note_hz, note_name, note_of, note_word};
use crate::music::Piece;
use crate::shades::Shades;
use crate::short;
use crate::voice::Pitch;

const WIDE: i32 = 1200;
const LEFT: i32 = 56;
const RIGHT: i32 = 62;
/// Pixels from the first to the last moment.
pub const ACROSS: i32 = WIDE - LEFT - RIGHT;
const SMALL: f32 = 12.0;
/// A line's height under a row.
const LINE: i32 = 15;
const DIM: Colour = [0x1d, 0x4a, 0x80, 255];
const QUIET: Colour = [255, 255, 255, 46];

/// A moment (from = to) or a stretch with its name.
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub from: f64,
    pub to: f64,
    pub name: String,
    /// How far a voice stands above the rest here.
    pub db: Option<f64>,
}

pub struct Board {
    /// The first and the last moment, in seconds of the file.
    pub time: [f64; 2],
    pub marks: Vec<Span>,
    pub spans: Vec<Span>,
    pub pics: Vec<Pic>,
}

/// Names in lines: each stands on the first line with room for it.
struct Names {
    top: f32,
    ends: Vec<f32>,
}

impl Names {
    fn new(top: i32, lines: usize) -> Self {
        Self { top: top as f32, ends: vec![0.0; lines] }
    }

    fn put(&mut self, p: &mut Pic, x: f32, words: &str) {
        let wide = shape::text_width(words, SMALL);
        let x = x.min(p.w as f32 - wide - 4.0).max(2.0);
        let Some(line) = self.ends.iter().position(|e| *e <= x) else { return };
        self.ends[line] = x + wide + 10.0;
        text(p, [x, self.top + (line as i32 * LINE) as f32 + 11.0], SMALL, words, TEXT);
    }
}

/// How long a row is when a sound is shown in at most so many.
pub fn rows_of(seconds: f64, most: usize) -> f64 {
    if seconds <= 40.0 {
        return seconds;
    }
    let good = [20.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1200.0];
    good.into_iter().find(|g| seconds / g <= most as f64).unwrap_or(seconds / most as f64)
}

/// The same for music, whose chords need more room.
pub fn staves_of(seconds: f64, most: usize) -> f64 {
    if seconds <= 24.0 {
        return seconds;
    }
    let good = [15.0, 20.0, 30.0, 45.0, 60.0, 90.0, 120.0, 180.0, 300.0];
    good.into_iter()
        .find(|g| seconds / g <= most.max(1) as f64)
        .unwrap_or(seconds / most.max(1) as f64)
}

/// The columns of levels, brightest at `top`.
pub fn paint(p: &mut Pic, plot: &Plot, v: &[f32], [floor, top]: [f32; 2]) {
    let [l, t, w, h] = plot.at.map(|v| v as usize);
    let shades: Vec<Colour> = (0..=255).map(|i| heat(i as f32 / 255.0)).collect();
    for (x, column) in v.chunks_exact(h).take(w).enumerate() {
        for (r, level) in column.iter().enumerate() {
            let i = ((level - floor) / (top - floor) * 255.0).clamp(0.0, 255.0) as usize;
            p.px[(t + h - 1 - r) * p.w + l + x] = shades[i];
        }
    }
}

/// The scale of colours beside a plot.
fn legend(p: &mut Pic, plot: &Plot, [floor, top]: [f32; 2]) {
    let [l, t, w, h] = plot.at;
    let x = l + w + 14;
    for y in 0..h {
        bar(p, x, t + y, 12, 1, heat(1.0 - y as f32 / (h - 1).max(1) as f32));
    }
    let own = Plot {
        at: [x, t, 12, h],
        x: [0.0, 1.0],
        y: [f64::from(floor), f64::from(top)],
        kind: [Axis::Even; 2],
    };
    for (v, words) in own.heights() {
        let y = own.put(0.0, v)[1].round();
        bar(p, x + 12, y as i32, 3, 1, MUTED);
        text(p, [(x + 18) as f32, y + 4.0], SMALL - 1.0, &words, MUTED);
    }
    text(p, [(x - 4) as f32, t as f32 - 9.0], SMALL, "dBFS", MUTED);
}

impl Board {
    fn long(&self) -> f64 {
        self.time[1] - self.time[0]
    }

    fn plot(&self, tall: i32, y: [f64; 2], up: Axis) -> Plot {
        Plot { at: [LEFT, ABOVE, ACROSS, tall], x: self.time, y, kind: [Axis::Even, up] }
    }

    fn blank(tall: i32) -> Pic {
        canvas::blank(WIDE as usize, (ABOVE + tall + UNDER) as usize, GROUND)
    }

    /// All graphs, one under the other.
    pub fn whole(&self) -> Pic {
        let gap = 4;
        let mut out = canvas::blank(
            WIDE as usize,
            self.pics.iter().map(|p| p.h + gap).sum::<usize>() + 4,
            GROUND,
        );
        let mut y = 0;
        for p in &self.pics {
            out.lay(p, [0, y as i32], 1.0, Blend::Normal);
            y += p.h + gap;
        }
        out
    }

    /// A line at each marked moment.
    fn moments(&self, p: &mut Pic, plot: &Plot, named: bool) {
        for m in self.marks.iter().filter(|m| (plot.x[0]..=plot.x[1]).contains(&m.from)) {
            plot.moment(p, m.from, if named { &m.name } else { "" }, CRITICAL);
        }
    }

    /// The wave; a short one sample by sample, with one wave of it measured.
    pub fn wave(&mut self, o: &Own, tall: i32, measured: bool) -> Option<Value> {
        let most = (o.heard.peak * 1.05).clamp(0.001, 1.05);
        let plot = self.plot(tall, [-most, most], Axis::Even);
        let mut p = Self::blank(tall);
        let [l, _, w, _] = plot.at;
        plot.across(&mut p, false);
        plot.up(&mut p, &plot.heights(), true);
        let each = if o.raw.is_empty() { 1000.0 } else { o.heard.rate };
        let per = self.long() * each / f64::from(w);
        let mut title = format!("Wave of {} (1 is the loudest a file can hold)", o.name);
        let (from, start) = (self.time[0], o.heard.from);
        if !o.raw.is_empty() && per < 3.0 {
            let two = o.raw.iter().any(|f| (f[0] - f[1]).abs() > 1e-4);
            for (k, c) in [(1, ORANGE), (0, BLUE)].into_iter().filter(|(k, _)| two || *k == 0) {
                let line: Vec<[f64; 2]> = o
                    .raw
                    .iter()
                    .enumerate()
                    .map(|(i, f)| [start + i as f64 / each, f64::from(f[k])])
                    .collect();
                plot.line(&mut p, &line, 1.6, c);
                if per < 0.12 {
                    line.iter().for_each(|q| canvas::dot(&mut p, plot.put(q[0], q[1]), 2.4, c));
                }
            }
            title += if two { ": left blue, right orange" } else { "" };
        } else {
            for x in 0..w {
                let at = |x: i32| {
                    ((from - start + f64::from(x) / f64::from(w) * self.long()) * each).max(0.0)
                        as usize
                };
                let (a, b) = (at(x), at(x + 1));
                let reach = |lo: f32, hi: f32, (l, h): (f32, f32)| (lo.min(l), hi.max(h));
                let none = (f32::MAX, f32::MIN);
                let (lo, hi) = if o.raw.is_empty() {
                    o.heard
                        .fine
                        .get(a..b.max(a + 1))
                        .unwrap_or(&[])
                        .iter()
                        .fold(none, |s, f| reach(f[0], f[1], s))
                } else {
                    let of = |s, f: &[f32; 2]| reach(f[0].min(f[1]), f[0].max(f[1]), s);
                    o.raw.get(a..b.max(a + 1)).unwrap_or(&[]).iter().fold(none, of)
                };
                if lo <= hi {
                    let (top, low) =
                        (plot.put(0.0, f64::from(hi))[1], plot.put(0.0, f64::from(lo))[1]);
                    bar(
                        &mut p,
                        l + x,
                        top.round() as i32,
                        1,
                        ((low - top).round() as i32).max(1),
                        BLUE,
                    );
                }
            }
        }
        plot.title(&mut p, &title);
        self.moments(&mut p, &plot, measured);
        let one = if measured && self.long() <= 0.1 { one_wave(&mut p, &plot, o) } else { None };
        self.pics.push(p);
        one
    }

    /// The frequencies of each sound, and of each side when asked, on the
    /// same scale of colours.
    pub fn frequencies(
        &mut self,
        all: &[Own],
        drawn: &[Shades],
        sides: &[Option<usize>],
        hz: [f64; 2],
        up: Axis,
        floor: Option<f32>,
    ) {
        let one =
            |s: &Shades, side: &Option<usize>| side.map_or_else(|| s.both(), |k| s.v[k].clone());
        let shown: Vec<(usize, Option<usize>, Vec<f32>)> = drawn
            .iter()
            .enumerate()
            .flat_map(|(i, s)| sides.iter().map(move |k| (i, *k, one(s, k))))
            .collect();
        let highest = shown.iter().flat_map(|s| &s.2).copied().fold(-130.0, f32::max);
        let top = ((highest / 10.0).ceil() * 10.0).min(0.0);
        let levels = [floor.unwrap_or(top - 90.0).min(top - 10.0), top];
        for (n, (i, side, v)) in shown.iter().enumerate() {
            let plot = self.plot(drawn[*i].h as i32, hz, up);
            let mut p = Self::blank(plot.at[3]);
            paint(&mut p, &plot, v, levels);
            let side = match side {
                Some(0) => ", left",
                Some(_) => ", right",
                None => "",
            };
            let title = format!("Frequencies of {}{side}, in Hz over seconds", all[*i].name);
            self.scaled(&mut p, &plot, &title, levels);
            self.moments(&mut p, &plot, n == 0 && self.pics.is_empty());
            self.pics.push(p);
        }
    }

    /// Title, numbers on both sides and the scale of colours.
    fn scaled(&self, p: &mut Pic, plot: &Plot, title: &str, levels: [f32; 2]) {
        plot.title(p, title);
        plot.across(p, false);
        let numbers = plot.heights();
        plot.up(p, &numbers, false);
        for (v, _) in &numbers {
            bar(p, LEFT + ACROSS, plot.put(plot.x[0], *v)[1].round() as i32, 4, 1, MUTED);
        }
        legend(p, plot, levels);
    }

    /// How loud it is, in rows of so many seconds; under each row the names of
    /// moments and the marked stretches.
    pub fn loudness(&mut self, all: &[Own], row: f64) {
        let [from, to] = self.time;
        let many = ((to - from) / row - 1e-6).ceil().max(1.0) as usize;
        let tall = match many * all.len() {
            1 => 130,
            2 | 3 => 110,
            4..=6 => 84,
            _ => 62,
        };
        let names = if self.marks.is_empty() { 0 } else { 2 * LINE };
        let spans = if self.spans.is_empty() { 0 } else { 8 + 2 * LINE };
        for (i, (n, o)) in (0..many).flat_map(|i| all.iter().enumerate().map(move |o| (i, o))) {
            let part = [from + i as f64 * row, from + (i + 1) as f64 * row];
            let above = if i == 0 { ABOVE } else { 8 };
            let plot = Plot {
                at: [LEFT, above, ACROSS, tall],
                x: part,
                y: [-60.0, 0.0],
                kind: Default::default(),
            };
            let mut p = canvas::blank(
                WIDE as usize,
                (above + tall + UNDER + names + spans) as usize,
                GROUND,
            );
            if i == 0 {
                plot.title(&mut p, &format!("How loud the ear hears {}, in LUFS", o.name));
            }
            let marks = [-60.0, -40.0, -20.0, 0.0].map(|v| (v, format!("{v}")));
            plot.up(&mut p, &marks, false);
            plot.across(&mut p, false);
            // Bars of a twentieth of a second, or as wide as three pixels.
            let each = (row / f64::from(ACROSS / 3)).max(if row < 6.0 { 0.01 } else { 0.05 });
            let start = o.heard.from;
            for k in 0..(row / each).ceil() as usize {
                let (a, b) =
                    (part[0] + k as f64 * each, (part[0] + (k + 1) as f64 * each).min(part[1]));
                let at = |t: f64| ((t - start) * 100.0).round().max(0.0) as usize;
                let own = o
                    .heard
                    .close
                    .get(at(a)..at(b).max(at(a) + 1).min(o.heard.close.len()))
                    .unwrap_or(&[]);
                if own.is_empty() {
                    continue;
                }
                let power = own.iter().map(|v| f64::from(*v)).sum::<f64>() / own.len() as f64;
                let (x, end) =
                    (plot.put(a, 0.0)[0].round() as i32, plot.put(b, 0.0)[0].round() as i32);
                let y = plot.put(a, lufs(power).clamp(-60.0, 0.0))[1].round() as i32;
                bar(&mut p, x, y, (end - x).max(1), above + tall - y, BLUE);
            }
            for v in [-40.0, -20.0] {
                bar(&mut p, LEFT, plot.put(0.0, v)[1].round() as i32, ACROSS, 1, QUIET);
            }
            self.moments(&mut p, &plot, false);
            let low = above + tall + UNDER;
            let mut lines = Names::new(low, 2);
            for m in self.marks.iter().filter(|m| (part[0]..part[1]).contains(&m.from)) {
                let x = plot.put(m.from, 0.0)[0];
                bar(&mut p, x.round() as i32, above + tall, 1, UNDER + 4, CRITICAL);
                lines.put(&mut p, x + 3.0, &m.name);
            }
            let mut lines = Names::new(low + names + 8, 2);
            for s in self.spans.iter().filter(|s| n == 0 && s.from < part[1] && s.to > part[0]) {
                let (a, b) =
                    (plot.put(s.from.max(part[0]), 0.0)[0], plot.put(s.to.min(part[1]), 0.0)[0]);
                let c = if s.db.is_some_and(|d| d < CLEAR) { WARNING } else { AQUA };
                bar(&mut p, a.round() as i32, low + names, ((b - a).round() as i32).max(2), 5, c);
                let level = s.db.map(|d| format!("{d:+.0} dB"));
                let words: Vec<String> = [Some(s.name.clone()), level]
                    .into_iter()
                    .flatten()
                    .filter(|w| !w.is_empty())
                    .collect();
                lines.put(&mut p, a, &words.join(" "));
            }
            self.pics.push(p);
        }
    }

    /// How loud each frequency is, and the names of the strongest tones.
    pub fn tones(&mut self, o: &Own, hz: [f64; 2], tall: i32) {
        let h = &o.heard;
        // A full tone has the power 0.5.
        let level = |p: f64| db(2.0 * p);
        let most = h.spectrum.iter().skip(1).copied().fold(0.0, f64::max);
        let top = ((level(most) / 10.0).ceil() * 10.0 + 10.0).clamp(-90.0, 10.0);
        let floor = top - 100.0;
        let plot = Plot {
            at: [LEFT, ABOVE, ACROSS, tall],
            x: hz,
            y: [floor, top],
            kind: [Axis::Octaves, Axis::Even],
        };
        let mut p = Self::blank(tall);
        plot.frame(
            &mut p,
            &format!("How loud each frequency of {} is, in dBFS over Hz", o.name),
            false,
        );
        let last = h.spectrum.len() - 1;
        let at = |x: i32| {
            (hz[0] * (hz[1] / hz[0]).powf(f64::from(x) / f64::from(ACROSS)) / h.each)
                .min(last as f64)
        };
        let mut line = Vec::new();
        for x in 0..ACROSS {
            let (a, b) = (at(x), at(x + 1));
            let power = if b - a >= 1.0 {
                h.spectrum[a as usize..=b as usize].iter().copied().fold(0.0, f64::max)
            } else {
                let i = (a as usize).min(last - 1);
                h.spectrum[i] * (1.0 - a.fract()) + h.spectrum[i + 1] * a.fract()
            };
            let v = level(power).clamp(floor, top);
            let y = plot.put(hz[0], v)[1];
            bar(&mut p, LEFT + x, y.round() as i32, 1, ABOVE + tall - y.round() as i32, DIM);
            line.push([(LEFT + x) as f32 + 0.5, y]);
        }
        canvas::line(&mut p, &line, false, 1.4, BLUE);
        let mut taken: Vec<[f32; 2]> = Vec::new();
        for t in h.tones(14).iter().filter(|t| (hz[0]..hz[1]).contains(&t.hz)) {
            let words = format!("{} {}", crate::chart::said(t.hz), note_name(t.hz));
            let [x, y] = plot.put(t.hz, level(t.power).clamp(floor, top));
            let wide = shape::text_width(&words, 12.5) + 14.0;
            if taken.iter().any(|q| (q[0] - x).abs() < wide && (q[1] - y).abs() < 22.0) {
                continue;
            }
            taken.push([x, y]);
            canvas::label(&mut p, [x - wide / 2.0, y - 13.0], &words, TEXT);
        }
        self.pics.push(p);
    }

    /// The pitch of a voice: on its frequencies, and as notes.
    pub fn pitch(&mut self, o: &Own, s: &Shades, hz: [f64; 2], l: &Pitch, tall: i32) {
        let v = s.both();
        let top = ((v.iter().copied().fold(-130.0, f32::max) / 10.0).ceil() * 10.0).min(0.0);
        let plot = self.plot(s.h as i32, hz, Axis::Hertz);
        let mut p = Self::blank(plot.at[3]);
        paint(&mut p, &plot, &v, [top - 80.0, top]);
        self.scaled(
            &mut p,
            &plot,
            &format!("Pitch of {} on its frequencies, in Hz over seconds", o.name),
            [top - 80.0, top],
        );
        let start = o.heard.from;
        // Stretches in which there is a pitch.
        let mut parts: Vec<Vec<[f64; 2]>> = vec![Vec::new()];
        for (i, hz) in l.hz.iter().enumerate() {
            match hz {
                h if *h > 0.0 => {
                    parts.last_mut().unwrap().push([start + (i as f64 + 0.5) * l.hop, *h])
                }
                _ if !parts.last().unwrap().is_empty() => parts.push(Vec::new()),
                _ => {}
            }
        }
        parts.retain(|p| p.len() > 1);
        for q in &parts {
            plot.line(&mut p, q, 4.0, [0, 0, 0, 170]);
            plot.line(&mut p, q, 1.8, CYAN);
        }
        self.moments(&mut p, &plot, true);
        self.pics.push(p);
        let heard = || parts.iter().flatten().map(|q| q[1]);
        let (lo, hi) = heard().fold((f64::MAX, 0.0f64), |s, h| (s.0.min(h), s.1.max(h)));
        if hi <= 0.0 {
            return;
        }
        // At least an octave, so that a steady voice looks steady.
        let middle = (lo * hi).sqrt();
        let y = [(lo / 1.09).min(middle / 1.42), (hi * 1.09).max(middle * 1.42)];
        let plot = self.plot(tall, y, Axis::Octaves);
        let mut p = Self::blank(tall);
        plot.title(&mut p, "The same as notes");
        plot.across(&mut p, false);
        let each = f64::from(tall) / (12.0 * (y[1] / y[0]).log2());
        plot.up(
            &mut p,
            &note_marks(note_of(y[0]).ceil() as i32, note_of(y[1]).floor() as i32, each, note_hz),
            true,
        );
        for q in &parts {
            plot.line(&mut p, q, 2.0, BLUE);
        }
        self.moments(&mut p, &plot, false);
        self.pics.push(p);
    }

    /// Which notes sound when, with the tune and the bass drawn on them;
    /// above them the parts and the chords, below them the numbers of the
    /// bars. In rows of so many seconds.
    pub fn music(&mut self, o: &Own, m: &Piece, row: f64) {
        const CHORDS: i32 = 17;
        let start = o.heard.from;
        let [from, to] = self.time;
        let many = ((to - from) / row - 1e-6).ceil().max(1.0) as usize;
        // From the lowest bass note to a little over the tune.
        let ends = |v: &[crate::music::Note]| {
            v.iter().map(|n| n.note).fold((200, 0), |s, n| (s.0.min(n), s.1.max(n)))
        };
        let ((a, b), (c, d)) = (ends(&m.bass), ends(&m.tune));
        let lo = (a.min(c) - 2).clamp(28, 60);
        let hi = (b.max(d) + 5).clamp(lo + 23, 96);
        let each = ([420, 250, 180, 150][many.min(4) - 1] / (hi - lo + 1)).max(3);
        let tall = each * (hi - lo + 1);
        // How strongly each note sounds under each pixel across.
        let wide = row / f64::from(ACROSS);
        let shown = m.sounding(from - start, row * many as f64, ACROSS as usize * many, lo..hi + 1);
        let mut order: Vec<f32> = shown.iter().flatten().copied().filter(|v| *v > 0.0).collect();
        let k = (order.len() * 995 / 1000).min(order.len().saturating_sub(1));
        let top = if order.is_empty() {
            1.0
        } else {
            order.select_nth_unstable_by(k, f32::total_cmp).1.max(1e-9)
        };
        let shades: Vec<Colour> = (0..=255).map(|i| heat(i as f32 / 255.0)).collect();
        let bars = said::bars(m);
        let of = |i: usize| [from + i as f64 * row, from + (i + 1) as f64 * row];
        // The chords' names in a row, and which of them have room in a size.
        let names = |i: usize| -> Vec<(f32, String)> {
            let [a, b] = of(i);
            let own = m.chords.iter().filter(|c| {
                !c.name.is_empty()
                    && c.sure >= said::CLEARLY
                    && start + c.from < b
                    && start + c.to > a
            });
            own.map(|c| {
                (LEFT as f32 + ((start + c.from - a).max(0.0) / wide) as f32, m.spelled(&c.name))
            })
            .collect()
        };
        let fits = |names: &[(f32, String)], size: f32| -> Vec<bool> {
            let mut end = 0.0;
            let one = |(x, w): &(f32, String)| {
                let to = x + shape::text_width(w, size);
                let fits = *x >= end && to < (LEFT + ACROSS + 40) as f32;
                end = if fits { to + 4.0 } else { end };
                fits
            };
            names.iter().map(one).collect()
        };
        // The largest letters in which nearly all of them have it, in all rows.
        let good = |size: &f32| {
            let all: Vec<bool> = (0..many).flat_map(|i| fits(&names(i), *size)).collect();
            all.iter().filter(|f| !**f).count() * 20 <= all.len()
        };
        let size = [SMALL, 11.0, 10.0].into_iter().find(good).unwrap_or(9.5);
        for i in 0..many {
            let part = of(i);
            let head = if i == 0 { ABOVE } else { 4 };
            let parts = if m.parts.len() > 1 { CHORDS + 3 } else { 0 };
            let above = head + parts + CHORDS;
            let plot = Plot {
                at: [LEFT, above, ACROSS, tall],
                x: part,
                y: [f64::from(lo) - 0.5, f64::from(hi) + 0.5],
                kind: Default::default(),
            };
            let mut p =
                canvas::blank(WIDE as usize, (above + tall + UNDER + LINE) as usize, GROUND);
            if i == 0 {
                text(
                    &mut p,
                    [LEFT as f32, head as f32 - 9.0],
                    SMALL + 1.0,
                    &format!("Notes of {} over seconds: tune blue, bass orange", o.name),
                    TEXT,
                );
            }
            let last = (to - part[0]).min(row);
            for x in 0..(last / wide).round() as usize {
                for (n, v) in shown[i * ACROSS as usize + x].iter().enumerate() {
                    let c = shades[((v / top).powf(0.7).min(1.0) * 255.0) as usize];
                    let y = above + tall - (n as i32 + 1) * each;
                    (0..each).for_each(|r| p.px[(y + r) as usize * p.w + LEFT as usize + x] = c);
                }
            }
            plot.across(&mut p, false);
            plot.up(&mut p, &note_marks(lo, hi, f64::from(each), f64::from), false);
            let put = |t: f64| plot.put((start + t).clamp(part[0], part[1]), 0.0)[0].round() as i32;
            let inside = |a: f64, b: f64| start + a < part[1] && start + b > part[0];
            for (k, q) in
                m.parts.iter().enumerate().filter(|(_, q)| parts > 0 && inside(q.from, q.to))
            {
                let (x, end) = (put(q.from), put(q.to));
                let c = if k % 2 == 0 { [52, 55, 64, 255] } else { [74, 78, 90, 255] };
                bar(&mut p, x + 1, head, (end - x - 2).max(1), CHORDS - 1, c);
                let words = format!("{} · {} bars", q.name, q.bars);
                let room = (end - x) as f32 - 10.0;
                let words = [words.as_str(), q.name.as_str()]
                    .into_iter()
                    .find(|w| shape::text_width(w, SMALL) < room);
                if let Some(w) = words {
                    text(&mut p, [x as f32 + 6.0, head as f32 + 12.0], SMALL, w, TEXT);
                }
            }
            let mut last = -100;
            for (k, [a, _]) in bars
                .iter()
                .enumerate()
                .filter(|(_, b)| (part[0]..part[1]).contains(&(start + b[0])))
            {
                let x = put(*a);
                bar(&mut p, x, above, 1, tall, [255, 255, 255, if k % 4 == 0 { 120 } else { 56 }]);
                if k % 4 == 0 && x - last > 46 {
                    text(
                        &mut p,
                        [x as f32, (above + tall + UNDER + 9) as f32],
                        SMALL - 1.0,
                        &format!("bar {}", k + 1),
                        MUTED,
                    );
                    last = x;
                }
            }
            let names = names(i);
            for ((x, w), _) in names.iter().zip(fits(&names, size)).filter(|(_, f)| *f) {
                text(&mut p, [x + 2.0, (above - 5) as f32], size, w, TEXT);
            }
            for (line, c) in [(&m.bass, ORANGE), (&m.tune, CYAN)] {
                for n in line.iter().filter(|n| inside(n.from, n.to) && (lo..=hi).contains(&n.note))
                {
                    let (x, end) = (put(n.from), put(n.to));
                    let y = above + tall - (n.note - lo) * each - each / 2 - 2;
                    bar(&mut p, x, y - 1, (end - x).max(2), 5, [0, 0, 0, 200]);
                    bar(&mut p, x + 1, y, (end - x - 2).max(1), 3, c);
                }
            }
            self.moments(&mut p, &plot, false);
            self.pics.push(p);
        }
        if many == 1 {
            self.loudness(std::slice::from_ref(o), self.long());
        }
    }
}

/// Names of notes at an axis with so many pixels for each half tone.
fn note_marks(lo: i32, hi: i32, each: f64, put: impl Fn(i32) -> f64) -> Vec<(f64, String)> {
    let shown: &[i32] = match each {
        e if e >= 14.0 => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        // E and F, B and C are only a half tone apart: not both.
        e if e >= 7.0 => &[0, 2, 4, 7, 9],
        e if e >= 4.3 => &[0, 4, 7],
        _ => &[0],
    };
    (lo..=hi)
        .filter(|n| shown.contains(&n.rem_euclid(12)))
        .map(|n| (put(n), note_word(n)))
        .collect()
}

/// Marks one wave of a short sound and says how long it is.
fn one_wave(p: &mut Pic, plot: &Plot, o: &Own) -> Option<Value> {
    let v: Vec<f32> = o
        .raw
        .iter()
        .map(|f| if o.heard.channels > 1 { (f[0] + f[1]) / 2.0 } else { f[0] })
        .collect();
    let rate = o.heard.rate;
    let long = period(&v)?;
    // It begins where the wave rises through zero, near the middle.
    let first = (v.len() as f64 - long) / 2.0;
    let from = (0..v.len() - 1)
        .filter(|i| v[*i] <= 0.0 && v[i + 1] > 0.0)
        .map(|i| i as f64 + f64::from(v[i] / (v[i] - v[i + 1])))
        .filter(|x| x + long < v.len() as f64)
        .min_by(|a, b| (a - first).abs().total_cmp(&(b - first).abs()))?;
    let (a, b) = (o.heard.from + from / rate, o.heard.from + (from + long) / rate);
    let hz = rate / long;
    let words = format!(
        "one wave: {} ms, {} Hz, {}",
        crate::chart::said(1000.0 * long / rate),
        crate::chart::said(hz),
        note_name(hz)
    );
    let [_, t, _, h] = plot.at;
    let (x, end) = (plot.put(a, 0.0)[0].round() as i32, plot.put(b, 0.0)[0].round() as i32);
    for x in [x, end] {
        bar(p, x, t, 1, h, CYAN);
    }
    bar(p, x, t + 8, end - x, 1, CYAN);
    canvas::label(p, [end as f32 + 6.0, t as f32 + 9.0], &words, TEXT);
    Some(
        json!({ "from": short(a, 5), "ms": short(1000.0 * long / rate, 3), "hz": short(hz, 2), "note": note_name(hz), "cm_in_air": short(34_300.0 / hz, 1) }),
    )
}

/// After how many samples a wave comes again, when it clearly does.
fn period(v: &[f32]) -> Option<f64> {
    let n = v.len();
    let fit = |lag: usize| -> f64 {
        let (a, b) = (&v[..n - lag], &v[lag..]);
        let dot =
            |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| f64::from(x * y)).sum::<f64>();
        dot(a, b) / (dot(a, a) * dot(b, b)).sqrt().max(1e-12)
    };
    let fits: Vec<f64> = (0..=n / 2).map(fit).collect();
    // Behind the first dip, so that the sound beside itself does not count.
    let dip = fits.iter().position(|f| *f < 0.5)?;
    let most = fits[dip..].iter().copied().fold(0.0, f64::max);
    if most < 0.8 {
        return None;
    }
    let i = (dip.max(1)..fits.len() - 1)
        .find(|i| fits[*i] > most * 0.95 && fits[*i] >= fits[i - 1] && fits[*i] >= fits[i + 1])?;
    let [a, b, c] = [fits[i - 1], fits[i], fits[i + 1]];
    Some(i as f64 + ((a - c) / (2.0 * (a - 2.0 * b + c)).min(-1e-12)).clamp(-0.5, 0.5))
}
