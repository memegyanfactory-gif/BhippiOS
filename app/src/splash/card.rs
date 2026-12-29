//! The splash's pictures, drawn whole on the CPU: the box the cursor draws,
//! the card it becomes (the name, the loop of lights ([`art`](super::art))
//! and the start-up as a git branch that fills up), and the flight through
//! the loop into the app. Nothing here touches a window, so a frame can be
//! drawn in a test and looked at.
//!
//! The layout is in the card's own 560 × 320 units and scales with the
//! card (a small window gets a smaller card, a 200 % display a sharper one).

use super::art::{Swarm, View, edge, outline};
use super::paint::{Clip, disc, lights, over, ring, slab};
use super::stage::Stage;
use super::steps::{Look, Status};
use super::team;
use super::text::{Canvas, Face, Fonts};
use super::timeline::{
    Course, DROP, PRESS, STEPS, clamp01, ease_out, grown, mix, opened, pulled, shown, smooth,
};

/// The card's own size.
pub const SIZE: (f32, f32) = (560., 320.);

const GROUND: [u8; 3] = [14, 15, 17];
const WHITE: [u8; 3] = [255; 3];
const NAME: [u8; 3] = [236, 238, 239];
const SOFT: [u8; 3] = [223, 226, 228];
const DIM: [u8; 3] = [123, 129, 135];
const AMBER: [u8; 3] = [0xff, 0xb4, 0x5c];
const RED: [u8; 3] = [0xff, 0x7a, 0x7a];
/// The branch before and after the start-up passed.
const REST: [u8; 3] = [52, 56, 60];
const DONE: [u8; 3] = [230, 232, 234];

/// The words' and the branch's edges, and their lines.
const PAD: f32 = 28.;
const TOP: f32 = 38.;
const RULE: f32 = 255.5;
const LANE: f32 = 12.;
const FOOT: f32 = 289.;
/// The steps on the side branches.
const ASIDE: [usize; 2] = [1, 3];
/// The part of the card the branch is in.
const BRANCH: Clip = (PAD - 2., RULE - LANE - 3., SIZE.0 - PAD + 2., RULE + 3.);
/// A code for every step, as a commit has one. They are only for show.
const CODES: [&str; STEPS] = ["3be47a1", "9f04c2d", "c71e8b0", "05ad6f3", "e2b9147", "6d83fa5"];

/// What a frame shows.
pub struct Scene<'a> {
    pub t: f32,
    /// Animation effects are off: the card is there at once and stands still.
    pub still: bool,
    pub course: &'a Course,
    /// What the step being told says; the last is "Ready".
    pub line: &'static str,
    pub status: &'a Status,
    /// What a slow step waits on, or why the start-up failed.
    pub holding: Option<&'a str>,
    pub version: &'a str,
}

/// The card on its way to the app window, in the window's pixels.
#[derive(Debug, Clone, Copy)]
pub struct Body {
    /// Where the card was, and the app window.
    pub card: (f32, f32),
    pub app: Clip,
    /// The corners' radius now.
    pub radius: f32,
}

pub struct Card {
    pub w: usize,
    pub h: usize,
    swarm: Swarm,
    /// How far each pixel of [`BRANCH`] is from the branch's line, in
    /// pixels, line after line of `wide`.
    branch: Vec<f32>,
    wide: usize,
    fonts: Fonts,
}

/// Where step `i`'s dot is.
fn dot(i: usize) -> (f32, f32) {
    let end = if i + 1 == STEPS { 3.5 } else { 0. };
    let x = PAD + (SIZE.0 - 2. * PAD) * (i + 1) as f32 / STEPS as f32 - end;
    (x, RULE - if ASIDE.contains(&i) { LANE } else { 0. })
}

/// The branch as short straight pieces: the main line, and the side
/// branches that leave it and come back.
fn branch() -> Vec<[(f32, f32); 2]> {
    let mut out = vec![[(PAD, RULE), dot(STEPS - 1)]];
    for i in ASIDE {
        let (a, b, y, c) = (dot(i - 1).0 + 8., dot(i + 1).0 - 8., RULE - LANE, 22.);
        let mut points = Vec::new();
        for n in 0..=12 {
            let (k, u) = (n as f32 / 12., 1. - n as f32 / 12.);
            let across = 3. * u * u * k * 0.6 + 3. * u * k * k * 0.4 + k * k * k;
            let up = 3. * u * k * k + k * k * k;
            points.push((a + c * across, mix(RULE, y, up)));
        }
        let back: Vec<_> = points.iter().rev().map(|p| (b - (p.0 - a), p.1)).collect();
        points.extend(back);
        out.extend(points.windows(2).map(|p| [p[0], p[1]]));
    }
    out
}

impl Card {
    /// A card of `w` × `h` device pixels.
    pub fn new(w: usize, h: usize) -> Self {
        let k = w as f32 / SIZE.0;
        let wide = ((BRANCH.2 - BRANCH.0) * k).ceil() as usize;
        let mut away = vec![0f32; wide * ((BRANCH.3 - BRANCH.1) * k).ceil() as usize];
        let pieces = branch();
        // From a whole pixel of the card on.
        let (left, top) = ((BRANCH.0 * k).round(), (BRANCH.1 * k).round());
        team::lines(&mut away, wide, |row, line| {
            for (col, out) in line.iter_mut().enumerate() {
                let x = (left + col as f32 + 0.5) / k;
                let y = (top + row as f32 + 0.5) / k;
                let near = pieces.iter().map(|&[(ax, ay), (bx, by)]| {
                    let (dx, dy) = (bx - ax, by - ay);
                    let at = clamp01(((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy));
                    (x - ax - dx * at).hypot(y - ay - dy * at)
                });
                *out = near.fold(f32::MAX, f32::min) * k;
            }
        });
        let swarm = Swarm::new(SIZE.0, SIZE.1);
        Self { w, h, swarm, branch: away, wide, fonts: Fonts::load() }
    }

    /// Draws the frame on `out`, the whole window of `stage` (premultiplied
    /// BGRA).
    pub fn draw(&mut self, out: &mut [u8], stage: &Stage, scene: &Scene) {
        if out.len() != stage.w * stage.h * 4 {
            return;
        }
        let open = if scene.still { 1. } else { opened(scene.t) };
        let k = self.w as f32 / SIZE.0;
        let m = stage.margin as f32;
        if open > 0. {
            stage.set(out);
            let [b, g, r] = [GROUND[2], GROUND[1], GROUND[0]];
            for line in out.chunks_exact_mut(stage.w * 4).skip(stage.margin).take(self.h) {
                let line = &mut line.as_chunks_mut::<4>().0[stage.margin..stage.margin + self.w];
                line.fill([b, g, r, 255]);
            }
            let all = self.swarm.lights(scene.t, scene.course.lit(), k, (m, m));
            let mut canvas = Canvas { buf: out, w: stage.w, h: stage.h };
            let clip = (m, m, m + self.w as f32, m + self.h as f32);
            lights(&mut canvas, &all, clip);
            self.words(&mut canvas, (m, m), 1., scene);
            stage.trim(out);
            if open < 1. {
                let much = (open * 256.) as u32;
                out.iter_mut().for_each(|v| *v = ((*v as u32 * much) >> 8) as u8);
            }
        } else {
            out.fill(0);
        }
        if !scene.still {
            let mut canvas = Canvas { buf: out, w: stage.w, h: stage.h };
            self.marquee(&mut canvas, m, k, scene.t, open);
        }
    }

    /// The box as the cursor draws it, its size, and the two clicks.
    fn marquee(&mut self, canvas: &mut Canvas, m: f32, k: f32, t: f32, open: f32) {
        for (at, corner) in [(PRESS, (0., 0.)), (DROP, SIZE)] {
            let a = (t - at) / 0.35;
            if a > 0. && a < 1. {
                let place = (m + corner.0 * k, m + corner.1 * k);
                ring(canvas, place, (4. + 20. * ease_out(a)) * k, 1.5 * k, WHITE, 0.6 * (1. - a));
            }
        }
        if t < PRESS || open >= 1. {
            return;
        }
        let k01 = pulled(t);
        let (w, h) = ((self.w as f32 * k01).round().max(2.), (self.h as f32 * k01).round().max(2.));
        let line = k.round().max(1.);
        slab(canvas, (m, m, w, h), 0., WHITE, 0.07 * (1. - open));
        let rim = 0.85 * (1. - open);
        for part in [
            (m, m, w, line),
            (m, m + h - line, w, line),
            (m, m + line, line, h - 2. * line),
            (m + w - line, m + line, line, h - 2. * line),
        ] {
            slab(canvas, part, 0., WHITE, rim);
        }
        let tools = 1. - smooth(DROP, DROP + 0.16, t);
        if tools <= 0. {
            return;
        }
        let side = (5. * k).round();
        for (x, y) in [(0., 0.), (w, 0.), (0., h), (w, h)] {
            let place = ((m + x - side / 2.).round(), (m + y - side / 2.).round(), side, side);
            slab(canvas, place, 0., WHITE, tools);
        }
        let say = format!("{:.0} × {:.0}", SIZE.0 * k01, SIZE.1 * k01);
        let size = 10.5 * k;
        let wide = self.fonts.width(&say, Face::Mono, size, 0.);
        if w > 60. * k {
            let x = m + w / 2. - wide / 2.;
            let place = (x - 7. * k, m + h + 9. * k, wide + 14. * k, 18. * k);
            slab(canvas, place, 4. * k, WHITE, tools);
            let ink = [16., 18., 20.].map(|v| (v * tools) as u8);
            let y = m + h + 21.7 * k;
            self.fonts.draw(canvas, x, y, &say, Face::Mono, size, ink, tools, 0.);
        }
    }

    /// The name, the version, the branch and what is being done, on the
    /// opaque card whose corner is at `corner`, at `shown`.
    fn words(&mut self, canvas: &mut Canvas, corner: (f32, f32), shown: f32, scene: &Scene) {
        let (k, t) = (self.w as f32 / SIZE.0, scene.t);
        let come = if scene.still { 1. } else { smooth(DROP + 0.12, DROP + 0.5, t) } * shown;
        if come <= 0. {
            return;
        }
        let place = |x: f32, y: f32| (corner.0 + x * k, corner.1 + y * k);
        let right = SIZE.0 - PAD;
        let fonts = &mut self.fonts;
        let (x, y) = place(PAD, TOP);
        fonts.draw(canvas, x, y, "Bhippi OS", Face::Name, 13. * k, NAME, come, 0.);
        let version = format!("Version {}", scene.version);
        let x = place(right, 0.).0 - fonts.width(&version, Face::Small, 10.5 * k, 0.);
        fonts.draw(canvas, x, y, &version, Face::Small, 10.5 * k, DIM, come, 0.);

        if scene.status.look == Look::Failed {
            let (x, y) = place(PAD, RULE - 6.);
            fonts.draw(canvas, x, y, scene.status.line, Face::Small, 12. * k, RED, come, 0.);
            let why = scene.holding.unwrap_or_default();
            let lines = fonts.wrap(why, Face::Small, 11. * k, (right - PAD) * k, 2);
            for (i, line) in lines.iter().enumerate() {
                let y = place(0., FOOT - 16. + 16. * i as f32).1;
                fonts.draw(canvas, x, y, line, Face::Small, 11. * k, SOFT, come, 0.);
            }
            return;
        }

        // The branch, white as far as the start-up is.
        let head = place(PAD + (right - PAD) * scene.course.far(t), 0.).0;
        let left = (corner.0 + (BRANCH.0 * k).round()) as usize;
        let top = (corner.1 + (BRANCH.1 * k).round()) as usize;
        let half = 0.625 * k;
        for (row, line) in self.branch.chunks_exact(self.wide).enumerate() {
            let at = ((top + row) * canvas.w + left) * 4;
            let Some(out) = canvas.buf.get_mut(at..at + self.wide * 4) else { break };
            for (col, (px, away)) in out.as_chunks_mut::<4>().0.iter_mut().zip(line).enumerate() {
                let cover = clamp01(half + 0.5 - away);
                if cover > 0. {
                    let past = clamp01(head - (left + col) as f32);
                    let tone =
                        std::array::from_fn(|c| mix(REST[c] as f32, DONE[c] as f32, past) as u8);
                    over(px, tone, cover * come);
                }
            }
        }
        let slow = scene.status.look == Look::Slow;
        for i in 0..STEPS {
            let (x, y) = dot(i);
            let at = place(x, y);
            // A gap round the dot keeps the line off it.
            disc(canvas, at, 5.6 * k, GROUND, come);
            match scene.course.lit().get(i) {
                Some(lit) => {
                    let pop = 1. - ease_out((t - lit) / 0.45);
                    if pop > 0. {
                        ring(canvas, at, (13. - 9. * pop) * k, k, WHITE, 0.5 * pop * come);
                    }
                    disc(canvas, at, (3.2 + 1.2 * pop) * k, WHITE, come);
                }
                None => {
                    let tone =
                        if slow && i == scene.course.lit().len() { AMBER } else { [74, 79, 84] };
                    ring(canvas, at, 3.2 * k, 1.25 * k, tone, come);
                }
            }
        }

        // What it is doing: the old line goes, then the new one comes up.
        let since = t - scene.course.since(scene.course.lit().len());
        let turn = ease_out((since - 0.09) / 0.3);
        let (x, y) = place(PAD, FOOT + 6. * (1. - turn));
        let size = 12. * k;
        let mut used =
            fonts.draw(canvas, x, y, scene.line, Face::Small, size, SOFT, come * turn, 0.);
        if slow {
            let time = &scene.status.time;
            used += 8. * k;
            used +=
                fonts.draw(canvas, x + used, y, time, Face::Small, size, AMBER, come * turn, 0.);
        }
        // On the right the step's code, which turns over like a counter
        // before it settles, or what a slow step waits on.
        let y = place(0., FOOT).1;
        let end = place(right, 0.).0;
        if let Some(why) = scene.holding.filter(|_| slow) {
            let size = 10.5 * k;
            let why = fonts.fit(why, Face::Small, size, end - x - used - 20. * k);
            let x = end - fonts.width(&why, Face::Small, size, 0.);
            fonts.draw(canvas, x, y, &why, Face::Small, size, DIM, come, 0.);
            return;
        }
        let code: String = CODES[scene.course.lit().len().min(STEPS - 1)]
            .chars()
            .enumerate()
            .map(|(i, c)| {
                let turned = (t * 28.).floor() as usize * 7 + i * 5;
                let any = b"0123456789abcdef"[(turned * turned / 3 + i) % 16];
                if since > 0.12 + i as f32 * 0.045 { c } else { any as char }
            })
            .collect();
        let size = 11. * k;
        let x = end - fonts.width(&code, Face::Mono, size, 0.);
        fonts.draw(canvas, x, y, &code, Face::Mono, size, DIM, come, 0.);
    }

    /// Draws the flight at `f` into `out` (premultiplied BGRA, `w` wide):
    /// the card grown towards the app window, the app seen through the
    /// loop's holes, and the lights streaking past.
    pub fn fly(&mut self, out: &mut [u8], w: usize, f: f32, body: &Body, scene: &Scene) {
        let (k, t) = (self.w as f32 / SIZE.0, scene.t);
        let (app, grow) = (body.app, grown(f));
        let x = mix(body.card.0, app.0, grow);
        let y = mix(body.card.1, app.1, grow);
        let wide = mix(self.w as f32, app.2, grow);
        let high = mix(self.h as f32, app.3, grow);
        // The app window's middle in the card's units.
        let to = ((app.0 + app.2 / 2. - body.card.0) / k, (app.1 + app.3 / 2. - body.card.1) / k);
        let view = |f: f32| View::new(f, to, app.2 / k);
        let now = view(f);
        let line = outline(t, &now);
        let holes: Vec<(f32, f32)> =
            line.iter().map(|p| (body.card.0 + p.0 * k, body.card.1 + p.1 * k)).collect();
        let clear = shown(f);
        // What the loop never reached clears with the last of the lights.
        let dark = 1. - smooth(0.86, 1., f);
        let [b, g, r] = [GROUND[2], GROUND[1], GROUND[0]].map(|v| (v as f32 * dark) as u8);
        let solid = [b, g, r, (255. * dark) as u8];
        team::lines(out, w * 4, |row, line| {
            let line = line.as_chunks_mut::<4>().0;
            line.fill([0; 4]);
            let v = row as f32 + 0.5 - y;
            if v <= 0. || v >= high {
                return;
            }
            let (from, end) = (x.max(0.) as usize, ((x + wide).ceil() as usize).min(w));
            line[from..end].fill(solid);
            if clear <= 0. {
                return;
            }
            let at = row as f32 + 0.5;
            let mut cuts: Vec<f32> = holes
                .windows(2)
                .filter(|p| (p[0].1 > at) != (p[1].1 > at))
                .map(|p| p[0].0 + (p[1].0 - p[0].0) * (at - p[0].1) / (p[1].1 - p[0].1))
                .collect();
            cuts.sort_by(f32::total_cmp);
            for hole in cuts.as_chunks::<2>().0 {
                let (a, b) = (hole[0].max(from as f32), hole[1].min(end as f32));
                if a >= b {
                    continue;
                }
                for (i, px) in
                    line[..(b.ceil() as usize).min(end)].iter_mut().enumerate().skip(a as usize)
                {
                    let cover = ((i as f32 + 1.).min(b) - (i as f32).max(a)).clamp(0., 1.);
                    let keep = ((1. - clear * cover) * 256.) as u32;
                    *px = px.map(|v| ((v as u32 * keep) >> 8) as u8);
                }
            }
        });
        let high_lines = out.len() / (w * 4);
        let mut canvas = Canvas { buf: out, w, h: high_lines };
        let was = view((f - 0.02).max(0.));
        let mut all = edge(&line, f, &now, k, body.card);
        all.extend(self.swarm.streaks(t, f, (&was, &now), k, body.card));
        lights(&mut canvas, &all, (x, y, x + wide, y + high));
        self.words(&mut canvas, body.card, 1. - smooth(0., 0.13, f), scene);
        round(out, w, (x, y, wide, high), body.radius);
    }
}

/// Clears the corners of the box `x`, `y`, `w`, `h` outside `radius`.
fn round(out: &mut [u8], wide: usize, (x, y, w, h): Clip, radius: f32) {
    let r = radius.ceil() as usize + 1;
    let (left, top) = (x.max(0.) as usize, y.max(0.) as usize);
    let (right, foot) = ((x + w).ceil() as usize, (y + h).ceil() as usize);
    for row in (top..top + r).chain(foot.saturating_sub(r)..foot) {
        for col in (left..left + r).chain(right.saturating_sub(r)..right) {
            let dx = (col as f32 + 0.5 - x - w / 2.).abs() - w / 2. + radius;
            let dy = (row as f32 + 0.5 - y - h / 2.).abs() - h / 2. + radius;
            let keep = clamp01(0.5 - (dx.max(0.).hypot(dy.max(0.)) - radius));
            if keep < 1.
                && col < wide
                && let Some(px) = out.get_mut((row * wide + col) * 4..(row * wide + col) * 4 + 4)
            {
                px.iter_mut().for_each(|v| *v = (*v as f32 * keep) as u8);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::steps::{StepId, Steps};
    use super::*;

    fn frame(card: &mut Card, stage: &Stage, steps: &Steps, course: &Course, t: f32) -> Vec<u8> {
        let mut out = vec![0u8; stage.w * stage.h * 4];
        let (status, holding) = (steps.status(t, false), steps.holding(t));
        let line = StepId::told(course.lit().len());
        let (still, holding, version) = (false, holding.as_deref(), "0.1.44");
        let status = &status;
        card.draw(&mut out, stage, &Scene { t, still, course, line, status, holding, version });
        out
    }

    fn brightest(out: &[u8], w: usize, x: std::ops::Range<usize>, y: std::ops::Range<usize>) -> u8 {
        let rows = y.map(|y| &out[(y * w + x.start) * 4..(y * w + x.end) * 4]);
        rows.flat_map(|r| r.as_chunks::<4>().0).map(|p| p[1]).max().unwrap_or(0)
    }

    #[test]
    fn the_box_is_drawn_opens_and_holds_the_loop_and_the_branch() {
        let (mut card, stage) = (Card::new(560, 320), Stage::new(560, 320, 1.));
        let (steps, mut course) = (Steps::default(), Course::default());
        let m = stage.margin;
        // Nothing until the cursor has pressed.
        let out = frame(&mut card, &stage, &steps, &course, 0.3);
        assert!(out.iter().all(|&v| v == 0));
        // Half drawn: see-through, with a line round it.
        let out = frame(&mut card, &stage, &steps, &course, 0.93);
        let inside = out[((m + 40) * stage.w + m + 40) * 4 + 3];
        assert!((10..30).contains(&inside), "{inside}");
        assert_eq!(out[((m + 300) * stage.w + m + 500) * 4 + 3], 0);
        assert!(brightest(&out, stage.w, m..m + 200, m..m + 2) > 180);
        // Open: solid, the loop in the middle, the words clear of it.
        course.follow(3., [true, true, false, false, false, false], false);
        course.follow(3.2, [true, true, false, false, false, false], false);
        let out = frame(&mut card, &stage, &steps, &course, 4.);
        assert_eq!(out[((m + 100) * stage.w + m + 60) * 4 + 3], 255);
        assert!(brightest(&out, stage.w, m + 150..m + 410, m + 80..m + 200) > 200);
        assert!(brightest(&out, stage.w, m + 30..m + 530, m + 218..m + 238) < 40);
        // The branch is white where the start-up was and grey ahead.
        let line = (m as f32 + RULE) as usize;
        assert!(brightest(&out, stage.w, m + 60..m + 80, line - 1..line + 2) > 200);
        assert!(brightest(&out, stage.w, m + 390..m + 420, line - 1..line + 2) < 90);
        assert!(out.as_chunks::<4>().0.iter().all(|p| p[..3].iter().all(|&c| c <= p[3])));
    }

    #[test]
    fn the_flight_opens_the_loop_onto_the_app_and_leaves_nothing() {
        let mut card = Card::new(560, 320);
        let (w, h) = (1000, 640);
        let app = (0., 0., 1000., 640.);
        let body = Body { card: (220., 160.), app, radius: 9. };
        let (steps, mut course) = (Steps::default(), Course::default());
        course.follow(9., [true; STEPS], true);
        let status = &steps.status(9., true);
        let mut fly = |f: f32| {
            let mut out = vec![7u8; w * h * 4];
            let (t, line, still) = (9. + f, "Ready", false);
            let scene =
                Scene { t, still, course: &course, line, status, holding: None, version: "1" };
            card.fly(&mut out, w, f, &body, &scene);
            assert!(out.as_chunks::<4>().0.iter().all(|p| p[..3].iter().all(|&c| c <= p[3])));
            out
        };
        // Covered whole before the app comes out under it, but its corners.
        let out = fly(super::super::timeline::ASK_AT);
        let clear = out.as_chunks::<4>().0.iter().filter(|p| p[3] < 255).count();
        assert!(clear > 4 && clear < 200, "{clear}");
        assert_eq!(out[3], 0);
        // Half way: the app shows through the holes, not beside them.
        let out = fly(0.55);
        let through = |x: usize, y: usize| out[(y * w + x) * 4 + 3];
        let open = (300..340).flat_map(|y| (480..520).map(move |x| (x, y)));
        assert!(open.filter(|&(x, y)| through(x, y) == 0).count() > 800);
        assert_eq!(through(960, 20), 255);
        assert!(fly(1.).iter().all(|&v| v == 0));
    }

    #[test]
    fn a_slow_step_and_a_failure_say_what_is_wrong() {
        let (mut card, stage) = (Card::new(560, 320), Stage::new(560, 320, 1.));
        let (mut steps, course) = (Steps::default(), Course::default());
        steps.begin(StepId::Data, 0.);
        let redder = |out: &[u8]| {
            let px = out.as_chunks::<4>().0.iter();
            px.filter(|p| p[2] as i32 - p[0] as i32 > 80).count()
        };
        assert_eq!(redder(&frame(&mut card, &stage, &steps, &course, 2.2)), 0);
        assert!(redder(&frame(&mut card, &stage, &steps, &course, 5.)) > 20);
        steps.fail(StepId::Data, "the database is locked by another program");
        assert!(redder(&frame(&mut card, &stage, &steps, &course, 5.)) > 60);
    }
}
