//! What the screens of ships, control rooms, spacecraft, buses and machines
//! show, drawn by code into one picture (the material `readout`): sixteen
//! pages, four in a row.

mod road;

use crate::bake::png;
use crate::flight::{FINE, Paper, WIDE, spot};
use crate::math::*;

/// The picture's height, in the measure of [`WIDE`].
pub(crate) const TALL: f64 = 1024.0;

type Rgb = [f64; 3];
const WHITE: Rgb = [0.90, 0.93, 0.95];
const GREY: Rgb = [0.40, 0.45, 0.50];
const GREEN: Rgb = [0.18, 0.92, 0.42];
const CYAN: Rgb = [0.22, 0.80, 0.95];
const AMBER: Rgb = [0.98, 0.60, 0.08];
const RED: Rgb = [0.95, 0.12, 0.08];
const NIGHT: Rgb = [0.006, 0.012, 0.022];

/// The pages by name, in the order they lie in the picture.
pub(crate) const PAGES: [&str; 16] = [
    "radar", "chart", "conning", "engine", "status", "depth", "camera", "targets", "stars", "hull",
    "orbit", "power", "dials", "route", "works", "rear",
];

/// Where a page lies in the picture.
pub(crate) fn page(name: &str) -> Result<[f64; 4], String> {
    let k = PAGES
        .iter()
        .position(|p| *p == name)
        .ok_or_else(|| format!("a screen shows one of {}, not {name}", PAGES.join(", ")))?;
    Ok([(k % 4) as f64 * 256.0, (k / 4) as f64 * 256.0, 256.0, 256.0])
}

/// A page to draw on: 256 by 256, its corner at 0.
struct Page<'a> {
    p: &'a mut Paper,
    o: [f64; 2],
}

impl Page<'_> {
    fn at(&self, a: [f64; 2]) -> [f64; 2] {
        [self.o[0] + a[0], self.o[1] + a[1]]
    }
    fn fill(&mut self, r: [f64; 4], c: Rgb) {
        let a = self.at([r[0], r[1]]);
        self.p.fill([a[0], a[1], r[2], r[3]], c);
    }
    fn put(&mut self, r: [f64; 4], f: impl Fn(f64, f64) -> (Rgb, f64)) {
        let (a, o) = (self.at([r[0], r[1]]), self.o);
        self.p.put([a[0], a[1], r[2], r[3]], |x, y| f(x - o[0], y - o[1]));
    }
    fn line(&mut self, l: &[[f64; 2]], w: f64, c: Rgb) {
        let l: Vec<[f64; 2]> = l.iter().map(|a| self.at(*a)).collect();
        self.p.line(&l, w, c);
    }
    fn ring(&mut self, at: [f64; 2], r: [f64; 2], a: [f64; 2], c: Rgb) {
        let at = self.at(at);
        self.p.ring(at, r, a, c);
    }
    fn text(&mut self, s: &str, x: f64, y: f64, high: f64, c: Rgb, left: bool) {
        let a = self.at([x, y]);
        self.p.text(s, a[0], a[1], high, c, left);
    }
    /// A title over the page and what stands in its corner.
    fn head(&mut self, title: &str, right: &str) {
        self.fill([0.0, 0.0, 256.0, 17.0], [0.035, 0.060, 0.085]);
        self.text(title, 7.0, 12.5, 8.0, WHITE, true);
        self.text(right, 214.0, 12.5, 7.0, CYAN, false);
        self.line(&[[0.0, 17.5], [256.0, 17.5]], 0.8, [0.10, 0.22, 0.30]);
    }
    /// A bar that is full up to `k`, with its name and number.
    fn bar(&mut self, at: [f64; 2], size: [f64; 2], k: f64, c: Rgb, name: &str, value: &str) {
        let [x, y] = at;
        let [w, h] = size;
        self.fill([x, y, w, h], [0.030, 0.045, 0.060]);
        self.fill([x, y + h * (1.0 - k), w, h * k], c.map(|q| q * 0.75));
        self.line(&[[x - 3.0, y + h * (1.0 - k)], [x + w + 3.0, y + h * (1.0 - k)]], 1.4, c);
        self.line(&[[x, y], [x + w, y], [x + w, y + h], [x, y + h], [x, y]], 0.7, GREY);
        self.text(name, x + w / 2.0, y - 4.0, 6.0, GREY, false);
        self.text(value, x + w / 2.0, y + h + 11.0, 8.0, WHITE, false);
    }
}

fn small(x: f64, y: f64, n: f64, seed: f64) -> f64 {
    clouds(v(x * n, y * n, seed), 5, 0)
}

/// Rings, a sweep, the coast as it echoes, ships with their ways.
fn radar(g: &mut Page<'_>) {
    g.fill([0.0, 0.0, 256.0, 256.0], NIGHT);
    let (at, r) = ([116.0, 137.0], 106.0);
    g.put([0.0, 18.0, 256.0, 238.0], |x, y| {
        let d = (x - at[0]).hypot(y - at[1]);
        let turn = (x - at[0]).atan2(at[1] - y).to_degrees();
        let sweep = 1.0 - ((62.0 - turn).rem_euclid(360.0) / 95.0).min(1.0);
        let c = [0.004 + 0.012 * sweep, 0.026 + 0.075 * sweep, 0.040 + 0.055 * sweep];
        (c, (r - d) * FINE + 0.5)
    });
    // Land gives a broken edge on the side the radar sees.
    g.put([0.0, 18.0, 256.0, 238.0], |x, y| {
        let (dx, dy) = (x - at[0], y - at[1]);
        let d = dx.hypot(dy);
        let shore = 74.0 + 34.0 * (small(dx.atan2(dy) * 0.9, 0.0, 1.7, 3.0) - 0.5) * 2.0;
        let west = smooth(-20.0, -52.0, dx + dy * 0.35);
        let k = west * smooth(shore, shore + 5.0, d) * smooth(shore + 34.0, shore + 8.0, d);
        let grain = smooth(0.42, 0.60, small(x, y, 0.16, 5.0));
        ([0.80, 0.72, 0.12], k * grain * if d < r { 0.95 } else { 0.0 })
    });
    for i in 1..=4 {
        let q = r * f64::from(i) / 4.0;
        g.ring(at, [q - 0.5, q + 0.3], [-180.0, 180.0], [0.10, 0.42, 0.30]);
    }
    for i in 0..36 {
        let a = f64::from(i) * 10.0;
        let long = if i % 3 == 0 { 7.0 } else { 3.5 };
        g.line(&[spot(at, r - long, a), spot(at, r, a)], 0.8, GREEN);
    }
    g.line(&[at, spot(at, r, 0.0)], 0.9, WHITE);
    g.line(&[at, spot(at, r, 62.0)], 1.0, GREEN);
    for (d, a, way, c) in [
        (46.0, 24.0, 205.0, CYAN),
        (71.0, 78.0, 300.0, CYAN),
        (88.0, 128.0, 340.0, AMBER),
        (35.0, 160.0, 12.0, CYAN),
        (63.0, 188.0, 40.0, CYAN),
    ] {
        let q = spot(at, d, a);
        g.ring(q, [3.6, 4.6], [-180.0, 180.0], c);
        g.line(&[q, spot(q, 15.0, way)], 0.8, c);
    }
    g.head("RADAR X-BAND", "RNG 12 NM");
    for (i, (a, b, c)) in [
        ("HDG", "048.2", WHITE),
        ("SOG", "21.4", WHITE),
        ("VRM", "3.62", GREEN),
        ("EBL", "128.0", GREEN),
        ("CPA", "0.4", AMBER),
        ("TCPA", "11:30", AMBER),
    ]
    .iter()
    .enumerate()
    {
        let y = 34.0 + 34.0 * i as f64;
        g.text(a, 228.0, y, 6.0, GREY, true);
        g.text(b, 228.0, y + 11.0, 7.5, *c, true);
    }
}

/// Water by its depth, land, buoys, the way laid out and the ship on it.
fn chart(g: &mut Page<'_>) {
    let deep =
        |x: f64, y: f64| small(x, y, 0.011, 9.0) + 0.0016 * (y - 120.0) - 0.0008 * (x - 128.0);
    g.put([0.0, 0.0, 256.0, 256.0], |x, y| {
        let d = deep(x, y);
        let c = if d > 0.60 {
            [0.52, 0.43, 0.20]
        } else if d > 0.575 {
            [0.25, 0.36, 0.20]
        } else if d > 0.53 {
            [0.055, 0.21, 0.36]
        } else if d > 0.47 {
            [0.034, 0.115, 0.215]
        } else {
            [0.018, 0.050, 0.100]
        };
        (c, 1.0)
    });
    g.put([0.0, 0.0, 256.0, 256.0], |x, y| {
        let d = deep(x, y);
        let edge = [0.60, 0.575, 0.53, 0.47, 0.42].iter().fold(9.0f64, |a, e| a.min((d - e).abs()));
        ([0.10, 0.20, 0.28], 1.0 - smooth(0.0008, 0.0022, edge))
    });
    for i in 0..5 {
        let k = f64::from(i) * 56.0 + 14.0;
        g.line(&[[k, 18.0], [k, 256.0]], 0.4, [0.12, 0.17, 0.22]);
        g.line(&[[0.0, k + 12.0], [256.0, k + 12.0]], 0.4, [0.12, 0.17, 0.22]);
    }
    let way = [[24.0, 60.0], [86.0, 84.0], [128.0, 130.0], [186.0, 142.0], [238.0, 92.0]];
    g.line(&way, 1.5, RED);
    for q in way {
        g.ring(q, [3.4, 4.8], [-180.0, 180.0], RED);
    }
    let at = [110.0, 110.0];
    g.line(
        &[spot(at, 9.0, 137.0), spot(at, 6.0, 257.0), spot(at, 6.0, 17.0), spot(at, 9.0, 137.0)],
        1.5,
        WHITE,
    );
    g.line(&[at, spot(at, 38.0, 137.0)], 1.0, WHITE);
    for (x, y, c) in [
        (146.0, 118.0, GREEN),
        (120.0, 152.0, RED),
        (200.0, 128.0, GREEN),
        (172.0, 160.0, RED),
        (66.0, 62.0, AMBER),
    ] {
        g.line(&[[x, y - 4.0], [x + 3.4, y + 2.4], [x - 3.4, y + 2.4], [x, y - 4.0]], 1.5, c);
    }
    for (x, y, s) in [
        (40.0, 120.0, "24"),
        (70.0, 146.0, "18"),
        (150.0, 96.0, "11"),
        (206.0, 170.0, "32"),
        (96.0, 190.0, "41"),
        (30.0, 196.0, "37"),
    ] {
        g.text(s, x, y, 6.0, [0.45, 0.62, 0.74], false);
    }
    g.head("CHART 1:50 000", "ROUTE 04");
    g.fill([0.0, 236.0, 256.0, 20.0], [0.020, 0.034, 0.050]);
    g.text("NEXT WP 05   1.84 NM   071.5   ETA 14:26", 8.0, 249.0, 6.8, WHITE, true);
}

/// Heading, speed and rudder in large figures.
fn conning(g: &mut Page<'_>) {
    g.fill([0.0, 0.0, 256.0, 256.0], NIGHT);
    let at = [128.0, 122.0];
    g.ring(at, [64.0, 82.0], [-180.0, 180.0], [0.025, 0.040, 0.055]);
    for i in 0..72 {
        let a = f64::from(i) * 5.0 - 48.0;
        let long = if i % 2 == 0 { 8.0 } else { 4.0 };
        g.line(
            &[spot(at, 82.0 - long, a), spot(at, 82.0, a)],
            0.8,
            if i % 6 == 0 { WHITE } else { GREY },
        );
    }
    for (s, a) in [("N", 0.0), ("E", 90.0), ("S", 180.0), ("W", 270.0)] {
        let q = spot(at, 65.0, a - 48.0);
        g.text(s, q[0], q[1] + 4.0, 8.5, if s == "N" { RED } else { WHITE }, false);
    }
    g.line(&[[128.0, 34.0], [122.0, 25.0], [134.0, 25.0], [128.0, 34.0]], 1.6, AMBER);
    g.text("048.2", 128.0, 122.0, 21.0, WHITE, false);
    g.text("HEADING", 128.0, 136.0, 6.0, GREY, false);
    g.text("21.4 KN", 128.0, 155.0, 10.0, CYAN, false);
    // The rudder: green to the right, red to the left.
    let r = [128.0, 178.0];
    g.ring(r, [47.0, 53.0], [90.0, 180.0], [0.05, 0.28, 0.13]);
    g.ring(r, [47.0, 53.0], [-180.0, -90.0], [0.30, 0.05, 0.04]);
    for i in -7..=7 {
        let a = 180.0 - f64::from(i) * 10.0;
        g.line(&[spot(r, 44.0, a), spot(r, 53.0, a)], 0.9, WHITE);
    }
    g.line(&[spot(r, 20.0, 172.0), spot(r, 51.0, 172.0)], 2.6, AMBER);
    g.text("RUDDER 4", 128.0, 190.0, 7.0, WHITE, false);
    g.head("CONNING", "AUTO TRACK");
    for (x, a, b) in [
        (24.0, "DEPTH", "41.6"),
        (24.0, "DRIFT", "0.3"),
        (232.0, "WIND", "18.2"),
        (232.0, "ROT", "-1.5"),
    ] {
        let y = if a == "DEPTH" || a == "WIND" { 40.0 } else { 212.0 };
        g.text(a, x, y, 6.0, GREY, false);
        g.text(b, x, y + 13.0, 9.5, WHITE, false);
    }
}

/// Shafts, heat, oil and fuel.
fn engine(g: &mut Page<'_>) {
    g.fill([0.0, 0.0, 256.0, 256.0], NIGHT);
    for (i, (s, k)) in [("PORT", 0.66), ("STBD", 0.68)].iter().enumerate() {
        let at = [70.0 + 116.0 * i as f64, 78.0];
        g.ring(at, [35.0, 45.0], [-130.0, 130.0], [0.030, 0.045, 0.060]);
        g.ring(at, [35.0, 45.0], [-130.0, -130.0 + 260.0 * k], GREEN);
        g.ring(at, [46.5, 48.5], [95.0, 130.0], RED);
        g.text(&format!("{:.0}", k * 220.0), at[0], at[1] + 6.0, 17.0, WHITE, false);
        g.text("RPM", at[0], at[1] + 17.0, 6.0, GREY, false);
        g.text(s, at[0], at[1] + 39.0, 7.5, CYAN, false);
    }
    for (i, (n, k, val, c)) in [
        ("OIL", 0.62, "4.1", GREEN),
        ("COOL", 0.55, "78", GREEN),
        ("EXH", 0.71, "412", AMBER),
        ("BOOST", 0.48, "1.9", GREEN),
        ("FUEL 1", 0.83, "83", CYAN),
        ("FUEL 2", 0.36, "36", CYAN),
    ]
    .iter()
    .enumerate()
    {
        g.bar([20.0 + 40.0 * i as f64, 150.0], [18.0, 78.0], *k, *c, n, val);
    }
    g.head("MAIN ENGINES", "NORMAL");
}

/// Lines of what runs and what does not.
fn status(g: &mut Page<'_>) {
    g.fill([0.0, 0.0, 256.0, 256.0], NIGHT);
    for (i, (n, s, c)) in [
        ("GENERATOR 1", "RUN", GREEN),
        ("GENERATOR 2", "RUN", GREEN),
        ("GENERATOR 3", "STANDBY", CYAN),
        ("FIRE MAIN", "7.2 BAR", GREEN),
        ("BILGE FWD", "LOW", GREEN),
        ("BILGE AFT", "PUMPING", AMBER),
        ("STEERING GEAR", "2 PUMPS", GREEN),
        ("WATERTIGHT DOORS", "CLOSED", GREEN),
        ("VENT DECK 3", "FAULT", RED),
        ("GYRO", "ALIGNED", GREEN),
        ("SAT LINK", "LOCK", GREEN),
        ("FRESH WATER", "64 %", CYAN),
    ]
    .iter()
    .enumerate()
    {
        let y = 24.0 + 18.6 * i as f64;
        if i % 2 == 0 {
            g.fill([4.0, y, 248.0, 18.6], [0.014, 0.024, 0.036]);
        }
        g.ring([15.0, y + 9.3], [0.0, 3.4], [-180.0, 180.0], *c);
        g.text(n, 27.0, y + 12.6, 7.2, WHITE, true);
        g.text(s, 172.0, y + 12.6, 7.2, *c, true);
    }
    g.head("SHIP SYSTEMS", "1 ALARM");
}

/// An echo sounder: the bed and what swims over it.
fn depth(g: &mut Page<'_>) {
    g.put([0.0, 0.0, 256.0, 256.0], |x, y| {
        let bed = 178.0 + 34.0 * (small(x, 0.0, 0.018, 2.0) - 0.5) * 2.0;
        let noise = small(x * 1.4, y * 0.5, 0.35, 11.0);
        let mut t = 0.10 + 0.14 * noise * smooth(60.0, 20.0, y) * 3.0;
        t = t.max(smooth(0.63, 0.80, small(x, y * 1.6, 0.050, 21.0)) * 0.8 * smooth(40.0, 70.0, y));
        if y > bed {
            t = t.max((1.0 - (y - bed) / 46.0).max(0.12) * (0.75 + 0.5 * noise));
        }
        let c = if t < 0.35 {
            mix3([0.004, 0.010, 0.045], [0.02, 0.22, 0.62], t / 0.35)
        } else if t < 0.7 {
            mix3([0.02, 0.22, 0.62], [0.88, 0.78, 0.10], (t - 0.35) / 0.35)
        } else {
            mix3([0.88, 0.78, 0.10], [0.85, 0.08, 0.03], ((t - 0.7) / 0.3).min(1.0))
        };
        (c, 1.0)
    });
    for i in 0..6 {
        let y = 30.0 + 40.0 * f64::from(i);
        g.line(&[[232.0, y], [256.0, y]], 0.8, WHITE);
        g.text(&format!("{}", i * 10), 240.0, y - 3.0, 6.0, WHITE, false);
    }
    g.fill([6.0, 26.0, 84.0, 34.0], [0.004, 0.008, 0.020]);
    g.text("41.6", 44.0, 50.0, 18.0, WHITE, false);
    g.text("M", 80.0, 50.0, 8.0, GREY, false);
    g.head("ECHO SOUNDER", "50 KHZ");
}

fn mix3(a: Rgb, b: Rgb, t: f64) -> Rgb {
    [0, 1, 2].map(|k| mix(a[k], b[k], t))
}

/// What a camera on the mast sees at night.
fn camera(g: &mut Page<'_>) {
    g.put([0.0, 0.0, 256.0, 256.0], |x, y| {
        let line = 112.0 + (x - 128.0) * 0.02;
        let l = if y < line {
            0.05 + 0.10 * small(x, y, 0.016, 31.0) + 0.05 * (y / line)
        } else {
            let far = (y - line) / 140.0;
            0.10 + 0.24 * small(x / (0.25 + far), 60.0 / (0.06 + far), 0.10, 33.0) * (0.4 + far)
        };
        let ship = (x - 172.0).abs() < 22.0 && y < line + 1.0 && y > line - 5.0
            || (x - 178.0).abs() < 7.0 && y < line && y > line - 13.0;
        let l = if ship { 0.62 } else { l };
        let grain = 0.94 + 0.12 * small(x, y, 0.9, 35.0);
        ([0.86, 1.0, 0.92].map(|c| c * l * grain), 1.0)
    });
    g.line(&[[148.0, 90.0], [148.0, 82.0], [156.0, 82.0]], 1.2, GREEN);
    g.line(&[[188.0, 82.0], [196.0, 82.0], [196.0, 90.0]], 1.2, GREEN);
    g.line(&[[196.0, 112.0], [196.0, 120.0], [188.0, 120.0]], 1.2, GREEN);
    g.line(&[[156.0, 120.0], [148.0, 120.0], [148.0, 112.0]], 1.2, GREEN);
    g.text("4.2 KM", 172.0, 131.0, 6.5, GREEN, false);
    for a in [[[128.0, 96.0], [128.0, 118.0]], [[117.0, 107.0], [139.0, 107.0]]] {
        g.line(&a, 0.8, WHITE);
    }
    g.head("MAST CAMERA", "IR X8");
}

/// The picture of the fight: arcs, tracks and what is locked.
fn targets(g: &mut Page<'_>) {
    g.fill([0.0, 0.0, 256.0, 256.0], NIGHT);
    let at = [128.0, 214.0];
    for i in 1..=5 {
        let r = 38.0 * f64::from(i);
        g.ring(at, [r - 0.5, r + 0.4], [-68.0, 68.0], [0.07, 0.28, 0.36]);
        g.text(&format!("{}", i * 5), at[0] + 4.0, at[1] - r + 8.0, 5.5, GREY, true);
    }
    for i in -4..=4 {
        let a = f64::from(i) * 17.0;
        g.line(&[spot(at, 14.0, a), spot(at, 190.0, a)], 0.5, [0.07, 0.28, 0.36]);
    }
    for (r, a, way, c, n) in [
        (92.0, -31.0, 160.0, RED, "T01"),
        (141.0, 12.0, 195.0, RED, "T02"),
        (168.0, 40.0, 240.0, AMBER, "T03"),
        (58.0, 33.0, 80.0, CYAN, "F11"),
        (112.0, -52.0, 40.0, CYAN, "F12"),
    ] {
        let q = spot(at, r, a);
        g.line(
            &[
                [q[0], q[1] - 5.0],
                [q[0] + 5.0, q[1]],
                [q[0], q[1] + 5.0],
                [q[0] - 5.0, q[1]],
                [q[0], q[1] - 5.0],
            ],
            1.2,
            c,
        );
        g.line(&[q, spot(q, 18.0, way)], 0.8, c);
        g.text(n, q[0] + 8.0, q[1] - 5.0, 6.0, c, true);
    }
    let q = spot(at, 92.0, -31.0);
    g.ring(q, [10.5, 12.0], [-180.0, 180.0], RED);
    g.head("FIRE CONTROL", "LOCK T01");
    g.fill([0.0, 230.0, 256.0, 26.0], [0.020, 0.034, 0.050]);
    g.text("BRG 329.0  RNG 12.1 KM  SPD 31 KN  MOUNT A READY", 7.0, 246.0, 5.8, WHITE, true);
}

/// Stars, the lanes between them and the way ahead.
fn stars(g: &mut Page<'_>) {
    g.put([0.0, 0.0, 256.0, 256.0], |x, y| {
        let c = small(x + y * 0.5, y - x * 0.3, 0.012, 41.0);
        let band = (-((y - x * 0.55 - 58.0) / 46.0).powi(2)).exp();
        let k = smooth(0.35, 0.80, c) * (0.25 + band);
        ([0.012 + 0.16 * k, 0.014 + 0.11 * k, 0.040 + 0.32 * k], 1.0)
    });
    let mut c = Chance(77);
    for _ in 0..190 {
        let (x, y, b) = (c.next() * 256.0, 20.0 + c.next() * 236.0, c.next());
        g.ring([x, y], [0.0, 0.4 + b * b * 1.1], [-180.0, 180.0], [0.6 + 0.4 * b, 0.75, 1.0]);
    }
    let way = [[36.0, 214.0], [74.0, 166.0], [118.0, 176.0], [158.0, 118.0], [214.0, 72.0]];
    g.line(&way, 1.2, CYAN);
    for (i, q) in way.iter().enumerate() {
        let c = if i == 2 { AMBER } else { CYAN };
        g.ring(*q, [0.0, 2.6], [-180.0, 180.0], c);
        g.ring(*q, [5.4, 6.4], [-180.0, 180.0], c);
    }
    for (x, y, s) in [
        (48.0, 224.0, "HAVEN"),
        (86.0, 158.0, "TARN"),
        (128.0, 190.0, "HERE"),
        (170.0, 124.0, "ORLO"),
        (188.0, 60.0, "VESTIBULE"),
    ] {
        g.text(s, x, y, 6.5, WHITE, true);
    }
    g.head("STAR CHART", "14.2 LY");
}

/// The craft from above, its parts and the shield round it.
fn hull(g: &mut Page<'_>) {
    g.fill([0.0, 0.0, 256.0, 256.0], NIGHT);
    let at = [104.0, 136.0];
    for (r, a, b, c) in
        [(94.0, -60.0, 60.0, CYAN), (94.0, 66.0, 176.0, CYAN), (94.0, -176.0, -66.0, AMBER)]
    {
        g.ring(at, [r - 5.0, r], [a, b], c.map(|q| q * 0.35));
        g.ring(at, [r - 1.4, r], [a, b], c);
    }
    let side = [
        [0.0, -74.0],
        [9.0, -44.0],
        [13.0, -10.0],
        [46.0, 22.0],
        [46.0, 34.0],
        [15.0, 32.0],
        [18.0, 58.0],
        [7.0, 62.0],
        [0.0, 58.0],
    ];
    for s in [1.0, -1.0] {
        let l: Vec<[f64; 2]> = side.iter().map(|p| [at[0] + p[0] * s, at[1] + p[1]]).collect();
        g.line(&l, 1.5, GREEN);
        g.line(&[[at[0] + 13.0 * s, at[1] - 10.0], [at[0], at[1] - 6.0]], 0.8, GREEN);
        g.line(&[[at[0] + 15.0 * s, at[1] + 32.0], [at[0], at[1] + 28.0]], 0.8, GREEN);
    }
    g.fill([at[0] - 5.0, at[1] - 32.0, 10.0, 16.0], CYAN.map(|q| q * 0.6));
    g.fill([at[0] - 8.0, at[1] + 36.0, 16.0, 14.0], AMBER.map(|q| q * 0.7));
    for (i, (n, k, c)) in
        [("FORE", 0.96, CYAN), ("AFT", 0.88, CYAN), ("LEFT", 0.41, AMBER), ("RIGHT", 0.92, CYAN)]
            .iter()
            .enumerate()
    {
        let y = 44.0 + 48.0 * i as f64;
        g.text(n, 212.0, y, 6.5, GREY, true);
        g.fill([212.0, y + 5.0, 36.0, 6.0], [0.030, 0.045, 0.060]);
        g.fill([212.0, y + 5.0, 36.0 * k, 6.0], *c);
        g.text(&format!("{:.0} %", k * 100.0), 212.0, y + 22.0, 7.0, WHITE, true);
    }
    g.head("HULL AND SHIELD", "87 %");
}

/// A world below, and the way round it.
fn orbit(g: &mut Page<'_>) {
    g.fill([0.0, 0.0, 256.0, 256.0], [0.003, 0.005, 0.012]);
    let (at, r) = ([128.0, 136.0], 58.0);
    g.put([60.0, 70.0, 136.0, 136.0], |x, y| {
        let (dx, dy) = ((x - at[0]) / r, (y - at[1]) / r);
        let q = 1.0 - dx * dx - dy * dy;
        let z = q.max(0.0).sqrt();
        let land = smooth(0.50, 0.56, small(dx * 2.0 + z, dy * 2.0, 1.4, 51.0));
        let cloud = smooth(0.52, 0.72, small(dx * 2.6 + z * 0.8, dy * 4.2, 1.6, 57.0));
        let light = (0.55 * z - 0.72 * dx - 0.42 * dy).max(0.0);
        let c = mix3(
            mix3([0.02, 0.11, 0.26], [0.16, 0.20, 0.08], land),
            [0.62, 0.68, 0.72],
            cloud * 0.8,
        );
        (c.map(|c| c * (0.06 + 1.15 * light)), q * r * 1.2)
    });
    g.ring(at, [r, r + 1.6], [-150.0, 30.0], [0.20, 0.55, 0.80]);
    let turn: Vec<[f64; 2]> = (0..=60)
        .map(|i| {
            let a = f64::from(i) / 60.0 * std::f64::consts::TAU;
            let (x, y) = (98.0 * a.cos(), 34.0 * a.sin());
            [at[0] + x * 0.94 + y * 0.34, at[1] - x * 0.34 + y * 0.94]
        })
        .collect();
    for (i, w) in turn.windows(2).enumerate() {
        // The far half is hidden behind the world.
        let hidden = (31..60).contains(&i) && (w[0][0] - at[0]).hypot(w[0][1] - at[1]) < r;
        if !hidden {
            g.line(w, 1.2, AMBER);
        }
    }
    let q = turn[12];
    g.ring(q, [0.0, 3.4], [-180.0, 180.0], WHITE);
    g.ring(q, [6.0, 7.2], [-180.0, 180.0], AMBER);
    g.head("ORBIT", "STABLE");
    for (x, a, b) in [
        (10.0, "PERI", "412 KM"),
        (10.0, "APO", "688 KM"),
        (188.0, "INCL", "28.4"),
        (188.0, "PERIOD", "95 MIN"),
    ] {
        let y = if a == "PERI" || a == "INCL" { 36.0 } else { 232.0 };
        g.text(a, x, y, 6.0, GREY, true);
        g.text(b, x, y + 12.0, 8.0, WHITE, true);
    }
}

/// The heart of the engine, its fields and its output.
fn power(g: &mut Page<'_>) {
    g.fill([0.0, 0.0, 256.0, 256.0], NIGHT);
    let at = [96.0, 128.0];
    g.put([0.0, 18.0, 200.0, 220.0], |x, y| {
        let d = (x - at[0]).hypot(y - at[1]);
        let k = (-(d / 20.0).powi(2)).exp() + 0.25 * (-(d / 52.0).powi(2)).exp();
        (mix3([0.10, 0.45, 0.95], [0.95, 1.0, 1.0], k.min(1.0)), k)
    });
    for (r, w, n, c) in
        [(34.0, 3.0, 6, CYAN), (50.0, 5.0, 12, [0.10, 0.42, 0.62]), (70.0, 2.0, 24, GREEN)]
    {
        for i in 0..n {
            let a = -180.0 + 360.0 * f64::from(i) / f64::from(n);
            g.ring(at, [r, r + w], [a, a + 300.0 / f64::from(n)], c);
        }
    }
    g.text("98.4 %", at[0], 220.0, 11.0, WHITE, false);
    g.text("FIELD", at[0], 233.0, 6.0, GREY, false);
    for (i, (n, k, val, c)) in
        [("OUT", 0.74, "742", GREEN), ("HEAT", 0.52, "2.1K", AMBER)].iter().enumerate()
    {
        g.bar([192.0 + 32.0 * i as f64, 50.0], [16.0, 158.0], *k, *c, n, val);
    }
    g.head("REACTOR", "ONLINE");
}

/// All pages in one picture.
pub(crate) fn picture() -> Result<Vec<u8>, String> {
    let (w, h) = ((WIDE * FINE) as usize, (TALL * FINE) as usize);
    let mut p = Paper::tall(TALL);
    let draw: [fn(&mut Page<'_>); 16] = [
        radar,
        chart,
        conning,
        engine,
        status,
        depth,
        camera,
        targets,
        stars,
        hull,
        orbit,
        power,
        road::dials,
        road::route,
        road::works,
        road::rear,
    ];
    for (f, name) in draw.iter().zip(PAGES) {
        let r = page(name)?;
        p.clip = r;
        f(&mut Page { p: &mut p, o: [r[0], r[1]] });
    }
    let rgb: Vec<u8> =
        (p.px.iter()).flat_map(|p| p.map(|q| (q.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)).collect();
    png(&rgb, w as u32, h as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_lies_within_the_picture() {
        for name in PAGES {
            let r = page(name).unwrap();
            assert!(r[0] + r[2] <= WIDE && r[1] + r[3] <= TALL, "{name}");
        }
        assert!(page("telephone").unwrap_err().contains("radar"));
    }
}
