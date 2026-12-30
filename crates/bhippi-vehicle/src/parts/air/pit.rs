//! Cockpits: tubs, consoles full of switches, panels with screens and
//! dials, head-up displays, sticks, yokes, pedals, throttles, and seats.

use std::f64::consts::{PI, TAU};

use super::hold::Room;
use super::{rod, round_box, slab, stick};
use crate::air::{Eject, Pit};
use crate::flight::{self, Dial};
use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;
use crate::parts::soft::Face;
use crate::parts::trim::{mat, outward};
use crate::shop::Shop;

/// Part of the instruments' picture on a flat place, `out` in front of it.
fn page(f: &Face, size: [f64; 2], px: [f64; 4], out: f64) -> Geo {
    let mut g = grid(1, 1, Mat::Avionics, |i, j| {
        f.put(v((i as f64 - 0.5) * size[0], (j as f64 - 0.5) * size[1], out))
    });
    for j in 0..2 {
        for i in 0..2 {
            let y = px[1] + px[3] * (1.0 - j as f64);
            g.uv[j * 2 + i] = [(px[0] + px[2] * i as f64) / flight::WIDE, y / flight::HIGH];
        }
    }
    g.shaded(30.0)
}

/// A flat piece on a face: its middle, width, height, thickness, corners.
/// Its back is not there: it lies on something.
fn plate(f: &Face, at: V, size: [f64; 3], r: f64, m: Mat) -> Geo {
    let long = size[0].max(size[1]);
    let h = size[2] / 2.0;
    let e = (size[2] * 0.2).min(0.004);
    // A key or a mark is too small for round corners.
    let plain = long < 0.06 && r < 0.0045 && size[2] < 0.012;
    let ring = |out: f64, less: f64| -> Vec<V> {
        let (a, b) = (size[0] - less * 2.0, size[1] - less * 2.0);
        let line = if plain {
            let (a, b) = (a / 2.0, b / 2.0);
            vec![[a, b], [-a, b], [-a, -b], [a, -b]]
        } else {
            round_box(a, b, (r - less).max(0.0002), if long < 0.045 { 1 } else { 2 })
        };
        line.iter().map(|p| f.put(at + v(p[0], p[1], out))).collect()
    };
    let mut rings = vec![ring(-h, 0.0)];
    if long > 0.014 {
        rings.push(ring(h - e, 0.0));
    }
    rings.push(ring(h, e.min(long * 0.1)));
    let g = loft(&rings, [false, true], m);
    let g = if g.face_normal(g.q[g.q.len() - 1]).dot(f.out()) < 0.0 { g.flipped() } else { g };
    g.shaded(40.0)
}

/// A screen in its frame, with keys round it if asked for.
fn screen(f: &Face, at: V, size: [f64; 2], px: [f64; 4], keys: bool) -> Geo {
    let f = Face { at: f.put(at), ..*f };
    let [w, h] = size;
    let e = if keys { 0.017 } else { 0.009 };
    let mut g =
        plate(&f, v(0.0, 0.0, 0.006), [w + e * 2.0, h + e * 2.0, 0.020], 0.007, Mat::Plastic);
    g.add(page(&f, size, px, 0.0166));
    // A thin raised edge round the picture.
    for (x, y, a, b) in [
        (0.0, h / 2.0 + 0.0015, w + 0.006, 0.003),
        (0.0, -h / 2.0 - 0.0015, w + 0.006, 0.003),
        (w / 2.0 + 0.0015, 0.0, 0.003, h),
        (-w / 2.0 - 0.0015, 0.0, 0.003, h),
    ] {
        g.add(plate(&f, v(x, y, 0.0168), [a, b, 0.003], 0.0008, Mat::Dark));
    }
    if keys {
        for k in 0..5 {
            let t = (f64::from(k) - 2.0) / 4.4;
            for s in [1.0, -1.0] {
                let q = [0.0105, 0.0080, 0.005];
                g.add(plate(&f, v(t * w, s * (h / 2.0 + e * 0.55), 0.0175), q, 0.002, Mat::Tone1));
                g.add(plate(
                    &f,
                    v(s * (w / 2.0 + e * 0.55), t * h, 0.0175),
                    [q[1], q[0], q[2]],
                    0.002,
                    Mat::Tone1,
                ));
            }
        }
        for (x, y) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
            g.add(turner(
                &f,
                v(x * (w / 2.0 + e * 0.45), y * (h / 2.0 + e * 0.45), 0.016),
                0.0058,
                0.010,
                Mat::Plastic,
            ));
        }
    }
    g
}

/// A small knob with a line on it.
fn turner(f: &Face, at: V, r: f64, high: f64, m: Mat) -> Geo {
    let (o, d) = (f.put(at), f.out());
    let mut g = rod(
        o,
        o + d,
        &[
            (0.0, r * 1.25, m),
            (high * 0.20, r * 1.18, m),
            (high * 0.23, r, m),
            (high * 0.93, r * 0.91, m),
            (high, r * 0.78, m),
            (high, 0.0, m),
        ],
        if r > 0.009 { 14 } else { 10 },
    );
    let top = Face { at: o + d * (high + 0.0002) + f.up * (r * 0.35), ..*f };
    g.add(plate(&top, V::default(), [r * 0.22, r * 0.8, 0.0008], r * 0.05, Mat::Plate));
    g
}

/// A little lever that goes up and down.
fn toggle(f: &Face, at: V, up: bool) -> Geo {
    let (o, d) = (f.put(at), f.out());
    let way = (d + f.up * if up { 0.42 } else { -0.42 }).unit();
    let mut g = rod(
        o,
        o + d,
        &[(0.0, 0.0051, Mat::Steel), (0.0028, 0.0046, Mat::Steel), (0.0042, 0.0, Mat::Steel)],
        6,
    );
    let a = o + d * 0.003;
    g.add(rod(
        a,
        a + way,
        &[(0.0, 0.0013, Mat::Satin), (0.0125, 0.0025, Mat::Satin), (0.0150, 0.0, Mat::Satin)],
        6,
    ));
    g
}

/// A round instrument with its rim.
fn round(f: &Face, at: V, r: f64, d: Dial) -> Geo {
    let f = Face { at: f.put(at), ..*f };
    let (o, out) = (f.at, f.out());
    let mut g = plate(&f, v(0.0, 0.0, 0.001), [r * 2.34, r * 2.34, 0.006], r * 0.34, Mat::Plastic);
    g.add(rod(
        o,
        o + out,
        &[
            (0.003, r * 1.10, Mat::Plastic),
            (0.0085, r * 1.07, Mat::Plastic),
            (0.0100, r * 1.02, Mat::Plastic),
            (0.0085, r * 0.97, Mat::Dark),
            (0.0050, r * 0.94, Mat::Dark),
        ],
        28,
    ));
    let px = flight::dial(d);
    let face =
        rod(o, o + out, &[(0.0052, r * 0.95, Mat::Avionics), (0.0052, 0.0, Mat::Avionics)], 28);
    g.add(face.laid(|p| {
        let q = p - o;
        let (x, y) = (q.dot(f.right) / (r * 1.90), q.dot(f.up) / (r * 1.90));
        [
            (px[0] + px[2] * (0.5 + x * 0.94)) / flight::WIDE,
            (px[1] + px[3] * (0.5 - y * 0.94)) / flight::HIGH,
        ]
    }));
    for k in 0..4 {
        let a = f64::from(k) * PI / 2.0 + PI / 4.0;
        let q = f.put(v(a.cos() * r * 1.42, a.sin() * r * 1.42, 0.004));
        g.add(rod(
            q,
            q + out,
            &[
                (0.0, r * 0.085, Mat::Steel),
                (0.0014, r * 0.075, Mat::Steel),
                (0.0014, 0.0, Mat::Steel),
            ],
            6,
        ));
    }
    g
}

/// A panel of labels with its switches, knobs and lit keys.
fn board(f: &Face, at: V, size: [f64; 2], kind: usize, chance: &mut Chance) -> Geo {
    let [w, h] = size;
    let f = Face { at: f.put(at), ..*f };
    let mut g = plate(&f, V::default(), [w, h, 0.008], 0.003, Mat::Plastic);
    g.add(page(&f, [w - 0.005, h - 0.004], flight::labels(kind), 0.0043));
    let y = (0.5 - 38.0 / 64.0) * h;
    let big = h * 0.13;
    for i in 0..6 {
        let x = ((24.0 + 41.6 * f64::from(i)) / 256.0 - 0.5) * w;
        let c = chance.next();
        let o = v(x, y, 0.0040);
        if c < 0.55 {
            g.add(toggle(&f, o, chance.next() > 0.35));
        } else if c < 0.80 {
            g.add(turner(&f, o, big.clamp(0.004, 0.0075), 0.011, Mat::Plastic));
        } else {
            let m = if c < 0.88 { Mat::LedAmber } else { Mat::Glow };
            g.add(plate(
                &f,
                o + v(0.0, 0.0, 0.0010),
                [w * 0.052, h * 0.20, 0.006],
                0.0015,
                Mat::Dark,
            ));
            g.add(plate(&f, o + v(0.0, 0.0, 0.0040), [w * 0.040, h * 0.05, 0.001], 0.0004, m));
        }
    }
    for x in [1.0, -1.0] {
        g.add(rod(
            f.put(v(x * (w / 2.0 - 0.006), h * 0.36, 0.004)),
            f.put(v(x * (w / 2.0 - 0.006), h * 0.36, 1.0)),
            &[(0.0, 0.0030, Mat::Steel), (0.0012, 0.0026, Mat::Steel), (0.0012, 0.0, Mat::Steel)],
            6,
        ));
    }
    g
}

/// A field of keys.
fn keypad(f: &Face, at: V, size: [f64; 2], n: [usize; 2]) -> Geo {
    let f = Face { at: f.put(at), ..*f };
    let mut g = plate(&f, V::default(), [size[0], size[1], 0.010], 0.004, Mat::Plastic);
    let (dx, dy) = (size[0] / (n[0] as f64 + 0.25), size[1] / (n[1] as f64 + 0.25));
    for i in 0..n[0] {
        for j in 0..n[1] {
            let q = v(
                (i as f64 - (n[0] as f64 - 1.0) / 2.0) * dx,
                (j as f64 - (n[1] as f64 - 1.0) / 2.0) * dy,
                0.0062,
            );
            g.add(plate(&f, q, [dx * 0.74, dy * 0.70, 0.005], 0.002, Mat::Tone1));
        }
    }
    g
}

/// A readout: a dark glass with a line of light in it.
fn readout(f: &Face, at: V, size: [f64; 2], m: Mat) -> Geo {
    let f = Face { at: f.put(at), ..*f };
    let mut g = plate(&f, V::default(), [size[0], size[1], 0.006], 0.002, Mat::Gloss);
    let n = ((size[0] / size[1] / 0.75) as usize).clamp(2, 6);
    for k in 0..n {
        let x = (k as f64 - (n as f64 - 1.0) / 2.0) * size[0] * 0.86 / n as f64;
        let w = size[0] * 0.5 / n as f64;
        // Digits as small strokes.
        for y in [0.26, 0.0, -0.26] {
            g.add(plate(&f, v(x, y * size[1], 0.0032), [w, size[1] * 0.07, 0.0006], 0.0002, m));
        }
        for s in [1.0, -1.0] {
            let h = if (k + s as usize).is_multiple_of(3) { 0.24 } else { 0.50 };
            g.add(plate(
                &f,
                v(x + s * w * 0.55, 0.0, 0.0032),
                [w * 0.16, size[1] * h, 0.0006],
                0.0002,
                m,
            ));
        }
    }
    g
}

/// A grip that a hand closes round: rings from its foot to its head, each
/// (up, forward, half width, half depth).
fn grip(at: V, up: V, fore: V, rings: &[[f64; 4]], m: Mat) -> Geo {
    let side = up.cross(fore).unit();
    let n = 14;
    let line: Vec<V> = rings.iter().map(|r| at + up * r[0] + fore * r[1]).collect();
    let fine = Line::new(spline(&line, &[], false, 4));
    let stops: Vec<f64> = line.iter().map(|p| fine.nearest(*p).0).collect();
    let of = |k: usize, s: f64| {
        let l: Vec<(f64, f64)> = stops.iter().zip(rings).map(|(a, r)| (*a, r[k])).collect();
        through(&l, s)
    };
    let steps = (rings.len() - 1) * 3;
    let all: Vec<Vec<V>> = (0..=steps)
        .map(|j| {
            let s = fine.length() * j as f64 / steps as f64;
            let (p, a, b) = (fine.along(s), of(2, s), of(3, s));
            (0..n)
                .map(|i| {
                    let q = i as f64 / n as f64 * TAU;
                    let (c, d) = (q.cos(), q.sin());
                    let e = |x: f64| x.signum() * x.abs().powf(0.86);
                    p + side * (e(c) * a) + fore * (e(d) * b)
                })
                .collect()
        })
        .collect();
    outward(loft(&all, [true, true], m)).shaded(50.0)
}

/// A pilot's stick: its boot, its tube, a grip full of buttons.
fn control(foot: V, hand: V, m: Mat) -> Geo {
    let mut g = Geo::default();
    // The boot: folds of rubber.
    let mut boot = Vec::new();
    for k in 0..5 {
        let t = f64::from(k) / 5.0;
        let r = mix(0.066, 0.022, t);
        boot.push((0.055 * t, r, Mat::Rubber));
        boot.push((0.055 * t + 0.006, r * 0.97, Mat::Rubber));
        boot.push((0.055 * t + 0.0075, r * 0.86, Mat::Rubber));
    }
    boot.push((0.060, 0.0, Mat::Rubber));
    g.add(rod(foot, foot + Y, &boot, 20));
    let up = (hand - foot).unit();
    let bend = foot.lerp(hand, 0.62) + Z * ((hand - foot).len() * 0.05);
    g.add(
        tube(&spline(&[foot + Y * 0.02, bend, hand], &[], false, 6), 0.0125, 12, Mat::Tone2)
            .shaded(60.0),
    );
    g.add(head(hand, (up + v(0.0, 0.8, 0.12)).unit(), m));
    g
}

/// The grip of a stick with its hats, trigger and buttons.
fn head(at: V, up: V, m: Mat) -> Geo {
    let fore = (Z - up * Z.dot(up)).unit();
    let side = up.cross(fore).unit();
    let mut g = grip(
        at,
        up,
        fore,
        &[
            [-0.008, 0.0, 0.0150, 0.0165],
            [0.000, 0.0, 0.0225, 0.0270],
            [0.010, 0.0, 0.0205, 0.0245],
            [0.034, 0.002, 0.0175, 0.0215],
            [0.062, 0.005, 0.0180, 0.0220],
            [0.088, 0.004, 0.0165, 0.0200],
            [0.104, 0.002, 0.0200, 0.0225],
            [0.124, -0.002, 0.0240, 0.0240],
            [0.142, -0.006, 0.0225, 0.0190],
        ],
        m,
    );
    // The trigger, in front.
    let t = at + up * 0.094 + fore * 0.022;
    let path: Vec<V> = (0..=6)
        .map(|k| {
            let q = f64::from(k) / 6.0;
            t + up * (0.010 - 0.030 * q) + fore * (0.004 + 0.007 * (q * PI).sin())
        })
        .collect();
    let ups = vec![fore; path.len()];
    g.add(
        outward(sweep(&path, Some(&ups), &bar_section(0.010, 0.0045, 0.0016), Mat::Tone4))
            .shaded(50.0),
    );
    // Hats and buttons on its face towards the pilot.
    let back = (-fore * 0.86 + up * 0.5).unit();
    for (x, y, r, k) in [
        (0.0095, 0.131, 0.0050, 0),
        (-0.0095, 0.131, 0.0050, 1),
        (0.0, 0.112, 0.0045, 2),
        (0.0115, 0.108, 0.0032, 1),
        (-0.0115, 0.108, 0.0032, 0),
    ] {
        let o = at + up * y + side * x - fore * 0.0195;
        let stuff = [Mat::Tone2, Mat::Tone4, Mat::Tone1][k];
        g.add(rod(
            o - back * 0.004,
            o + back,
            &[
                (0.0, r * 1.15, Mat::Dark),
                (0.0045, r * 1.1, Mat::Dark),
                (0.005, r * 0.55, stuff),
                (0.0085, r * 0.55, stuff),
                (0.0100, r, stuff),
                (0.0125, r * 0.86, stuff),
                (0.0118, 0.0, stuff),
            ],
            12,
        ));
    }
    // A rest for the hand at its foot.
    g.add(slab(
        &round_box(0.040, 0.030, 0.012, 3),
        at + up * 0.012 - fore * 0.014,
        side,
        fore,
        0.007,
        m,
    ));
    g
}

/// Two pedals on their bar.
fn pedals(at: V, wide: f64, m: Mat) -> Geo {
    let mut g = Geo::default();
    for s in [1.0, -1.0] {
        let p = at + X * (s * wide);
        let up = v(0.0, 0.94, 0.34).unit();
        let out = X.cross(up);
        g.add(slab(&round_box(0.092, 0.150, 0.016, 3), p, X, up, 0.010, m));
        for k in 0..5 {
            let q = p + up * (0.024 * f64::from(k) - 0.048) + out * 0.006;
            g.add(slab(&round_box(0.078, 0.006, 0.002, 1), q, X, up, 0.004, Mat::Rubber));
            g.add(slab(
                &round_box(0.078, 0.006, 0.002, 1),
                q - out * 0.012,
                X,
                up,
                0.004,
                Mat::Rubber,
            ));
        }
        let foot = p - up * 0.075 + Z * 0.012;
        g.add(stick(foot, foot + v(0.0, 0.02, 0.24), 0.012, 10, Mat::Steel));
        g.add(stick(foot - X * 0.055, foot + X * 0.055, 0.009, 10, Mat::Steel));
        g.add(stick(p + up * 0.05 + Z * 0.008, p + up * 0.02 + Z * 0.16, 0.006, 8, Mat::Steel));
    }
    let bar = at + v(0.0, -0.055, 0.25);
    g.add(stick(bar - X * (wide + 0.07), bar + X * (wide + 0.07), 0.014, 12, Mat::Steel));
    g
}

/// A quadrant with levers in slots.
fn quadrant(f: &Face, at: V, size: [f64; 2], levers: &[(f64, f64, Mat, u8)]) -> Geo {
    let f = Face { at: f.put(at), ..*f };
    let [w, h] = size;
    // Its top is an arch.
    let n = 12;
    let rows: Vec<Vec<V>> = (0..=n)
        .map(|k| {
            let t = f64::from(k) / f64::from(n) * 2.0 - 1.0;
            let up = 0.034 * (1.0 - t * t).max(0.0).sqrt().powf(0.8);
            [
                (-0.5, -0.006),
                (-0.5, up - 0.003),
                (-0.47, up),
                (0.47, up),
                (0.5, up - 0.003),
                (0.5, -0.006),
            ]
            .iter()
            .map(|(x, z)| f.put(v(x * w, t * h / 2.0, *z)))
            .collect()
        })
        .collect();
    let mut g = outward(loft(&rows, [true, true], Mat::Plastic)).shaded(45.0);
    for (x, t, m, kind) in levers {
        let a = t * 0.9;
        let way = (f.out() * a.cos() + f.up * a.sin()).unit();
        let o = f.put(v(x * w, 0.0, 0.0));
        // Its slot.
        for k in 0..6 {
            let q = (f64::from(k) + 0.5) / 6.0 * 1.5 - 0.75;
            let z = 0.034 * (1.0 - q * q).max(0.0).sqrt().powf(0.8) + 0.0006;
            g.add(plate(
                &f,
                v(x * w, q * h / 2.0, z),
                [0.0045, h * 0.125, 0.0012],
                0.001,
                Mat::Dark,
            ));
        }
        let top = o + way * 0.105;
        g.add(slab(
            &round_box(0.012, 0.105, 0.003, 1),
            o.lerp(top, 0.5),
            f.up,
            way,
            0.0035,
            Mat::Satin,
        ));
        match kind {
            0 => {
                // A cross bar that fits a hand.
                let s = f.right * 0.017;
                g.add(rod(
                    top - s,
                    top + s,
                    &[
                        (0.0, 0.0, *m),
                        (0.0, 0.0105, *m),
                        (0.003, 0.0130, *m),
                        (0.031, 0.0130, *m),
                        (0.034, 0.0105, *m),
                        (0.034, 0.0, *m),
                    ],
                    14,
                ));
            }
            1 => g.add(blob([0.024, 0.024, 0.024], 2.2, 5, *m).shaded(60.0).at(top)),
            _ => g.add(rod(
                top - f.right * 0.007,
                top + f.right,
                &[
                    (0.0, 0.0, *m),
                    (0.0, 0.014, *m),
                    (0.002, 0.016, *m),
                    (0.012, 0.016, *m),
                    (0.014, 0.014, *m),
                    (0.014, 0.0, *m),
                ],
                16,
            )),
        }
    }
    g
}

/// The throttle of a fighter, for the whole hand.
fn throttle(f: &Face, at: V, m: Mat) -> Geo {
    let f = Face { at: f.put(at), ..*f };
    let mut g = plate(&f, v(0.0, 0.0, 0.004), [0.088, 0.260, 0.014], 0.010, Mat::Plastic);
    g.add(plate(&f, v(0.0, 0.0, 0.0114), [0.016, 0.230, 0.002], 0.005, Mat::Dark));
    let o = f.put(v(0.0, 0.020, 0.0));
    let (up, fore) = (f.out(), f.up);
    g.add(slab(&round_box(0.030, 0.075, 0.004, 1), o + up * 0.040, fore, up, 0.010, Mat::Satin));
    let c = o + up * 0.078;
    let rings = [
        [-0.030, -0.006, 0.026, 0.040],
        [-0.022, -0.004, 0.034, 0.054],
        [0.000, 0.000, 0.036, 0.060],
        [0.018, 0.004, 0.033, 0.054],
        [0.028, 0.006, 0.022, 0.038],
    ];
    g.add(grip(c, up, fore, &rings, m));
    let front = c + fore * 0.052;
    for (x, y, r, k) in [
        (0.018, 0.012, 0.0050, 0),
        (-0.004, 0.014, 0.0050, 1),
        (0.010, -0.008, 0.0055, 2),
        (-0.016, -0.006, 0.0042, 0),
    ] {
        let q = front + f.right * x + up * y;
        let stuff = [Mat::Tone1, Mat::Tone2, Mat::Tone4][k];
        g.add(rod(
            q - fore * 0.006,
            q + fore,
            &[
                (0.0, r, Mat::Dark),
                (0.009, r, Mat::Dark),
                (0.010, r * 0.7, stuff),
                (0.015, r * 0.8, stuff),
                (0.017, r * 0.5, stuff),
                (0.017, 0.0, stuff),
            ],
            10,
        ));
    }
    g
}

/// The hood over an instrument panel: from its lip forward to the glass.
fn hood(top: V, half: f64, front: f64, share: f64, rise: f64, lip: f64, m: Mat) -> Geo {
    let long = (front - top.z).max(0.10);
    let (nu, nv) = (20, 12);
    let g = grid(nu, nv, m, |i, j| {
        let u = i as f64 / nu as f64 * 2.0 - 1.0;
        let (z, y, k) = match j {
            // Under the lip, round it, then forward.
            0 => (0.030, -0.020, 1.0),
            1 => (0.018 - lip, -0.020, 1.0),
            2 => (0.002 - lip, -0.012, 1.01),
            3 => (-lip, 0.000, 1.01),
            4 => (0.008 - lip, 0.012, 1.01),
            _ => {
                let t = (j - 4) as f64 / (nv - 4) as f64;
                (
                    mix(0.008 - lip, long, t),
                    0.012 + rise * (t * 1.6 * PI / 2.0).sin() * (1.0 - t * 0.5),
                    mix(1.01, share, t * t),
                )
            }
        };
        // It bends down at the sides.
        let side = 0.030 * u * u + 0.055 * u.powi(8);
        v(top.x + u * half * k, top.y + y - side, top.z + z)
    });
    let mid = g.q[(nv - 3) * nu + nu / 2];
    let g = if g.face_normal(mid).y < 0.0 { g.flipped() } else { g };
    g.shaded(50.0)
}

/// The glass that a fighter's pilot looks through at the figures.
fn hud(at: V) -> Geo {
    let f = Face::new(at + v(0.0, 0.118, -0.020), 24.0, 0.0);
    let mut g =
        rbox([0.150, 0.046, 0.200], 0.010, Mat::Plastic).at(at + v(0.0, 0.020, 0.030)).shaded(45.0);
    let lens = at + v(0.0, 0.044, 0.010);
    g.add(rod(
        lens,
        lens + Y,
        &[
            (0.0, 0.056, Mat::Satin),
            (0.004, 0.055, Mat::Satin),
            (0.004, 0.050, Mat::Privacy),
            (0.010, 0.030, Mat::Privacy),
            (0.012, 0.0, Mat::Privacy),
        ],
        28,
    ));
    let outline = round_box(0.168, 0.150, 0.026, 4);
    g.add(slab(&outline, f.at, f.right, f.up, 0.005, Mat::Lens));
    // Its frame.
    let ring: Vec<V> =
        round_box(0.172, 0.154, 0.028, 4).iter().map(|p| f.put(v(p[0], p[1], 0.0))).collect();
    let ups = vec![f.out(); ring.len()];
    g.add(outward(hoop(&ring, &ups, &bar_section(0.005, 0.009, 0.001), Mat::Tone2)).shaded(45.0));
    for s in [1.0, -1.0] {
        let a = f.put(v(s * 0.086, 0.020, 0.0));
        let b = at + v(-s * 0.080, 0.022, 0.050);
        g.add(slab(
            &[[0.0, 0.0], [0.014, 0.0], [0.014, 1.0], [0.0, 1.0]]
                .map(|p| [p[0], p[1] * (a - b).len()]),
            b,
            Z,
            (a - b).unit(),
            0.005,
            Mat::Tone2,
        ));
    }
    g.add(keypad(
        &Face::new(at + v(0.0, 0.016, -0.074), 12.0, 0.0),
        V::default(),
        [0.130, 0.030],
        [6, 1],
    ));
    g
}

/// The gunner's sight: a screen that stands out of the panel, a grip full of
/// buttons on either side of it.
fn aim(f: &Face, at: V) -> Geo {
    let f = Face { at: f.put(at), ..*f };
    let (o, out) = (f.at, f.out());
    let deep = 0.150;
    let mut g = slab(
        &round_box(0.172, 0.186, 0.020, 4),
        o + out * (deep / 2.0),
        f.right,
        f.up,
        deep,
        Mat::Plastic,
    );
    let face = Face { at: o + out * (deep - 0.004), ..f };
    g.add(screen(&face, v(0.0, 0.006, 0.0), [0.118, 0.118], flight::RADAR, true));
    // Ribs along its sides that keep it cool.
    for s in [1.0, -1.0] {
        for k in 0..6 {
            let q =
                o + f.right * (s * 0.0875) + f.up * (0.062 - 0.025 * f64::from(k)) + out * 0.070;
            g.add(slab(&round_box(0.005, 0.005, 0.0012, 1), q, f.right, f.up, 0.100, Mat::Tone2));
        }
        let arm = o + f.right * (s * 0.080) + f.up * -0.062 + out * (deep - 0.045);
        let hand = o + f.right * (s * 0.142) + f.up * -0.088 + out * (deep + 0.006);
        g.add(
            tube(
                &spline(&[arm, arm + f.right * (s * 0.040) - f.up * 0.006, hand], &[], false, 5),
                0.0135,
                12,
                Mat::Tone2,
            )
            .shaded(60.0),
        );
        g.add(head(hand, (f.up * 0.94 + out * 0.26 - f.right * (s * 0.12)).unit(), Mat::Tone2));
    }
    g
}

/// One row of seats side by side: where their middle is.
struct Row {
    seats: Vec<V>,
    mid: V,
}

struct Pits<'a> {
    p: &'a Pit,
    /// The skin its walls stay inside of.
    skin: Option<Room<'a>>,
    /// How many rows of seats there are.
    rows: usize,
    trim: Mat,
    chance: Chance,
    g: Geo,
}

pub(crate) fn pit(shop: &Shop, p: &Pit) -> Result<Geo, String> {
    if p.seats.is_empty() {
        return Err("a cockpit needs a seat".into());
    }
    let kinds = ["fighter", "wide", "trainer", "heli", "liner", "classic", "glider"];
    if !kinds.contains(&p.kind.as_str()) {
        return Err(format!("there is no cockpit {}; there are: {}", p.kind, kinds.join(", ")));
    }
    let mut seats: Vec<V> = p.seats.iter().map(|s| V::of(*s)).collect();
    seats.sort_by(|a, b| b.z.total_cmp(&a.z));
    let mut rows: Vec<Row> = Vec::new();
    for s in seats {
        match rows.last_mut() {
            Some(r) if (r.mid.z - s.z).abs() < 0.3 => r.seats.push(s),
            _ => rows.push(Row { seats: vec![s], mid: s }),
        }
    }
    for r in &mut rows {
        r.mid = r.seats.iter().fold(V::default(), |a, b| a + *b) * (1.0 / r.seats.len() as f64);
    }
    let skin = match p.on.as_str() {
        "" => None,
        on => Some(Room { m: shop.master(Some(on))?, deep: 0.035 }),
    };
    let mut c = Pits {
        p,
        skin,
        rows: rows.len(),
        trim: mat(&p.trim)?,
        chance: Chance(p.seats.len() as u64 * 7919 + (p.wide * 1000.0) as u64),
        g: Geo::default(),
    };
    c.tub(&rows);
    let ask = std::env::var_os("COUNT").is_some();
    let mut seen = 0;
    let mut said = |g: &Geo, what: &str| {
        if ask {
            eprintln!("pit {what}: {}", g.q.len() - seen);
        }
        seen = g.q.len();
    };
    said(&c.g, "tub");
    for (k, r) in rows.iter().enumerate() {
        c.front(r, k)?;
        said(&c.g, "front");
        c.sides(r, k);
        said(&c.g, "sides");
        c.walls(r, &rows);
        said(&c.g, "walls");
        c.controls(r);
        said(&c.g, "controls");
        for s in &r.seats {
            let kind = match p.kind.as_str() {
                "fighter" | "wide" | "trainer" => "eject",
                "heli" => "armour",
                "liner" => "liner",
                "glider" => "sling",
                _ => "bucket",
            };
            // In a glider one lies.
            let lean = if p.kind == "glider" { 38.0 } else { Eject::default().lean };
            let own = Eject {
                at: [s.x, s.y, s.z],
                kind: kind.into(),
                lean,
                m: p.m.clone(),
                m2: p.m2.clone(),
                ..Eject::default()
            };
            c.g.add(seat(&own)?);
        }
        said(&c.g, "seats");
    }
    if p.over > 0.0 {
        c.over(&rows[0]);
    }
    Ok(c.g)
}

/// Half a cockpit's width at z: narrower in front of the first panel.
fn half_at(p: &Pit, z: f64, rows: &[Row]) -> f64 {
    let from = rows[0].mid.z + p.dash[0] * 0.6;
    let t = ((z - from) / (p.ends[0] - from).max(1e-6)).clamp(0.0, 1.0);
    let last = rows[rows.len() - 1].mid.z - 0.15;
    let back = smooth(0.0, 1.0, ((last - z) / (last - p.ends[1]).max(1e-6)).clamp(0.0, 1.0));
    p.wide * mix(1.0, p.taper, t) * mix(1.0, p.tail, back)
}

/// The tub's half width at a height, inside of the skin.
fn half_in(p: &Pit, skin: Option<&Room<'_>>, z: f64, y: f64, rows: &[Row], share: f64) -> f64 {
    let w = half_at(p, z, rows) * share;
    skin.map_or(w, |r| w.min(r.half(z, y)))
}

impl Pits<'_> {
    /// Floor, walls with their frames, the bulkheads.
    fn tub(&mut self, rows: &[Row]) {
        let p = self.p;
        let skin = self.skin.as_ref();
        let half = |z: f64, y: f64, share: f64| half_in(p, skin, z, y, rows, share);
        let [z0, z1] = p.ends;
        let n = ((z0 - z1) / 0.075).ceil().max(8.0) as usize;
        // Each row has its own floor; a step behind the seat in front.
        let level = |z: f64| -> (f64, f64) {
            let mut y = (rows[0].mid.y - p.floor, rows[0].mid.y + p.wall);
            for w in rows.windows(2) {
                let at = w[0].mid.z - 0.42;
                let t = 1.0 - smooth(at - 0.06, at + 0.02, z);
                y.0 = mix(y.0, w[1].mid.y - p.floor, t);
                y.1 = mix(
                    y.1,
                    w[1].mid.y + p.wall,
                    smooth(
                        0.0,
                        1.0,
                        ((w[0].mid.z + 0.3 - z) / (w[0].mid.z + 0.3 - w[1].mid.z).max(0.1))
                            .clamp(0.0, 1.0),
                    ),
                );
            }
            y
        };
        let section = |z: f64| -> Vec<V> {
            let (lo, hi) = level(z);
            let w = half_at(p, z, rows);
            let r = 0.07f64.min(w * 0.4);
            let mut q = vec![v(0.0, lo, z), v(w * 0.45, lo, z)];
            for k in 0..=4 {
                let a = f64::from(k) / 4.0 * PI / 2.0;
                q.push(v(w * 0.94 - r + r * a.sin(), lo + r - r * a.cos(), z));
            }
            for t in [0.35, 0.7, 1.0] {
                q.push(v(w * mix(0.94, 1.0, t), mix(lo + r, hi, t), z));
            }
            for p in &mut q {
                p.x = p.x.min(half(z, p.y, 1.0));
            }
            q
        };
        let rings: Vec<Vec<V>> =
            (0..=n).map(|j| section(mix(z0, z1, j as f64 / n as f64))).collect();
        let k = rings[0].len() - 1;
        let left = grid(k, n, self.trim, |i, j| rings[j][i]);
        let up = left.q[0];
        let left = if left.face_normal(up).y < 0.0 { left.flipped() } else { left };
        self.g.add(left.both().shaded(40.0));
        // Frames along the walls, a rail on their upper edge.
        let frames = ((z0 - z1) / 0.42).round().max(2.0) as usize;
        for j in 1..frames {
            let z = mix(z0, z1, j as f64 / frames as f64);
            let q: Vec<V> = section(z)[5..].to_vec();
            let inner = |p: &V| v(p.x - 0.006, p.y, p.z);
            let line: Vec<V> = q.iter().map(inner).collect();
            let ups = vec![-X; line.len()];
            self.g.add(
                outward(sweep(&line, Some(&ups), &bar_section(0.030, 0.016, 0.004), self.trim))
                    .shaded(45.0)
                    .both(),
            );
        }
        let rail: Vec<V> = rings.iter().map(|r| r[k] - X * 0.004).collect();
        let ups = vec![Y; rail.len()];
        self.g.add(
            outward(sweep(&rail, Some(&ups), &bar_section(0.026, 0.012, 0.004), self.trim))
                .shaded(45.0)
                .both(),
        );
        // Walls across at both ends, ribbed.
        for (z, s) in [(z0, -1.0), (z1, 1.0)] {
            let (lo, hi) = level(z);
            let (nu, nv) = (12, 7);
            let wall = grid(nu, nv, self.trim, |i, j| {
                let u = i as f64 / nu as f64 * 2.0 - 1.0;
                let rib = if (i + j) % 2 == 0 && i > 0 && i < nu && j > 0 && j < nv {
                    0.006
                } else {
                    0.0
                };
                let y = mix(lo, hi, j as f64 / nv as f64);
                v(u * half(z, y, 1.0), y, z + s * rib)
            });
            self.g.add(wall.facing(Z * s).shaded(30.0));
        }
        // Lines of cable along the walls.
        for (h, r, m) in
            [(0.60, 0.007, Mat::Dark), (0.66, 0.005, Mat::Tone1), (0.71, 0.004, Mat::Copper)]
        {
            let steps = 14;
            let line: Vec<V> = (0..=steps)
                .map(|j| {
                    let t = f64::from(j) / f64::from(steps);
                    let z = mix(z0 - 0.05, z1 + 0.05, t);
                    let (lo, hi) = level(z);
                    let w = half(z, mix(lo, hi, h), mix(0.94, 1.0, h));
                    v(w - 0.013 - r, mix(lo, hi, h) + 0.006 * (t * 19.0 + h * 40.0).sin(), z)
                })
                .collect();
            self.g.add(tube(&line, r, 7, m).shaded(60.0).both());
        }
    }

    /// The panel in front of a row, with all that is on it.
    fn front(&mut self, r: &Row, k: usize) -> Result<(), String> {
        let p = self.p;
        let [far, half, high] = p.dash;
        let lean = match p.kind.as_str() {
            "liner" => 14.0,
            "classic" => 6.0,
            _ => 12.0,
        };
        let two = r.seats.len() > 1;
        let top = v(r.mid.x, r.mid.y + high, r.mid.z + far);
        if p.kind == "glider" {
            self.pod(r, top);
            return Ok(());
        }
        let deep = match p.kind.as_str() {
            "liner" => 0.36,
            "classic" => 0.30,
            _ if two => 0.34,
            _ => 0.30,
        };
        // Its plate hangs from the top edge.
        let f0 = Face::new(top, lean, 0.0);
        let f = Face { at: f0.put(v(0.0, -deep / 2.0, 0.0)), ..f0 };
        let g = &mut self.g;
        let w = half * 2.0;
        g.add(plate(
            &f,
            v(0.0, 0.0, -0.008),
            [w, deep, 0.016],
            if two { 0.05 } else { 0.07 },
            self.trim,
        ));
        let y = |down: f64| deep / 2.0 - down;
        match (p.kind.as_str(), two) {
            ("fighter", _) => {
                let s = ((w - 0.19) / 3.0).clamp(0.105, 0.155);
                g.add(screen(
                    &f,
                    v(-(w / 2.0 - s / 2.0 - 0.030), y(0.025 + s / 2.0 + 0.017), 0.0),
                    [s, s],
                    flight::STORES,
                    true,
                ));
                g.add(screen(
                    &f,
                    v(w / 2.0 - s / 2.0 - 0.030, y(0.025 + s / 2.0 + 0.017), 0.0),
                    [s, s],
                    flight::RADAR,
                    true,
                ));
                g.add(screen(
                    &f,
                    v(0.0, y(deep - s / 2.0 + 0.02), 0.0),
                    [s, s],
                    flight::TERRAIN,
                    true,
                ));
                // Keys and readouts above it.
                g.add(keypad(&f, v(0.0, y(0.064), 0.004), [s * 0.62, 0.064], [3, 4]));
                for x in [1.0, -1.0] {
                    g.add(readout(
                        &f,
                        v(x * s * 0.47, y(0.045), 0.004),
                        [s * 0.28, 0.020],
                        Mat::Glow,
                    ));
                    g.add(readout(
                        &f,
                        v(x * s * 0.47, y(0.080), 0.004),
                        [s * 0.28, 0.020],
                        Mat::Glow,
                    ));
                }
                let q = w / 2.0 - s / 2.0 - 0.030;
                g.add(round(&f, v(q - 0.034, y(deep - 0.042), 0.0), 0.024, Dial::Horizon));
                g.add(round(&f, v(q + 0.034, y(deep - 0.042), 0.0), 0.024, Dial::Height));
                g.add(board(
                    &f,
                    v(-q, y(deep - 0.040), 0.004),
                    [s * 0.95, 0.040],
                    0,
                    &mut self.chance,
                ));
            }
            ("wide", _) => {
                // One wide screen, four pages side by side.
                let h = 0.20f64.min(w * 0.30);
                let pages = [flight::STORES, flight::TERRAIN, flight::RADAR];
                let n = pages.len() as f64;
                g.add(plate(
                    &f,
                    v(0.0, y(0.03 + h / 2.0), 0.006),
                    [h * n + 0.030, h + 0.030, 0.020],
                    0.012,
                    Mat::Gloss,
                ));
                for (i, px) in pages.iter().enumerate() {
                    g.add(page(&f, [h, h], *px, 0.0166).at(
                        f.up * y(0.03 + h / 2.0) + f.right * ((i as f64 - (n - 1.0) / 2.0) * h)
                    ));
                }
                g.add(round(&f, v(0.0, y(deep - 0.034), 0.0), 0.024, Dial::Horizon));
                for x in [1.0, -1.0] {
                    g.add(board(
                        &f,
                        v(x * 0.15, y(deep - 0.034), 0.004),
                        [0.16, 0.040],
                        2,
                        &mut self.chance,
                    ));
                }
            }
            ("trainer", _) | ("heli", false) => {
                let s = ((w - 0.22) / 2.0).clamp(0.12, 0.185);
                let q = w / 2.0 - s / 2.0 - 0.032;
                let px = if p.kind == "heli" {
                    [flight::PFD, flight::TERRAIN]
                } else {
                    [flight::PFD, flight::ND]
                };
                let px =
                    if k == 1 && p.kind == "heli" { [flight::RADAR, flight::TERRAIN] } else { px };
                g.add(screen(&f, v(-q, y(0.030 + s / 2.0 + 0.010), 0.0), [s, s], px[0], true));
                g.add(screen(&f, v(q, y(0.030 + s / 2.0 + 0.010), 0.0), [s, s], px[1], true));
                if p.kind == "heli" && k == 0 && self.rows > 1 {
                    // The one in front aims the gun and the sight.
                    g.add(aim(&f, v(0.0, y(0.118), 0.0)));
                } else {
                    for (i, d) in [Dial::Horizon, Dial::Speed, Dial::Height].iter().enumerate() {
                        g.add(round(&f, v(0.0, y(0.048 + 0.075 * i as f64), 0.0), 0.028, *d));
                    }
                }
                for x in [1.0, -1.0] {
                    g.add(board(
                        &f,
                        v(x * q, y(deep - 0.030), 0.004),
                        [s * 1.05, 0.042],
                        1 + k,
                        &mut self.chance,
                    ));
                }
            }
            ("heli", true) => {
                let s = 0.170;
                for (x, px) in [
                    (-0.52, flight::PFD),
                    (-0.31, flight::ND),
                    (0.31, flight::ND),
                    (0.52, flight::PFD),
                ] {
                    let x = x / 0.62 * half * 0.90;
                    g.add(screen(&f, v(x, y(0.040 + s / 2.0), 0.0), [s, s], px, true));
                }
                g.add(screen(&f, v(0.0, y(0.040 + s / 2.0), 0.0), [s, s], flight::ENGINE, true));
                for (x, d) in [
                    (-0.15, Dial::Clock),
                    (-0.05, Dial::Horizon),
                    (0.05, Dial::Height),
                    (0.15, Dial::Load),
                ] {
                    g.add(round(&f, v(x, y(deep - 0.056), 0.0), 0.030, d));
                }
                for x in [1.0, -1.0] {
                    g.add(board(
                        &f,
                        v(x * half * 0.66, y(deep - 0.052), 0.004),
                        [0.24, 0.050],
                        3,
                        &mut self.chance,
                    ));
                }
            }
            ("liner", _) => {
                let s = 0.200;
                let out =
                    r.seats.iter().map(|s| (s.x - r.mid.x).abs()).fold(0.0, f64::max).max(0.45);
                for (x, [a, b]) in
                    [(1.0, [flight::PFD, flight::ND]), (-1.0, [flight::ND, flight::PFD])]
                {
                    // The left pilot sits at +x: to the right is -x.
                    let mid = -x * out;
                    g.add(screen(&f, v(mid - s * 0.58, y(0.050 + s / 2.0), 0.0), [s, s], a, false));
                    g.add(screen(&f, v(mid + s * 0.58, y(0.050 + s / 2.0), 0.0), [s, s], b, false));
                    g.add(board(
                        &f,
                        v(mid, y(deep - 0.040), 0.004),
                        [0.36, 0.052],
                        3,
                        &mut self.chance,
                    ));
                    // Air vents at the outer ends.
                    let e = f.put(v(mid - x * (s * 1.36), y(0.10), 0.0));
                    g.add(rod(
                        e,
                        e + f.out(),
                        &[
                            (0.0, 0.036, Mat::Plastic),
                            (0.010, 0.034, Mat::Plastic),
                            (0.006, 0.026, Mat::Dark),
                            (0.0, 0.024, Mat::Dark),
                            (0.004, 0.0, Mat::Dark),
                        ],
                        20,
                    ));
                }
                g.add(screen(&f, v(0.0, y(0.050 + s / 2.0), 0.0), [s, s], flight::ENGINE, false));
                g.add(round(&f, v(-0.155, y(0.09), 0.0), 0.030, Dial::Horizon));
                g.add(round(&f, v(0.155, y(0.09), 0.0), 0.030, Dial::Trim));
                // The wheels' lever.
                let o = f.put(v(-0.155, y(0.205), 0.0));
                g.add(plate(
                    &f,
                    v(-0.155, y(0.205), 0.003),
                    [0.040, 0.120, 0.008],
                    0.006,
                    Mat::Dark,
                ));
                g.add(stick(o, o + f.out() * 0.055 + f.up * 0.030, 0.005, 10, Mat::Satin));
                let e = o + f.out() * 0.058 + f.up * 0.032;
                g.add(stick(e - f.right * 0.013, e + f.right * 0.013, 0.021, 20, Mat::Plate));
            }
            (_, _) => {
                // Round instruments: six for each pilot, the engine's beside.
                let r1 = 0.040;
                let mut six = |x: f64| {
                    for (i, d) in [
                        Dial::Speed,
                        Dial::Horizon,
                        Dial::Height,
                        Dial::Turn,
                        Dial::Heading,
                        Dial::Climb,
                    ]
                    .iter()
                    .enumerate()
                    {
                        let (a, b) = ((i % 3) as f64 - 1.0, (i / 3) as f64);
                        g.add(round(
                            &f,
                            v(x + a * r1 * 2.42, y(0.054 + b * r1 * 2.42), 0.0),
                            r1,
                            *d,
                        ));
                    }
                };
                if two {
                    let out = (r.seats[0].x - r.mid.x).abs();
                    six(-out);
                    for (i, d) in
                        [Dial::Revs, Dial::Boost, Dial::Oil, Dial::Fuel, Dial::Heat, Dial::Amps]
                            .iter()
                            .enumerate()
                    {
                        let q = 0.030;
                        let (a, b) = ((i % 2) as f64, (i / 2) as f64);
                        g.add(round(
                            &f,
                            v(out + 0.03 + a * q * 2.4, y(0.045 + b * q * 2.4), 0.0),
                            q,
                            *d,
                        ));
                    }
                    g.add(screen(
                        &f,
                        v(0.055, y(0.062), 0.0),
                        [0.13, 0.075],
                        flight::TERRAIN,
                        false,
                    ));
                    g.add(readout(&f, v(0.055, y(0.134), 0.004), [0.15, 0.030], Mat::LedAmber));
                    g.add(readout(&f, v(0.055, y(0.170), 0.004), [0.15, 0.030], Mat::LedAmber));
                    g.add(round(&f, v(0.02, y(0.225), 0.0), 0.026, Dial::Beacon));
                    g.add(round(&f, v(0.09, y(0.225), 0.0), 0.026, Dial::Clock));
                    g.add(board(
                        &f,
                        v(-out, y(deep - 0.036), 0.004),
                        [0.26, 0.046],
                        2,
                        &mut self.chance,
                    ));
                } else {
                    six(0.0);
                    let q = 0.028;
                    let edge = (half - q * 1.35).max(r1 * 4.2);
                    for (i, d) in [Dial::Revs, Dial::Boost, Dial::Oil].iter().enumerate() {
                        g.add(round(&f, v(edge, y(0.044 + i as f64 * q * 2.42), 0.0), q, *d));
                    }
                    for (i, d) in [Dial::Clock, Dial::Fuel, Dial::Load].iter().enumerate() {
                        g.add(round(&f, v(-edge, y(0.044 + i as f64 * q * 2.42), 0.0), q, *d));
                    }
                    g.add(board(
                        &f,
                        v(0.0, y(deep - 0.036), 0.004),
                        [0.26, 0.046],
                        1,
                        &mut self.chance,
                    ));
                }
            }
        }
        // The hood, padded and dull.
        let front = if k == 0 { p.ends[0] - 0.02 } else { top.z + 0.16 };
        let share = if k == 0 { p.taper } else { 0.9 };
        let hooded = top + v(0.0, 0.016, 0.004);
        // Old ones shade their dials only a little.
        let lip = if p.kind == "classic" { 0.036 } else { 0.096 };
        g.add(hood(hooded, half * 1.03, front, share, p.rise, lip, Mat::Trim));
        if p.hud && !two && p.kind != "classic" {
            g.add(hud(hooded + v(0.0, 0.010, 0.020)));
        }
        if p.kind == "liner" {
            // What steers by itself, in the edge of the hood.
            let f = Face::new(hooded + v(0.0, 0.046, -0.080), 8.0, 0.0);
            g.add(
                rbox([half * 1.24, 0.078, 0.150], 0.012, self.trim)
                    .at(f.at + v(0.0, 0.0, 0.074))
                    .shaded(45.0),
            );
            for i in 0..5 {
                let x = (f64::from(i) - 2.0) * half * 0.225;
                g.add(readout(&f, v(x, 0.018, 0.001), [half * 0.13, 0.022], Mat::LedAmber));
                g.add(turner(&f, v(x, -0.014, 0.001), 0.0105, 0.020, Mat::Tone1));
                for s in [1.0, -1.0] {
                    g.add(plate(
                        &f,
                        v(x + s * half * 0.060, -0.014, 0.003),
                        [0.016, 0.013, 0.006],
                        0.002,
                        Mat::Tone1,
                    ));
                }
            }
        }
        if !two && p.kind != "classic" {
            // Between the knees down to the floor.
            let floor = r.mid.y - p.floor;
            let low = f.put(v(0.0, -deep / 2.0, 0.0));
            let (w0, w1) = (0.110, 0.085);
            let rings: Vec<Vec<V>> = [0.0, 0.25, 0.6, 1.0]
                .iter()
                .map(|t| {
                    let q = low.lerp(v(low.x, floor, low.z + 0.06), *t);
                    let w = mix(w0, w1, *t);
                    [
                        (1.0, -0.005),
                        (0.94, -0.012),
                        (-0.94, -0.012),
                        (-1.0, -0.005),
                        (-1.0, 0.13),
                        (1.0, 0.13),
                    ]
                    .iter()
                    .map(|(x, z)| q + v(x * w, 0.0, *z))
                    .collect()
                })
                .collect();
            g.add(outward(loft(&rings, [true, true], self.trim)).shaded(40.0));
        }
        Ok(())
    }

    /// A glider's few instruments on their post.
    fn pod(&mut self, r: &Row, top: V) {
        let f = Face::new(top - Y * 0.10, 14.0, 0.0);
        let g = &mut self.g;
        let p = [
            [0.13, -0.13],
            [0.15, 0.02],
            [0.12, 0.10],
            [0.05, 0.13],
            [-0.05, 0.13],
            [-0.12, 0.10],
            [-0.15, 0.02],
            [-0.13, -0.13],
        ];
        g.add(slab(&p, f.put(v(0.0, 0.0, -0.05)), f.right, f.up, 0.10, self.trim));
        for (x, y, d) in [
            (-0.048, 0.058, Dial::Speed),
            (0.048, 0.058, Dial::Height),
            (-0.048, -0.036, Dial::Climb),
            (0.048, -0.036, Dial::Heading),
        ] {
            g.add(round(&f, v(x, y, 0.0), 0.036, d));
        }
        let floor = r.mid.y - self.p.floor;
        g.add(
            rbox([0.11, (top.y - 0.2 - floor).max(0.05), 0.09], 0.02, self.trim)
                .at(v(top.x, (top.y - 0.2 + floor) / 2.0, top.z + 0.05))
                .shaded(45.0),
        );
        let q = f.put(v(-0.10, -0.112, 0.0));
        g.add(stick(q, q + f.out() * 0.03, 0.003, 8, Mat::Steel));
        g.add(blob([0.028; 3], 2.0, 5, Mat::Tone3).shaded(60.0).at(q + f.out() * 0.034));
    }

    /// Consoles beside the seats.
    fn sides(&mut self, r: &Row, k: usize) {
        let p = self.p;
        if p.kind == "glider" {
            return;
        }
        let two = r.seats.len() > 1;
        let classic = p.kind == "classic";
        let edge = r.seats.iter().map(|s| (s.x - r.mid.x).abs()).fold(0.0, f64::max);
        let x0 = edge + if p.kind == "liner" { 0.31 } else { 0.262 };
        let x1 = p.wide * 0.97;
        let g = &mut self.g;
        if x1 - x0 > 0.06 && !classic {
            let (za, zb) = (r.mid.z + p.dash[0] - 0.05, r.mid.z - 0.20);
            let low = r.mid.y - p.floor;
            let high = |z: f64| r.mid.y + mix(0.045, 0.125, ((z - zb) / (za - zb)).clamp(0.0, 1.0));
            // Inside of the skin, further down even more so.
            let skin = self.skin.as_ref();
            let most = |z: f64, y: f64| skin.map_or(f64::MAX, |k| k.half(z, y));
            let x1 = (0..=6)
                .map(|j| mix(za, zb, f64::from(j) / 6.0))
                .fold(x1, |x, z| x.min(most(z, high(z))));
            let b = 0.010;
            for s in [1.0, -1.0] {
                let rings: Vec<Vec<V>> = (0..=6)
                    .map(|j| {
                        let z = mix(za, zb, f64::from(j) / 6.0);
                        let h = high(z);
                        [
                            (x0, low),
                            (x0, h - b),
                            (x0 + b, h),
                            (x1 - b, h),
                            (x1, h - b),
                            (x1.min(most(z, low)).max(x0 + b), low),
                        ]
                        .iter()
                        .map(|(x, y)| v(r.mid.x + s * x, *y, z))
                        .collect()
                    })
                    .collect();
                g.add(outward(loft(&rings, [true, true], self.trim)).shaded(40.0));
                // From the front to the rear: one panel after the other.
                let w = x1 - x0 - 0.016;
                let xm = r.mid.x + s * (x0 + x1) / 2.0;
                let lean = ((high(za) - high(zb)) / (za - zb)).atan().to_degrees();
                let f = |z: f64| Face::new(v(xm, high(z) + 0.001, z), 90.0 - lean, 0.0);
                let mut z = za - 0.024;
                let mut i = if s > 0.0 { 0 } else { 1 };
                let hand = s > 0.0 && p.kind != "heli" && p.kind != "liner";
                let (h0, h1) = (r.mid.z + 0.40, r.mid.z + 0.13);
                while z > zb + 0.03 {
                    if hand && z < h0 && z > h1 {
                        let c = (h0 + h1) / 2.0;
                        let levers = f(c);
                        g.add(throttle(&levers, V::default(), Mat::Tone2));
                        z = h1 - 0.026;
                        continue;
                    }
                    if s < 0.0 && p.stick == "side" && z < h0 - 0.02 && z > h1 + 0.03 {
                        // The stick stands on this side.
                        let c = f(h0 - 0.10);
                        g.add(plate(
                            &c,
                            V::default(),
                            [w.min(0.10), 0.12, 0.010],
                            0.02,
                            Mat::Plastic,
                        ));
                        g.add(control(c.at, c.at + v(0.0, 0.070, 0.010), Mat::Tone2));
                        g.add(
                            rbox([0.085, 0.045, 0.24], 0.02, Mat::Leather)
                                .at(c.at + v(0.0, 0.045, -0.24))
                                .shaded(50.0),
                        );
                        z = h1 - 0.02;
                        continue;
                    }
                    let own = f(z);
                    let step = match i % 5 {
                        2 => {
                            g.add(keypad(&own, v(0.0, -0.022, 0.004), [w * 0.86, 0.076], [4, 4]));
                            0.088
                        }
                        4 => {
                            g.add(plate(
                                &own,
                                v(0.0, -0.012, 0.0),
                                [w * 0.98, 0.060, 0.008],
                                0.003,
                                Mat::Plastic,
                            ));
                            for x in [-0.28, 0.0, 0.28] {
                                g.add(turner(
                                    &own,
                                    v(x * w, -0.012, 0.004),
                                    (w * 0.10).min(0.014),
                                    0.018,
                                    Mat::Plastic,
                                ));
                            }
                            0.066
                        }
                        n => {
                            g.add(board(
                                &own,
                                V::default(),
                                [w * 0.98, 0.043],
                                n + k,
                                &mut self.chance,
                            ));
                            0.048
                        }
                    };
                    z -= step;
                    i += 1;
                }
            }
            // The hose for air, ribbed, from the console to the seat.
            if !two && p.kind != "heli" {
                let a = v(r.mid.x - x0 - 0.02, high(r.mid.z - 0.10), r.mid.z - 0.12);
                let line = spline(
                    &[
                        a,
                        a + v(-0.01, 0.08, 0.03),
                        a + v(0.07, 0.16, 0.07),
                        v(r.mid.x - 0.10, r.mid.y + 0.17, r.mid.z + 0.03),
                    ],
                    &[],
                    false,
                    9,
                );
                g.add(tube(&line, 0.013, 10, Mat::Rubber).shaded(60.0));
                for q in Line::new(line).even(26).windows(2) {
                    g.add(rod(
                        q[0],
                        q[1],
                        &[
                            (0.0, 0.0155, Mat::Rubber),
                            (0.004, 0.0155, Mat::Rubber),
                            (0.005, 0.0128, Mat::Rubber),
                        ],
                        10,
                    ));
                }
            }
        }
        if two && !classic {
            // The pedestal between the seats.
            let half = (edge - 0.30).clamp(0.11, 0.24);
            let (za, zb) = (r.mid.z + p.dash[0] - 0.02, r.mid.z - 0.05);
            let low = r.mid.y - p.floor;
            let head = r.mid.y + p.dash[2] - 0.36;
            let high = |z: f64| {
                mix(
                    r.mid.y - 0.02,
                    head.max(r.mid.y + 0.05),
                    smooth(0.35, 1.0, ((z - zb) / (za - zb)).clamp(0.0, 1.0)),
                )
            };
            let rings: Vec<Vec<V>> = (0..=10)
                .map(|j| {
                    let z = mix(za, zb, f64::from(j) / 10.0);
                    let h = high(z);
                    [
                        (-half, low),
                        (-half, h - 0.012),
                        (-half + 0.012, h),
                        (half - 0.012, h),
                        (half, h - 0.012),
                        (half, low),
                    ]
                    .iter()
                    .map(|(x, y)| v(r.mid.x + x, *y, z))
                    .collect()
                })
                .collect();
            g.add(outward(loft(&rings, [true, true], self.trim)).shaded(40.0));
            let f = |z: f64| {
                let a = (high(z + 0.03) - high(z - 0.03)) / 0.06;
                Face::new(v(r.mid.x, high(z) + 0.001, z), 90.0 - a.atan().to_degrees(), 0.0)
            };
            let wide = half * 2.0 - 0.02;
            if p.kind == "liner" {
                g.add(screen(&f(za - 0.10), V::default(), [0.13, 0.13], flight::SYSTEM, false));
                for x in [1.0, -1.0] {
                    g.add(keypad(
                        &f(za - 0.10),
                        v(x * (half - 0.055), 0.0, 0.004),
                        [0.075, 0.13],
                        [4, 6],
                    ));
                }
                let c = za - 0.34;
                g.add(quadrant(
                    &f(c),
                    V::default(),
                    [wide * 0.62, 0.20],
                    &[
                        (-0.20, 0.25, Mat::Plate, 0),
                        (0.20, 0.25, Mat::Plate, 0),
                        (-0.42, -0.5, Mat::Tone2, 1),
                        (0.42, -0.35, Mat::Tone2, 2),
                    ],
                ));
                // Wheels for the trim, with a white mark.
                for x in [1.0, -1.0] {
                    let o = f(c).put(v(x * (wide * 0.39), 0.0, -0.045));
                    g.add(rod(
                        o - X * 0.012,
                        o + X,
                        &[
                            (0.0, 0.0, Mat::Dark),
                            (0.0, 0.106, Mat::Dark),
                            (0.003, 0.110, Mat::Dark),
                            (0.021, 0.110, Mat::Dark),
                            (0.024, 0.106, Mat::Dark),
                            (0.024, 0.0, Mat::Dark),
                        ],
                        32,
                    ));
                    g.add(slab(
                        &round_box(0.020, 0.030, 0.002, 1),
                        o + Y * 0.1104,
                        X,
                        Z,
                        0.001,
                        Mat::Plate,
                    ));
                }
                let mut z = c - 0.145;
                let mut i = 0;
                while z > zb + 0.03 {
                    for x in [1.0, -1.0] {
                        g.add(board(
                            &f(z),
                            v(x * wide * 0.25, 0.0, 0.002),
                            [wide * 0.48, 0.046],
                            i,
                            &mut self.chance,
                        ));
                    }
                    z -= 0.050;
                    i += 1;
                }
            } else {
                let mut z = za - 0.05;
                let mut i = 0;
                while z > zb + 0.03 {
                    let step = if i % 4 == 1 {
                        g.add(keypad(&f(z), v(0.0, -0.018, 0.004), [wide * 0.92, 0.074], [6, 4]));
                        0.084
                    } else {
                        g.add(board(
                            &f(z),
                            v(0.0, 0.0, 0.002),
                            [wide * 0.96, 0.046],
                            i,
                            &mut self.chance,
                        ));
                        0.051
                    };
                    z -= step;
                    i += 1;
                }
            }
        }
        if classic {
            if two {
                // Knobs to pull in the middle, and the flaps' lever.
                let o = v(r.mid.x, r.mid.y + p.dash[2] - 0.31, r.mid.z + p.dash[0] - 0.03);
                for (i, m) in [Mat::Tone2, Mat::Tone5, Mat::Tone4].iter().enumerate() {
                    let q = o + v(0.030 - 0.045 * i as f64, 0.0, 0.0);
                    g.add(stick(q, q - Z * 0.055, 0.004, 8, Mat::Satin));
                    let e = q - Z * 0.055;
                    g.add(rod(
                        e + Z * 0.004,
                        e - Z,
                        &[
                            (0.0, 0.0, *m),
                            (0.0, 0.014, *m),
                            (0.005, 0.017, *m),
                            (0.018, 0.017, *m),
                            (0.024, 0.012, *m),
                            (0.024, 0.0, *m),
                        ],
                        16,
                    ));
                }
                let q = v(r.mid.x, r.mid.y - p.floor + 0.02, r.mid.z + 0.26);
                g.add(stick(q, q + v(0.0, 0.22, -0.24), 0.011, 10, Mat::Tone1));
                g.add(stick(
                    q + v(0.0, 0.17, -0.185),
                    q + v(0.0, 0.235, -0.255),
                    0.017,
                    14,
                    Mat::Rubber,
                ));
            } else {
                // A quadrant on the left wall.
                let f = Face::new(
                    v(r.mid.x + p.wide - 0.070, r.mid.y + 0.10, r.mid.z + 0.28),
                    90.0,
                    0.0,
                );
                g.add(
                    rbox([0.075, 0.16, 0.24], 0.015, self.trim).at(f.at - Y * 0.082).shaded(45.0),
                );
                g.add(quadrant(
                    &f,
                    V::default(),
                    [0.070, 0.20],
                    &[
                        (-0.32, 0.4, Mat::Tone2, 1),
                        (0.0, 0.55, Mat::Tone5, 1),
                        (0.32, 0.2, Mat::Tone4, 1),
                    ],
                ));
                // A wheel for the trim below it, and the lever for the gear.
                let o = v(r.mid.x + p.wide - 0.034, r.mid.y - 0.02, r.mid.z + 0.10);
                g.add(rod(
                    o + X * 0.012,
                    o - X,
                    &[
                        (0.0, 0.0, Mat::Dark),
                        (0.0, 0.066, Mat::Dark),
                        (0.003, 0.070, Mat::Dark),
                        (0.017, 0.070, Mat::Dark),
                        (0.020, 0.066, Mat::Dark),
                        (0.020, 0.0, Mat::Dark),
                    ],
                    24,
                ));
                let f = Face::new(
                    v(r.mid.x - p.wide + 0.055, r.mid.y + 0.13, r.mid.z + 0.16),
                    62.0,
                    0.0,
                );
                g.add(
                    rbox([0.085, 0.13, 0.42], 0.015, self.trim).at(f.at - Y * 0.080).shaded(45.0),
                );
                for i in 0..4 {
                    let o = v(0.0, 0.15 - 0.065 * f64::from(i), 0.0);
                    let flat = Face::new(f.at, 90.0, 0.0);
                    g.add(board(&flat, o, [0.080, 0.050], i as usize, &mut self.chance));
                }
            }
        }
    }

    /// What hangs on the walls beside a row: the lever that throws the
    /// canopy off, a pocket with maps, a lamp on its neck, air, signs, plugs.
    fn walls(&mut self, r: &Row, rows: &[Row]) {
        let p = self.p;
        if matches!(p.kind.as_str(), "liner" | "glider") || p.wall < 0.24 {
            return;
        }
        let high = r.mid.y + p.wall;
        let skin = self.skin.as_ref();
        // The wall at (z, height under its upper edge), s 1 left, -1 right:
        // a face that looks inwards.
        let on = |s: f64, z: f64, down: f64| {
            let share = mix(1.0, 0.962, (down / p.wall).clamp(0.0, 1.0));
            let x = half_in(p, skin, z, high - down, rows, share) - 0.002;
            Face { at: v(r.mid.x + s * x, high - down, z), right: Z * s, up: Y }
        };
        let far = p.dash[0];
        let g = &mut self.g;
        // Yellow and black: pull to get out.
        let f = on(1.0, r.mid.z + far * 0.62, 0.085);
        g.add(plate(&f, v(0.0, 0.0, 0.004), [0.150, 0.052, 0.008], 0.008, Mat::Tone2));
        for k in 0..6 {
            let a = f.put(v(0.018 * (f64::from(k) - 3.0), 0.0, 0.030));
            g.add(stick(
                a,
                a + f.right * 0.018,
                0.0085,
                12,
                if k % 2 == 0 { Mat::Tone3 } else { Mat::Dark },
            ));
        }
        for x in [-0.056, 0.056] {
            let a = f.put(v(x, 0.0, 0.004));
            g.add(stick(a, a + f.out() * 0.030, 0.006, 10, Mat::Steel));
        }
        // The pocket with its maps, a cord across.
        let f = on(-1.0, r.mid.z + far * 0.36, 0.170);
        for (k, (w, h, m)) in
            [(0.190, 0.205, Mat::Plate), (0.175, 0.222, Mat::Tone1)].iter().enumerate()
        {
            let q = Face {
                up: (f.up + f.right * (0.05 - 0.07 * k as f64)).unit(),
                right: (f.right - f.up * (0.05 - 0.07 * k as f64)).unit(),
                ..f
            };
            g.add(plate(
                &q,
                v(0.004, 0.022, 0.010 + 0.006 * k as f64),
                [*w, *h, 0.0026],
                0.003,
                *m,
            ));
        }
        g.add(slab(
            &round_box(0.225, 0.150, 0.014, 3),
            f.put(v(0.0, -0.010, 0.017)),
            f.right,
            f.up,
            0.026,
            Mat::Tone6,
        ));
        g.add(slab(
            &round_box(0.232, 0.016, 0.006, 2),
            f.put(v(0.0, 0.062, 0.018)),
            f.right,
            f.up,
            0.031,
            Mat::Tone6,
        ));
        // A lamp on a neck one can bend, at the edge.
        let a = on(1.0, r.mid.z - 0.06, 0.030).put(v(0.0, 0.0, 0.010));
        let e = a + v(-0.050, 0.085, 0.060);
        g.add(rbox([0.026, 0.034, 0.040], 0.006, Mat::Plastic).at(a).shaded(45.0));
        g.add(
            tube(
                &spline(
                    &[a, a + v(-0.004, 0.070, -0.004), a + v(-0.022, 0.108, 0.022), e],
                    &[],
                    false,
                    6,
                ),
                0.0042,
                8,
                Mat::Tone2,
            )
            .shaded(60.0),
        );
        let d = v(-0.35, -0.75, 0.40).unit();
        g.add(rod(
            e - d * 0.010,
            e + d,
            &[
                (0.0, 0.0, Mat::Tone2),
                (0.0, 0.010, Mat::Tone2),
                (0.008, 0.0125, Mat::Tone2),
                (0.034, 0.0165, Mat::Tone2),
                (0.036, 0.0150, Mat::Tone2),
                (0.032, 0.0140, Mat::Plate),
                (0.032, 0.0, Mat::Plate),
            ],
            16,
        ));
        // Air: a ball that turns in its ring, on both sides in front.
        for s in [1.0, -1.0] {
            let f = on(s, r.mid.z + far - 0.115, 0.165);
            let (o, d) = (f.at, f.out());
            g.add(rod(
                o,
                o + d,
                &[
                    (0.0, 0.039, Mat::Plastic),
                    (0.008, 0.037, Mat::Plastic),
                    (0.011, 0.032, Mat::Plastic),
                    (0.009, 0.029, Mat::Dark),
                ],
                24,
            ));
            let way = (d + Y * 0.22 - Z * 0.30).unit();
            let c = o + d * 0.001;
            g.add(rod(
                c,
                c + way,
                &[
                    (0.002, 0.0275, Mat::Tone2),
                    (0.012, 0.0255, Mat::Tone2),
                    (0.019, 0.0200, Mat::Tone2),
                    (0.021, 0.0165, Mat::Tone2),
                    (0.014, 0.0140, Mat::Dark),
                    (0.014, 0.0, Mat::Dark),
                ],
                20,
            ));
            // Small signs, and a box with its plug.
            for (z, down, k) in [(0.40, 0.045, 0), (0.17, 0.052, 2), (-0.12, 0.120, 1)] {
                let f = on(s, r.mid.z + far * z, down);
                g.add(plate(&f, v(0.0, 0.0, 0.001), [0.060, 0.019, 0.002], 0.002, Mat::Plastic));
                g.add(page(&f, [0.056, 0.014], flight::labels(k), 0.0024));
            }
        }
        let f = on(1.0, r.mid.z + 0.09, 0.190);
        g.add(slab(
            &round_box(0.085, 0.060, 0.006, 2),
            f.put(v(0.0, 0.0, 0.014)),
            f.right,
            f.up,
            0.028,
            Mat::Tone6,
        ));
        for (x, k) in [(-0.022, 0), (0.022, 1)] {
            let a = f.put(v(x, -0.002, 0.028));
            g.add(rod(
                a,
                a + f.out(),
                &[
                    (0.0, 0.011, Mat::Steel),
                    (0.003, 0.011, Mat::Steel),
                    (0.004, 0.009, Mat::Steel),
                    (0.014, 0.009, Mat::Steel),
                    (0.015, 0.0, Mat::Steel),
                ],
                12,
            ));
            if k == 0 {
                let b = a + f.out() * 0.014;
                let line = [
                    b,
                    b + f.out() * 0.016 - Y * 0.012,
                    b + f.out() * 0.010 - Y * 0.075 - Z * 0.03,
                    b - f.out() * 0.020 - Y * 0.150 - Z * 0.09,
                ];
                g.add(tube(&spline(&line, &[], false, 6), 0.0052, 8, Mat::Rubber).shaded(60.0));
            }
        }
        if p.kind == "heli" {
            // Against fire.
            let f = on(-1.0, r.mid.z - 0.10, 0.0);
            let a = f.put(v(0.0, -0.300, 0.046));
            let m = Mat::Tone4;
            g.add(rod(
                a,
                a + Y,
                &[
                    (0.0, 0.0, m),
                    (0.0, 0.026, m),
                    (0.008, 0.034, m),
                    (0.200, 0.034, m),
                    (0.222, 0.024, m),
                    (0.228, 0.013, Mat::Steel),
                    (0.246, 0.013, Mat::Steel),
                    (0.246, 0.0, Mat::Steel),
                ],
                20,
            ));
            g.add(
                rbox([0.016, 0.016, 0.070], 0.004, Mat::Dark)
                    .at(a + v(0.0, 0.256, 0.012))
                    .shaded(45.0),
            );
            for h in [0.050, 0.160] {
                g.add(rod(
                    a + Y * h,
                    a + Y * (h + 1.0),
                    &[
                        (0.0, 0.0350, Mat::Steel),
                        (0.0004, 0.0362, Mat::Steel),
                        (0.0136, 0.0362, Mat::Steel),
                        (0.014, 0.0350, Mat::Steel),
                    ],
                    20,
                ));
            }
        }
    }

    /// Stick or yoke, pedals, the lever of a helicopter.
    fn controls(&mut self, r: &Row) {
        let p = self.p;
        let g = &mut self.g;
        let floor = r.mid.y - p.floor;
        for s in &r.seats {
            let foot = v(s.x, floor, s.z + 0.37);
            let hand = v(s.x, s.y + 0.115, s.z + 0.345);
            match p.stick.as_str() {
                "yoke" => {
                    // A column with horns, or a shaft out of the panel.
                    let hub = v(s.x, s.y + 0.235, s.z + 0.43);
                    if p.kind == "liner" {
                        g.add(
                            control(foot + Z * 0.10, foot + Z * 0.10 + Y * 0.10, Mat::Tone2)
                                .at(-Y * 0.4),
                        );
                        let base = foot + Z * 0.14;
                        g.add(
                            tube(
                                &spline(
                                    &[base, base + v(0.0, 0.25, 0.01), hub + Z * 0.05],
                                    &[],
                                    false,
                                    6,
                                ),
                                0.026,
                                14,
                                Mat::Tone2,
                            )
                            .shaded(60.0),
                        );
                    } else {
                        g.add(stick(
                            hub,
                            hub + Z * (p.dash[0] - 0.40).max(0.1),
                            0.013,
                            12,
                            Mat::Satin,
                        ));
                    }
                    g.add(rbox([0.090, 0.060, 0.045], 0.014, Mat::Tone2).at(hub).shaded(50.0));
                    for x in [1.0, -1.0] {
                        let path = spline(
                            &[
                                hub + X * (x * 0.03),
                                hub + v(x * 0.10, -0.012, -0.005),
                                hub + v(x * 0.148, 0.020, -0.012),
                                hub + v(x * 0.142, 0.085, -0.022),
                                hub + v(x * 0.128, 0.120, -0.030),
                            ],
                            &[],
                            false,
                            6,
                        );
                        g.add(tube(&path, 0.0155, 12, Mat::Tone2).shaded(60.0));
                        let e = path[path.len() - 1];
                        g.add(blob([0.034, 0.034, 0.034], 2.2, 5, Mat::Tone2).shaded(60.0).at(e));
                        g.add(rod(
                            e - Z * 0.012,
                            e - Z,
                            &[
                                (0.0, 0.007, Mat::Tone4),
                                (0.008, 0.006, Mat::Tone4),
                                (0.008, 0.0, Mat::Tone4),
                            ],
                            10,
                        ));
                    }
                    g.add(plate(
                        &Face::new(hub - Z * 0.024, 10.0, 0.0),
                        v(0.0, 0.004, 0.0),
                        [0.056, 0.036, 0.004],
                        0.005,
                        Mat::Plate,
                    ));
                }
                "side" => {
                    if p.kind == "liner" {
                        let x = s.x + (s.x - r.mid.x).signum() * 0.36;
                        let o = v(x, s.y + 0.06, s.z + 0.34);
                        g.add(rbox([0.10, 0.05, 0.14], 0.02, Mat::Plastic).at(o).shaded(45.0));
                        g.add(control(o + Y * 0.022, o + v(0.0, 0.085, 0.004), Mat::Tone2));
                    }
                }
                _ => g.add(control(foot, hand, Mat::Tone2)),
            }
            if p.kind == "heli" {
                // The lever at the left that lifts it.
                let a = v(s.x + 0.268, floor + 0.17, s.z - 0.10);
                let b = v(s.x + 0.268, s.y + 0.105, s.z + 0.32);
                g.add(
                    tube(
                        &spline(&[a, a.lerp(b, 0.5) + Y * 0.01, b], &[], false, 5),
                        0.013,
                        12,
                        Mat::Tone2,
                    )
                    .shaded(60.0),
                );
                let t = (b - a).unit();
                g.add(rod(
                    b - t * 0.13,
                    b,
                    &[
                        (0.0, 0.013, Mat::Rubber),
                        (0.002, 0.018, Mat::Rubber),
                        (0.128, 0.018, Mat::Rubber),
                        (0.130, 0.013, Mat::Rubber),
                    ],
                    14,
                ));
                g.add(
                    rbox([0.052, 0.050, 0.075], 0.010, Mat::Plastic).at(b + t * 0.034).shaded(45.0),
                );
                let f = Face::new(b + t * 0.034 + v(0.0, 0.026, 0.0), 80.0, 0.0);
                for (x, y) in [(0.013, 0.018), (-0.013, 0.018), (0.013, -0.012), (-0.013, -0.012)] {
                    g.add(toggle(&f, v(x, y, 0.0), y > 0.0));
                }
            }
            let far = if p.kind == "glider" { 0.72 } else { p.dash[0] + 0.02 };
            g.add(pedals(v(s.x, floor + 0.14, s.z + far), 0.100, Mat::Satin));
        }
    }

    /// Switches over the heads.
    fn over(&mut self, r: &Row) {
        let p = self.p;
        let half = if r.seats.len() > 1 { 0.30f64.min(p.wide * 0.5) } else { 0.16 };
        let (za, zb) = (r.mid.z + 0.42, r.mid.z - 0.16);
        let y = |z: f64| r.mid.y + p.over - 0.10 * smooth(zb, za, z).powi(2);
        let g = &mut self.g;
        let rings: Vec<Vec<V>> = (0..=6)
            .map(|j| {
                let z = mix(za, zb, f64::from(j) / 6.0);
                [
                    (-half, 0.05),
                    (-half, 0.012),
                    (-half + 0.012, 0.0),
                    (half - 0.012, 0.0),
                    (half, 0.012),
                    (half, 0.05),
                ]
                .iter()
                .map(|(x, h)| v(r.mid.x + x, y(z) + h, z))
                .collect()
            })
            .collect();
        g.add(outward(loft(&rings, [true, true], self.trim)).shaded(40.0));
        let rows = 9;
        let across = if half > 0.2 { 3 } else { 1 };
        let w = (half * 2.0 - 0.03) / f64::from(across);
        for j in 0..rows {
            let z = mix(za - 0.045, zb + 0.040, f64::from(j) / f64::from(rows - 1));
            let a = ((y(z + 0.02) - y(z - 0.02)) / 0.04).atan().to_degrees();
            let f = Face::new(v(r.mid.x, y(z) - 0.001, z), -90.0 - a, 0.0);
            for i in 0..across {
                let x = (f64::from(i) - (f64::from(across) - 1.0) / 2.0) * w;
                g.add(board(
                    &f,
                    v(x, 0.0, 0.002),
                    [w * 0.97, 0.052],
                    (i + j) as usize,
                    &mut self.chance,
                ));
            }
        }
    }
}

/// A strap that lies along points, its flat side towards `up`.
fn strap(p: &[V], up: &[V], wide: f64) -> Geo {
    let line = spline(p, &[], false, 5);
    let l = Line::new(p.to_vec());
    let ups: Vec<V> = line
        .iter()
        .map(|q| {
            let s = l.nearest(*q).0;
            let k = l.at.iter().rposition(|a| *a <= s).unwrap_or(0).min(p.len() - 2);
            let t = (s - l.at[k]) / (l.at[k + 1] - l.at[k]).max(1e-9);
            up[k].lerp(up[k + 1], t).unit()
        })
        .collect();
    outward(sweep(&line, Some(&ups), &bar_section(wide, 0.0036, 0.0012), Mat::Belt)).shaded(60.0)
}

/// A pilot's seat.
pub(crate) fn seat(e: &Eject) -> Result<Geo, String> {
    let (m, m2) = (mat(&e.m)?, mat(&e.m2)?);
    let mut g = Geo::default();
    // Everything leans back round the hip point.
    let lean = e.lean;
    let back = |g: Geo| g.turned([-lean, 0.0, 0.0]);
    let pad = |at: V, size: [f64; 3], pow: f64, m: Mat| blob(size, pow, 7, m).shaded(60.0).at(at);
    let harness = |g: &mut Geo, top: f64, deep: f64| {
        for s in [1.0, -1.0] {
            let p = [
                v(s * 0.075, top, deep),
                v(s * 0.085, top - 0.10, deep + 0.055),
                v(s * 0.080, 0.34, deep + 0.075),
                v(s * 0.045, 0.16, deep + 0.085),
                v(s * 0.012, 0.075, deep + 0.115),
            ];
            let up = [v(0.0, 0.6, 0.8), v(0.0, 0.2, 1.0), Z, Z, v(0.0, 0.3, 1.0)];
            g.add(strap(&p, &up, 0.044));
            let p = [
                v(s * 0.225, -0.035, 0.02),
                v(s * 0.175, 0.030, 0.085),
                v(s * 0.08, 0.058, 0.125),
                v(s * 0.015, 0.062, 0.135),
            ];
            let up =
                [v(s * 1.0, 0.2, 0.0), v(s * 0.7, 0.7, 0.2), v(0.0, 1.0, 0.4), v(0.0, 1.0, 0.5)];
            g.add(strap(&p, &up, 0.044));
            // An adjuster on the shoulder.
            g.add(
                rbox([0.052, 0.034, 0.008], 0.002, Mat::Satin)
                    .at(v(s * 0.082, 0.36, deep + 0.079))
                    .shaded(40.0),
            );
        }
        let o = v(0.0, 0.066, deep.max(0.0) + 0.128);
        let d = v(0.0, 0.5, 1.0).unit();
        g.add(rod(
            o,
            o + d,
            &[
                (0.0, 0.030, Mat::Satin),
                (0.010, 0.030, Mat::Satin),
                (0.013, 0.027, Mat::Satin),
                (0.014, 0.022, Mat::Steel),
                (0.018, 0.020, Mat::Steel),
                (0.019, 0.0, Mat::Steel),
            ],
            20,
        ));
    };
    match e.kind.as_str() {
        "eject" => {
            let mut b = Geo::default();
            // The rails it goes up on, and the frame between them.
            for s in [1.0, -1.0] {
                b.add(
                    rbox([0.046, 1.36, 0.062], 0.006, Mat::Tone5)
                        .at(v(s * 0.158, 0.32, -0.265))
                        .shaded(40.0),
                );
                b.add(
                    rbox([0.020, 1.30, 0.020], 0.003, Mat::Steel)
                        .at(v(s * 0.158, 0.32, -0.226))
                        .shaded(40.0),
                );
                for k in 0..6 {
                    b.add(rod(
                        v(s * 0.182, 0.24 * f64::from(k) - 0.20, -0.262),
                        v(s, 0.24 * f64::from(k) - 0.20, -0.262),
                        &[
                            (0.0, 0.007, Mat::Steel),
                            (0.004, 0.006, Mat::Steel),
                            (0.004, 0.0, Mat::Steel),
                        ],
                        6,
                    ));
                }
                // The tubes that shoot it out.
                b.add(rod(
                    v(s * 0.095, -0.24, -0.215),
                    v(s * 0.095, 2.0, -0.215),
                    &[
                        (0.0, 0.0, m2),
                        (0.0, 0.022, m2),
                        (0.01, 0.025, m2),
                        (1.02, 0.025, m2),
                        (1.03, 0.018, Mat::Steel),
                        (1.10, 0.018, Mat::Steel),
                        (1.10, 0.0, Mat::Steel),
                    ],
                    14,
                ));
            }
            b.add(rbox([0.30, 0.86, 0.055], 0.012, m2).at(v(0.0, 0.26, -0.180)).shaded(45.0));
            // The box for the parachute, the headrest on it.
            b.add(rbox([0.365, 0.245, 0.170], 0.026, m2).at(v(0.0, 0.830, -0.150)).shaded(45.0));
            b.add(rbox([0.330, 0.012, 0.150], 0.004, m).at(v(0.0, 0.957, -0.150)).shaded(45.0));
            b.add(pad(v(0.0, 0.800, -0.062), [0.215, 0.175, 0.062], 4.0, m));
            for s in [1.0, -1.0] {
                // Cheeks beside the head, breakers for the canopy, drogue.
                b.add(
                    rbox([0.026, 0.205, 0.105], 0.009, m2)
                        .at(v(s * 0.156, 0.810, -0.048))
                        .shaded(45.0),
                );
                let o = v(s * 0.135, 0.955, -0.150);
                b.add(rod(
                    o,
                    o + Y,
                    &[
                        (0.0, 0.014, Mat::Steel),
                        (0.05, 0.012, Mat::Steel),
                        (0.075, 0.0, Mat::Steel),
                    ],
                    8,
                ));
            }
            b.add(rod(
                v(0.205, 0.52, -0.170),
                v(0.205, 2.0, -0.170),
                &[
                    (0.0, 0.0, Mat::Tone1),
                    (0.0, 0.034, Mat::Tone1),
                    (0.008, 0.040, Mat::Tone1),
                    (0.36, 0.040, Mat::Tone1),
                    (0.37, 0.034, Mat::Tone3),
                    (0.385, 0.030, Mat::Tone3),
                    (0.385, 0.0, Mat::Tone3),
                ],
                18,
            ));
            // Red triangles that warn.
            for s in [1.0, -1.0] {
                let t = [[0.0, 0.0], [0.040, 0.0], [0.021, 0.034], [0.019, 0.034]];
                b.add(slab(&t, v(s * 0.1838, 0.80, -0.215), Z, Y, 0.0016, Mat::Tone4));
            }
            // Cushion for the back, in two fields.
            b.add(pad(v(0.0, 0.225, -0.118), [0.350, 0.270, 0.085], 4.5, m));
            b.add(pad(v(0.0, 0.515, -0.122), [0.335, 0.330, 0.080], 4.5, m));
            b.add(pad(v(0.0, 0.060, -0.092), [0.300, 0.110, 0.070], 3.5, m));
            harness(&mut b, 0.690, -0.085);
            g.add(back(b));
            // The bucket: two sides, a floor, the pad with the kit below it.
            for s in [1.0, -1.0] {
                let p = [
                    [-0.225, -0.185],
                    [0.330, -0.185],
                    [0.352, -0.120],
                    [0.330, -0.030],
                    [0.120, 0.010],
                    [-0.020, 0.105],
                    [-0.160, 0.115],
                    [-0.235, 0.060],
                ];
                g.add(slab(&p, v(s * 0.226, 0.0, 0.0), Z, Y, 0.014, m2));
                g.add(
                    rbox([0.034, 0.024, 0.300], 0.009, m2)
                        .at(v(s * 0.226, 0.045, 0.02))
                        .turned([6.0, 0.0, 0.0])
                        .shaded(45.0),
                );
                // Handles at its sides: one yellow, one plain.
                let c = if s > 0.0 { Mat::Tone3 } else { Mat::Tone1 };
                let line = spline(
                    &[
                        v(s * 0.238, -0.03, 0.16),
                        v(s * 0.246, 0.035, 0.175),
                        v(s * 0.246, 0.040, 0.225),
                        v(s * 0.238, -0.025, 0.250),
                    ],
                    &[],
                    false,
                    5,
                );
                g.add(tube(&line, 0.0065, 8, c).shaded(60.0));
                // Straps for the legs.
                let hold: Vec<V> = (0..=10)
                    .map(|k| {
                        let a = f64::from(k) / 10.0 * TAU * 0.92;
                        v(s * (0.13 + 0.052 * a.cos()), -0.085 + 0.046 * a.sin(), 0.385)
                    })
                    .collect();
                g.add(tube(&hold, 0.0055, 6, Mat::Belt).shaded(60.0));
            }
            g.add(rbox([0.440, 0.105, 0.520], 0.016, m2).at(v(0.0, -0.140, 0.065)).shaded(45.0));
            g.add(pad(v(0.0, -0.072, 0.080), [0.408, 0.090, 0.470], 5.0, m));
            g.add(pad(v(0.0, -0.060, 0.255), [0.390, 0.080, 0.110], 3.0, m));
            // The handle between the knees, yellow and black.
            #[expect(clippy::approx_constant, reason = "a place on the seat, not 1/pi")]
            let front = 0.318;
            let loop_: Vec<V> = (0..=22)
                .map(|k| {
                    let a = PI * f64::from(k) / 22.0;
                    v(
                        0.046 * a.cos().signum() * a.cos().abs().powf(0.7),
                        -0.058 + 0.082 * a.sin().powf(0.62),
                        front,
                    )
                })
                .collect();
            let mut h = tube(&loop_, 0.0078, 10, Mat::Tone3).shaded(60.0);
            for (k, m) in h.m.iter_mut().enumerate() {
                if (k / 10) % 4 >= 2 {
                    *m = Mat::Dark;
                }
            }
            g.add(h);
        }
        "armour" => {
            let mut b = Geo::default();
            for s in [1.0, -1.0] {
                b.add(
                    rbox([0.040, 1.10, 0.050], 0.008, Mat::Tone1)
                        .at(v(s * 0.150, 0.20, -0.235))
                        .shaded(40.0),
                );
                // Plates that stand beside the shoulders.
                let p = [
                    [-0.190, -0.02],
                    [0.060, -0.02],
                    [0.140, 0.12],
                    [0.150, 0.42],
                    [0.090, 0.60],
                    [-0.030, 0.68],
                    [-0.150, 0.68],
                    [-0.190, 0.60],
                ];
                b.add(slab(&p, v(s * 0.262, 0.0, 0.0), Z, Y, 0.016, m2));
                b.add(rod(
                    v(s * 0.20, 0.10, -0.245),
                    v(s * 0.20, 1.0, -0.245),
                    &[
                        (0.0, 0.0, Mat::Steel),
                        (0.0, 0.016, Mat::Steel),
                        (0.22, 0.016, Mat::Steel),
                        (0.22, 0.022, m2),
                        (0.50, 0.022, m2),
                        (0.50, 0.0, m2),
                    ],
                    12,
                ));
            }
            b.add(rbox([0.500, 0.720, 0.030], 0.012, m2).at(v(0.0, 0.330, -0.190)).shaded(45.0));
            b.add(pad(v(0.0, 0.215, -0.128), [0.410, 0.300, 0.095], 4.5, m));
            b.add(pad(v(0.0, 0.520, -0.132), [0.390, 0.320, 0.090], 4.5, m));
            b.add(rbox([0.250, 0.200, 0.030], 0.010, m2).at(v(0.0, 0.800, -0.175)).shaded(45.0));
            b.add(pad(v(0.0, 0.800, -0.135), [0.235, 0.175, 0.070], 3.6, m));
            harness(&mut b, 0.690, -0.090);
            g.add(back(b));
            g.add(rbox([0.500, 0.040, 0.500], 0.014, m2).at(v(0.0, -0.140, 0.055)).shaded(45.0));
            g.add(pad(v(0.0, -0.085, 0.065), [0.440, 0.100, 0.480], 5.0, m));
            for s in [1.0, -1.0] {
                g.add(
                    rbox([0.022, 0.120, 0.440], 0.008, m2)
                        .at(v(s * 0.252, -0.085, 0.040))
                        .shaded(45.0),
                );
                g.add(stick(
                    v(s * 0.19, -0.15, 0.24),
                    v(s * 0.19, -0.33, 0.16),
                    0.014,
                    10,
                    Mat::Steel,
                ));
                g.add(
                    rbox([0.040, 0.024, 0.560], 0.005, Mat::Steel)
                        .at(v(s * 0.19, -0.335, 0.0))
                        .shaded(45.0),
                );
            }
        }
        "liner" => {
            let mut b = Geo::default();
            b.add(rbox([0.460, 0.640, 0.070], 0.026, m2).at(v(0.0, 0.330, -0.175)).shaded(50.0));
            b.add(pad(v(0.0, 0.200, -0.118), [0.440, 0.290, 0.110], 4.2, m));
            b.add(pad(v(0.0, 0.495, -0.120), [0.430, 0.330, 0.105], 4.2, m));
            for s in [1.0, -1.0] {
                b.add(pad(v(s * 0.205, 0.33, -0.095), [0.070, 0.54, 0.100], 2.8, m));
                b.add(stick(
                    v(s * 0.07, 0.62, -0.165),
                    v(s * 0.07, 0.76, -0.165),
                    0.007,
                    8,
                    Mat::Satin,
                ));
            }
            b.add(pad(v(0.0, 0.790, -0.135), [0.270, 0.170, 0.095], 3.4, m));
            harness(&mut b, 0.660, -0.075);
            g.add(back(b));
            g.add(rbox([0.480, 0.060, 0.480], 0.020, m2).at(v(0.0, -0.150, 0.050)).shaded(45.0));
            g.add(pad(v(0.0, -0.080, 0.065), [0.460, 0.125, 0.480], 4.6, m));
            for s in [1.0, -1.0] {
                // Arms that fold up.
                g.add(
                    rbox([0.050, 0.036, 0.330], 0.014, Mat::Leather)
                        .at(v(s * 0.268, 0.135, 0.045))
                        .shaded(50.0),
                );
                g.add(stick(
                    v(s * 0.268, 0.115, -0.105),
                    v(s * 0.232, 0.020, -0.150),
                    0.011,
                    10,
                    Mat::Satin,
                ));
                g.add(
                    rbox([0.036, 0.020, 0.620], 0.004, Mat::Steel)
                        .at(v(s * 0.15, -0.385, -0.02))
                        .shaded(45.0),
                );
            }
            let c = v(0.0, -0.385, 0.03);
            g.add(rod(
                c,
                c + Y,
                &[
                    (0.0, 0.17, Mat::Tone1),
                    (0.02, 0.165, Mat::Tone1),
                    (0.05, 0.095, Mat::Tone1),
                    (0.19, 0.085, Mat::Tone1),
                    (0.215, 0.12, Mat::Tone1),
                ],
                20,
            ));
        }
        "bucket" => {
            // A pan pressed from one sheet, cushions in it.
            let (nu, nv) = (16, 18);
            let shell = |i: usize, j: usize, out: f64| -> V {
                let u = i as f64 / nu as f64 * 2.0 - 1.0;
                let t = j as f64 / nv as f64;
                let w = through(
                    &[(0.0, 0.205), (0.35, 0.225), (0.55, 0.225), (0.85, 0.205), (1.0, 0.150)],
                    t,
                );
                let side = u.abs().powf(3.2)
                    * through(
                        &[(0.0, 0.03), (0.35, 0.09), (0.55, 0.12), (0.85, 0.07), (1.0, 0.03)],
                        t,
                    );
                let line = [
                    (0.0, [0.0, -0.085, 0.30]),
                    (0.35, [0.0, -0.120, 0.02]),
                    (0.47, [0.0, -0.090, -0.12]),
                    (0.56, [0.0, 0.020, -0.185]),
                    (1.0, [0.0, 0.560, -0.300]),
                ];
                let k = |c: usize| through(&line.map(|q| (q.0, q.1[c])), t);
                let floor = v(0.0, 1.0, 0.0).lerp(v(0.0, 0.2, 1.0), smooth(0.40, 0.60, t)).unit();
                v(u * w, k(1), k(2)) + floor * (side - out)
            };
            let inner = grid(nu, nv, m2, |i, j| shell(i, j, 0.0));
            let q = inner.q[nv / 4 * nu + nu / 2];
            let inner = if inner.face_normal(q).y < 0.0 { inner.flipped() } else { inner };
            g.add(inner.shaded(50.0));
            let outer = grid(nu, nv, m2, |i, j| shell(i, j, 0.006));
            let outer = if outer.face_normal(q).y > 0.0 { outer.flipped() } else { outer };
            g.add(outer.shaded(50.0));
            // Its edge.
            let mut rim: Vec<V> = (0..=nu).map(|i| shell(i, 0, 0.003)).collect();
            rim.extend((1..=nv).map(|j| shell(nu, j, 0.003)));
            rim.extend((0..nu).rev().map(|i| shell(i, nv, 0.003)));
            rim.extend((1..nv).rev().map(|j| shell(0, j, 0.003)));
            let mut line = rim.clone();
            line.push(rim[0]);
            g.add(tube(&line, 0.0065, 7, m2).shaded(60.0));
            g.add(pad(v(0.0, -0.072, 0.085), [0.395, 0.085, 0.420], 4.5, m));
            let mut b = Geo::default();
            b.add(pad(v(0.0, 0.245, -0.148), [0.365, 0.460, 0.075], 4.5, m));
            harness(&mut b, 0.520, -0.115);
            g.add(b.turned([-lean, 0.0, 0.0]));
            for s in [1.0, -1.0] {
                g.add(stick(
                    v(s * 0.16, -0.12, 0.22),
                    v(s * 0.17, -0.30, 0.24),
                    0.011,
                    8,
                    Mat::Steel,
                ));
                g.add(stick(
                    v(s * 0.16, -0.10, -0.12),
                    v(s * 0.17, -0.30, -0.16),
                    0.011,
                    8,
                    Mat::Steel,
                ));
            }
        }
        "sling" => {
            let mut b = Geo::default();
            b.add(pad(v(0.0, 0.300, -0.115), [0.400, 0.640, 0.085], 4.0, m));
            b.add(pad(v(0.0, 0.700, -0.110), [0.240, 0.150, 0.085], 3.2, m));
            harness(&mut b, 0.600, -0.080);
            g.add(b.turned([-lean, 0.0, 0.0]));
            g.add(pad(v(0.0, -0.070, 0.100), [0.420, 0.085, 0.480], 4.4, m));
            for s in [1.0, -1.0] {
                g.add(stick(
                    v(s * 0.215, -0.09, 0.33),
                    v(s * 0.215, -0.07, -0.13),
                    0.012,
                    10,
                    Mat::Steel,
                ));
            }
        }
        k => {
            return Err(format!(
                "there is no pilot's seat {k}; there are: eject, armour, liner, bucket, sling"
            ));
        }
    }
    Ok(g.turned([0.0, e.yaw, 0.0]).at(V::of(e.at)))
}
