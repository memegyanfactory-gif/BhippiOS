//! What people hold on to: railings and ladders.

use super::trim;
use crate::math::*;
use crate::mats::Mat;
use crate::mesh::{self, Geo};

/// Posts of height `size[0]` every `size[2]` along a line, and bars of
/// radius `size[1]` between them.
pub(crate) fn rail(
    p: &[[f64; 3]],
    lin: bool,
    size: [f64; 3],
    rails: usize,
    up: V,
    m: Mat,
) -> Result<Geo, String> {
    if p.len() < 2 {
        return Err("a railing needs two points or more".into());
    }
    let [h, r, step] = size;
    let foot = trim::path(p, lin);
    let line = Line::new(foot.clone());
    let long = line.length();
    let posts = (long / step.max(0.1)).round().max(1.0) as usize;
    if posts > 2000 {
        return Err("a railing of more than 2,000 posts".into());
    }
    let mut g = Geo::default();
    for i in 0..=posts {
        let at = line.along(long * i as f64 / posts as f64);
        g.add(mesh::tube(&[at, at + up * h], r, 6, m));
    }
    for k in 0..rails.max(1) {
        // The top one is a little thicker.
        let high = h * (1.0 - k as f64 / rails.max(1) as f64);
        let bar: Vec<V> = foot.iter().map(|q| *q + up * high).collect();
        g.add(mesh::tube(&bar, if k == 0 { r * 1.15 } else { r * 0.8 }, 6, m));
    }
    Ok(g.shaded(60.0))
}

/// `size`: width, radius, distance between rungs.
pub(crate) fn ladder(
    from: V,
    to: V,
    size: [f64; 3],
    out: V,
    cage: bool,
    m: Mat,
) -> Result<Geo, String> {
    let [w, r, step] = size;
    let long = (to - from).len();
    if long < 0.05 {
        return Err("a ladder needs a length".into());
    }
    let way = (to - from) * (1.0 / long);
    let side = way.cross(out).unit();
    let front = side.cross(way).unit();
    let mut g = Geo::default();
    for s in [-0.5, 0.5] {
        let o = side * (w * s);
        g.add(mesh::tube(&[from + o, to + o], r, 6, m));
    }
    let n = (long / step.max(0.05)).floor().max(1.0) as usize;
    for i in 0..n {
        let at = from + way * ((i as f64 + 0.5) * long / n as f64);
        g.add(mesh::tube(&[at - side * (w * 0.5), at + side * (w * 0.5)], r * 0.75, 6, m));
    }
    if cage && long > 2.6 {
        let hoops = ((long - 2.2) / 0.9).ceil().max(1.0) as usize;
        let ring = |high: f64| -> Vec<V> {
            (0..=10)
                .map(|k| {
                    let a = f64::from(k) / 10.0 * std::f64::consts::PI;
                    let (x, y) = (-a.cos() * w * 0.5, a.sin() * 0.72);
                    from + way * high + side * x + front * y
                })
                .collect()
        };
        for i in 0..=hoops {
            g.add(mesh::tube(&ring(mix(2.2, long, i as f64 / hoops as f64)), r * 0.7, 5, m));
        }
        for k in [2usize, 5, 8] {
            let (a, b) = (ring(2.2)[k], ring(long)[k]);
            g.add(mesh::tube(&[a, b], r * 0.7, 5, m));
        }
    }
    Ok(g.shaded(60.0))
}
