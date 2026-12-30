//! What one sits on, sleeps in and dries oneself with: weaves whose threads
//! go over and under each other, knitting, loops, pile, hide and wicker.

use super::*;

/// The second colour of a cloth that was given one only: a shade of the first.
const NONE: &str = "#000000";

pub(super) fn kind(name: &str) -> Option<Kind> {
    Some(match name {
        "cloth_weave" => stone(0.32, NONE, false, |o| weave(o, 0.0025, plain, &|o, _| o.a)),
        "cloth_linen" => stone(0.256, NONE, false, |o| weave(o, 0.00128, plain, &|o, _| o.a)),
        "cloth_tweed" => stone(0.384, NONE, false, tweed),
        "cloth_velvet" => stone(0.9, NONE, false, velvet),
        "cloth_knit" => stone(0.36, NONE, false, knit),
        "cloth_terry" => stone(0.24, NONE, false, terry),
        "cloth_ticking" => stone(0.32, "#3d5168", false, |o| weave(o, 0.0016, twill, &ticking)),
        "cloth_gingham" => stone(0.32, "#f1ede2", false, |o| weave(o, 0.0020, plain, &gingham)),
        "cloth_plaid" => stone(0.48, "#1f3b34", false, |o| weave(o, 0.0020, twill, &plaid)),
        "cloth_felt" => stone(0.40, NONE, false, felt),
        "cloth_plush" => stone(0.30, NONE, false, plush),
        "hide" => stone(0.45, NONE, false, hide),
        "wicker" => stone(0.28, NONE, false, wicker),
        _ => return None,
    })
}

/// The second colour, or a darker first one.
fn other(o: &On) -> C {
    if grey(o.b) < 1e-5 { mul(o.a, 0.70) } else { o.b }
}

/// Whether the upright thread `i` lies over the level thread `j`.
type Over = fn(i64, i64) -> bool;

fn plain(i: i64, j: i64) -> bool {
    (i + j).rem_euclid(2) == 0
}

fn twill(i: i64, j: i64) -> bool {
    (i + j).rem_euclid(4) < 2
}

/// Threads `step` metres apart. `dye` gives the colour of the upright threads
/// (true) and of the level ones at a place.
fn weave(o: &On, step: f64, over: Over, dye: &dyn Fn(&On, bool) -> C) -> Px {
    let count = (o.wide / step).round();
    let step = o.wide / count;
    let (x, y) = (o.x / step, o.y / step);
    let (i, j) = (x.floor() as i64, y.floor() as i64);
    let up = over(i, j);
    // Across the thread that lies on top, and along it.
    let (u, w) = if up { (x.fract(), y.fract()) } else { (y.fract(), x.fract()) };
    let (u, w) = (u * 2.0 - 1.0, w * 2.0 - 1.0);
    // It dives where the next cell has the other thread on top.
    let far = if w > 0.0 { 1 } else { -1 };
    let on = if up { over(i, j + far) } else { !over(i + far, j) };
    let dive = if on { 1.0 } else { (w * PI / 2.0).cos().max(0.0).sqrt() };
    // Spun by hand: thicker here, thinner there.
    let n = count as i64;
    let own = |k: i64, s: f64| hash(k.rem_euclid(n) as f64, s, 11.0);
    let (line, along) = if up { (own(i, 1.0), o.y) } else { (own(j, 2.0), o.x) };
    let slub = {
        let k = (along / o.wide * 24.0).floor();
        let t = (along / o.wide * 24.0).fract();
        let at = |k: f64| hash(k.rem_euclid(24.0), line * 900.0, 5.0);
        mix(at(k), at(k + 1.0), smooth(0.0, 1.0, t))
    };
    let thick = 0.80 + 0.24 * slub;
    let round = (1.0 - (u / thick).powi(2)).max(0.0).sqrt();
    let high = round * (0.35 + 0.65 * dive);
    // Two strands turned round each other.
    let strand = 0.5 + 0.5 * ((along / step * 1.3 + u * 0.45) * 2.0 * PI).cos();
    let c = mul(dye(o, up), (0.80 + 0.34 * line) * (0.93 + 0.14 * slub));
    let c = mul(c, (0.42 + 0.66 * high) * (0.93 + 0.09 * strand) * 1.13);
    px(step * 0.42 * high + step * 0.05 * strand * high, c, 0.96 - 0.05 * high)
}

fn tweed(o: &On) -> Px {
    // Herringbone: the ribs turn round every sixteen threads.
    let b = other(o);
    let speck = o.bits(0.012, 0.16, [0.0012, 0.0024], 9.0);
    let mut p = weave(
        o,
        0.0030,
        |i, j| {
            let k = if i.div_euclid(8).rem_euclid(2) == 0 { i + j } else { j - i - 1 };
            k.rem_euclid(4) < 2
        },
        &move |o, up| if up { o.a } else { b },
    );
    if speck.0 > 0.0 {
        // Knots of another wool.
        let fleck = if speck.1 > 0.5 { [0.55, 0.42, 0.26] } else { [0.62, 0.60, 0.55] };
        p.c = blend(p.c, fleck, 0.55 * smooth(0.0, 0.4, speck.0));
    }
    p
}

fn ticking(o: &On, up: bool) -> C {
    // One broad stripe between two fine ones.
    let d = from(o.x, 0.040);
    let on = d < 0.0042 || (d - 0.0092).abs() < 0.0010;
    if on && up {
        o.b
    } else if on {
        blend(o.b, o.a, 0.30)
    } else {
        o.a
    }
}

fn gingham(o: &On, up: bool) -> C {
    let at = if up { o.x } else { o.y };
    if at.rem_euclid(0.040) < 0.020 { o.a } else { o.b }
}

fn plaid(o: &On, up: bool) -> C {
    let at = (if up { o.x } else { o.y }).rem_euclid(0.16);
    let line = |m: f64, w: f64| (at - m).abs() < w;
    if line(0.040, 0.0022) || line(0.120, 0.0016) {
        [0.72, 0.56, 0.20]
    } else if line(0.080, 0.0022) {
        [0.78, 0.76, 0.70]
    } else if (0.052..0.108).contains(&at) {
        o.b
    } else {
        o.a
    }
}

fn velvet(o: &On) -> Px {
    // Pile that a hand has stroked this way and that.
    let lie = o.n(0.30, 0.22, 3, 2.0);
    let lie = 0.5 + (lie - 0.5) * 1.5;
    let fine = o.n(0.0026, 0.0042, 2, 5.0);
    let rib = o.n(0.0016, 0.03, 1, 8.0);
    let c = mul(o.a, (0.86 + 0.24 * lie) * (0.84 + 0.32 * fine));
    px(0.00035 * fine + 0.0002 * rib, c, 0.88 - 0.14 * lie)
}

fn knit(o: &On) -> Px {
    // Columns of V: each stitch comes out of the one below it.
    let (w, h) = (o.wide / 40.0, o.wide / 48.0);
    let col = (o.x / w).floor();
    let u = (o.x / w - col) * 2.0 - 1.0;
    let a = u.abs();
    let y = o.y / h - (1.0 - a) * 0.95;
    let row = y.floor();
    let t = (y - row) * 2.0 - 1.0;
    let d = ((a - 0.50) / 0.52).powi(2);
    let leg = (1.0 - d).max(0.0).sqrt() * (1.0 - 0.80 * t.abs().powi(3));
    // The wool's own twist.
    let turn = 0.5 + 0.5 * ((t * 1.6 + (a - 0.5) * 2.6 * u.signum()) * 2.0 * PI).cos();
    let own = hash(col.rem_euclid(40.0), row.rem_euclid(48.0), 3.0);
    let line = hash(row.rem_euclid(48.0), 7.0, 4.0);
    let c = mul(o.a, (0.86 + 0.16 * own) * (0.92 + 0.12 * line));
    let c = mul(c, (0.36 + 0.72 * leg) * (0.90 + 0.14 * turn) * 1.12);
    px(0.0042 * leg + 0.0005 * turn * leg, c, 0.96)
}

fn terry(o: &On) -> Px {
    // Loops stand close together, each leans its own way.
    let lean = [o.n(0.008, 0.008, 1, 1.0) - 0.5, o.n(0.008, 0.008, 1, 2.0) - 0.5];
    let q = On { x: o.x + lean[0] * 0.003, y: o.y + lean[1] * 0.003, ..*o };
    let (d, id, _) = q.stones(0.0019, 0.0025, 0.8, 3.0);
    let round = smooth(0.0, 0.0009, d);
    let lie = o.n(0.10, 0.10, 2, 6.0);
    let c = mul(o.a, (0.86 + 0.20 * id) * (0.93 + 0.14 * lie));
    px(0.0012 * round * (0.6 + 0.4 * id), mul(c, 0.62 + 0.46 * round), 0.98)
}

fn felt(o: &On) -> Px {
    let hair = o.n(0.0020, 0.0075, 2, 3.0) + o.n(0.0075, 0.0020, 2, 4.0) - 1.0;
    let cloud = o.n(0.05, 0.05, 3, 9.0);
    let c = mul(o.a, (0.90 + 0.20 * cloud) * (1.0 + 0.42 * hair));
    px(0.0007 * hair + 0.0004 * cloud, c, 0.97)
}

fn plush(o: &On) -> Px {
    // Soft hair in locks that lean their own ways.
    let lean = [o.n(0.030, 0.030, 2, 1.0) - 0.5, o.n(0.030, 0.030, 2, 2.0) - 0.5];
    let q = On { x: o.x + lean[0] * 0.020, y: o.y + lean[1] * 0.020, ..*o };
    let hair = q.n(0.0010, 0.0080, 2, 6.0);
    let lock = q.n(0.0045, 0.0110, 2, 9.0);
    let c = mul(o.a, (0.72 + 0.50 * lock) * (0.74 + 0.52 * hair));
    px(0.0011 * lock + 0.0009 * hair, c, 0.98)
}

fn hide(o: &On) -> Px {
    // Grain: small cushions between folds, larger ones where it was a belly.
    let loose = o.n(0.11, 0.11, 2, 3.0);
    let (d, id, _) = o.stones(0.0026, 0.0023, 0.9, 7.0);
    let (e, _, _) = o.stones(0.0105, 0.0085, 0.9, 17.0);
    let grain = smooth(0.0, 0.00055, d);
    let fold = smooth(0.0, 0.0011, e);
    let pore = o.bits(0.004, 0.35, [0.00022, 0.00034], 4.0).0;
    let high = 0.00016 * grain + 0.00022 * fold * smooth(0.40, 0.62, loose) + 0.00004 * id;
    let tone = o.n(0.15, 0.15, 3, 8.0);
    let c = mul(o.a, (0.86 + 0.26 * tone) * (0.80 + 0.20 * grain) * (0.88 + 0.12 * fold));
    let c = mul(c, 1.0 - 0.35 * smooth(0.0, 0.3, pore));
    px(high, c, 0.52 - 0.12 * grain * fold + 0.10 * tone)
}

fn wicker(o: &On) -> Px {
    // Rods round upright stakes, in front of one, behind the next.
    let (stake, rod) = (o.wide / 8.0, o.wide / 40.0);
    let j = (o.y / rod).floor();
    let u = (o.y / rod - j) * 2.0 - 1.0;
    let odd = if j.rem_euclid(2.0) == 1.0 { 1.0 } else { 0.0 };
    let t = o.x / stake + odd;
    // How far in front of the stakes' plane the rod is.
    let out = (t * PI).cos();
    let thick = 0.90 + 0.10 * hash(j.rem_euclid(40.0), 1.0, 2.0);
    let round = (1.0 - (u / thick).powi(2)).max(0.0).sqrt();
    let near = from(o.x, stake) / stake;
    let mut high = 0.45 + 0.42 * out;
    let mut c = mul(o.a, 0.78 + 0.34 * hash(j.rem_euclid(40.0), 3.0, 2.0));
    let mut full = round;
    if near < 0.085 && out < 0.0 {
        // The stake itself, in front of the rod behind it.
        full = (1.0 - (near / 0.085).powi(2)).max(0.0).sqrt();
        high = 0.55;
        c = mul(o.a, 0.88);
    }
    let grain = o.n(0.030, 0.0012, 2, 5.0);
    let c = mul(c, (0.30 + 0.80 * full * (0.62 + 0.38 * high)) * (0.88 + 0.24 * grain));
    px(0.0040 * (high * 0.6 + 0.4) * full, c, 0.62 + 0.10 * grain)
}
