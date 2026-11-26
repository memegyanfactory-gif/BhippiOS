//! What a pet decides to do next when nothing is happening, by
//! personality: how long it idles, how often it wanders, runs, sits,
//! sleeps, shows off or follows the cursor.

use crate::manifest::Personality;

/// A personality's numbers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Traits {
    /// Seconds of idling between decisions (min, max).
    pub idle: (f32, f32),
    /// Walk speed multiplier.
    pub speed: f32,
    /// Weights of the choices after idling.
    pub wander: f32,
    pub run: f32,
    pub sit: f32,
    pub nap: f32,
    pub show_off: f32,
    pub follow: f32,
    /// Jumping or flying to another panel.
    pub explore: f32,
    /// Seconds of sitting or napping (min, max).
    pub rest: (f32, f32),
}

impl Traits {
    pub const fn of(p: Personality) -> Self {
        match p {
            Personality::Calm => Self {
                idle: (3.5, 8.),
                speed: 0.85,
                wander: 3.,
                run: 0.2,
                sit: 3.,
                nap: 1.,
                show_off: 0.6,
                follow: 0.3,
                explore: 0.8,
                rest: (6., 16.),
            },
            Personality::Playful => Self {
                idle: (1.5, 4.5),
                speed: 1.05,
                wander: 3.,
                run: 1.5,
                sit: 0.8,
                nap: 0.3,
                show_off: 1.4,
                follow: 1.5,
                explore: 1.6,
                rest: (4., 9.),
            },
            Personality::Proud => Self {
                idle: (2.5, 6.),
                speed: 0.9,
                wander: 2.5,
                run: 0.4,
                sit: 1.2,
                nap: 0.3,
                show_off: 2.5,
                follow: 0.3,
                explore: 1.2,
                rest: (5., 10.),
            },
            Personality::Lazy => Self {
                idle: (5., 12.),
                speed: 0.7,
                wander: 1.2,
                run: 0.1,
                sit: 3.,
                nap: 3.5,
                show_off: 0.4,
                follow: 0.2,
                explore: 0.3,
                rest: (10., 30.),
            },
            Personality::Hyper => Self {
                idle: (0.6, 2.),
                speed: 1.35,
                wander: 2.,
                run: 3.,
                sit: 0.3,
                nap: 0.05,
                show_off: 1.8,
                follow: 1.8,
                explore: 2.5,
                rest: (2., 5.),
            },
        }
    }
}

/// A small, seedable random source (xorshift).
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    /// 0..1
    pub fn f(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn range(&mut self, (lo, hi): (f32, f32)) -> f32 {
        lo + (hi - lo) * self.f()
    }
    pub fn chance(&mut self, p: f32) -> bool {
        self.f() < p
    }
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        if items.is_empty() {
            return None;
        }
        Some(&items[(self.next_u64() % items.len() as u64) as usize])
    }
}

/// What to do after idling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Choice {
    Idle,
    Wander,
    Run,
    Sit,
    Nap,
    ShowOff,
    Follow,
    Explore,
}

/// What the pet knows when choosing.
#[derive(Debug, Clone, Copy, Default)]
pub struct Context {
    /// It has a signature move to show.
    pub has_signature: bool,
    /// The cursor is inside its bounds.
    pub cursor_near: bool,
    /// Another surface it could jump or fly to.
    pub can_explore: bool,
    /// Minutes since the user last did anything; sleepier as it grows.
    pub user_idle_min: f32,
}

/// The next activity after idling, weighted by personality and situation.
pub fn decide(traits: &Traits, ctx: &Context, rng: &mut Rng) -> Choice {
    let sleepy = 1. + ctx.user_idle_min.min(5.) * 0.6;
    let options = [
        (Choice::Idle, 1.),
        (Choice::Wander, traits.wander),
        (Choice::Run, traits.run),
        (Choice::Sit, traits.sit * sleepy.sqrt()),
        (Choice::Nap, traits.nap * sleepy),
        (Choice::ShowOff, if ctx.has_signature { traits.show_off } else { 0. }),
        (Choice::Follow, if ctx.cursor_near { traits.follow } else { 0. }),
        (Choice::Explore, if ctx.can_explore { traits.explore } else { 0. }),
    ];
    let total: f32 = options.iter().map(|(_, w)| w).sum();
    let mut roll = rng.f() * total;
    for (choice, w) in options {
        if roll < w {
            return choice;
        }
        roll -= w;
    }
    Choice::Idle
}

#[cfg(test)]
mod tests {
    use super::*;

    fn histogram(p: Personality, ctx: Context) -> std::collections::HashMap<Choice, u32> {
        let mut rng = Rng::new(7);
        let mut counts = std::collections::HashMap::new();
        for _ in 0..20_000 {
            *counts.entry(decide(&Traits::of(p), &ctx, &mut rng)).or_insert(0) += 1;
        }
        counts
    }

    #[test]
    fn personalities_differ() {
        let ctx = Context {
            has_signature: true,
            cursor_near: true,
            can_explore: true,
            ..Default::default()
        };
        let lazy = histogram(Personality::Lazy, ctx);
        let hyper = histogram(Personality::Hyper, ctx);
        let proud = histogram(Personality::Proud, ctx);
        assert!(lazy[&Choice::Nap] > 5 * hyper.get(&Choice::Nap).copied().unwrap_or(1));
        assert!(hyper[&Choice::Run] > 10 * lazy[&Choice::Run]);
        assert!(proud[&Choice::ShowOff] > lazy[&Choice::ShowOff] * 3);
        assert!(Traits::of(Personality::Hyper).idle.1 < Traits::of(Personality::Lazy).idle.0);
    }

    #[test]
    fn only_possible_choices() {
        let none = histogram(Personality::Playful, Context::default());
        assert!(!none.contains_key(&Choice::ShowOff));
        assert!(!none.contains_key(&Choice::Follow));
        assert!(!none.contains_key(&Choice::Explore));
    }

    #[test]
    fn gets_sleepier_when_the_user_is_away() {
        let awake = histogram(Personality::Calm, Context::default());
        let away =
            histogram(Personality::Calm, Context { user_idle_min: 4., ..Default::default() });
        assert!(away[&Choice::Nap] > awake[&Choice::Nap] * 2);
    }

    #[test]
    fn rng_is_deterministic_and_in_range() {
        let (mut a, mut b) = (Rng::new(3), Rng::new(3));
        for _ in 0..1000 {
            let x = a.f();
            assert_eq!(x, b.f());
            assert!((0. ..1.).contains(&x));
        }
        assert_eq!(a.pick::<u8>(&[]), None);
    }
}
