//! What a vehicle's screens show, drawn by code into one picture.

use crate::bake::png;
use crate::font;
use crate::math::*;

pub(crate) const WIDE: f64 = 1024.0;
pub(crate) const HIGH: f64 = 768.0;
/// Where each screen lies in the picture: x, y, width, height.
pub(crate) const CLUSTER: [f64; 4] = [0.0, 0.0, 640.0, 240.0];
pub(crate) const MAP: [f64; 4] = [0.0, 240.0, 640.0, 360.0];
pub(crate) const CLIMATE: [f64; 4] = [0.0, 600.0, 640.0, 96.0];
pub(crate) const RACE: [f64; 4] = [640.0, 0.0, 384.0, 240.0];
pub(crate) const DIALS: [f64; 4] = [640.0, 240.0, 384.0, 384.0];
pub(crate) const RADIO: [f64; 4] = [640.0, 624.0, 384.0, 144.0];

type Rgb = [f64; 3];
const WHITE: Rgb = [0.93, 0.95, 0.97];
const GREY: Rgb = [0.48, 0.52, 0.57];
const DIM: Rgb = [0.20, 0.23, 0.27];

struct Canvas {
    px: Vec<Rgb>,
}

impl Canvas {
    /// Lays a colour over every place of a rectangle, as much as `f` says.
    fn put(&mut self, r: [f64; 4], f: impl Fn(f64, f64) -> (Rgb, f64)) {
        let (x0, y0) = (r[0].max(0.0) as usize, r[1].max(0.0) as usize);
        let x1 = ((r[0] + r[2]).ceil().min(WIDE)) as usize;
        let y1 = ((r[1] + r[3]).ceil().min(HIGH)) as usize;
        for y in y0..y1 {
            for x in x0..x1 {
                let (c, a) = f(x as f64 + 0.5, y as f64 + 0.5);
                let a = a.clamp(0.0, 1.0);
                if a > 0.0 {
                    let p = &mut self.px[y * WIDE as usize + x];
                    for k in 0..3 {
                        p[k] = mix(p[k], c[k], a);
                    }
                }
            }
        }
    }
    fn slab(&mut self, r: [f64; 4], round: f64, c: Rgb, a: f64) {
        self.put(r, |x, y| {
            let (hx, hy) = (r[2] / 2.0 - round, r[3] / 2.0 - round);
            let dx = ((x - r[0] - r[2] / 2.0).abs() - hx).max(0.0);
            let dy = ((y - r[1] - r[3] / 2.0).abs() - hy).max(0.0);
            (c, a * (round - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0))
        });
    }
    /// Text with its foot at `y`, starting at `x`; `x` is its middle if asked.
    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, s: &str, x: f64, y: f64, high: f64, thick: f64, c: Rgb, mid: bool) {
        let (lines, long) = font::lines(s, 0.0);
        let x = if mid { x - long * high / 2.0 } else { x };
        let w = thick / 2.0 / high;
        let r = [
            x - thick,
            y - high - thick,
            long * high + thick * 2.0 + high * 0.1,
            high + thick * 2.0,
        ];
        self.put(r, |a, b| {
            let d = font::away(&lines, [(a - x) / high, (y - b) / high]);
            (c, ((w - d) * high + 0.5).clamp(0.0, 1.0))
        });
    }
    /// Part of a ring, from one angle to another, clockwise from the top.
    fn ring(&mut self, at: [f64; 2], r: [f64; 2], a: [f64; 2], c: Rgb, k: f64) {
        let b = r[1] + 1.0;
        self.put([at[0] - b, at[1] - b, b * 2.0, b * 2.0], |x, y| {
            let (dx, dy) = (x - at[0], y - at[1]);
            let d = (dx * dx + dy * dy).sqrt();
            let turn = dx.atan2(-dy).to_degrees();
            let mut t = turn;
            while t < a[0] {
                t += 360.0;
            }
            if t > a[1] {
                return (c, 0.0);
            }
            (c, k * (r[1] - d + 0.5).clamp(0.0, 1.0) * (d - r[0] + 0.5).clamp(0.0, 1.0))
        });
    }
    fn line(&mut self, p: &[[f64; 2]], w: f64, c: Rgb, k: f64) {
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for q in p {
            for i in 0..2 {
                lo[i] = lo[i].min(q[i] - w);
                hi[i] = hi[i].max(q[i] + w);
            }
        }
        let all = [p.to_vec()];
        self.put([lo[0], lo[1], hi[0] - lo[0], hi[1] - lo[1]], |x, y| {
            (c, k * (w / 2.0 - font::away(&all, [x, y]) + 0.5).clamp(0.0, 1.0))
        });
    }
}

fn place(at: [f64; 2], r: f64, deg: f64) -> [f64; 2] {
    let (s, c) = deg.to_radians().sin_cos();
    [at[0] + r * s, at[1] - r * c]
}

/// A round instrument with ticks, figures and a needle.
#[allow(clippy::too_many_arguments)]
fn dial(
    c: &mut Canvas,
    at: [f64; 2],
    r: f64,
    figures: &[&str],
    ticks: usize,
    now: f64,
    hot: f64,
    tint: Rgb,
    name: &str,
) {
    let (from, to) = (-130.0, 130.0);
    c.ring(at, [0.0, r], [-180.0, 180.0], [0.012, 0.014, 0.018], 1.0);
    c.ring(at, [r * 0.965, r], [-180.0, 180.0], [0.30, 0.32, 0.35], 1.0);
    c.ring(at, [r * 0.86, r * 0.90], [mix(from, to, hot), to], [0.92, 0.10, 0.08], 1.0);
    for i in 0..=ticks {
        let t = i as f64 / ticks as f64;
        let a = mix(from, to, t);
        let big = i % (ticks / (figures.len() - 1)).max(1) == 0;
        let (r0, w) = if big { (0.80, r * 0.028) } else { (0.85, r * 0.013) };
        let k = if t >= hot { [0.95, 0.20, 0.16] } else { WHITE };
        c.line(&[place(at, r * r0, a), place(at, r * 0.91, a)], w, k, 1.0);
    }
    for (i, f) in figures.iter().enumerate() {
        let a = mix(from, to, i as f64 / (figures.len() - 1) as f64);
        let q = place(at, r * 0.63, a);
        c.text(f, q[0], q[1] + r * 0.065, r * 0.13, r * 0.024, WHITE, true);
    }
    c.text(name, at[0], at[1] + r * 0.46, r * 0.075, r * 0.014, GREY, true);
    let a = mix(from, to, now);
    c.line(&[place(at, -r * 0.16, a), place(at, r * 0.80, a)], r * 0.035, tint, 1.0);
    c.ring(at, [0.0, r * 0.10], [-180.0, 180.0], [0.10, 0.11, 0.12], 1.0);
    c.ring(at, [r * 0.085, r * 0.10], [-180.0, 180.0], [0.35, 0.37, 0.40], 1.0);
}

/// All screens of a vehicle. `tint` is the colour its lines glow in.
pub(crate) fn picture(tint: Rgb) -> Result<Vec<u8>, String> {
    let mut c = Canvas { px: vec![[0.0; 3]; (WIDE * HIGH) as usize] };
    let deep = tint.map(|t| t * 0.35);
    // The driver's display: speed on the left, revs on the right, the road.
    c.put(CLUSTER, |x, y| {
        let d = ((x - 320.0) / 330.0).powi(2) + ((y - 130.0) / 150.0).powi(2);
        let k = (1.0 - d).max(0.0);
        ([0.012 + deep[0] * 0.16 * k, 0.015 + deep[1] * 0.16 * k, 0.022 + deep[2] * 0.16 * k], 1.0)
    });
    for (at, now, big, small) in
        [([118.0, 124.0], 0.36, "72", "KM/H"), ([522.0, 124.0], 0.44, "4", "GEAR")]
    {
        c.ring(at, [84.0, 98.0], [-135.0, 135.0], [0.09, 0.10, 0.12], 1.0);
        c.ring(at, [84.0, 98.0], [-135.0, mix(-135.0, 135.0, now)], tint, 1.0);
        c.ring(
            at,
            [74.0, 84.0],
            [mix(-135.0, 135.0, now) - 34.0, mix(-135.0, 135.0, now)],
            tint,
            0.28,
        );
        for i in 0..=27 {
            let a = mix(-135.0, 135.0, i as f64 / 27.0);
            let long = if i % 3 == 0 { 103.0 } else { 100.0 };
            c.line(
                &[place(at, 110.0, a), place(at, long, a)],
                if i % 3 == 0 { 2.4 } else { 1.2 },
                if i > 22 && at[0] > 300.0 { [0.95, 0.15, 0.12] } else { GREY },
                1.0,
            );
        }
        c.text(big, at[0], at[1] + 24.0, 54.0, 7.5, WHITE, true);
        c.text(small, at[0], at[1] + 52.0, 11.0, 1.9, GREY, true);
    }
    // The lane ahead with the car in it.
    c.put([232.0, 62.0, 176.0, 128.0], |x, y| {
        let t = (y - 62.0) / 128.0;
        let half = mix(16.0, 84.0, t);
        let u = (x - 320.0) / half;
        let edge = (1.0 - ((u.abs() - 0.96).abs() * half - 1.2)).clamp(0.0, 1.0);
        let fill = if u.abs() < 0.96 { 0.10 + 0.22 * t } else { 0.0 };
        (tint, (edge * t).max(fill * t))
    });
    for i in 0..4 {
        let t = 0.25 + 0.22 * f64::from(i);
        let (y, w) = (62.0 + 128.0 * t, mix(4.0, 15.0, t));
        c.slab([320.0 - w, y, w * 2.0, 3.0 + 3.0 * t], 1.5, WHITE, 0.55 * t);
    }
    c.slab([296.0, 142.0, 48.0, 30.0], 9.0, [0.72, 0.75, 0.79], 1.0);
    c.slab([301.0, 146.0, 38.0, 11.0], 4.0, [0.06, 0.07, 0.09], 1.0);
    c.slab([298.0, 161.0, 9.0, 4.0], 2.0, [0.95, 0.12, 0.10], 1.0);
    c.slab([333.0, 161.0, 9.0, 4.0], 2.0, [0.95, 0.12, 0.10], 1.0);
    c.text("18:24", 320.0, 32.0, 15.0, 2.2, WHITE, true);
    c.text("21 C", 262.0, 32.0, 11.0, 1.7, GREY, true);
    c.text("D4", 378.0, 32.0, 12.0, 1.9, tint, true);
    c.text("486 KM", 320.0, 222.0, 12.0, 1.9, GREY, true);
    for (x, k) in
        [(196.0, [0.16, 0.75, 0.36]), (444.0, [0.16, 0.75, 0.36]), (214.0, DIM), (426.0, DIM)]
    {
        c.ring([x, 26.0], [4.2, 6.0], [-180.0, 180.0], k, 1.0);
    }
    // The map in the middle.
    let [_, my, _, _] = MAP;
    c.put(MAP, |x, y| {
        let n = clouds(v(x / 90.0, y / 90.0, 3.0), 3, 0);
        let park = smooth(0.12, 0.17, n);
        let sea = smooth(-0.20, -0.26, n);
        let mut q = [0.055, 0.066, 0.085];
        for k in 0..3 {
            q[k] = mix(q[k], [0.045, 0.110, 0.080][k], park);
            q[k] = mix(q[k], [0.030, 0.085, 0.150][k], sea);
        }
        (q, 1.0)
    });
    let road = [0.24, 0.27, 0.32];
    for i in 0..9 {
        let x = 150.0 + 62.0 * f64::from(i);
        c.line(&[[x, my + 40.0], [x - 70.0, my + 180.0], [x - 40.0, my + 318.0]], 3.0, road, 0.62);
        let y = my + 56.0 + 31.0 * f64::from(i);
        c.line(&[[120.0, y], [330.0, y + 18.0], [640.0, y - 26.0]], 2.6, road, 0.55);
    }
    let main = [
        [120.0, my + 300.0],
        [250.0, my + 262.0],
        [330.0, my + 190.0],
        [450.0, my + 172.0],
        [640.0, my + 96.0],
    ];
    c.line(&main, 13.0, [0.30, 0.34, 0.40], 1.0);
    let way = [
        [306.0, my + 318.0],
        [318.0, my + 238.0],
        [338.0, my + 190.0],
        [450.0, my + 172.0],
        [470.0, my + 96.0],
        [548.0, my + 40.0],
    ];
    c.line(&way, 15.0, tint.map(|t| t * 0.45), 1.0);
    c.line(&way, 9.0, tint, 1.0);
    c.ring([318.0, my + 238.0], [0.0, 17.0], [-180.0, 180.0], tint, 0.35);
    c.ring([318.0, my + 238.0], [0.0, 10.0], [-180.0, 180.0], WHITE, 1.0);
    c.ring([318.0, my + 238.0], [0.0, 6.5], [-180.0, 180.0], tint, 1.0);
    // What is next, on a card.
    c.slab([112.0, my + 50.0, 168.0, 92.0], 12.0, [0.035, 0.042, 0.055], 0.94);
    c.line(&[[142.0, my + 118.0], [142.0, my + 86.0], [170.0, my + 86.0]], 7.0, WHITE, 1.0);
    c.line(&[[161.0, my + 74.0], [174.0, my + 86.0], [161.0, my + 98.0]], 6.0, WHITE, 1.0);
    c.text("400 M", 192.0, my + 100.0, 21.0, 3.2, WHITE, false);
    c.text("RING ROAD", 192.0, my + 122.0, 10.0, 1.6, GREY, false);
    // Its bars: the menu at the side, facts on top, music below.
    c.put([0.0, my, 84.0, 360.0], |_, _| ([0.022, 0.026, 0.034], 0.98));
    c.put([84.0, my, 556.0, 34.0], |_, _| ([0.022, 0.026, 0.034], 0.90));
    c.put([84.0, my + 318.0, 556.0, 42.0], |_, _| ([0.022, 0.026, 0.034], 0.95));
    c.text("18:24", 104.0, my + 24.0, 14.0, 2.2, WHITE, false);
    c.text("21 C", 604.0, my + 24.0, 12.0, 1.9, WHITE, true);
    c.text("5G", 550.0, my + 24.0, 12.0, 1.9, GREY, true);
    for i in 0..5 {
        let y = my + 40.0 + 66.0 * f64::from(i);
        let k = if i == 1 { tint } else { [0.13, 0.15, 0.18] };
        c.slab([22.0, y, 40.0, 40.0], 11.0, k, 1.0);
        let w = if i == 1 { [0.03, 0.04, 0.05] } else { WHITE };
        match i {
            0 => c.line(
                &[
                    [31.0, y + 21.0],
                    [42.0, y + 11.0],
                    [53.0, y + 21.0],
                    [53.0, y + 30.0],
                    [31.0, y + 30.0],
                    [31.0, y + 21.0],
                ],
                2.6,
                w,
                1.0,
            ),
            1 => c.line(
                &[
                    [33.0, y + 31.0],
                    [42.0, y + 9.0],
                    [51.0, y + 31.0],
                    [42.0, y + 26.0],
                    [33.0, y + 31.0],
                ],
                2.6,
                w,
                1.0,
            ),
            2 => {
                c.line(
                    &[[37.0, y + 29.0], [37.0, y + 12.0], [51.0, y + 10.0], [51.0, y + 26.0]],
                    2.6,
                    w,
                    1.0,
                );
                c.ring([34.5, y + 29.0], [0.0, 3.8], [-180.0, 180.0], w, 1.0);
                c.ring([48.5, y + 26.5], [0.0, 3.8], [-180.0, 180.0], w, 1.0);
            }
            3 => c.line(
                &[
                    [33.0, y + 11.0],
                    [33.0, y + 17.0],
                    [46.0, y + 30.0],
                    [52.0, y + 30.0],
                    [52.0, y + 25.0],
                    [46.0, y + 24.0],
                ],
                2.8,
                w,
                1.0,
            ),
            _ => {
                for k in 0..4 {
                    let (a, b) = (f64::from(k % 2) * 13.0, f64::from(k / 2) * 13.0);
                    c.slab([31.0 + a, y + 9.0 + b, 9.0, 9.0], 2.5, w, 1.0);
                }
            }
        }
    }
    c.slab([100.0, my + 325.0, 28.0, 28.0], 6.0, tint.map(|t| t * 0.7), 1.0);
    c.text("NIGHT DRIVE", 140.0, my + 340.0, 11.0, 1.8, WHITE, false);
    c.slab([140.0, my + 347.0, 190.0, 3.0], 1.5, DIM, 1.0);
    c.slab([140.0, my + 347.0, 96.0, 3.0], 1.5, tint, 1.0);
    for (i, x) in [470.0, 510.0, 550.0].iter().enumerate() {
        let y = my + 339.0;
        if i == 1 {
            c.slab([x - 6.0, y - 8.0, 4.5, 16.0], 1.5, WHITE, 1.0);
            c.slab([x + 2.0, y - 8.0, 4.5, 16.0], 1.5, WHITE, 1.0);
        } else {
            let s = if i == 0 { -1.0 } else { 1.0 };
            c.line(
                &[[x - 5.0 * s, y - 7.0], [x + 4.0 * s, y], [x - 5.0 * s, y + 7.0]],
                3.0,
                WHITE,
                1.0,
            );
        }
    }
    // The climate strip.
    c.put(CLIMATE, |_, _| ([0.010, 0.012, 0.015], 1.0));
    let y = CLIMATE[1];
    for (x, t) in [(74.0, "21.5"), (566.0, "21.5")] {
        c.text(t, x, y + 60.0, 26.0, 3.6, WHITE, true);
        c.text("-", x - 52.0, y + 58.0, 20.0, 3.4, [0.25, 0.55, 0.95], true);
        c.text("+", x + 52.0, y + 58.0, 20.0, 3.4, [0.95, 0.30, 0.18], true);
    }
    for i in 0..5 {
        let x = 176.0 + 72.0 * f64::from(i);
        c.slab([x - 26.0, y + 22.0, 52.0, 52.0], 10.0, [0.045, 0.052, 0.062], 1.0);
        let k = if i == 0 { tint } else { WHITE };
        match i {
            0 | 4 => {
                // A seat with warmth rising.
                c.line(
                    &[[x - 9.0, y + 36.0], [x - 5.0, y + 58.0], [x + 9.0, y + 58.0]],
                    4.0,
                    k,
                    1.0,
                );
                c.line(
                    &[[x + 2.0, y + 34.0], [x + 5.0, y + 41.0], [x + 2.0, y + 48.0]],
                    2.2,
                    k,
                    1.0,
                );
                c.line(
                    &[[x + 9.0, y + 34.0], [x + 12.0, y + 41.0], [x + 9.0, y + 48.0]],
                    2.2,
                    k,
                    1.0,
                );
            }
            2 => {
                for a in 0..4 {
                    let q = place([x, y + 47.0], 8.0, 90.0 * f64::from(a) + 20.0);
                    c.ring(q, [0.0, 5.4], [-180.0, 180.0], k, 1.0);
                }
                c.ring([x, y + 47.0], [0.0, 3.0], [-180.0, 180.0], [0.045, 0.052, 0.062], 1.0);
            }
            _ => {
                c.line(
                    &[
                        [x - 13.0, y + 58.0],
                        [x - 9.0, y + 37.0],
                        [x + 9.0, y + 37.0],
                        [x + 13.0, y + 58.0],
                        [x - 13.0, y + 58.0],
                    ],
                    2.4,
                    k,
                    1.0,
                );
                for a in 0..3 {
                    let q = x - 6.0 + 6.0 * f64::from(a);
                    c.line(
                        &[[q, y + 64.0], [q + 1.5, y + 54.0], [q - 1.5, y + 49.0], [q, y + 42.0]],
                        1.8,
                        k,
                        1.0,
                    );
                }
            }
        }
    }
    // A racing display.
    let [rx, _, _, _] = RACE;
    c.put(RACE, |_, _| ([0.006, 0.007, 0.009], 1.0));
    for i in 0..15 {
        let k = match i {
            0..=4 => [0.10, 0.85, 0.30],
            5..=9 => [0.95, 0.75, 0.08],
            _ => [0.95, 0.12, 0.10],
        };
        c.slab(
            [rx + 14.0 + 24.0 * f64::from(i), 12.0, 19.0, 15.0],
            3.0,
            k,
            if i < 9 { 1.0 } else { 0.16 },
        );
    }
    c.slab([rx + 140.0, 44.0, 104.0, 128.0], 8.0, [0.05, 0.055, 0.065], 1.0);
    c.text("4", rx + 192.0, 152.0, 88.0, 14.0, WHITE, true);
    for (x, t, s) in [(70.0, "214", "KM/H"), (314.0, "7850", "RPM")] {
        c.text(t, rx + x, 92.0, 30.0, 4.8, WHITE, true);
        c.text(s, rx + x, 112.0, 10.0, 1.8, GREY, true);
    }
    for (x, t, s, k) in
        [(70.0, "88", "WATER", [0.25, 0.75, 0.95]), (314.0, "104", "OIL", [0.95, 0.75, 0.08])]
    {
        c.text(t, rx + x, 156.0, 22.0, 3.6, k, true);
        c.text(s, rx + x, 172.0, 9.0, 1.6, GREY, true);
    }
    c.slab([rx + 14.0, 186.0, 356.0, 42.0], 6.0, [0.03, 0.10, 0.05], 1.0);
    c.text("1.43.218", rx + 110.0, 216.0, 20.0, 3.2, WHITE, true);
    c.text("-0.241", rx + 292.0, 216.0, 20.0, 3.2, [0.15, 0.90, 0.35], true);
    // Round instruments.
    let [dx, dy, _, _] = DIALS;
    c.put(DIALS, |_, _| ([0.008, 0.009, 0.011], 1.0));
    let red = [0.98, 0.22, 0.10];
    dial(
        &mut c,
        [dx + 96.0, dy + 96.0],
        90.0,
        &["0", "40", "80", "120", "160", "200", "240"],
        24,
        0.0,
        1.1,
        red,
        "KM/H",
    );
    dial(
        &mut c,
        [dx + 288.0, dy + 96.0],
        90.0,
        &["0", "1", "2", "3", "4", "5", "6", "7", "8"],
        32,
        0.10,
        0.82,
        red,
        "X1000",
    );
    dial(&mut c, [dx + 96.0, dy + 288.0], 90.0, &["E", "", "F"], 8, 0.72, 1.1, red, "FUEL");
    dial(&mut c, [dx + 288.0, dy + 288.0], 90.0, &["C", "", "H"], 8, 0.46, 0.88, red, "WATER");
    // A radio with keys.
    let [ox, oy, _, _] = RADIO;
    c.put(RADIO, |_, _| ([0.012, 0.014, 0.017], 1.0));
    c.slab([ox + 92.0, oy + 12.0, 200.0, 62.0], 5.0, [0.02, 0.05, 0.06], 1.0);
    c.text("FM 101.4", ox + 192.0, oy + 50.0, 24.0, 3.4, tint, true);
    for i in 0..6 {
        let x = ox + 24.0 + 58.0 * f64::from(i);
        c.slab([x, oy + 92.0, 48.0, 34.0], 5.0, [0.07, 0.075, 0.085], 1.0);
        c.text(&format!("{}", i + 1), x + 24.0, oy + 115.0, 13.0, 2.1, WHITE, true);
    }
    let rgb: Vec<u8> =
        (c.px.iter()).flat_map(|p| p.map(|q| (q.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)).collect();
    png(&rgb, WIDE as u32, HIGH as u32)
}
