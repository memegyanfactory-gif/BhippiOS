//! Seats: cushions with seams, side supports and channels, headrests,
//! racing shells, benches.

use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;
use crate::parts::soft::seam;
use crate::parts::trim::{boxed, outward};

const FLAT: [f64; 3] = [0.0; 3];
const SAME: [f64; 2] = [1.0, 1.0];

/// One ring of a cushion: height and depth of its middle, half its width,
/// how high its sides stand, how thick it is.
type Ring = [f64; 5];

/// One place across a cushion: how far out, then its height by itself, in
/// side heights, in thicknesses and in channels, and what follows it.
#[derive(Clone, Copy)]
struct Across {
    x: f64,
    c: f64,
    b: f64,
    t: f64,
    g: f64,
    m: Mat,
}

struct Pad {
    rings: Vec<Vec<V>>,
    geo: Geo,
}

/// `flat`: its back is one plane, also where its face bends over at the top.
fn pad(
    way: &[Ring],
    n: usize,
    across: &[Across],
    channel: &dyn Fn(usize) -> f64,
    flat: bool,
) -> Pad {
    let ctrl: Vec<V> = way.iter().map(|r| v(0.0, r[0], r[1])).collect();
    let line = Line::new(spline(&ctrl, &[], false, 14));
    let at: Vec<f64> = ctrl.iter().map(|p| line.nearest(*p).0).collect();
    let stops =
        |k: usize| -> Vec<(f64, f64)> { at.iter().zip(way).map(|(s, r)| (*s, r[k])).collect() };
    let (wide, side, thick) = (stops(2), stops(3), stops(4));
    let long = line.length();
    let plane = X.cross(ctrl[ctrl.len() - 1] - ctrl[0]).unit();
    let rings: Vec<Vec<V>> = (0..=n)
        .map(|j| {
            let s = long * j as f64 / n as f64;
            let p = line.along(s);
            let t = (line.along(s + 0.014) - line.along(s - 0.014)).unit();
            let up = X.cross(t).unit();
            let down = if flat { plane } else { up };
            let (w, b, k, g) =
                (through(&wide, s), through(&side, s), through(&thick, s), channel(j));
            across
                .iter()
                .map(|a| p + X * (a.x * w) + up * (a.c + a.b * b + a.g * g) - down * (a.t * k))
                .collect()
        })
        .collect();
    let mut geo = loft(&rings, [true, true], across[across.len() / 2].m);
    let k = across.len();
    for (i, m) in geo.m.iter_mut().enumerate().take(n * k) {
        *m = across[i % k].m;
    }
    Pad { rings, geo: outward(geo).shaded(50.0) }
}

/// Stitches along a cushion between two of its places.
fn stitches(p: &Pad, i: usize, k: usize, t: f64, span: [f64; 2]) -> Geo {
    let r = &p.rings;
    let n = r.len() - 1;
    let (a, b) = ((n as f64 * span[0]) as usize, (n as f64 * span[1]) as usize);
    let at: Vec<V> = (a..=b).map(|j| r[j][i].lerp(r[j][k], t)).collect();
    let up: Vec<V> = (a..=b)
        .map(|j| {
            let l = r[(j + 1).min(n)][i] - r[j.saturating_sub(1)][i];
            let mid = r[j].iter().fold(V::default(), |s, q| s + *q) * (1.0 / r[j].len() as f64);
            let u = (r[j][k] - r[j][i]).cross(l).unit();
            if u.dot(at[j - a] - mid) < 0.0 { u * -1.0 } else { u }
        })
        .collect();
    seam(&at, &up, 0.0038)
}

/// The section of a seat for one: middle panel, seam, side support, back.
fn one(mid: Mat, m: Mat, back: Mat, shell: Option<Mat>) -> Vec<Across> {
    let out = shell.unwrap_or(m);
    let half = [
        (0.00, 0.0060, 0.00, 0.0, 1.0, mid),
        (0.20, 0.0052, 0.00, 0.0, 1.0, mid),
        (0.39, 0.0032, 0.00, 0.0, 0.9, mid),
        (0.51, 0.0012, 0.00, 0.0, 0.25, mid),
        (0.558, -0.0060, 0.00, 0.0, 0.0, m),
        (0.592, 0.0020, 0.09, 0.0, 0.0, m),
        (0.68, 0.0030, 0.44, 0.0, 0.0, m),
        (0.775, 0.0030, 0.84, 0.0, 0.0, m),
        (0.86, 0.0020, 1.00, 0.0, 0.0, m),
        (0.93, 0.0000, 0.93, 0.0, 0.0, out),
        (0.978, 0.0000, 0.60, 0.08, 0.0, out),
        (1.00, 0.0000, 0.10, 0.34, 0.0, out),
        (0.985, 0.0000, 0.00, 0.78, 0.0, out),
        (0.925, 0.0000, 0.00, 0.97, 0.0, back),
        (0.50, 0.0000, 0.00, 1.03, 0.0, back),
    ];
    let to = |(x, c, b, t, g, m): (f64, f64, f64, f64, f64, Mat)| Across { x, c, b, t, g, m };
    let mut all: Vec<Across> = half.iter().map(|h| to(*h)).collect();
    all.push(Across { x: 0.0, c: 0.0, b: 0.0, t: 1.04, g: 0.0, m: back });
    for k in (1..half.len()).rev() {
        let h = half[k];
        all.push(Across { x: -h.0, m: half[k - 1].5, ..to(h) });
    }
    all
}

const CUSHION: [Ring; 9] = [
    [-0.120, 0.446, 0.222, 0.000, 0.030],
    [-0.075, 0.490, 0.232, 0.080, 0.050],
    [-0.020, 0.494, 0.238, 0.200, 0.080],
    [0.010, 0.452, 0.244, 0.360, 0.105],
    [0.012, 0.380, 0.250, 0.560, 0.115],
    [-0.004, 0.240, 0.258, 0.820, 0.115],
    [-0.024, 0.100, 0.262, 0.960, 0.115],
    [-0.034, 0.000, 0.262, 1.000, 0.115],
    [-0.036, -0.100, 0.255, 0.920, 0.110],
];

const BACK: [Ring; 9] = [
    [-0.055, -0.060, 0.240, 0.40, 0.060],
    [0.010, -0.088, 0.252, 0.60, 0.090],
    [0.120, -0.112, 0.266, 0.86, 0.105],
    [0.260, -0.150, 0.274, 1.00, 0.108],
    [0.390, -0.198, 0.268, 0.90, 0.102],
    [0.490, -0.236, 0.250, 0.62, 0.092],
    [0.570, -0.264, 0.222, 0.30, 0.078],
    [0.612, -0.284, 0.194, 0.08, 0.054],
    [0.624, -0.314, 0.172, 0.00, 0.022],
];

/// A back that runs up into its own headrest.
const HIGH: [Ring; 12] = [
    [-0.055, -0.060, 0.240, 0.40, 0.060],
    [0.010, -0.088, 0.252, 0.60, 0.090],
    [0.120, -0.112, 0.268, 0.86, 0.100],
    [0.260, -0.150, 0.276, 1.00, 0.100],
    [0.390, -0.198, 0.268, 0.90, 0.095],
    [0.490, -0.236, 0.244, 0.62, 0.086],
    [0.560, -0.260, 0.204, 0.36, 0.076],
    [0.618, -0.277, 0.160, 0.22, 0.070],
    [0.680, -0.289, 0.142, 0.24, 0.075],
    [0.760, -0.302, 0.140, 0.26, 0.080],
    [0.816, -0.314, 0.124, 0.14, 0.066],
    [0.838, -0.344, 0.102, 0.00, 0.030],
];

fn scaled(way: &[Ring], side: f64, wide: f64) -> Vec<Ring> {
    way.iter().map(|r| [r[0], r[1], r[2] * wide, r[3] * side, r[4]]).collect()
}

/// Which stuff the middle of a seat has in this style.
fn middle(style: &str, m2: Mat) -> Mat {
    match (style, m2) {
        ("sport", Mat::Leather2) => Mat::Perf,
        ("lux", Mat::Leather2) => Mat::Quilt,
        _ => m2,
    }
}

pub(crate) fn seat(at: V, style: &str, low: bool, m: Mat, m2: Mat) -> Geo {
    if style == "bench" {
        return bench(at, 0.235, 1, (low, false), m, middle("sport", m2));
    }
    let sport = matches!(style, "sport" | "race") && !low;
    let race = style == "race";
    let side = if race {
        0.105
    } else if sport {
        0.066
    } else if matches!(style, "work" | "classic") {
        0.022
    } else {
        0.034
    };
    let mid = middle(style, m2);
    let shell = race.then_some(Mat::Carbon);
    let back = if race { Mat::Carbon } else { Mat::Trim };
    let mut g = Geo::default();
    // Channels across the middle, four rings each.
    let old = style == "classic";
    let deep = if sport && !race || old { 0.0058 } else { 0.0 };
    let channel = move |from: usize, to: usize| {
        move |j: usize| {
            if j < from || j > to {
                return 0.0;
            }
            match (j - from) % 4 {
                0 => -deep,
                2 => deep * 0.30,
                _ => deep * 0.08,
            }
        }
    };
    let across = one(mid, m, back, shell);
    let base = pad(&scaled(&CUSHION, side * 0.72, 1.0), 44, &across, &channel(10, 38), false);
    let way = if sport { scaled(&HIGH, side, 1.0) } else { scaled(&BACK, side, 1.0) };
    let rest = pad(
        &way,
        if sport { 64 } else { 50 },
        &across,
        &channel(6, if sport { 42 } else { 38 }),
        true,
    );
    if !race {
        for (p, span) in [(&base, [0.14, 0.97]), (&rest, [0.04, if sport { 0.70 } else { 0.90 }])] {
            for (i, k) in [(5, 6), (25, 24)] {
                g.add(stitches(p, i, k, 0.30, span));
            }
        }
    }
    g.add(base.geo);
    if !race {
        g.add(pocket(&rest, if sport { [0.10, 0.42] } else { [0.12, 0.54] }, m));
    }
    g.add(rest.geo);
    if race {
        // Openings for the harness, in the shell under the headrest.
        for s in [-1.0, 1.0] {
            let at = v(s * 0.070, 0.588, -0.250);
            let rot = [-15.0, 0.0, s * 14.0];
            g.add(boxed(at, [0.062, 0.036, 0.012], 0.005, rot, [0.86, 1.0], Mat::Gloss));
            g.add(boxed(
                at + v(0.0, 0.002, 0.0045),
                [0.048, 0.023, 0.006],
                0.003,
                rot,
                [0.86, 1.0],
                Mat::Dark,
            ));
        }
    }
    if !sport && !low {
        g.add(headrest(v(0.0, 0.738, -0.292), 0.275, m));
    }
    if race {
        harness(&mut g);
    } else {
        // Plastic along both flanks, with the switches on the outer one.
        let out = if at.x < 0.0 { -1.0 } else { 1.0 };
        for s in [-1.0, 1.0] {
            g.add(boxed(
                v(s * 0.250, -0.118, 0.155),
                [0.034, 0.088, 0.430],
                0.014,
                [0.0, 0.0, s * -4.0],
                [0.9, 0.94],
                Mat::Trim,
            ));
        }
        let x = out * 0.2690;
        for (z, y, w, h) in [
            (0.245, -0.098, 0.105, 0.017),
            (0.140, -0.094, 0.018, 0.050),
            (0.300, -0.128, 0.040, 0.010),
        ]
        .into_iter()
        .skip(if old { 2 } else { 0 })
        {
            g.add(boxed(v(x, y, z), [0.008, h, w], 0.0035, FLAT, SAME, Mat::Satin));
        }
        // The buckle for the belt, on the side of the middle.
        let q = v(-out * 0.272, 0.012, -0.075);
        g.add(boxed(q, [0.022, 0.085, 0.044], 0.008, [-14.0, 0.0, out * 8.0], SAME, Mat::Trim));
        g.add(boxed(
            q + v(out * 0.002, 0.041, -0.010),
            [0.014, 0.008, 0.028],
            0.003,
            [-14.0, 0.0, out * 8.0],
            SAME,
            Mat::Ruby,
        ));
        g.add(boxed(v(0.0, -0.170, 0.150), [0.44, 0.10, 0.40], 0.03, FLAT, SAME, Mat::Dark));
    }
    g.at(at)
}

/// A pocket on the back of a seat, its brim stitched.
fn pocket(p: &Pad, span: [f64; 2], m: Mat) -> Geo {
    let rows = p.rings.len() - 1;
    let (a, b) = ((rows as f64 * span[0]) as usize, (rows as f64 * span[1]) as usize);
    let n = b - a;
    let at = |i: f64, j: usize, more: f64| -> V {
        let r = &p.rings[a + j.min(n)];
        let out = (r[15] - r[0]).unit();
        let t = i / 10.0;
        let full = smooth(0.0, 0.16, t)
            * (1.0 - smooth(0.84, 1.0, t))
            * smooth(0.0, 0.22, j as f64 / n as f64);
        let sag = 0.006 * (1.0 - (2.0 * t - 1.0).powi(2)) * smooth(0.6, 1.0, j as f64 / n as f64);
        r[14].lerp(r[16], mix(-0.34, 1.34, t)) + out * (0.0015 + 0.017 * full * more) - Y * sag
    };
    // Its last row turns in, so that the brim has a thickness.
    let mut g = grid(10, n + 1, m, |i, j| {
        if j > n { at(i as f64, n, 0.62) - Y * 0.002 } else { at(i as f64, j, 1.0) }
    });
    g = g.looking(-Z).shaded(50.0);
    let brim: Vec<V> = (0..=20).map(|i| at(f64::from(i) / 2.0, n, 1.0) - Y * 0.012).collect();
    let up: Vec<V> = brim.iter().map(|_| v(0.0, 0.25, -1.0).unit()).collect();
    g.add(seam(&brim, &up, 0.0038));
    g
}

/// A headrest on two posts: a cushion with a welt round its face.
fn headrest(at: V, wide: f64, m: Mat) -> Geo {
    let (half, high, nu, nv) = (wide * 0.5, 0.093, 16usize, 10usize);
    // A square laid on an oval with full corners, a little narrower at its foot.
    let rim = |s: f64, t: f64, rho: f64| -> (f64, f64) {
        let far = s.abs().max(t.abs());
        if far < 1e-9 {
            return (0.0, 0.0);
        }
        let (a, b) = (s / far, t / far);
        let k = rho * (a.abs().powf(3.2) + b.abs().powf(3.2)).powf(-1.0 / 3.2);
        (a * k * (1.0 + 0.045 * b * k), b * k)
    };
    // The face leans forward at its top; the back is fuller at its foot.
    let put = |(a, b): (f64, f64), k: f64| -> V {
        let face = 0.047 - 0.017 * a * a - 0.012 * b * b + 0.005 * b;
        let back = -0.056 + 0.010 * a * a + 0.012 * (b + 0.25).powi(2);
        v(a * half, b * high, face * (1.0 - k) + back * k)
    };
    let cell =
        |i: usize, j: usize| (i as f64 / nu as f64 * 2.0 - 1.0, j as f64 / nv as f64 * 2.0 - 1.0);
    let flat = |rho: f64, k: f64| {
        grid(nu, nv, m, |i, j| {
            let (s, t) = cell(i, j);
            put(rim(s, t, rho * s.abs().max(t.abs())), k)
        })
    };
    let round: Vec<(f64, f64)> = (0..nu)
        .map(|i| cell(i, 0))
        .chain((0..nv).map(|j| cell(nu, j)))
        .chain((0..nu).map(|i| cell(nu - i, nv)))
        .chain((0..nv).map(|j| cell(0, nv - j)))
        .collect();
    let steps = [
        (0.780, 0.000),
        (0.822, 0.022),
        (0.850, 0.052),
        (0.885, 0.058),
        (0.930, 0.115),
        (0.968, 0.215),
        (0.991, 0.345),
        (1.000, 0.490),
        (0.990, 0.640),
        (0.962, 0.780),
        (0.910, 0.900),
        (0.840, 0.972),
        (0.760, 1.000),
    ];
    let n = round.len();
    let ring = |(rho, k): (f64, f64)| -> Vec<V> {
        round.iter().map(|(s, t)| put(rim(*s, *t, rho), k)).collect()
    };
    let rings: Vec<Vec<V>> = steps.iter().map(|s| ring(*s)).collect();
    let mut cushion = flat(steps[0].0, 0.0);
    cushion.add(grid(n, rings.len() - 1, m, |i, j| rings[j][i % n]).flipped());
    cushion.add(flat(steps[steps.len() - 1].0, 1.0).flipped());
    let mut g = Geo::default();
    let welt: Vec<V> = (0..=n).map(|i| rings[2][i % n]).collect();
    let up: Vec<V> = (0..=n)
        .map(|i| {
            let (a, b) = (rings[1][(i + n - 1) % n], rings[1][(i + 1) % n]);
            let u = (b - a).cross(rings[1][i % n] - rings[3][i % n]).unit();
            if u.z < 0.0 { u * -1.0 } else { u }
        })
        .collect();
    g.add(seam(&welt, &up, 0.0038));
    g.add(outward(cushion).shaded(50.0));
    for x in [-0.058, 0.058] {
        g.add(
            tube(&[v(x, -0.170, 0.004), v(x, -0.040, -0.004)], 0.0062, 10, Mat::Chrome)
                .shaded(60.0),
        );
        g.add(
            lathe(&[(0.0, 0.0115), (0.007, 0.0105), (0.008, 0.0060)], 14, Mat::Trim)
                .moved(|p| v(x + p.y, -0.123 + p.x, 0.002 - p.z))
                .shaded(50.0),
        );
    }
    g.at(at)
}

/// Belts over the shoulders and round the hips, with their lock.
fn harness(g: &mut Geo) {
    let band = |p: &[V], up: V, w: f64| {
        let line = spline(p, &[], false, 7);
        let ups = vec![up.unit(); line.len()];
        sweep(&line, Some(&ups), &bar_section(w, 0.0032, 0.0012), Mat::Belt).shaded(50.0)
    };
    for s in [-1.0, 1.0] {
        g.add(band(
            &[
                v(s * 0.070, 0.640, -0.262),
                v(s * 0.076, 0.520, -0.205),
                v(s * 0.078, 0.330, -0.120),
                v(s * 0.066, 0.170, -0.040),
                v(s * 0.024, 0.075, 0.020),
            ],
            v(0.0, 0.35, 1.0),
            0.050,
        ));
        g.add(band(
            &[
                v(s * 0.205, 0.045, -0.055),
                v(s * 0.150, 0.060, 0.030),
                v(s * 0.070, 0.070, 0.055),
                v(s * 0.022, 0.070, 0.045),
            ],
            v(0.0, 1.0, 0.55),
            0.046,
        ));
        for y in [0.455, 0.200] {
            let z = through(&[(0.17, -0.040), (0.33, -0.120), (0.52, -0.205)], y) + 0.006;
            g.add(boxed(
                v(s * 0.076, y, z),
                [0.060, 0.030, 0.006],
                0.0025,
                [-26.0, 0.0, 0.0],
                SAME,
                Mat::Satin,
            ));
        }
    }
    g.add(band(
        &[v(0.0, -0.020, 0.300), v(0.0, 0.010, 0.170), v(0.0, 0.055, 0.055)],
        v(0.0, 1.0, 0.3),
        0.044,
    ));
    let lock = [(0.0, 0.030), (0.010, 0.030), (0.014, 0.026), (0.015, 0.0005)];
    g.add(
        lathe(&lock, 24, Mat::Satin)
            .moved(|p| turned(v(p.y, p.x, -p.z), [28.0, 0.0, 0.0]) + v(0.0, 0.072, 0.042))
            .shaded(40.0),
    );
}

/// A bench for one or more: hollows with ridges between them.
pub(crate) fn bench(
    at: V,
    half: f64,
    seats: usize,
    (low, front): (bool, bool),
    m: Mat,
    mid: Mat,
) -> Geo {
    let n = seats as f64;
    let mut top: Vec<Across> = Vec::new();
    let mut seams = Vec::new();
    for k in 0..seats {
        let c = -1.0 + (2.0 * k as f64 + 1.0) / n;
        let places = [
            (-0.99, -0.0070, 0.32, 0.0, m),
            (-0.90, 0.0020, 0.72, 0.0, m),
            (-0.77, 0.0020, 0.60, 0.0, m),
            (-0.64, 0.0010, 0.12, 0.0, m),
            (-0.60, -0.0060, 0.02, 0.0, mid),
            (-0.55, 0.0010, 0.0, 0.4, mid),
            (-0.28, 0.0045, 0.0, 1.0, mid),
            (0.0, 0.0060, 0.0, 1.0, mid),
            (0.28, 0.0045, 0.0, 1.0, mid),
            (0.55, 0.0010, 0.0, 0.4, mid),
            (0.60, -0.0060, 0.02, 0.0, m),
            (0.64, 0.0010, 0.12, 0.0, m),
            (0.77, 0.0020, 0.60, 0.0, m),
            (0.90, 0.0020, 0.72, 0.0, m),
        ];
        let base = top.len();
        seams.push((base + 3, base + 2));
        seams.push((base + 11, base + 12));
        for (i, (x, h, b, g, m)) in places.iter().enumerate() {
            // The valley between two seats belongs to both.
            if i == 0 && k == 0 {
                continue;
            }
            top.push(Across { x: c + x / n, c: *h, b: *b, t: 0.0, g: *g, m: *m });
        }
        if k == 0 {
            for s in &mut seams {
                *s = (s.0 - 1, s.1 - 1);
            }
        }
    }
    let side = [(0.985, 0.55, 0.10, m), (1.0, 0.10, 0.36, m), (0.99, 0.0, 0.80, m)];
    for (x, b, t, m) in side {
        top.push(Across { x, c: 0.0, b, t, g: 0.0, m });
    }
    let (below, first) = (7, top.len());
    for i in 0..=below {
        let x = mix(0.955, -0.955, f64::from(i) / f64::from(below));
        let (t, m) = if front { (1.12 - 0.12 * x * x, m) } else { (1.0, Mat::Trim) };
        top.push(Across { x, c: 0.0, b: 0.0, t, g: 0.0, m });
    }
    for (x, b, t, m) in side.iter().rev() {
        top.push(Across { x: -x, c: 0.0, b: *b, t: *t, g: 0.0, m: *m });
    }
    if top.len() % 2 == 1 {
        top.insert(top.len() - 3, Across { x: -0.976, c: 0.0, b: 0.0, t: 0.92, g: 0.0, m });
    }
    let fit = |way: &[Ring], side: f64| -> Vec<Ring> {
        way.iter()
            .map(|r| [r[0], r[1], half * mix(1.0, r[2] / 0.262, 0.10), r[3] * side, r[4]])
            .collect()
    };
    let deep = if mid == Mat::Perf || low { 0.0050 } else { 0.0 };
    let channel = move |j: usize| {
        if !(8..=36).contains(&j) {
            return 0.0;
        }
        match j % 4 {
            0 => -deep,
            2 => deep * 0.3,
            _ => 0.0,
        }
    };
    let base = pad(&fit(&CUSHION, 0.030), 40, &top, &channel, false);
    let mut way = fit(&BACK, 0.040);
    // A bench keeps its width to the top.
    for r in way.iter_mut().skip(5) {
        r[2] = half * 0.985;
    }
    let rest = pad(&way, 46, &top, &channel, true);
    let mut g = Geo::default();
    for (i, k) in seams {
        g.add(stitches(&base, i, k, 0.35, [0.16, 0.96]));
        g.add(stitches(&rest, i, k, 0.35, [0.05, 0.88]));
    }
    g.add(base.geo);
    if front {
        behind(&mut g, &rest, first, m);
    }
    g.add(rest.geo);
    for k in 0..seats {
        let x = half * (-1.0 + (2.0 * k as f64 + 1.0) / n);
        let wide = (half * 2.0 / n * 0.62).min(0.27);
        if !low {
            g.add(headrest(v(x, 0.716, -0.300), wide, m));
        }
        // Buckles in the crease.
        if k + 1 < seats || seats == 1 {
            let q = v(x + half / n * 0.96, 0.030, -0.078);
            g.add(boxed(q, [0.022, 0.060, 0.042], 0.007, [-18.0, 0.0, 0.0], SAME, Mat::Trim));
            g.add(boxed(
                q + v(0.0, 0.029, -0.008),
                [0.014, 0.008, 0.026],
                0.003,
                [-18.0, 0.0, 0.0],
                SAME,
                Mat::Ruby,
            ));
        }
    }
    g.at(at)
}

/// The back of a bench others sit behind: a seam round it, two pockets, a
/// rail to hold on to. `first` is where its back begins across.
fn behind(g: &mut Geo, p: &Pad, first: usize, m: Mat) {
    let n = p.rings.len() - 1;
    // A place on it: across from 0 to 7, up from 0 to 1, how far out.
    let on = |u: f64, t: f64, far: f64| -> V {
        let i = (u.max(0.0).floor() as usize).min(6);
        let (a, b) = (first + i, first + i + 1);
        let j = (t * n as f64).clamp(0.0, n as f64 - 0.001);
        let r = |k: usize| p.rings[j as usize][k].lerp(p.rings[j as usize + 1][k], j.fract());
        r(a).lerp(r(b), u - i as f64) + v(0.0, 0.25, -1.0).unit() * far
    };
    let up = v(0.0, 0.25, -1.0).unit();
    let line = |q: Vec<V>, w: f64| seam(&q, &vec![up; q.len()], w);
    for (a, b) in [([0.35, 0.10], [0.35, 0.86]), ([6.65, 0.10], [6.65, 0.86])] {
        let q = (0..=24).map(|i| {
            let t = f64::from(i) / 24.0;
            on(mix(a[0], b[0], t), mix(a[1], b[1], t), 0.0004)
        });
        g.add(line(q.collect(), 0.0038));
    }
    for t in [0.10, 0.86] {
        g.add(line(
            (0..=40).map(|i| on(mix(0.35, 6.65, f64::from(i) / 40.0), t, 0.0004)).collect(),
            0.0038,
        ));
    }
    for (a, b) in [(0.75, 3.05), (3.95, 6.25)] {
        let at = |i: f64, j: f64, more: f64| -> V {
            let t = i / 14.0;
            let full = smooth(0.0, 0.14, t) * (1.0 - smooth(0.86, 1.0, t)) * smooth(0.0, 0.24, j);
            let sag = 0.010 * (1.0 - (2.0 * t - 1.0).powi(2)) * smooth(0.5, 1.0, j);
            on(mix(a, b, t), mix(0.16, 0.50, j), 0.0015 + 0.024 * full * more) - Y * sag
        };
        let bag = grid(14, 11, m, |i, j| {
            if j > 10 {
                at(i as f64, 1.0, 0.55) - Y * 0.003
            } else {
                at(i as f64, j as f64 / 10.0, 1.0)
            }
        });
        g.add(bag.looking(-Z).shaded(50.0));
        let brim = (0..=28).map(|i| at(f64::from(i) / 2.0, 1.0, 1.0) - Y * 0.014 + up * 0.0006);
        g.add(line(brim.collect(), 0.0038));
    }
    let mut rail: Vec<V> = vec![on(1.0, 0.68, -0.004)];
    rail.extend((0..=20).map(|i| on(mix(1.06, 5.94, f64::from(i) / 20.0), 0.68, 0.034)));
    rail.push(on(6.0, 0.68, -0.004));
    g.add(tube(&spline(&rail, &[], false, 2), 0.0062, 12, Mat::Chrome).shaded(60.0));
    for u in [1.02, 5.98] {
        let foot = [(0.0, 0.0150), (0.0030, 0.0145), (0.0055, 0.0100), (0.0060, 0.0050)];
        let c = on(u, 0.68, 0.0);
        let (right, high) = (X, up.cross(X).unit());
        let put = |q: V| c + up * q.x + right * q.y + high * q.z;
        g.add(outward(lathe(&foot, 20, Mat::Chrome).moved(put)).shaded(45.0));
    }
}
