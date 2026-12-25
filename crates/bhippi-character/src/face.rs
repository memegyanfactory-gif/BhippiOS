//! Faces that differ: a number gives a face of its own, and no face is quite
//! the same on both sides.

use crate::data::Human;
use crate::math::*;

/// What tells faces apart, and how far each may go.
const TRAITS: [(&str, f32); 50] = [
    ("head-scale-horiz", 0.4),
    ("head-scale-vert", 0.35),
    ("head-fat", 0.3),
    ("head-angle", 0.35),
    ("forehead-scale-vert", 0.45),
    ("forehead-nubian", 0.35),
    ("forehead-temple", 0.4),
    ("forehead-move-depth", 0.3),
    ("eyebrows-angle", 0.4),
    ("eyebrows-move-vert", 0.35),
    ("eyebrows-move-depth", 0.45),
    ("eye-scale", 0.35),
    ("eye-move-side", 0.4),
    ("eye-height1", 0.35),
    ("eye-height3", 0.3),
    ("eye-corner1", 0.4),
    ("eye-corner2", 0.5),
    ("eye-bag", 0.35),
    ("eye-eyefold", 0.45),
    ("nose-scale-vert", 0.45),
    ("nose-scale-horiz", 0.4),
    ("nose-scale-depth", 0.45),
    ("nose-hump", 0.5),
    ("nose-curve", 0.45),
    ("nose-point", 0.5),
    ("nose-point-width", 0.5),
    ("nose-width1", 0.45),
    ("nose-width2", 0.45),
    ("nose-width3", 0.45),
    ("nose-base", 0.4),
    ("nose-flaring", 0.4),
    ("nose-volume", 0.35),
    ("mouth-scale-horiz", 0.45),
    ("mouth-angles", 0.25),
    ("mouth-cupidsbow", 0.5),
    ("mouth-upperlip-volume", 0.5),
    ("mouth-lowerlip-volume", 0.5),
    ("mouth-upperlip-height", 0.4),
    ("mouth-lowerlip-height", 0.4),
    ("mouth-move-vert", 0.35),
    ("mouth-philtrum-volume", 0.4),
    ("cheek-bones", 0.5),
    ("cheek-volume", 0.45),
    ("cheek-inner", 0.3),
    ("chin-width", 0.4),
    ("chin-height", 0.4),
    ("chin-prominent", 0.45),
    ("chin-jaw-drop", 0.4),
    ("ear-scale", 0.4),
    ("ear-wing", 0.45),
];

/// The data's average looks stern at rest: lids low, brows drawn. A relaxed
/// face has them open.
const RELAXED: [(&str, f32); 2] = [("eyebrows-angle", 0.45), ("eye-height2", 0.45)];

/// The sliders of the face with this number; 0 is the plain average.
pub(crate) fn sliders(number: u64) -> Vec<(String, f32)> {
    let mut out: Vec<_> = RELAXED.iter().map(|(n, v)| (n.to_string(), *v)).collect();
    if number == 0 {
        return out;
    }
    let mut chance = Chance(number.wrapping_mul(0x2545_F491_4F6C_DD1D));
    for (name, much) in TRAITS {
        // Most stay near the middle, a few go far.
        let v = (chance.both() + chance.both() + chance.both()) * 0.46;
        let v = v.clamp(-1.0, 1.0) * much;
        out.push((name.to_string(), v));
    }
    out
}

/// Moves the two sides of the head apart a little, `much` 0 to 1.
pub(crate) fn uneven(human: &Human, points: &mut [V3], much: f32, seed: u64) {
    let from = [(seed % 97) as f32 * 1.7, (seed % 89) as f32 * 2.3, 5.0];
    let wave = |p: V3, k: f32| noise(add(add(mul(p, 1.9), from), [k; 3])) - 0.5;
    for (p, at) in points.iter_mut().zip(&human.points) {
        let there = smooth(6.0, 6.5, at[1]) * smooth(0.75, 0.6, at[0].abs());
        if there > 0.0 {
            // Only what differs between the sides: the rest is the face's own.
            let other = [-at[0], at[1], at[2]];
            let odd = |k: f32| (wave(*at, k) - wave(other, k)) * 0.5;
            let d = [odd(0.0), odd(40.0) * 1.3, odd(80.0) * 0.8];
            *p = add(*p, mul(d, there * much * 0.12));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_trait_is_a_slider_that_goes_both_ways() {
        let human = crate::data::human().unwrap();
        for (name, v) in sliders(7) {
            assert!(human.two_way(&name), "{name}");
            assert!(v.abs() <= 0.56, "{name} {v}");
        }
        assert_ne!(sliders(7), sliders(8));
        assert_eq!(sliders(0).len(), RELAXED.len());
    }
}
