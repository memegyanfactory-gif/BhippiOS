//! Four faces for each one of the head: lips, lids and nostrils in the data
//! are bent from faces several millimetres wide, and it shows. The old points
//! stay where they are; the new ones lie on the smooth curve through them, by
//! fixed shares of old points, so every shape and bone moves them too.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::data::{Human, Quad};
use crate::math::*;

/// A new point as shares of old ones.
type Mix = Vec<(u16, f32)>;

fn wanted(p: V3) -> bool {
    p[1] > 6.15 && p[2] > 0.15 && p[0].abs() < 0.8
}

fn pair(a: u16, b: u16) -> (u16, u16) {
    (a.min(b), a.max(b))
}

fn gather(shares: impl Iterator<Item = (u16, f32)>) -> Mix {
    let mut all: BTreeMap<u16, f32> = BTreeMap::new();
    for (i, w) in shares {
        *all.entry(i).or_default() += w;
    }
    all.into_iter().filter(|(_, w)| w.abs() > 1e-6).collect()
}

fn of(mix: &Mix, points: &[V3]) -> V3 {
    mix.iter().fold([0.0; 3], |s, (i, w)| add(s, mul(points[usize::from(*i)], *w)))
}

pub(crate) fn head(human: &mut Human) {
    let Some(body) = human.groups.get("body").cloned() else { return };
    let near = |q: &Quad| q.iter().all(|(p, _)| wanted(human.points[usize::from(*p)]));
    let sides = |q: &Quad| {
        let n = if q[2] == q[3] { 3 } else { 4 };
        (0..n).map(move |k| (k, (k + 1) % n)).collect::<Vec<_>>()
    };
    let mut beside: HashMap<u16, BTreeSet<u16>> = HashMap::new();
    let mut together: BTreeSet<(u16, u16, u16)> = BTreeSet::new();
    let mut split: BTreeSet<(u16, u16)> = BTreeSet::new();
    for q in &body {
        let edges = sides(q);
        let n = edges.len();
        for (a, b) in edges {
            beside.entry(q[a].0).or_default().insert(q[b].0);
            beside.entry(q[b].0).or_default().insert(q[a].0);
            let c = q[(b + 1) % n].0;
            // Two edges of one face that meet in the middle one.
            together.extend([(q[a].0, q[b].0, c), (c, q[b].0, q[a].0)]);
            if near(q) {
                split.insert(pair(q[a].0, q[b].0));
            }
        }
    }
    // What goes on in line past `at`, coming from `from`.
    let onward = |from: u16, at: u16| -> Vec<u16> {
        let round = beside.get(&at).into_iter().flatten().copied();
        round.filter(|n| *n != from && !together.contains(&(from, at, *n))).collect()
    };
    let mut mixes: Vec<Mix> = Vec::new();
    let first = human.points.len();
    let mut middles: HashMap<(u16, u16), u16> = HashMap::new();
    for (a, b) in &split {
        let (a, b) = (*a, *b);
        // (9 (a + b) - before - after) / 16, a curve through all four; where
        // the mesh ends or parts, the line goes on straight.
        let mut push: Vec<(u16, f32)> = Vec::new();
        for (end, other) in [(a, b), (b, a)] {
            let on = onward(other, end);
            if !on.is_empty() {
                push.extend([(end, 0.125), (other, -0.0625)]);
                let each = -0.0625 / on.len() as f32;
                push.extend(on.iter().map(|n| (*n, each)));
            }
        }
        let push = gather(push.into_iter());
        let far = len(of(&push, &human.points));
        let edge = len(sub(human.points[usize::from(a)], human.points[usize::from(b)]));
        // Beside a sharp fold it would swing out.
        let much = (edge * 0.12 / far.max(1e-9)).min(1.0);
        let whole =
            [(a, 0.5), (b, 0.5)].into_iter().chain(push.iter().map(|(i, w)| (*i, w * much)));
        middles.insert((a, b), (first + mixes.len()) as u16);
        mixes.push(gather(whole));
    }
    let mut flat: HashMap<(u16, u16), u16> = HashMap::new();
    let mut out: Vec<Quad> = Vec::with_capacity(body.len() * 2);
    for q in &body {
        let n = if q[2] == q[3] { 3 } else { 4 };
        let mut uv_between = |a: u16, b: u16| {
            *flat.entry(pair(a, b)).or_insert_with(|| {
                let [p, r] = [a, b].map(|i| human.uvs[usize::from(i)]);
                human.uvs.push([(p[0] + r[0]) * 0.5, (p[1] + r[1]) * 0.5]);
                (human.uvs.len() - 1) as u16
            })
        };
        let mid: Vec<Option<(u16, u16)>> = (0..n)
            .map(|k| {
                let (a, b) = (q[k], q[(k + 1) % n]);
                let on = middles.get(&pair(a.0, b.0))?;
                Some((*on, uv_between(a.1, b.1)))
            })
            .collect();
        if mid.iter().all(Option::is_none) {
            out.push(*q);
            continue;
        }
        if mid.iter().all(Option::is_some) && n == 4 {
            // Its middle, from its four sides.
            let mut shares: Vec<(u16, f32)> = q.iter().map(|(p, _)| (*p, -0.25)).collect();
            for (m, _) in mid.iter().flatten() {
                let from = &mixes[usize::from(*m) - first];
                shares.extend(from.iter().map(|(i, w)| (*i, w * 0.5)));
            }
            let centre = (first + mixes.len()) as u16;
            mixes.push(gather(shares.into_iter()));
            let uv = q.iter().fold([0.0; 2], |s, (_, uv)| {
                let v = human.uvs[usize::from(*uv)];
                [s[0] + v[0] * 0.25, s[1] + v[1] * 0.25]
            });
            human.uvs.push(uv);
            let centre = (centre, (human.uvs.len() - 1) as u16);
            for k in 0..4 {
                if let (Some(after), Some(before)) = (mid[k], mid[(k + 3) % 4]) {
                    out.push([q[k], after, centre, before]);
                }
            }
            continue;
        }
        // At the border: a fan over the corners and the split sides.
        let mut ring = Vec::with_capacity(8);
        for k in 0..n {
            ring.push(q[k]);
            ring.extend(mid[k]);
        }
        // From a new point, so that no triangle is flat.
        let from = ring.iter().position(|(p, _)| usize::from(*p) >= first).unwrap_or(0);
        ring.rotate_left(from);
        for k in 1..ring.len() - 1 {
            out.push([ring[0], ring[k], ring[k + 1], ring[k + 1]]);
        }
    }
    if first + mixes.len() > usize::from(u16::MAX) || human.uvs.len() > usize::from(u16::MAX) {
        return;
    }
    let new: Vec<V3> = mixes.iter().map(|m| of(m, &human.points)).collect();
    human.points.extend(new);
    let held: Vec<[(u16, f32); 4]> = mixes
        .iter()
        .map(|m| {
            let mut all: BTreeMap<u16, f32> = BTreeMap::new();
            for (i, w) in m.iter().filter(|(_, w)| *w > 0.0) {
                for (bone, on) in human.held[usize::from(*i)] {
                    *all.entry(bone).or_default() += on * w;
                }
            }
            let mut all: Vec<(u16, f32)> = all.into_iter().collect();
            all.sort_by(|a, b| b.1.total_cmp(&a.1));
            all.resize(4, (0, 0.0));
            let sum = all.iter().map(|h| h.1).sum::<f32>().max(1e-6);
            std::array::from_fn(|k| (all[k].0, all[k].1 / sum))
        })
        .collect();
    human.held.extend(held);
    // Which new points each old one has a share in.
    let mut shares: HashMap<u16, Vec<(usize, f32)>> = HashMap::new();
    for (n, m) in mixes.iter().enumerate() {
        for (i, w) in m {
            shares.entry(*i).or_default().push((n, *w));
        }
    }
    for shape in human.shapes_mut() {
        let mut moved: BTreeMap<usize, V3> = BTreeMap::new();
        for (i, d) in shape.points.iter().zip(&shape.moves) {
            for (n, w) in shares.get(i).into_iter().flatten() {
                let at = moved.entry(*n).or_default();
                *at = add(*at, mul(*d, *w));
            }
        }
        for (n, d) in moved.into_iter().filter(|(_, d)| len(*d) > 1e-6) {
            shape.points.push((first + n) as u16);
            shape.moves.push(d);
        }
    }
    human.groups.insert("body".into(), out);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_finer_head_is_whole() {
        let human = crate::data::human().unwrap();
        // Every edge has a face on each side: no crack where fine meets coarse.
        let mut edges: HashMap<(u16, u16), i32> = HashMap::new();
        for t in crate::surface::triangles(human.quads("body")) {
            for k in 0..3 {
                *edges.entry(pair(t[k].0, t[(k + 1) % 3].0)).or_default() += 1;
            }
        }
        assert!(
            edges.values().all(|n| *n == 2),
            "{:?}",
            edges.values().filter(|n| **n != 2).count()
        );
        assert_eq!(human.held.len(), human.points.len());
        let count = human.points.len();
        assert!((20_000..60_000).contains(&count), "{count} points");
        for h in &human.held {
            assert!((h.iter().map(|h| h.1).sum::<f32>() - 1.0).abs() < 0.02);
        }
    }
}
