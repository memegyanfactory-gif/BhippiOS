//! The splash card, drawn whole on the CPU: the living form of light
//! ([`entity`](super::entity)) on a dark ground, and under it, small and
//! thin, the app's name, a fine line per start-up step and what Bhippi is
//! doing. Nothing here touches a window, so a frame can be drawn in a test
//! and looked at.
//!
//! The layout is in the card's own 940 × 560 units and scales with the
//! card (a small window gets a smaller card, a 200 % display a sharper one).

use super::entity::{Entity, Moment};
use super::glow::Glow;
use super::steps::{Look, Status};
use super::team;
use super::text::{Canvas, Face, Fonts};
use super::timeline::{clamp01, ease_out, smooth};

/// The card's own size.
pub const SIZE: (f32, f32) = (940., 560.);
/// The form is worked out at no more pixels than this per card unit, and
/// enlarged on a sharper display.
const SHARPEST: f32 = 1.35;

/// The ground, before its corners darken: red, green, blue.
const GROUND: [f32; 3] = [10., 11., 13.];
const WHITE: [u8; 3] = [240, 243, 246];
const SOFT: [u8; 3] = [200, 206, 212];
const DIM: [u8; 3] = [128, 134, 142];
const GREEN: [u8; 3] = [0x3b, 0xe4, 0x7a];
const AMBER: [u8; 3] = [0xff, 0xb4, 0x5c];
const RED: [u8; 3] = [0xff, 0x7a, 0x7a];

/// Where the words are, in card units.
const NAME_Y: f32 = 446.;
const LINES_Y: f32 = 467.;
const STATUS_Y: f32 = 497.;
const SENTENCE_Y: f32 = 519.;
const SENTENCE_W: f32 = 620.;
const CORNER: (f32, f32) = (30., 534.);
/// A step's line: how long, how high, and the gap to the next.
const LINE: (f32, f32, f32) = (26., 1.8, 6.);

/// What a frame shows.
pub struct Scene<'a> {
    pub form: Moment,
    /// Animation effects are off: the form's clock stands still, and a new
    /// line of words is there at once.
    pub still: bool,
    /// How much of the words shows, 0 to 1.
    pub words: f32,
    pub looks: &'a [Look],
    /// How far each step's line is filled, 0 to 1.
    pub fills: &'a [f32],
    pub status: &'a Status,
    /// The sentence under the status: what a slow step waits on, or why the
    /// start-up failed.
    pub holding: Option<&'a str>,
    pub version: &'a str,
}

/// The card on its way to the app window's size, in the window's pixels.
#[derive(Debug, Clone, Copy)]
pub struct Body {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radius: f32,
    /// How much of its dark has cleared, 0 to 1.
    pub clear: f32,
}

pub struct Card {
    pub w: usize,
    pub h: usize,
    entity: Entity,
    glow: Glow,
    /// The dark ground with a fine grain (so its slow gradients show no
    /// steps): how light it is, in 128ths of [`GROUND`].
    ground: Vec<u8>,
    /// The form as a picture, while the mark rushes past.
    picture: Vec<u8>,
    fonts: Fonts,
    /// The line shown and when it changed.
    said: (&'static str, f32),
    /// How many of the form's points are drawn, 0 to 1.
    fine: f32,
}

fn ground(w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0; w * h];
    team::lines(&mut out, w, |y, line| {
        let mut seed = (y as u32 + 1).wrapping_mul(0x9e37_79b9) | 1;
        let mut roll = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed >> 8) as f32 / 16_777_216. - 0.5
        };
        for (x, px) in line.iter_mut().enumerate() {
            let away = (x as f32 / w as f32 - 0.5).hypot(y as f32 / h as f32 - 0.42);
            let light = 1.25 - 0.6 * away;
            let grain = (roll() + roll() + roll()) * 0.24;
            *px = ((light + grain) * 128.).clamp(0., 255.) as u8;
        }
    });
    out
}

/// Line `y` of `from` (`w` × `h` BGRA) moved and enlarged: pixel `x` of
/// `out` shows it at `left + x * step`.
fn enlarged(
    from: &[u8],
    (w, h): (usize, usize),
    y: f32,
    left: f32,
    step: f32,
    out: &mut [[u8; 4]],
) {
    if y < -1. || y > h as f32 {
        return out.fill([0; 4]);
    }
    let y = y.clamp(0., (h - 1) as f32);
    let (y0, fy) = (y as usize, (y.fract() * 256.) as u32);
    let line = |y: usize| from[y * w * 4..(y + 1) * w * 4].as_chunks::<4>().0;
    let (top, foot) = (line(y0), line((y0 + 1).min(h - 1)));
    for (x, o) in out.iter_mut().enumerate() {
        let u = left + x as f32 * step;
        if u < 0. || u >= (w - 1) as f32 {
            *o = [0; 4];
            continue;
        }
        let (x0, fx) = (u as usize, (u.fract() * 256.) as u32);
        let (a, b, c, d) = (top[x0], top[x0 + 1], foot[x0], foot[x0 + 1]);
        *o = std::array::from_fn(|i| {
            let up = a[i] as u32 * (256 - fx) + b[i] as u32 * fx;
            let low = c[i] as u32 * (256 - fx) + d[i] as u32 * fx;
            ((up * (256 - fy) + low * fy) >> 16) as u8
        });
    }
}

fn fill(
    out: &mut [u8],
    w: usize,
    (x, y): (f32, f32),
    (wide, high): (f32, f32),
    rgb: [u8; 3],
    a: f32,
) {
    // A box whose edges may lie between pixels.
    let cover = |at: usize, from: f32, to: f32| {
        ((at as f32 + 1.).min(to) - (at as f32).max(from)).clamp(0., 1.)
    };
    for row in y as usize..(y + high).ceil() as usize {
        for col in x as usize..(x + wide).ceil() as usize {
            let a = a * cover(row, y, y + high) * cover(col, x, x + wide);
            if let Some(px) = out.get_mut((row * w + col) * 4..(row * w + col) * 4 + 3) {
                for (c, v) in [rgb[2], rgb[1], rgb[0]].into_iter().enumerate() {
                    px[c] = (px[c] as f32 + (v as f32 - px[c] as f32) * a).round() as u8;
                }
            }
        }
    }
}

impl Card {
    /// A card of `w` × `h` device pixels.
    pub fn new(w: usize, h: usize) -> Self {
        let k = w as f32 / SIZE.0;
        let scale = k.min(SHARPEST);
        let (lw, lh) = if scale < k {
            ((w as f32 * scale / k).round() as usize, (h as f32 * scale / k).round() as usize)
        } else {
            (w, h)
        };
        Self {
            w,
            h,
            entity: Entity::new(lw, lh, scale, team::size()),
            glow: Glow::new(lw, lh, scale),
            ground: ground(w, h),
            picture: vec![0; lw * lh * 4],
            fonts: Fonts::load(),
            said: ("", -1.),
            fine: 1.,
        }
    }

    /// A slow computer draws fewer points: `took` is the last frame's work
    /// and `budget` what it may take.
    pub fn keep_up(&mut self, took: f32, budget: f32) {
        if took > budget {
            self.fine = (self.fine - 0.1).max(0.2);
        } else if took < budget * 0.6 {
            self.fine = (self.fine + 0.02).min(1.);
        }
    }

    fn form(&mut self, form: &Moment) {
        self.entity.draw(form, self.fine);
        let spark = smooth(0., 0.05, form.t + 0.02) * (1. - smooth(0., 0.55, form.t));
        self.glow.gather(&self.entity, spark);
    }

    /// Draws the frame into the middle of `out` (BGRA, with `margin` pixels
    /// round the card).
    pub fn draw(&mut self, out: &mut [u8], margin: usize, scene: &Scene) {
        let (w, h) = (self.w, self.h);
        let wide = w + 2 * margin;
        if out.len() != wide * (h + 2 * margin) * 4 {
            return;
        }
        self.form(&scene.form);
        let same = self.glow.w == w;
        if !same {
            self.glow.develop(&mut self.picture);
        }
        let (glow, ground, picture) = (&self.glow, &self.ground, &self.picture);
        let step = glow.w as f32 / w as f32;
        // The ground's colour for every lightness, so a line is one look-up.
        let tones: Vec<[u32; 3]> = (0..256)
            .map(|v| [2, 1, 0].map(|c: usize| (GROUND[c] * v as f32 * 2.) as u32))
            .collect();
        let shade = |light: [u8; 4], under: u8| {
            let tone = &tones[under as usize];
            let c = |i: usize| {
                let light = light[i] as u32;
                (light + ((tone[i] * (255 - light)) >> 16)).min(255) as u8
            };
            [c(0), c(1), c(2), 255]
        };
        let card = &mut out[margin * wide * 4..(margin + h) * wide * 4];
        team::lines(card, wide * 4, |y, line| {
            let line = &mut line.as_chunks_mut::<4>().0[margin..margin + w];
            let under = &ground[y * w..(y + 1) * w];
            if same {
                glow.line(y, |x, light| line[x] = shade(light, under[x]));
            } else {
                let y = (y as f32 + 0.5) * step - 0.5;
                enlarged(picture, (glow.w, glow.h), y, 0.5 * step - 0.5, step, line);
                line.iter_mut().zip(under).for_each(|(px, &under)| *px = shade(*px, under));
            }
        });
        if scene.words > 0. {
            self.words(out, margin, scene);
        }
    }

    /// Draws the mark rushing past while the card, grown to `body`, clears
    /// off the app, into `out` (premultiplied BGRA, `w` wide).
    pub fn pass(&mut self, out: &mut [u8], w: usize, form: &Moment, body: Body) {
        // It moves fast now and the window is bigger: fewer points do.
        self.entity.draw(form, self.fine * 0.7);
        self.glow.gather(&self.entity, 0.);
        self.glow.develop(&mut self.picture);
        let (glow, picture) = (&self.glow, &self.picture);
        let zoom = (body.w / glow.w as f32).max(body.h / glow.h as f32);
        let left = body.x + body.w / 2. - glow.w as f32 / 2. * zoom;
        let top = body.y + body.h * 0.385 - glow.h as f32 * 0.385 * zoom;
        let dark = 1. - body.clear;
        // The last of the light goes with the dark.
        let last = 1. - smooth(0.75, 1., form.pass);
        let under = GROUND.map(|v| v * 1.05);
        team::lines(out, w * 4, |y, line| {
            let line = line.as_chunks_mut::<4>().0;
            let v = y as f32 + 0.5 - body.y;
            if v <= -1. || v >= body.h + 1. {
                return line.fill([0; 4]);
            }
            // The rounded corners: how far in this line starts.
            let r = body.radius;
            let deep = (r - v).max(v - (body.h - r)).clamp(0., r);
            let inset = r - (r * r - deep * deep).sqrt();
            let (from, to) = (body.x + inset, body.x + body.w - inset);
            let edge = (v + 0.5).min(body.h - v + 0.5).clamp(0., 1.);
            let first = (from.floor().max(0.) as usize).min(w);
            let end = (to.ceil().max(0.) as usize).clamp(first, w);
            line[..first].fill([0; 4]);
            line[end..].fill([0; 4]);
            let at = (y as f32 + 0.5 - top) / zoom - 0.5;
            let start = (first as f32 + 0.5 - left) / zoom - 0.5;
            let size = (glow.w, glow.h);
            enlarged(picture, size, at, start, 1. / zoom, &mut line[first..end]);
            let shown = (last * 256.) as u32;
            let base = [under[2], under[1], under[0]].map(|v| (v * dark * 256.) as u32);
            let solid = (dark * 255.) as u32;
            for px in &mut line[first..end] {
                let light = px.map(|v| (v as u32 * shown) >> 8);
                for c in 0..3 {
                    px[c] = (light[c] + ((base[c] * (255 - light[c])) >> 16)).min(255) as u8;
                }
                px[3] = (light[3] + ((solid * (255 - light[3])) / 255)).min(255) as u8;
            }
            let mut soften = |x: usize, cover: f32| {
                if let Some(px) = line.get_mut(x) {
                    *px = px.map(|v| (v as f32 * cover) as u8);
                }
            };
            if end > first {
                soften(first, (first as f32 + 1. - from).clamp(0., 1.));
                soften(end - 1, (to - (end - 1) as f32).clamp(0., 1.));
            }
            if edge < 1. {
                (first..end).for_each(|x| soften(x, edge));
            }
        });
    }

    fn words(&mut self, out: &mut [u8], margin: usize, scene: &Scene) {
        let k = self.w as f32 / SIZE.0;
        let px = |v: f32| v * k;
        let edge = margin as f32;
        // Down the card, on the whole picture.
        let down = |v: f32| v * k + edge;
        let (w, h, shown) = (self.w + 2 * margin, self.h + 2 * margin, scene.words);
        let middle = w as f32 / 2.;
        let fonts = &mut self.fonts;

        // The steps, a fine line each.
        let count = scene.looks.len() as f32;
        let (long, high, gap) = LINE;
        let start = middle - px(count * long + (count - 1.) * gap) / 2.;
        for (i, &look) in scene.looks.iter().enumerate() {
            let x = (start + px(i as f32 * (long + gap))).round();
            let at = (x, down(LINES_Y).round());
            let size = (px(long).round(), px(high).round().max(1.));
            fill(out, w, at, size, [62, 65, 70], shown * 0.9);
            let (tone, much) = match look {
                Look::Waiting => continue,
                Look::Done => (WHITE, 1.),
                Look::Active => (GREEN, scene.fills.get(i).copied().unwrap_or(0.)),
                Look::Slow => (AMBER, scene.fills.get(i).copied().unwrap_or(0.)),
                Look::Failed => (RED, 1.),
            };
            fill(out, w, at, (size.0 * clamp01(much), size.1), tone, shown);
        }

        let mut canvas = Canvas { buf: out, w, h };
        // The name draws together as it comes.
        let apart = px(11. + 7. * (1. - shown));
        let (name, size) = ("BHIPPI OS", px(26.));
        let wide = fonts.width(name, Face::Light, size, apart);
        let x = middle - wide / 2.;
        fonts.draw(&mut canvas, x, down(NAME_Y), name, Face::Light, size, WHITE, shown, apart);

        // What it is doing: a new line comes up from below.
        let status = scene.status;
        if status.line != self.said.0 {
            self.said = (status.line, scene.form.t);
        }
        let turn =
            if scene.still { 1. } else { ease_out((scene.form.t - self.said.1 + 0.03) / 0.25) };
        let tone = match status.look {
            Look::Slow => AMBER,
            Look::Failed => RED,
            _ => SOFT,
        };
        let y = down(STATUS_Y + 5. * (1. - turn));
        let (size, apart) = (px(15.4), px(0.4));
        let wide = fonts.width(status.line, Face::Small, size, apart);
        let x = middle - wide / 2.;
        let a = turn * shown;
        fonts.draw(&mut canvas, x, y, status.line, Face::Small, size, tone, a, apart);
        let x = middle + wide / 2. + px(11.);
        fonts.draw(&mut canvas, x, y, &status.time, Face::Small, px(14.2), DIM, a, 0.);
        if let Some(sentence) = scene.holding {
            let size = px(14.2);
            for (i, line) in
                fonts.wrap(sentence, Face::Small, size, px(SENTENCE_W), 2).iter().enumerate()
            {
                let x = middle - fonts.width(line, Face::Small, size, 0.) / 2.;
                let y = down(SENTENCE_Y + 18. * i as f32);
                fonts.draw(&mut canvas, x, y, line, Face::Small, size, SOFT, shown * 0.9, 0.);
            }
        }

        // In the corners: how many steps are done, and the version.
        let done = scene.looks.iter().filter(|&&look| look == Look::Done).count();
        let count = format!("{done:02} / {:02}", scene.looks.len());
        let version = format!("v{}", scene.version);
        let (size, y) = (px(12.8), down(CORNER.1));
        let apart = px(0.7);
        fonts.draw(
            &mut canvas,
            edge + px(CORNER.0),
            y,
            &count,
            Face::Small,
            size,
            DIM,
            shown,
            apart,
        );
        let wide = fonts.width(&version, Face::Small, size, apart);
        let x = w as f32 - edge - px(CORNER.0) - wide;
        fonts.draw(&mut canvas, x, y, &version, Face::Small, size, DIM, shown, apart);
    }
}

#[cfg(test)]
mod tests {
    use super::super::steps::{StepId, Steps};
    use super::*;

    fn still(card: &mut Card, steps: &Steps, now: f32, form: Moment) -> Vec<u8> {
        let mut out = vec![0u8; card.w * card.h * 4];
        let (looks, fills) = (steps.looks(now), steps.fills(now));
        let status = steps.status(now, false);
        let (still, words, holding, version) = (true, 1., None, "0.1.42");
        let scene = Scene {
            form,
            still,
            words,
            looks: &looks,
            fills: &fills,
            status: &status,
            holding,
            version,
        };
        card.draw(&mut out, 0, &scene);
        out
    }

    fn frame(card: &mut Card, steps: &Steps, now: f32, form: Moment, words: f32) -> Vec<u8> {
        let holding = steps.holding(now);
        let scene = Scene {
            form,
            still: false,
            words,
            looks: &steps.looks(now),
            fills: &steps.fills(now),
            status: &steps.status(now, steps.progress().0 == StepId::SHOWN.len()),
            holding: holding.as_deref(),
            version: "0.1.42",
        };
        let mut out = vec![0u8; card.w * card.h * 4];
        card.draw(&mut out, 0, &scene);
        out
    }

    #[test]
    fn with_animation_effects_off_a_new_line_of_words_is_there_at_once() {
        let mut steps = Steps::default();
        steps.begin(StepId::Data, 0.);
        // Where the status line stands, on a card whose clock stands still.
        let words = |card: &Card, frame: &[u8]| bright(card, frame, 0.40..0.60, 0.86..0.90);
        let mut card = Card::new(760, 453);
        let first = still(&mut card, &steps, 0.1, at(1.7));
        let first = words(&card, &first);
        let mut card = Card::new(760, 453);
        frame(&mut card, &steps, 0.1, at(1.7), 1.);
        let settled = frame(&mut card, &steps, 0.1, at(2.7), 1.);
        let settled = words(&card, &settled);
        assert!((first - settled).abs() < settled * 0.1, "{first} {settled}");
        // While with them on it fades in.
        let mut card = Card::new(760, 453);
        let fading = frame(&mut card, &steps, 0.1, at(1.7), 1.);
        assert!(words(&card, &fading) < first * 0.8);
    }

    fn at(t: f32) -> Moment {
        Moment { t, ..Moment::default() }
    }

    /// The average brightness of the card's part `x`, `y` (0 to 1).
    fn bright(card: &Card, frame: &[u8], x: std::ops::Range<f32>, y: std::ops::Range<f32>) -> f32 {
        let (w, h) = (card.w as f32, card.h as f32);
        let (mut sum, mut n) = (0., 0.);
        for row in (y.start * h) as usize..(y.end * h) as usize {
            for col in (x.start * w) as usize..(x.end * w) as usize {
                sum += frame[(row * card.w + col) * 4 + 1] as f32;
                n += 1.;
            }
        }
        sum / n
    }

    #[test]
    fn the_form_grows_from_a_spark_and_stays_clear_of_the_words() {
        let mut card = Card::new(470, 280);
        let steps = Steps::default();
        let first = frame(&mut card, &steps, 0., at(0.02), 0.);
        assert!(first.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
        // The first frame already has its green spark, on a dark card.
        let spark = bright(&card, &first, 0.48..0.52, 0.35..0.42);
        assert!(spark > 60., "{spark}");
        assert!(bright(&card, &first, 0. ..0.2, 0.7..1.) < 25.);
        for t in [1., 2., 3., 6., 30.] {
            let grown = frame(&mut card, &steps, 0., at(t), 0.);
            let form = bright(&card, &grown, 0.35..0.65, 0.2..0.6);
            assert!(form > 60., "{t}: {form}");
            let foot = bright(&card, &grown, 0.3..0.7, 0.84..0.96);
            assert!(foot < 45., "{t}: {foot}");
        }
    }

    #[test]
    fn the_mark_has_its_green_node_at_the_top_left() {
        let mut card = Card::new(470, 280);
        let form = Moment { t: 3., morph: 1., ..Moment::default() };
        let mark = frame(&mut card, &Steps::default(), 0., form, 0.);
        let greenest = mark
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(_, px)| px[1] as i32 - px[2].max(px[0]) as i32 > 70)
            .map(|(i, _)| (i % 470, i / 470))
            .collect::<Vec<_>>();
        assert!(greenest.len() > 40, "{}", greenest.len());
        assert!(greenest.iter().all(|&(x, y)| x < 235 && y < 90), "{greenest:?}");
    }

    #[test]
    fn at_the_end_nothing_is_left_over_the_app() {
        let mut card = Card::new(470, 280);
        let (w, h) = (600, 400);
        let body = |clear| Body { x: 0., y: 0., w: 600., h: 400., radius: 8., clear };
        let mut out = vec![7u8; w * h * 4];
        let form = |pass| Moment { t: 3., morph: 1., pass, ..Moment::default() };
        card.pass(&mut out, w, &form(0.3), body(0.));
        // The app is covered, but for the rounded corners.
        assert_eq!(out[3], 0);
        assert_eq!(out[(200 * w + 300) * 4 + 3], 255);
        card.pass(&mut out, w, &form(0.6), body(0.5));
        // Premultiplied: no colour is brighter than its alpha.
        assert!(out.as_chunks::<4>().0.iter().all(|p| p[..3].iter().all(|&c| c <= p[3])));
        card.pass(&mut out, w, &form(1.), body(1.));
        assert!(out.iter().all(|&v| v == 0));
    }

    /// Writes the card at several moments of a start-up to
    /// `BHIPPI_SHOT_DIR` (or the temp folder) for a look, and prints what a
    /// frame takes: `cargo test -p bhippi splash_pictures -- --ignored`.
    #[test]
    #[ignore = "writes pictures for a visual check"]
    fn splash_pictures() {
        let dir = std::env::var_os("BHIPPI_SHOT_DIR")
            .map_or_else(|| std::env::temp_dir().join("bhippi-splash"), std::path::PathBuf::from);
        std::fs::create_dir_all(&dir).unwrap();
        for (suffix, w, h) in [("", 760, 453), ("@2x", 1520, 906)] {
            let save = |name: &str, bgra: &[u8]| {
                let mut rgba = bgra.to_vec();
                rgba.as_chunks_mut::<4>().0.iter_mut().for_each(|px| px.swap(0, 2));
                let kind = image::ColorType::Rgba8;
                image::save_buffer(dir.join(format!("{name}{suffix}.png")), &rgba, w, h, kind)
                    .unwrap();
            };
            let made = std::time::Instant::now();
            let mut card = Card::new(w as usize, h as usize);
            println!("{w}: made in {:?}", made.elapsed());
            let mut steps = Steps::default();
            steps.begin(StepId::Data, 0.03);
            save("1-first", &frame(&mut card, &steps, 0.06, at(0.02), 0.));
            save("2-born", &frame(&mut card, &steps, 0.2, at(0.2), 0.3));
            steps.done(StepId::Data, 0.11, "");
            steps.done(StepId::Sessions, 0.4, "");
            steps.begin(StepId::Window, 0.4);
            let form = Moment { t: 0.75, done: 2., waves: vec![0.3], ..Moment::default() };
            save("3-window", &frame(&mut card, &steps, 0.9, form, 1.));
            save("4-later", &frame(&mut card, &steps, 1.7, at(1.7), 1.));
            steps.done(StepId::Window, 1.8, "");
            steps.done(StepId::Server, 1.8, "");
            let mut slow = steps.clone();
            slow.begin(StepId::Projects, 1.8);
            save("5-slow", &frame(&mut card, &slow, 5.6, at(5.6), 1.));
            slow.fail(StepId::Projects, "the database is locked by another program");
            save("6-failed", &frame(&mut card, &slow, 6., at(6.), 1.));
            StepId::ALL.into_iter().for_each(|id| steps.done(id, 2.3, ""));
            for (i, morph) in [0.3, 0.6, 0.8, 1.].into_iter().enumerate() {
                let form = Moment { t: 2.3, done: 7., morph, ..Moment::default() };
                save(&format!("7-mark-{i}"), &frame(&mut card, &steps, 2.3, form, 1.));
            }
            let started = std::time::Instant::now();
            for i in 0..60 {
                frame(&mut card, &steps, 2.3, at(1. + i as f32 / 60.), 1.);
            }
            println!("{w}: {:?} a frame", started.elapsed() / 60);
        }
    }
}
