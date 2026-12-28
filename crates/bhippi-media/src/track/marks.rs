//! The followed things drawn into the film: rings, outlines, ways, what a
//! point draws, and a card with the numbers.

use bhippi_draw::Pic;
use bhippi_draw::pic::{Blend, Colour};
use bhippi_draw::shape::text_width;

use super::{Known, Many};
use crate::canvas::{self, CYAN, GREEN, MUTED, TEXT, YELLOW};
use crate::chart;
use crate::geo::{P, add, far, mul, sub, unit};
use crate::written::Written;

/// What a card is as large as at 1280 pixels: its width, its rim, a row.
const WIDE: f32 = 208.0;
const RIM: f32 = 13.0;
const ROW: f32 = 19.0;
const GRAPH: f32 = 34.0;
const SHEET: f32 = 78.0;

const FOUND: Colour = [98, 226, 255, 255];
const PEN: Colour = [255, 146, 64, 255];

pub(super) struct Marks<'a> {
    pub known: &'a [Known],
    pub many: &'a [Many],
    pub ink: &'a [Option<Written>],
    pub draws: &'a [[usize; 2]],
    pub fps: Option<f64>,
    cards: Vec<Card<'a>>,
    k: f32,
    wide: usize,
}

/// The numbers of one point, as they are shown.
struct Card<'a> {
    of: usize,
    ink: Option<&'a Written>,
    speed: Vec<Option<f64>>,
    most: f64,
    at: [f32; 2],
    tall: f32,
}

impl<'a> Marks<'a> {
    pub fn new(
        known: &'a [Known],
        many: &'a [Many],
        ink: &'a [Option<Written>],
        draws: &'a [[usize; 2]],
        fps: Option<f64>,
        size: [usize; 2],
    ) -> Self {
        let k = (size[0].max(size[1]) as f32 / 1280.0).clamp(0.55, 3.0);
        let mut cards = Vec::new();
        for (of, one) in known.iter().enumerate().filter(|(_, k)| !k.said.flat).take(2) {
            let ink = draws.iter().zip(ink).find(|(d, _)| d[0] == of).and_then(|(_, w)| w.as_ref());
            let speed = one.speed(ink, fps);
            let mut all: Vec<f64> = speed.iter().flatten().copied().collect();
            all.sort_by(f64::total_cmp);
            let most =
                all.get(all.len().saturating_sub(1) * 98 / 100).copied().unwrap_or(1.0).max(1e-6);
            let rows = if ink.is_some() { 4.0 } else { 3.0 };
            let sheet = if ink.is_some() { SHEET + 10.0 } else { 0.0 };
            cards.push(Card {
                of,
                ink,
                speed,
                most,
                at: [0.0; 2],
                tall: (2.0 * RIM + 24.0 + rows * ROW + 8.0 + GRAPH + sheet) * k,
            });
        }
        let mut out = Self { known, many, ink, draws, fps, cards, k, wide: size[0] };
        out.settle(size);
        out
    }

    /// Each card goes to the corner where least happens.
    fn settle(&mut self, size: [usize; 2]) {
        let [w, h] = size.map(|v| v as f32);
        let gap = 16.0 * self.k;
        let ways: Vec<P> = self
            .known
            .iter()
            .flat_map(|o| {
                (0..o.way.steps.len())
                    .step_by(3)
                    .flat_map(|i| o.places(i).into_iter().chain(o.far_end(i)))
            })
            .collect();
        let mut taken: Vec<[f32; 2]> = Vec::new();
        for c in &mut self.cards {
            let wide = WIDE * self.k;
            let spots = [
                [gap, gap],
                [w - gap - wide, gap],
                [gap, h - gap - c.tall],
                [w - gap - wide, h - gap - c.tall],
            ];
            let inside = |s: &[f32; 2]| {
                ways.iter()
                    .filter(|p| {
                        p[0] as f32 > s[0] - gap
                            && p[1] as f32 > s[1] - gap
                            && (p[0] as f32) < s[0] + wide + gap
                            && (p[1] as f32) < s[1] + c.tall + gap
                    })
                    .count()
            };
            if let Some(best) =
                spots.iter().filter(|s| !taken.contains(s)).min_by_key(|s| inside(s))
            {
                c.at = *best;
                taken.push(*best);
            }
        }
    }

    /// Draws them into a frame, which may be a smaller copy; the numbers then
    /// would be too small to read and stay away.
    pub fn on(&self, p: &mut Pic, i: usize) {
        let whole = p.w == self.wide;
        let part = p.w as f64 / self.wide as f64;
        let k = if whole { self.k } else { (self.k * part as f32).max(0.8) };
        let at = |q: P| [((q[0] + 0.5) * part) as f32, ((q[1] + 0.5) * part) as f32];
        for m in self.many {
            for t in &m.points.tracks {
                let Some(now) = t.on(i) else { continue };
                let tail: Vec<[f32; 2]> =
                    (i.saturating_sub(10)..=i).filter_map(|j| t.on(j)).map(at).collect();
                canvas::line(p, &tail, false, 1.1 * k, [98, 226, 255, 120]);
                canvas::dot(p, at(now), 1.8 * k, FOUND);
            }
        }
        for (d, w) in self.draws.iter().zip(self.ink) {
            let (Some(w), on) = (w, &self.known[d[1]]) else { continue };
            for s in w.lines(i) {
                let line: Vec<[f32; 2]> =
                    s.iter().filter_map(|q| on.way.other(*q, i)).map(at).collect();
                canvas::line(p, &line, false, 5.0 * k, [0, 0, 0, 70]);
                canvas::line(p, &line, false, 2.6 * k, PEN);
            }
        }
        for one in self.known {
            let sure = one.way.steps[i].is_some_and(|s| s.sure);
            let c = if sure { FOUND } else { YELLOW };
            let places: Vec<[f32; 2]> = one.places(i).into_iter().map(at).collect();
            let Some(first) = places.first().copied() else { continue };
            if one.said.flat {
                canvas::line(p, &places, true, 3.4 * k, [0, 0, 0, 90]);
                canvas::line(p, &places, true, 1.5 * k, c);
                places.iter().for_each(|q| canvas::dot(p, *q, 3.2 * k, c));
                canvas::label(p, [first[0] + 8.0 * k, first[1] - 13.0 * k], &one.said.name, TEXT);
                continue;
            }
            if let (Some(end), Some(tip)) = (one.far_end(i), one.way.at(i)) {
                axis(p, at(tip), at(end), c, k);
            }
            let tail: Vec<[f32; 2]> =
                (i.saturating_sub(9)..=i).filter_map(|j| one.way.at(j)).map(at).collect();
            if self.draws.iter().all(|d| !std::ptr::eq(one, &self.known[d[0]])) {
                canvas::line(p, &tail, false, 1.6 * k, [c[0], c[1], c[2], 150]);
            }
            canvas::ring(p, first, 9.0 * k, 3.6 * k, [0, 0, 0, 120]);
            canvas::ring(p, first, 9.0 * k, 1.7 * k, c);
            canvas::dot(p, first, 2.0 * k, c);
        }
        for c in self.cards.iter().filter(|_| whole) {
            self.card(p, c, i);
        }
    }

    fn card(&self, p: &mut Pic, c: &Card, i: usize) {
        let k = self.k;
        let one = &self.known[c.of];
        let [x, y] = c.at;
        let wide = WIDE * k;
        canvas::plate(
            p,
            [x, y],
            [wide, c.tall],
            10.0 * k,
            [16, 17, 20, 214],
            [255, 255, 255, 34],
            1.0 * k,
        );
        let (left, right) = (x + RIM * k, x + wide - RIM * k);
        let sure = one.way.steps[i].is_some_and(|s| s.sure);
        let down = c.ink.and_then(|w| w.down.get(i).copied().flatten());
        let (word, colour) = match (sure, down) {
            (_, Some(true)) => ("down", GREEN),
            (_, Some(false)) => ("up", MUTED),
            (true, None) => ("seen", CYAN),
            (false, None) => ("a guess", YELLOW),
        };
        let mut row = y + (RIM + 12.0) * k;
        let size = 15.0 * k;
        canvas::text(
            p,
            [left, row],
            size,
            &canvas::fitting(&one.said.name, wide * 0.5, size),
            TEXT,
        );
        let small = 12.5 * k;
        let long = text_width(word, small);
        canvas::text(p, [right - long, row], small, word, colour);
        canvas::dot(p, [right - long - 8.0 * k, row - 4.4 * k], 3.2 * k, colour);
        row += 24.0 * k;
        let mut fact = |name: &str, value: String| {
            canvas::text(p, [left, row], small, name, MUTED);
            canvas::text(p, [right - text_width(&value, small), row], small, &value, TEXT);
            row += ROW * k;
        };
        let place =
            one.way.at(i).map_or("not seen".into(), |q| format!("{:.1}, {:.1}", q[0], q[1]));
        fact("place", place);
        match one.angle(i) {
            Some(a) => fact("angle", format!("{a:.1}°")),
            None => fact("turned", one.turn(i).map_or("–".into(), |t| format!("{:+.1}°", t.0))),
        }
        let unit = one_unit(self.known, self.draws, c.of);
        if let Some(w) = c.ink {
            let (long, strokes) = w.so_far(i);
            fact(
                "drawn",
                format!(
                    "{long:.1} {unit}, {strokes} stroke{}",
                    if strokes == 1 { "" } else { "s" }
                ),
            );
        }
        let each = if self.fps.is_some() { "/s" } else { "/frame" };
        fact(
            "speed",
            c.speed[i].map_or("–".into(), |v| {
                format!(
                    "{} {unit}{each}",
                    if v < 100.0 { format!("{v:.1}") } else { format!("{v:.0}") }
                )
            }),
        );
        // How fast it went over the last while.
        let (top, tall) = (row - 6.0 * k, GRAPH * k);
        canvas::line(
            p,
            &[[left, top + tall], [right, top + tall]],
            false,
            1.0 * k,
            [255, 255, 255, 40],
        );
        const LAST: usize = 60;
        let from = i.saturating_sub(LAST);
        let line: Vec<[f32; 2]> = (from..=i)
            .filter_map(|j| Some((j, c.speed[j]?)))
            .map(|(j, v)| {
                [
                    right - (i - j) as f32 / LAST as f32 * (right - left),
                    top + tall - (v / c.most).min(1.0) as f32 * (tall - 3.0 * k),
                ]
            })
            .collect();
        canvas::line(p, &line, false, 1.6 * k, chart::BLUE);
        if let Some(end) = line.last() {
            canvas::dot(p, *end, 2.4 * k, chart::BLUE);
        }
        if let Some(w) = c.ink {
            let (sw, sh) = ((right - left) as usize, (SHEET * k) as usize);
            p.lay(
                &w.sheet(i, sw, sh),
                [left as i32, (top + tall + 10.0 * k) as i32],
                1.0,
                Blend::Normal,
            );
        }
    }
}

/// The thing's own line from its point to its far end, with ticks.
fn axis(p: &mut Pic, tip: [f32; 2], end: [f32; 2], c: Colour, k: f32) {
    let (tip, end) = (tip.map(f64::from), end.map(f64::from));
    let along = unit(sub(end, tip));
    let across = [-along[1], along[0]];
    let to = |q: P| q.map(|v| v as f32);
    let size = f64::from(k);
    let from = add(tip, mul(along, 11.0 * size));
    let soft = [c[0], c[1], c[2], 170];
    canvas::line(p, &[to(from), to(end)], false, 2.6 * k, [0, 0, 0, 70]);
    canvas::line(p, &[to(from), to(end)], false, 1.1 * k, soft);
    let long = far(tip, end);
    let step = (long / 10.0).max(12.0 * size);
    for n in 1..=(long / step) as usize {
        let at = add(tip, mul(along, n as f64 * step));
        let half = if n % 5 == 0 { 7.0 } else { 4.0 } * size;
        canvas::line(
            p,
            &[to(add(at, mul(across, -half))), to(add(at, mul(across, half)))],
            false,
            1.2 * k,
            soft,
        );
    }
    canvas::ring(p, to(end), 13.0 * k, 3.2 * k, [0, 0, 0, 90]);
    canvas::ring(p, to(end), 13.0 * k, 1.4 * k, soft);
}

/// The unit lengths of a point are given in.
pub(super) fn one_unit(known: &[Known], draws: &[[usize; 2]], of: usize) -> String {
    let on = draws.iter().find(|d| d[0] == of).map(|d| &known[d[1]].said);
    on.filter(|s| s.real.is_some()).map_or("px".into(), |s| s.unit.clone())
}
