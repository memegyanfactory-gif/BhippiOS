//! Hair whose every strand is known: how much of it is found, how close the
//! lines lie, and how much is made up.

use bhippi_media::field::Field;
use bhippi_media::geo::{P, add, dot, from_line, length, mul, side, sub, unit};
use bhippi_media::matte::{Look, Sides};
use bhippi_media::planes::{Planes, depth};
use bhippi_media::strand::{self, Lines, Strand, Zone};

/// Numbers that look thrown but are the same each time.
pub struct Dice(pub u64);

impl Dice {
    /// From 0 to 1.
    pub fn next(&mut self) -> f64 {
        self.0 =
            self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as f64) / f64::from(1u32 << 31)
    }

    pub fn from(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.next()
    }

    /// A bell round 0 with a width of 1.
    pub fn bell(&mut self) -> f64 {
        (-2.0 * self.next().max(1e-12).ln()).sqrt() * (std::f64::consts::TAU * self.next()).cos()
    }
}

/// One true hair: its line, and how thick it is at its root.
pub struct Hair {
    pub line: Vec<P>,
    pub wide: f64,
}

pub struct Scene {
    pub is: Planes,
    /// The same without the loose hairs.
    pub bare: Planes,
    pub deep: Field,
    pub hairs: Vec<Hair>,
    /// How much of each pixel loose hairs cover.
    pub on: Field,
}

/// Dark hair before a lit wall with bumps, over a dark shoulder on which the
/// same hair shines; loose strands stand off its edge.
pub fn scene(seed: u64, many: usize) -> Scene {
    let (w, h) = (560usize, 640usize);
    let mut dice = Dice(seed);
    let edge = |y: f64| 380.0 + 25.0 * (y / 70.0).sin();
    let inside: Vec<bool> =
        (0..w * h).map(|i| (i % w) as f64 + 0.5 > edge((i / w) as f64 + 0.5)).collect();
    let deep = Field { w, h, v: depth(&inside, w, h) };
    // The ground: bumps on the wall, folds on the shoulder.
    let bumps: Vec<[f64; 4]> = (0..90)
        .map(|_| {
            [
                dice.from(0.0, 560.0),
                dice.from(0.0, 640.0),
                dice.from(12.0, 40.0),
                dice.from(-8.0, 8.0),
            ]
        })
        .collect();
    let streaks: Vec<f64> = (0..w).map(|_| dice.bell()).collect();
    let shoulder = |x: f64, y: f64| y > 520.0 - x * 0.3;
    let mut bare = Planes::new(w, h);
    for (i, inside) in inside.iter().enumerate() {
        let (x, y) = ((i % w) as f64 + 0.5, (i / w) as f64 + 0.5);
        let bump: f64 = bumps
            .iter()
            .map(|b| {
                b[3] * (-((x - b[0]).powi(2) + (y - b[1]).powi(2)) / (2.0 * b[2] * b[2])).exp()
            })
            .sum();
        let c = if *inside {
            let s = streaks[((x - edge(y) + 30.0) as usize).min(w - 1)];
            [44.0, 32.0, 24.0].map(|c| c + s * 9.0 + if s > 1.3 { 40.0 } else { 0.0 })
        } else if shoulder(x, y) {
            [66.0, 50.0, 44.0].map(|c| c + bump * 0.6)
        } else {
            [208.0, 203.0, 189.0].map(|c| c - x * 0.02 + bump)
        };
        bare.put(i, c.map(|c| c as f32));
    }
    // Hairs from the edge, most of them the way the hair falls.
    let mut hairs = Vec::new();
    while hairs.len() < many {
        let y = dice.from(15.0, 610.0);
        let mut p = [edge(y) + 3.0, y];
        let mut turn =
            if dice.next() < 0.85 { dice.from(98.0, 150.0) } else { dice.from(90.0, 255.0) }
                .to_radians();
        let (bend, more) = (dice.from(-0.009, 0.009), dice.from(-0.00006, 0.00006));
        let long = dice.from(35.0, 190.0);
        let mut line = vec![p];
        for i in 0..(long / 2.0) as usize {
            turn += (bend + more * i as f64 * 2.0) * 2.0;
            p = add(p, [turn.cos() * 2.0, turn.sin() * 2.0]);
            line.push(p);
        }
        hairs.push(Hair { line, wide: 0.12 + 0.75 * dice.next().powi(2) });
    }
    // Drawn by asking 36 places in each pixel, then seen through a lens.
    let mut on = Field::new(w, h);
    for hair in &hairs {
        let mut own = std::collections::HashMap::new();
        let long = length(&hair.line, false);
        for (k, v) in hair.line.windows(2).enumerate() {
            let wide = hair.wide * (1.0 - k as f64 * 2.0 / long).max(0.0).sqrt();
            let (x, y) = (v[0][0] as i64, v[0][1] as i64);
            for y in (y - 4).max(0)..(y + 5).min(h as i64) {
                for x in (x - 4).max(0)..(x + 5).min(w as i64) {
                    for s in 0..36 {
                        let q = [
                            x as f64 + (f64::from(s % 6) + 0.5) / 6.0,
                            y as f64 + (f64::from(s / 6) + 0.5) / 6.0,
                        ];
                        let d = from_line(q, v, false).0;
                        let c = ((wide / 2.0 - d) * 6.0 + 0.5).clamp(0.0, 1.0);
                        if c > 0.0 {
                            let o = own.entry((y as usize * w + x as usize, s)).or_insert(0f64);
                            *o = o.max(c);
                        }
                    }
                }
            }
        }
        let mut share = std::collections::HashMap::new();
        own.into_iter().for_each(|((i, _), c)| *share.entry(i).or_insert(0f64) += c / 36.0);
        share.into_iter().for_each(|(i, c)| on.v[i] = 1.0 - (1.0 - on.v[i]) * (1.0 - c as f32));
    }
    let on = on.blurred(0.5);
    let mut is = bare.clone();
    for i in 0..w * h {
        let (x, y) = ((i % w) as f64 + 0.5, (i / w) as f64 + 0.5);
        let (a, b) = (on.v[i], bare.px(i));
        let own = if inside[i] {
            b
        } else if shoulder(x, y) {
            [122.0, 104.0, 95.0]
        } else {
            [50.0, 36.0, 28.0]
        };
        is.put(
            i,
            std::array::from_fn(|k| {
                (b[k] * (1.0 - a) + own[k] * a + dice.bell() as f32).clamp(0.0, 255.0).round()
            }),
        );
    }
    Scene { is, bare, deep, hairs, on }
}

/// What the finder finds, looked for as the roto tool looks.
pub fn found(s: &Scene, reach: f32, rounds: usize) -> Vec<Strand> {
    let sides = Sides::of(&s.is, &s.deep, 3.0, 3.0);
    let grain = strand::grain(&s.is, |i| s.deep.v[i] < -4.0);
    let (w, h) = (s.is.w, s.is.h);
    let near: Vec<usize> =
        (0..w * h).filter(|i| s.deep.v[*i] < 0.0 && s.deep.v[*i] > -reach).step_by(7).collect();
    let mean = |k: usize| {
        let mut m = [0f32; 3];
        near.iter().for_each(|i| {
            (0..3).for_each(|n| m[n] += sides.colour(k, i % w, i / w)[n] / near.len() as f32)
        });
        m
    };
    let mix = strand::mixes(mean(0), mean(1), &grain)[4];
    let look = Look::of(&s.is, &s.deep, &sides, mix.of, reach);
    Lines::every(&look.seen, &Zone { deep: &s.deep, reach, only: None }, Vec::new(), rounds, 3.0)
}

/// Places along lines, one each 2 pixels, with their direction.
fn places(line: &[P]) -> Vec<(P, P)> {
    line.windows(2).map(|v| (mul(add(v[0], v[1]), 0.5), unit(sub(v[1], v[0])))).collect()
}

/// How much of `these` lies on `those`, and how far off it is there.
fn on(these: &[(P, P)], those: &[(P, P)]) -> (f64, f64) {
    let (mut n, mut off) = (0usize, 0.0);
    for (p, d) in these {
        let best = those
            .iter()
            .filter(|(q, _)| (q[0] - p[0]).abs() < 2.5 && (q[1] - p[1]).abs() < 2.5)
            .filter(|(_, e)| dot(*d, *e).abs() > 0.93)
            .map(|(q, e)| dot(sub(*p, *q), side(*e)).abs())
            .fold(f64::MAX, f64::min);
        if best < 1.2 {
            (n, off) = (n + 1, off + best);
        }
    }
    (n as f64 / these.len().max(1) as f64, off / n.max(1) as f64)
}

#[test]
fn single_hairs_are_found_and_few_are_made_up() {
    const REACH: f32 = 90.0;
    for (seed, many) in [(3, 60), (8, 150)] {
        let s = scene(seed, many);
        if let Ok(to) = std::env::var("BHIPPI_SHOW") {
            let mut p = bhippi_media::canvas::blank(s.is.w, s.is.h, [0, 0, 0, 255]);
            (0..p.px.len()).for_each(|i| (0..3).for_each(|k| p.px[i][k] = s.is.c[k][i] as u8));
            std::fs::write(format!("{to}/hair-{many}.png"), bhippi_media::files::png(&p).unwrap())
                .unwrap();
        }
        let t = std::time::Instant::now();
        let got = found(&s, REACH, 3);
        let ms = t.elapsed().as_millis();
        let out = |p: P| {
            let d = s.deep.at(p[0], p[1]);
            d < -4.0 && d > -REACH + 3.0 && p[1] > 3.0 && p[1] < 637.0
        };
        let true_ones = |lo: f64, hi: f64| -> Vec<(P, P)> {
            let all = s.hairs.iter().flat_map(|h| {
                let n = h.line.len() as f64;
                places(&h.line)
                    .into_iter()
                    .enumerate()
                    .map(move |(i, p)| (p, h.wide * (1.0 - i as f64 / n).max(0.0).sqrt()))
            });
            all.filter(|((p, _), w)| out(*p) && (lo..hi).contains(w)).map(|v| v.0).collect()
        };
        let seen: Vec<(P, P)> =
            got.iter().flat_map(|s| places(&s.line)).filter(|(p, _)| out(*p)).collect();
        let all = true_ones(0.0, 9.0);
        let (is, off) = on(&all, &seen);
        let (real, _) = on(&seen, &all);
        println!(
            "{many} hairs, {} px: {} strands, {} px in {ms} ms; found {:.0} % ({:.2} px off), thin {:.0} %, middle {:.0} %, thick {:.0} %; real {:.0} %",
            all.len() * 2,
            got.len(),
            seen.len() * 2,
            is * 100.0,
            off,
            on(&true_ones(0.0, 0.2), &seen).0 * 100.0,
            on(&true_ones(0.2, 0.4), &seen).0 * 100.0,
            on(&true_ones(0.4, 9.0), &seen).0 * 100.0,
            real * 100.0
        );
        // How well the picture is explained by them.
        let cover = strand::cover(&got, s.is.w, s.is.h);
        let (mut miss, mut much, mut have) = (0.0, 0.0, 0.0);
        for i in (0..cover.len()).filter(|i| out([(i % s.is.w) as f64, (i / s.is.w) as f64])) {
            let d = s.on.v[i] - cover[i];
            (miss, much, have) = (miss + d.max(0.0), much + (-d).max(0.0), have + s.on.v[i]);
        }
        println!(
            "   of what hairs cover {:.0} % is missing, {:.0} % too much",
            miss / have * 100.0,
            much / have * 100.0
        );
        for (name, dark) in [("wall", false), ("shoulder", true)] {
            let (mut a, mut b) = (0.0, 0.0);
            for i in (0..cover.len()).filter(|i| {
                (s.bare.c[0][*i] < 120.0) == dark && out([(i % s.is.w) as f64, (i / s.is.w) as f64])
            }) {
                (a, b) = (a + s.on.v[i], b + cover[i]);
            }
            println!("   {name}: true cover {a:.0}, found {b:.0}");
            // Before a lit wall as much hair is drawn as there is.
            assert!(
                dark || (b - a).abs() < 0.1 * a,
                "{many} hairs before the {name}: true cover {a:.0}, found {b:.0}"
            );
        }
        // Measured on 2026-12-26: 75 and 82 % found, 90 and 97 % real, 0.13 and
        // 0.18 px off. The rest lies over other hairs or is too faint to see.
        let least = if many < 100 { [0.70, 0.86] } else { [0.78, 0.93] };
        assert!(
            is > least[0] && real > least[1] && off < 0.25,
            "{many} hairs: found {is:.2}, real {real:.2}, {off:.2} px off"
        );
    }
}
