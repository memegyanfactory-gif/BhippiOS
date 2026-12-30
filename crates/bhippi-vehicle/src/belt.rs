//! Belts that run, such as a tank's tracks: links one after the other, and the
//! way they go ("Belts that run" in `docs/vehicles/CONTRACT.md`).

use std::f64::consts::{PI, TAU};

use bhippi_formats::glb_scene::SceneBelt;

use crate::math::*;

/// How many places of the way there are to each link.
const PLACES: usize = 4;

#[derive(Clone)]
pub(crate) struct Belt {
    /// The first island of each link, as they were drawn.
    firsts: Vec<u32>,
    /// Which one in the order they go each of those is.
    order: Vec<u16>,
    /// Once round, in metres.
    length: f64,
    /// Seen from the node: y, z and the turn about x in degrees.
    path: Vec<[f64; 3]>,
}

/// Where a link lies: y, z, and how far it is turned about x, in radians.
type Lies = [f64; 3];

/// Where a link looks that is turned about x: up on the middle of the belt is
/// forward.
fn along(turn: f64) -> [f64; 2] {
    [-turn.sin(), turn.cos()]
}

/// The way from one link to the next: straight where both look the same way,
/// round where they do not. `t` from 0 to 1.
fn between(a: Lies, b: Lies, ahead: f64, t: f64) -> [f64; 2] {
    let chord = (b[0] - a[0]).hypot(b[1] - a[1]);
    // As long at its ends as the arc of a circle would have it.
    let long = ahead * chord / ((b[2] - a[2]) / 4.0).cos().powi(2);
    let (s, e) = (along(a[2]), along(b[2]));
    let (t2, t3) = (t * t, t * t * t);
    let w = [2.0 * t3 - 3.0 * t2 + 1.0, t3 - 2.0 * t2 + t, 3.0 * t2 - 2.0 * t3, t3 - t2];
    [0, 1].map(|k| a[k] * w[0] + s[k] * long * w[1] + b[k] * w[2] + e[k] * long * w[3])
}

impl Belt {
    /// From where the links lie, one after the other round the belt, and the
    /// first island of each.
    pub fn new(lies: &[Lies], firsts: Vec<u32>) -> Result<Belt, String> {
        let n = lies.len();
        if n < 6 {
            return Err(format!("a belt of {n} links; it needs six or more"));
        }
        // Below it goes from the front to the rear, above to the front.
        let area: f64 = (0..n)
            .map(|k| (lies[k], lies[(k + 1) % n]))
            .map(|(a, b)| a[1] * b[0] - b[1] * a[0])
            .sum();
        let was: Vec<usize> = (0..n).map(|k| if area > 0.0 { (n - k) % n } else { k }).collect();
        let mut order = vec![0; n];
        was.iter().enumerate().for_each(|(k, i)| order[*i] = k as u16);
        let mut lies: Vec<Lies> = was.iter().map(|i| lies[*i]).collect();
        // The first one once more, once round.
        lies.push(lies[0]);
        for k in 0..n {
            let by = lies[k + 1][2] - lies[k][2];
            lies[k + 1][2] -= (by / TAU).round() * TAU;
        }
        let round = (lies[n][2] - lies[0][2]) / TAU;
        if (round - 1.0).abs() > 0.01 {
            return Err(format!(
                "its links turn {:.0} degrees on their way round, not 360",
                round * 360.0
            ));
        }
        let step = |k: usize| (lies[k + 1][0] - lies[k][0]).hypot(lies[k + 1][1] - lies[k][1]);
        let mean = (0..n).map(step).sum::<f64>() / n as f64;
        if let Some(k) = (0..n).find(|k| step(*k) > mean * 1.6 || step(*k) < mean * 0.4) {
            let [a, b] = [was[k], was[(k + 1) % n]];
            let (own, mean) = (step(k) * 1000.0, mean * 1000.0);
            return Err(format!(
                "from link {a} to link {b} it is {own:.0} mm, elsewhere {mean:.0} mm"
            ));
        }
        // They are drawn looking the way the belt goes, or all against it.
        let agrees = |k: usize| {
            let (d, to) = (step(k).max(1e-9), along((lies[k][2] + lies[k + 1][2]) / 2.0));
            (to[0] * (lies[k + 1][0] - lies[k][0]) + to[1] * (lies[k + 1][1] - lies[k][1])) / d
        };
        let ahead = if (0..n).map(agrees).sum::<f64>() < 0.0 { -1.0 } else { 1.0 };
        if let Some(k) = (0..n).find(|k| agrees(*k) * ahead < 0.8) {
            return Err(format!("link {} does not lie along the belt", was[k]));
        }
        let (mut path, mut length) = (Vec::with_capacity(n * PLACES), 0.0);
        for k in 0..n {
            let (a, b) = (lies[k], lies[k + 1]);
            for j in 0..PLACES {
                let t = j as f64 / PLACES as f64;
                let [y, z] = between(a, b, ahead, t);
                path.push([y, z, mix(a[2], b[2], t).to_degrees()]);
            }
            const FINE: usize = 16;
            let at = |j: usize| between(a, b, ahead, j as f64 / FINE as f64);
            length += (0..FINE)
                .map(|j| (at(j), at(j + 1)))
                .map(|(p, q)| (q[0] - p[0]).hypot(q[1] - p[1]))
                .sum::<f64>();
        }
        Ok(Belt { firsts, order, length, path })
    }

    /// The link an island is on.
    pub fn link(&self, island: u32) -> u16 {
        let k = self.firsts.partition_point(|f| *f <= island);
        self.order.get(k.saturating_sub(1)).copied().unwrap_or(0)
    }

    /// Whether a place, y and z seen from the belt's node, is inside its loop.
    pub fn holds(&self, [y, z]: [f64; 2]) -> bool {
        let n = self.path.len();
        let from = |k: usize| [self.path[k % n][0] - y, self.path[k % n][1] - z];
        let turns: f64 = (0..n)
            .map(|k| (from(k), from(k + 1)))
            .map(|(a, b)| (a[1] * b[0] - a[0] * b[1]).atan2(a[0] * b[0] + a[1] * b[1]))
            .sum();
        turns.abs() > PI
    }

    /// Of a wheel with its axle there: how far the belt goes while that turns
    /// once, if it bends round it. A whole number of links, so that the teeth
    /// of a sprocket stay between them.
    pub fn around(&self, [y, z]: [f64; 2]) -> Option<f64> {
        let n = self.path.len();
        let far = |k: usize| (self.path[k % n][0] - y).hypot(self.path[k % n][1] - z);
        let least = (0..n).map(far).fold(f64::MAX, f64::min);
        let near = |k: usize| far(k) < least * 1.05 + 0.004;
        let bend = |k: usize| {
            let by = self.path[(k + 1) % n][2] - self.path[k][2];
            (by + 180.0).rem_euclid(360.0) - 180.0
        };
        let on: Vec<usize> =
            (0..n).filter(|k| near(*k) && near(*k + 1) && bend(*k) > 0.25 / n as f64).collect();
        let bent: f64 = on.iter().map(|k| bend(*k)).sum();
        // Less is only a roller that carries it, or the first road wheel.
        if bent < 40.0 {
            return None;
        }
        let r = on.iter().map(|k| (far(*k) + far(k + 1)) * 0.5 * bend(*k)).sum::<f64>() / bent;
        let link = self.length / self.order.len() as f64;
        Some((TAU * r / link).round().max(1.0) * link)
    }

    /// As the file has it; `on` says which link each point of its meshes is
    /// on.
    pub fn told(&self, on: Vec<Vec<u16>>) -> SceneBelt {
        let place = |[y, z, turn]: &[f64; 3]| [*y as f32, *z as f32, *turn as f32];
        SceneBelt {
            links: self.order.len(),
            length: self.length as f32,
            path: self.path.iter().map(place).collect(),
            on,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Links of a belt round two wheels of half a metre, two metres apart: 40
    /// of them, from the middle of the upper run on, and which way they go.
    fn track(forward: bool) -> Vec<Lies> {
        let (r, half) = (0.5, 1.0);
        let all = 4.0 * half + TAU * r;
        let lies = |k: usize| {
            let s = k as f64 / 40.0 * all;
            // Above to the front, round it, below to the rear, up again.
            if s < half {
                [2.0 * r, s, 0.0]
            } else if s < half + PI * r {
                let a = (s - half) / r;
                [r + r * a.cos(), half + r * a.sin(), a]
            } else if s < 3.0 * half + PI * r {
                [0.0, half - (s - half - PI * r), PI]
            } else if s < 3.0 * half + TAU * r {
                let a = PI + (s - 3.0 * half - PI * r) / r;
                [r + r * a.cos(), -half + r * a.sin(), a]
            } else {
                [2.0 * r, s - all, TAU]
            }
        };
        (0..40).map(|k| lies(if forward { k } else { (40 - k) % 40 })).collect()
    }

    #[test]
    fn links_go_round_the_way_the_vehicle_drives() {
        let round = 4.0 + PI;
        for forward in [true, false] {
            let belt = Belt::new(&track(forward), (0..40).map(|k| k * 3).collect()).unwrap();
            assert!((belt.length - round).abs() < 0.004, "{}", belt.length);
            assert_eq!(belt.path.len(), 160);
            // At rest each one is where it was drawn, whichever way round.
            for (k, lies) in track(forward).iter().enumerate() {
                let link = belt.link(k as u32 * 3 + 2);
                let at = belt.path[usize::from(link) * 4];
                assert!((at[0] - lies[0]).hypot(at[1] - lies[1]) < 1e-9, "{k} {link}");
            }
            let mut before = belt.path[159];
            before[2] -= 360.0;
            for at in &belt.path {
                let go = [at[0] - before[0], at[1] - before[1]];
                // Even steps, straight on the straight, round on the round.
                assert!((go[0].hypot(go[1]) - round / 160.0).abs() < 0.001, "{at:?} {before:?}");
                assert!(at[2] - before[2] > -1e-9, "it turns one way only");
                let off = if at[1].abs() < 1.0 {
                    (at[0] - 0.5).abs() - 0.5
                } else {
                    (at[0] - 0.5).hypot(at[1].abs() - 1.0) - 0.5
                };
                assert!(off.abs() < 0.002, "{at:?} is {off} off its way");
                if at[0] < 0.01 && before[0] < 0.01 {
                    assert!(go[1] < 0.0, "below it goes to the rear");
                }
                before = *at;
            }
            assert!((before[2] - belt.path[0][2] - 360.0).abs() < 1e-6, "once round");
        }
    }

    #[test]
    fn wheels_it_bends_round_turn_with_its_links() {
        let belt = Belt::new(&track(true), (0..40).collect()).unwrap();
        let link = (4.0 + PI) / 40.0;
        // 17.6 links would go round it: 18, and never a tooth on a link.
        let round = belt.around([0.5, 1.0]).unwrap();
        assert!((round - link * 18.0).abs() < 0.002, "{round}");
        // A roller between them, and a wheel beside the belt.
        assert!(belt.holds([0.2, 0.0]) && belt.holds([0.5, 1.0]));
        assert_eq!(belt.around([0.2, 0.0]), None);
        assert!(!belt.holds([0.5, 2.0]) && !belt.holds([-0.1, 0.0]));
    }

    #[test]
    fn what_is_no_belt_is_refused() {
        let told = |lies: Vec<Lies>| Belt::new(&lies, (0..40).collect()).err().unwrap();
        assert!(told(track(true)[..5].to_vec()).contains("six or more"));
        assert!(told(track(true)[..36].to_vec()).contains("from link 35 to link 0"));
        let mut turned = track(true);
        turned.iter_mut().for_each(|l| l[2] += 1.2);
        assert!(told(turned).contains("does not lie along"));
        let mut still = track(true);
        still.iter_mut().for_each(|l| l[2] = 0.0);
        assert!(told(still).contains("not 360"));
    }
}
