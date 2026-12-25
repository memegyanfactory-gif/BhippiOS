//! The body's surface: places on it that stay with it when its shape
//! changes, and the way out of it for hair and clothes.

use std::collections::HashMap;

use crate::data::Quad;
use crate::math::*;

/// Triangles of the faces that are not empty.
pub(crate) fn triangles(quads: &[Quad]) -> impl Iterator<Item = [(u16, u16); 3]> + '_ {
    quads.iter().flat_map(|q| {
        let second = (q[2] != q[3]).then_some([q[0], q[2], q[3]]);
        [Some([q[0], q[1], q[2]]), second].into_iter().flatten()
    })
}

/// One normal per point, from the faces round it.
pub(crate) fn normals(points: &[V3], quads: &[Quad]) -> Vec<V3> {
    let mut out = vec![[0.0; 3]; points.len()];
    for t in triangles(quads) {
        let [a, b, c] = t.map(|(p, _)| points[usize::from(p)]);
        let n = cross(sub(b, a), sub(c, a));
        for (p, _) in t {
            out[usize::from(p)] = add(out[usize::from(p)], n);
        }
    }
    out.into_iter().map(unit).collect()
}

/// How deep each point lies in a fold, 0 to 1.
pub(crate) fn folds(points: &[V3], normals: &[V3], quads: &[Quad]) -> Vec<f32> {
    let mut near: Vec<Vec<u16>> = vec![Vec::new(); points.len()];
    for q in quads {
        for i in 0..4 {
            let (a, b) = (q[i].0, q[(i + 1) % 4].0);
            if a != b {
                near[usize::from(a)].push(b);
                near[usize::from(b)].push(a);
            }
        }
    }
    let mean = |values: &[f32], i: usize| {
        let sum: f32 = near[i].iter().map(|n| values[usize::from(*n)]).sum();
        sum / near[i].len().max(1) as f32
    };
    let mut deep: Vec<f32> = (0..points.len())
        .map(|i| {
            let rise = near[i].iter().map(|n| sub(points[usize::from(*n)], points[i]));
            let sum: f32 = rise.map(|d| dot(d, normals[i]) / len(d).max(1e-9)).sum();
            (sum / near[i].len().max(1) as f32).max(0.0)
        })
        .collect();
    for _ in 0..2 {
        deep = (0..deep.len()).map(|i| deep[i] * 0.5 + mean(&deep, i) * 0.5).collect();
    }
    deep.into_iter().map(|d| smooth(0.03, 0.42, d)).collect()
}

/// A place on the skin: three points and their shares.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Spot {
    pub at: [u16; 3],
    pub share: V3,
}

impl Spot {
    pub fn of(&self, values: &[V3]) -> V3 {
        (0..3)
            .fold([0.0; 3], |sum, k| add(sum, mul(values[usize::from(self.at[k])], self.share[k])))
    }
}

pub(crate) struct Surface<'a> {
    pub points: &'a [V3],
    pub normals: &'a [V3],
    cells: HashMap<[i32; 3], Vec<u16>>,
    size: f32,
}

impl<'a> Surface<'a> {
    /// `size`: about how far apart its points lie.
    pub fn new(points: &'a [V3], normals: &'a [V3], used: &[bool], size: f32) -> Self {
        let mut cells: HashMap<[i32; 3], Vec<u16>> = HashMap::new();
        for (i, p) in points.iter().enumerate().filter(|(i, _)| used[*i]) {
            cells.entry(p.map(|v| (v / size).floor() as i32)).or_default().push(i as u16);
        }
        Self { points, normals, cells, size }
    }

    /// The nearest points, within two cells.
    fn near(&self, p: V3) -> Option<(V3, V3)> {
        let c = p.map(|v| (v / self.size).floor() as i32);
        let (mut at, mut out, mut sum) = ([0.0; 3], [0.0; 3], 0.0f32);
        let mut found: Vec<(f32, u16)> = Vec::new();
        for reach in 1..=2 {
            for x in -reach..=reach {
                for y in -reach..=reach {
                    for z in -reach..=reach {
                        let Some(ids) = self.cells.get(&[c[0] + x, c[1] + y, c[2] + z]) else {
                            continue;
                        };
                        let far = |i: &u16| len(sub(self.points[usize::from(*i)], p));
                        found.extend(ids.iter().map(|i| (far(i), *i)));
                    }
                }
            }
            if !found.is_empty() {
                break;
            }
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (d, i) in found.iter().take(4) {
            let w = 1.0 / (d + self.size * 0.05);
            at = add(at, mul(self.points[usize::from(*i)], w));
            out = add(out, mul(self.normals[usize::from(*i)], w));
            sum += w;
        }
        (sum > 0.0).then(|| (mul(at, 1.0 / sum), unit(out)))
    }

    /// `p`, drawn `much` of the way in to `gap` off the skin when it is
    /// farther than that and the skin is near.
    pub fn hugging(&self, p: V3, gap: f32, much: f32) -> V3 {
        let Some((at, n)) = self.near(p) else { return p };
        let d = dot(sub(p, at), n);
        if d > gap { sub(p, mul(n, (d - gap) * much)) } else { p }
    }

    /// `p`, moved out until it is `gap` off the skin; and the skin's way out
    /// there, when the skin is near.
    pub fn outside(&self, p: V3, gap: f32) -> (V3, Option<V3>) {
        match self.near(p) {
            None => (p, None),
            Some((at, n)) => {
                let d = dot(sub(p, at), n);
                (if d < gap { add(p, mul(n, gap - d)) } else { p }, Some(n))
            }
        }
    }
}

/// The spot of a front view (x, y) nearest the viewer.
pub(crate) fn from_front(points: &[V3], quads: &[Quad], x: f32, y: f32) -> Option<Spot> {
    let mut best: Option<(f32, Spot)> = None;
    for t in triangles(quads) {
        let at = t.map(|(p, _)| p);
        let [a, b, c] = at.map(|p| points[usize::from(p)]);
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
        if area.abs() < 1e-9 {
            continue;
        }
        let v = ((x - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (y - a[1])) / area;
        let w = ((b[0] - a[0]) * (y - a[1]) - (x - a[0]) * (b[1] - a[1])) / area;
        let share = [1.0 - v - w, v, w];
        if share.iter().any(|s| *s < 0.0) {
            continue;
        }
        let z = a[2] * share[0] + b[2] * share[1] + c[2] * share[2];
        if best.is_none_or(|(old, _)| z > old) {
            best = Some((z, Spot { at, share }));
        }
    }
    best.map(|(_, s)| s)
}

/// Spots spread evenly by area over the faces `wanted` keeps (by its middle);
/// what it answers is how thickly, 0 to 1.
pub(crate) fn scatter(
    points: &[V3],
    quads: &[Quad],
    count: usize,
    chance: &mut Chance,
    wanted: impl Fn(V3) -> f32,
) -> Vec<Spot> {
    let mut faces = Vec::new();
    let mut total = 0.0;
    for t in triangles(quads) {
        let at = t.map(|(p, _)| p);
        let [a, b, c] = at.map(|p| points[usize::from(p)]);
        let share = wanted(mul(add(add(a, b), c), 1.0 / 3.0));
        if share > 0.0 {
            total += len(cross(sub(b, a), sub(c, a))) * share;
            faces.push((total, at));
        }
    }
    if faces.is_empty() {
        return Vec::new();
    }
    // Even steps through the area with a little chance: no bald spots.
    (0..count)
        .map(|i| {
            let want = (i as f32 + chance.next()) / count as f32 * total;
            let (_, at) = faces[faces.partition_point(|f| f.0 < want).min(faces.len() - 1)];
            let (mut u, mut v) = (chance.next(), chance.next());
            if u + v > 1.0 {
                (u, v) = (1.0 - u, 1.0 - v);
            }
            Spot { at, share: [1.0 - u - v, u, v] }
        })
        .collect()
}
