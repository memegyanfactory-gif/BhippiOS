//! Lips that meet. The data's rims pass each other at some places and leave
//! a gap at others, more so on faces of other shapes.

use crate::data::Human;
use crate::math::*;
use crate::surface::{from_front, normals};

/// How far the mouth goes to each side, and where its lips meet, in the
/// data's dm.
const WIDE: f32 = 0.262;
const SEAM: f32 = 6.61;
/// How far one rim goes past the other.
const OVER: f32 = 0.016;

/// The edges of both lips as one sees them from the front.
struct Rims {
    /// From one corner to the other: (across in the data, point).
    upper: Vec<(f32, usize)>,
    lower: Vec<(f32, usize)>,
    /// 1 for what goes with the jaw.
    jaw: Vec<f32>,
}

impl Rims {
    fn new(human: &Human) -> Option<Self> {
        // The jaw and what hangs on it: the lower lip has bones of its own.
        let mut with = vec![false; human.bones.len()];
        for (i, bone) in human.bones.iter().enumerate() {
            with[i] = bone.name == "jaw" || bone.parent.is_some_and(|p| with[p]);
        }
        let held = human.held.iter().map(|h| {
            let on = h.iter().filter(|(b, _)| with[usize::from(*b)]);
            smooth(0.12, 0.4, on.map(|(_, w)| w).sum::<f32>())
        });
        let jaw: Vec<f32> = held.collect();
        let body = human.quads("body");
        let round = normals(&human.points, body);
        let mut used = vec![false; human.points.len()];
        for (p, _) in body.iter().flatten() {
            used[usize::from(*p)] = true;
        }
        let seen = |i: usize| {
            let p = human.points[i];
            p[0].abs() < WIDE
                && (p[1] - SEAM).abs() < 0.07
                && p[2] > 1.25
                && round[i][2] > 0.15
                && from_front(&human.points, body, p[0], p[1])
                    .is_some_and(|s| s.of(&human.points)[2] < p[2] + 0.004)
        };
        const STEPS: usize = 19;
        let mut rims = [vec![None::<(f32, usize)>; STEPS], vec![None; STEPS]];
        for i in (0..human.points.len()).filter(|i| used[*i] && seen(*i)) {
            let p = human.points[i];
            let step = ((p[0] / WIDE + 1.0) * 0.5 * STEPS as f32) as usize;
            let below = jaw[i] > 0.5;
            let best = &mut rims[usize::from(below)][step.min(STEPS - 1)];
            let nearer = |old: usize| (p[1] > human.points[old][1]) == below;
            if best.is_none_or(|(_, old)| nearer(old)) {
                *best = Some((p[0], i));
            }
        }
        let [upper, lower] = rims.map(|r| {
            let mut r: Vec<(f32, usize)> = r.into_iter().flatten().collect();
            r.sort_by(|a, b| a.0.total_cmp(&b.0));
            r
        });
        (upper.len() > 4 && lower.len() > 4).then_some(Self { upper, lower, jaw })
    }

    /// How far apart they are at each of these places across.
    fn gaps(&self, points: &[V3], across: impl Iterator<Item = f32>) -> Vec<(f32, f32)> {
        let line = |rim: &[(f32, usize)]| -> Vec<(f32, f32)> {
            rim.iter().map(|(x, i)| (*x, points[*i][1])).collect()
        };
        let (upper, lower) = (line(&self.upper), line(&self.lower));
        across.map(|x| (x, along(&upper, x) - along(&lower, x))).collect()
    }
}

/// Closes the mouth, in the data's dm.
pub(crate) fn seal(human: &Human, points: &mut [V3]) {
    let Some(rims) = Rims::new(human) else { return };
    let steps = (-12..=12).map(|s| s as f32 / 12.0 * WIDE);
    let gaps: Vec<(f32, f32)> =
        rims.gaps(points, steps).iter().map(|(x, g)| (*x, (g + OVER).clamp(0.0, 0.12))).collect();
    for (i, at) in human.points.iter().enumerate() {
        if at[0].abs() > WIDE || (at[1] - SEAM).abs() > 0.2 || at[2] < 1.15 {
            continue;
        }
        let much = along(&gaps, at[0])
            * smooth(0.2, 0.05, (at[1] - SEAM).abs())
            * smooth(WIDE, WIDE - 0.022, at[0].abs());
        points[i][1] += much * (rims.jaw[i] - 0.4);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lips_of_every_face_meet() {
        let human = crate::data::human().unwrap();
        let rims = Rims::new(human).unwrap();
        for (female, looks) in [(true, [1.0, 0.0, 0.0]), (false, [0.0, 1.0, 0.0])] {
            for face in [0, 3, 5, 9] {
                let mut points = human.build(female, 30.0, 0.5, 0.5, looks);
                for (name, v) in crate::face::sliders(face) {
                    human.slide(&mut points, &name, v);
                }
                for (name, v) in crate::REST {
                    human.slide(&mut points, name, v);
                }
                let before = points.clone();
                seal(human, &mut points);
                let gaps = rims.gaps(&points, (-8..=8).map(|s| s as f32 / 12.0 * WIDE));
                let open = gaps.iter().fold(f32::MIN, |m, g| m.max(g.1));
                assert!(open < 0.01, "{female} {face}: {open} dm");
                let moved = before.iter().zip(&points).map(|(a, b)| len(sub(*a, *b)));
                assert!(moved.fold(0.0, f32::max) < 0.08, "{female} {face}");
            }
        }
    }
}
