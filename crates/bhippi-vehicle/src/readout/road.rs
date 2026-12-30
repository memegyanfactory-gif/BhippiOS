//! The pages of buses, trucks and machines: instruments, the way to the next
//! stop, what the machine lifts, the camera that looks back.

use super::*;

/// A round instrument: ticks and figures along its arc, coloured bands, a
/// needle at `k` of the way.
fn gauge(
    g: &mut Page<'_>,
    at: [f64; 2],
    r: f64,
    figures: &[&str],
    bands: &[(f64, f64, Rgb)],
    k: f64,
) {
    let turn = |t: f64| -128.0 + 256.0 * t;
    g.ring(at, [r - 0.8, r], [-134.0, 134.0], [0.30, 0.36, 0.42]);
    for (a, b, c) in bands {
        g.ring(at, [r - 4.4, r - 1.4], [turn(*a), turn(*b)], *c);
    }
    let n = (figures.len() - 1) * 4;
    for i in 0..=n {
        let a = turn(i as f64 / n as f64);
        let big = i % 4 == 0;
        g.line(
            &[spot(at, r - 2.0, a), spot(at, r - if big { 9.0 } else { 5.6 }, a)],
            if big { 1.3 } else { 0.7 },
            WHITE,
        );
        if big {
            let p = spot(at, r - r * 0.36, a);
            g.text(figures[i / 4], p[0], p[1] + r * 0.065, r * 0.17, WHITE, false);
        }
    }
    let a = turn(k);
    g.line(&[spot(at, r * 0.14, a + 180.0), spot(at, r - 4.5, a)], r * 0.042, [1.0, 0.22, 0.10]);
    g.ring(at, [0.0, r * 0.115], [-180.0, 180.0], [0.10, 0.11, 0.12]);
}

/// Speed and engine, gear, air and fuel, small instruments, warnings. A wide
/// display shows the upper part alone.
pub(super) fn dials(g: &mut Page<'_>) {
    g.fill([0.0, 0.0, 256.0, 256.0], [0.005, 0.008, 0.012]);
    let speed = ["0", "20", "40", "60", "80", "100", "120"];
    gauge(g, [58.0, 56.0], 48.0, &speed, &[(100.0 / 120.0, 1.0, RED)], 0.0);
    let revs = ["0", "5", "10", "15", "20", "25", "30"];
    gauge(g, [198.0, 56.0], 48.0, &revs, &[(0.33, 0.57, GREEN), (0.80, 1.0, RED)], 0.20);
    g.text("KM/H", 58.0, 84.0, 5.4, GREY, false);
    g.text("X100", 198.0, 84.0, 5.4, GREY, false);
    g.text("N", 128.0, 34.0, 20.0, GREEN, false);
    g.text("184 306 KM", 128.0, 47.0, 5.6, WHITE, false);
    for (i, (n, k, c)) in
        [("AIR 1", 0.82, GREEN), ("AIR 2", 0.78, GREEN), ("FUEL", 0.62, AMBER)].iter().enumerate()
    {
        let y = 58.0 + 12.0 * i as f64;
        g.text(n, 109.0, y + 5.0, 5.0, GREY, true);
        g.fill([128.0, y, 26.0, 5.0], [0.04, 0.06, 0.08]);
        g.fill([128.0, y, 26.0 * k, 5.0], *c);
    }
    for (i, c) in
        [AMBER, GREEN, [0.15, 0.35, 0.95], RED, GREEN, AMBER, GREY, GREY].iter().enumerate()
    {
        let x = 107.0 + 6.0 * i as f64;
        g.ring([x, 99.0], [0.9, 2.3], [-180.0, 180.0], *c);
    }
    g.line(&[[8.0, 112.0], [248.0, 112.0]], 0.8, [0.10, 0.22, 0.30]);
    for (i, (n, k, low)) in
        [("OIL", 0.55, true), ("WATER", 0.50, false), ("VOLT", 0.62, true), ("BRAKE", 0.80, true)]
            .iter()
            .enumerate()
    {
        let at = [36.0 + 61.5 * i as f64, 150.0];
        let red = if *low { (0.0, 0.22, RED) } else { (0.80, 1.0, RED) };
        gauge(g, at, 26.0, &["0", "", "1"], &[red], *k);
        g.text(n, at[0], at[1] + 24.0, 5.6, GREY, false);
    }
    for (i, (n, on, c)) in [
        ("DOORS CLOSED", true, GREEN),
        ("PARKING BRAKE", true, RED),
        ("STOP REQUEST", false, AMBER),
        ("KNEELING", false, CYAN),
        ("LIGHTS", true, GREEN),
        ("RETARDER", false, CYAN),
    ]
    .iter()
    .enumerate()
    {
        let (x, y) = (8.0 + 121.0 * (i % 2) as f64, 188.0 + 21.0 * (i / 2) as f64);
        let c = if *on { *c } else { [0.10, 0.13, 0.16] };
        g.line(&[[x, y], [x + 119.0, y], [x + 119.0, y + 17.0], [x, y + 17.0], [x, y]], 0.9, c);
        g.text(n, x + 59.5, y + 11.2, 7.0, if *on { c } else { GREY }, false);
    }
}

/// Streets, the way through them and the stops to come.
pub(super) fn route(g: &mut Page<'_>) {
    g.fill([0.0, 0.0, 256.0, 256.0], [0.030, 0.045, 0.055]);
    g.put([0.0, 17.0, 256.0, 150.0], |x, y| {
        let park = small(x, y, 0.016, 3.0);
        let river = (y - 128.0 - 16.0 * (x / 34.0).sin() - 0.18 * x).abs();
        if river < 9.0 {
            ([0.05, 0.17, 0.28], 1.0)
        } else if park > 0.60 {
            ([0.05, 0.13, 0.07], 1.0)
        } else {
            ([0.045, 0.060, 0.072], 1.0)
        }
    });
    for i in 0..9 {
        let k = f64::from(i);
        let w = if i % 3 == 0 { 3.2 } else { 1.6 };
        g.line(&[[k * 32.0 - 20.0, 17.0], [k * 32.0 + 22.0, 167.0]], w, [0.13, 0.16, 0.18]);
        if i < 6 {
            g.line(&[[0.0, 24.0 + k * 27.0], [256.0, 8.0 + k * 27.0]], w, [0.13, 0.16, 0.18]);
        }
    }
    let way = [
        [52.0, 167.0],
        [36.0, 104.0],
        [102.0, 98.0],
        [90.0, 52.0],
        [170.0, 44.0],
        [186.0, 100.0],
        [256.0, 92.0],
    ];
    g.line(&way, 5.0, [0.06, 0.26, 0.55]);
    g.line(&way, 3.2, [0.16, 0.55, 0.98]);
    for q in [[69.0, 101.0], [96.0, 75.0], [130.0, 48.0], [178.0, 72.0], [220.0, 96.0]] {
        g.ring(q, [0.0, 4.2], [-180.0, 180.0], WHITE);
        g.ring(q, [0.0, 2.4], [-180.0, 180.0], [0.04, 0.10, 0.20]);
    }
    let me = [43.0, 131.0];
    g.line(
        &[
            spot(me, 8.0, -14.0),
            spot(me, 6.5, 126.0),
            spot(me, 2.5, 166.0),
            spot(me, 6.5, 206.0),
            spot(me, 8.0, -14.0),
        ],
        2.6,
        AMBER,
    );
    g.fill([0.0, 167.0, 256.0, 89.0], [0.012, 0.020, 0.030]);
    for (i, (n, t)) in [
        ("MARKET HALL", "2 MIN"),
        ("OLD BRIDGE", "5 MIN"),
        ("HARBOUR SQUARE", "9 MIN"),
        ("CITY CENTRE", "14 MIN"),
    ]
    .iter()
    .enumerate()
    {
        let y = 180.0 + 20.0 * i as f64;
        let c = if i == 0 { WHITE } else { [0.55, 0.62, 0.68] };
        g.line(&[[16.0, y - 3.0], [16.0, if i < 3 { y + 17.0 } else { y - 3.0 }]], 1.6, CYAN);
        g.ring([16.0, y - 3.0], [0.0, 3.6], [-180.0, 180.0], if i == 0 { AMBER } else { CYAN });
        g.text(n, 30.0, y, 8.4, c, true);
        g.text(t, 206.0, y, 7.6, c, true);
    }
    g.head("LINE 12", "+1 MIN");
}

/// What a machine lifts and how hard it works.
pub(super) fn works(g: &mut Page<'_>) {
    g.fill([0.0, 0.0, 256.0, 256.0], NIGHT);
    let at = [78.0, 102.0];
    for (a, b, c) in [(0.0, 0.72, GREEN), (0.74, 0.89, AMBER), (0.91, 1.0, RED)] {
        g.ring(at, [52.0, 62.0], [-120.0 + 240.0 * a, -120.0 + 240.0 * b], c.map(|q| q * 0.80));
    }
    let a = -120.0 + 240.0 * 0.62;
    g.line(&[spot(at, 34.0, a), spot(at, 60.0, a)], 4.0, WHITE);
    g.text("62 %", at[0], at[1] + 4.0, 17.0, WHITE, false);
    g.text("RATED LOAD", at[0], at[1] + 18.0, 6.4, GREY, false);
    for (i, (n, s, c)) in [
        ("LOAD", "4.20 T", WHITE),
        ("REACH", "7.6 M", WHITE),
        ("HEIGHT", "5.1 M", WHITE),
        ("BOOM", "38.5", CYAN),
        ("TOOL", "BUCKET 1.2", CYAN),
    ]
    .iter()
    .enumerate()
    {
        let y = 24.0 + 25.0 * i as f64;
        g.fill([152.0, y, 98.0, 22.0], [0.014, 0.024, 0.036]);
        g.text(n, 157.0, y + 8.0, 5.6, GREY, true);
        g.text(s, 157.0, y + 18.6, 9.0, *c, true);
    }
    for (i, (n, k, v, c)) in [
        ("BOOM", 0.71, "248", GREEN),
        ("ARM", 0.44, "152", GREEN),
        ("SWING", 0.18, "64", CYAN),
        ("TRAVEL", 0.05, "18", CYAN),
        ("OIL C", 0.56, "61", GREEN),
        ("FUEL", 0.70, "70", AMBER),
    ]
    .iter()
    .enumerate()
    {
        g.bar([18.0 + 41.0 * i as f64, 176.0], [16.0, 56.0], *k, *c, n, v);
    }
    g.head("WORK MODE 3", "1650 RPM");
}

/// A yard behind the vehicle with the lines that show its way back.
pub(super) fn rear(g: &mut Page<'_>) {
    g.put([0.0, 0.0, 256.0, 256.0], |x, y| {
        let far = 92.0;
        let c = if y < far {
            let house = [(14.0, 74.0, 38.0), (92.0, 58.0, 54.0), (158.0, 82.0, 30.0)]
                .iter()
                .any(|(a, w, h)| x > *a && x < a + w && y > far - h);
            if house {
                mix3([0.30, 0.29, 0.27], [0.20, 0.20, 0.21], (y / far).clamp(0.0, 1.0))
            } else {
                mix3([0.42, 0.50, 0.58], [0.62, 0.64, 0.64], y / far)
            }
        } else {
            let k = 0.20
                + 0.10
                    * small(x * (150.0 / (y - far + 14.0)), 2600.0 / (y - far + 14.0), 0.11, 5.0);
            [k, k, k * 1.02]
        };
        (c.map(|q| q * 0.86), 1.0)
    });
    for (y, h, c) in [(226.0, 0.0, RED), (176.0, 0.33, AMBER), (136.0, 0.62, GREEN)] {
        let half = |t: f64| 96.0 - 62.0 * t;
        g.line(&[[128.0 - half(h), y], [128.0 + half(h), y]], 2.2, c);
        let n = (y - if h < 0.5 { 40.0 } else { 22.0 }, h + if h < 0.5 { 0.26 } else { 0.16 });
        for s in [-1.0, 1.0] {
            g.line(&[[128.0 + s * half(h), y], [128.0 + s * half(n.1), n.0]], 2.2, c);
        }
    }
    g.fill([0.0, 236.0, 256.0, 20.0], [0.010, 0.012, 0.014]);
    g.text("CAMERA 2   REAR", 8.0, 249.5, 7.4, WHITE, true);
    g.text("1.8 M", 212.0, 249.5, 8.0, AMBER, true);
}
