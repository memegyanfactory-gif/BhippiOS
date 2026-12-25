//! Hairstyles, brows, lashes and beards, grown from the skin.

use bhippi_formats::glb::GlbAsset;

use crate::data::{Human, Quad};
use crate::math::*;
use crate::rig::Hold;
use crate::strand::Strand;
use crate::surface::{Spot, Surface, from_front, scatter};

/// Stripes in the hair picture (`skin::hair_picture`).
pub(crate) const STRIPES: u32 = 8;

/// The way hair is combed.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    /// From the crown down, all round.
    Down,
    /// To both sides of a line, this far from the middle (dm).
    Part(f32),
    Back,
    Forward,
    /// Straight out of the skin.
    Out,
}

#[derive(Clone, Copy, PartialEq)]
enum Tail {
    Loose,
    Pony,
    Bun,
    Braid,
}

#[derive(Clone, Copy)]
struct Look {
    name: &'static str,
    about: &'static str,
    locks: usize,
    /// Length in metres on top, at the sides and at the back.
    top: f32,
    side: f32,
    back: f32,
    way: Way,
    /// How far it stands up at the root, 0 to 1.
    lift: f32,
    /// How soon it falls, 0 to 1.
    fall: f32,
    /// Radius of its curls in metres, and turns per metre.
    curl: f32,
    turns: f32,
    /// Half a lock's width, in metres.
    wide: f32,
    /// How far its layers reach off the head, in metres.
    full: f32,
    tail: Tail,
}

const PLAIN: Look = Look {
    name: "",
    about: "",
    locks: 900,
    top: 0.06,
    side: 0.03,
    back: 0.03,
    way: Way::Down,
    lift: 0.25,
    fall: 0.25,
    curl: 0.0,
    turns: 0.0,
    wide: 0.0042,
    full: 0.012,
    tail: Tail::Loose,
};

const LOOKS: [Look; 15] = [
    Look {
        name: "buzz",
        about: "clipped to a few millimetres",
        locks: 2600,
        top: 0.007,
        side: 0.005,
        back: 0.005,
        way: Way::Out,
        lift: 1.0,
        fall: 0.0,
        wide: 0.0009,
        full: 0.002,
        ..PLAIN
    },
    Look {
        name: "crop",
        about: "short, combed forward",
        locks: 2200,
        top: 0.045,
        side: 0.018,
        back: 0.02,
        way: Way::Forward,
        lift: 0.35,
        wide: 0.0025,
        ..PLAIN
    },
    Look {
        name: "side-part",
        about: "short and neat, parted on the left",
        locks: 2000,
        top: 0.085,
        side: 0.026,
        back: 0.026,
        way: Way::Part(0.32),
        lift: 0.35,
        fall: 0.42,
        wide: 0.0028,
        full: 0.016,
        ..PLAIN
    },
    Look {
        name: "slick-back",
        about: "combed straight back",
        locks: 1100,
        top: 0.12,
        side: 0.06,
        back: 0.05,
        way: Way::Back,
        lift: 0.2,
        fall: 0.15,
        full: 0.01,
        ..PLAIN
    },
    Look {
        name: "quiff",
        about: "short sides, the front lifted up and back",
        locks: 1200,
        top: 0.085,
        side: 0.014,
        back: 0.018,
        way: Way::Back,
        lift: 0.95,
        fall: 0.12,
        full: 0.03,
        ..PLAIN
    },
    Look {
        name: "spiky",
        about: "short spikes, as in cartoons",
        locks: 420,
        top: 0.075,
        side: 0.045,
        back: 0.05,
        way: Way::Out,
        lift: 1.0,
        fall: 0.05,
        wide: 0.0085,
        full: 0.02,
        ..PLAIN
    },
    Look {
        name: "mohawk",
        about: "a tall strip down the middle, shaved sides",
        locks: 900,
        top: 0.095,
        side: 0.0,
        back: 0.08,
        way: Way::Out,
        lift: 1.0,
        fall: 0.03,
        wide: 0.0036,
        full: 0.02,
        ..PLAIN
    },
    Look {
        name: "bob",
        about: "to the chin, parted in the middle",
        locks: 1500,
        top: 0.21,
        side: 0.125,
        back: 0.12,
        way: Way::Part(0.0),
        lift: 0.14,
        fall: 0.8,
        wide: 0.0038,
        full: 0.02,
        ..PLAIN
    },
    Look {
        name: "long-straight",
        about: "past the shoulders, parted in the middle",
        locks: 1500,
        top: 0.52,
        side: 0.44,
        back: 0.42,
        way: Way::Part(0.0),
        lift: 0.1,
        fall: 0.85,
        wide: 0.004,
        full: 0.02,
        ..PLAIN
    },
    Look {
        name: "long-wavy",
        about: "past the shoulders in loose waves, parted at the side",
        locks: 1000,
        top: 0.5,
        side: 0.42,
        back: 0.4,
        way: Way::Part(0.25),
        lift: 0.16,
        fall: 0.75,
        curl: 0.008,
        turns: 7.0,
        wide: 0.0048,
        full: 0.02,
        ..PLAIN
    },
    Look {
        name: "curly",
        about: "chin-length ringlets",
        locks: 900,
        top: 0.25,
        side: 0.19,
        back: 0.19,
        way: Way::Part(0.15),
        lift: 0.35,
        fall: 0.6,
        curl: 0.0095,
        turns: 17.0,
        wide: 0.0042,
        full: 0.022,
        ..PLAIN
    },
    Look {
        name: "afro",
        about: "a round cloud of tight coils",
        locks: 1100,
        top: 0.1,
        side: 0.085,
        back: 0.085,
        way: Way::Out,
        lift: 1.0,
        fall: 0.0,
        curl: 0.0065,
        turns: 30.0,
        wide: 0.0036,
        full: 0.05,
        ..PLAIN
    },
    Look {
        name: "ponytail",
        about: "combed back into a high tail",
        locks: 1500,
        top: 0.34,
        side: 0.34,
        back: 0.34,
        way: Way::Back,
        fall: 0.6,
        wide: 0.0032,
        full: 0.006,
        tail: Tail::Pony,
        ..PLAIN
    },
    Look {
        name: "bun",
        about: "combed back into a knot",
        locks: 1500,
        top: 0.4,
        side: 0.4,
        back: 0.4,
        way: Way::Back,
        wide: 0.003,
        full: 0.006,
        tail: Tail::Bun,
        ..PLAIN
    },
    Look {
        name: "braid",
        about: "combed back into one long plait",
        locks: 1200,
        top: 0.46,
        side: 0.46,
        back: 0.46,
        way: Way::Back,
        wide: 0.0034,
        full: 0.006,
        tail: Tail::Braid,
        ..PLAIN
    },
];

/// Every hairstyle, with a word on each. `bald` is none.
pub fn styles() -> impl Iterator<Item = (&'static str, &'static str)> {
    LOOKS.iter().map(|l| (l.name, l.about)).chain([("bald", "no hair")])
}

/// Where hair grows, 0 to 1, on the head as the data has it (dm).
pub(crate) fn scalp(p: V3) -> f32 {
    const LINE: [(f32, f32); 11] = [
        (-0.4, 6.62),
        (-0.1, 6.6),
        (0.1, 6.78),
        (0.2, 7.4),
        (0.62, 7.52),
        (0.7, 7.18),
        (0.86, 7.22),
        (0.95, 7.72),
        (1.08, 7.9),
        (1.25, 7.98),
        (1.5, 8.02),
    ];
    // The ears stand off the head.
    if p[0].abs() > 0.79 && p[1] < 7.5 {
        return 0.0;
    }
    let ragged = (noise(mul(p, 14.0)) - 0.5) * 0.09;
    smooth(0.0, 0.07, p[1] - along(&LINE, p[2]) + ragged)
}

/// Where a beard grows, 0 to 1.
pub(crate) fn jaw(p: V3) -> f32 {
    let x = p[0].abs();
    // Under the chin, up the cheeks to the sideburns, round the mouth.
    let top =
        along(&[(0.0, 6.46), (0.2, 6.44), (0.3, 6.6), (0.4, 6.74), (0.55, 6.88), (0.68, 7.15)], x);
    let bottom = along(&[(0.2, 6.35), (0.7, 6.4), (1.0, 6.2), (1.6, 6.05)], p[2]);
    let lip = smooth(0.37, 0.25, x)
        * smooth(6.69, 6.73, p[1])
        * smooth(0.02, -0.03, p[1] - along(&[(0.0, 6.79), (0.12, 6.8), (0.36, 6.7)], x));
    let front = smooth(0.58, 0.8, p[2]);
    let chin = smooth(top + 0.09, top - 0.09, p[1]) * smooth(bottom, bottom + 0.08, p[1]);
    (chin.max(lip * smooth(1.3, 1.4, p[2]))) * front
}

/// A strand rooted in one spot goes where the spot goes.
fn rooted(hold: &mut Vec<[(u16, f32); 4]>, out: &GlbAsset, spot: &Spot) {
    let on = [0, 1, 2, 3].map(|k| if k < 3 { (spot.at[k], spot.share[k]) } else { (0, 0.0) });
    hold.resize(out.positions.len(), on);
}

/// The arch of a brow: x and y (dm) from the inner end, 0, to the outer, 1.
fn brow(t: f32) -> [f32; 2] {
    let y = along(&[(0.0, 7.475), (0.3, 7.52), (0.62, 7.55), (0.85, 7.515), (1.0, 7.46)], t);
    [mix(0.13, 0.57, t), y]
}

/// How near a spot of the face lies to a brow, 0 to 1.
pub(crate) fn brow_shade(p: V3) -> f32 {
    if p[2] < 1.0 {
        return 0.0;
    }
    let t = ((p[0].abs() - 0.13) / 0.44).clamp(0.0, 1.0);
    let [x, y] = brow(t);
    let off = ((p[0].abs() - x).powi(2) + (p[1] - y).powi(2)).sqrt();
    smooth(0.055, 0.015, off)
}

/// All that hair needs to know about the person.
pub(crate) struct Head<'a> {
    pub human: &'a Human,
    /// As the data has them (dm), and as made (metres).
    pub base: &'a [V3],
    pub points: &'a [V3],
    pub normals: &'a [V3],
    /// Every point the body uses.
    pub used: &'a [bool],
    /// This person's size by the data's, times ten.
    pub size: f32,
    pub seed: u64,
}

impl Head<'_> {
    pub fn quads(&self) -> &[Quad] {
        self.human.quads("body")
    }

    /// A spot of the data's head (dm), where it is on this person: carried
    /// by the nearest point of the body.
    fn carried(&self, p: V3) -> V3 {
        let near = self.used.iter().enumerate().filter(|(_, u)| **u).map(|(i, _)| i);
        let far = |i: &usize| len(sub(self.base[*i], p));
        let i = near.min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(0);
        add(self.points[i], mul(sub(p, self.base[i]), 0.1 * self.size))
    }
}

/// Grows a hairstyle. `longer` times its lengths, `detail` times its locks.
pub(crate) fn hair(head: &Head, style: &str, longer: f32, detail: f32) -> GlbAsset {
    // Clipped and spiked hair is solid; the rest is cut from ribbons.
    let solid = matches!(style, "buzz" | "spiky");
    let mut out = GlbAsset { name: "hair".into(), cut_out: !solid, ..GlbAsset::default() };
    let Some(look) = LOOKS.iter().find(|l| l.name == style) else { return out };
    let mut chance = Chance(head.seed ^ 0xA17);
    // The ears are left out: long hair bulges over them (`over_the_ear`).
    let ears = head.human.mask("ears/ear-scale-incr");
    // The shape that makes ears big also reaches over the temples, where
    // hair does grow: only what stands off the head is ear.
    let off = |i: usize| ears[i] > 0.04 && head.base[i][0].abs() > 0.765 && head.base[i][1] < 7.52;
    let bare: Vec<bool> = head.used.iter().enumerate().map(|(i, u)| *u && !off(i)).collect();
    let skin = Surface::new(head.points, head.normals, &bare, 0.02 * head.size);
    let (mut ear, mut count) = ([0.0f32; 3], 0.0f32);
    for (i, p) in head.points.iter().enumerate().filter(|(i, _)| ears[*i] > 0.5) {
        if head.used[i] {
            ear = [ear[0].max(p[0].abs()), ear[1] + p[1], ear[2] + p[2]];
            count += 1.0;
        }
    }
    let ear = [ear[0], ear[1] / count.max(1.0), ear[2] / count.max(1.0)];
    let keep = |p: V3| match look.name {
        "mohawk" => scalp(p) * smooth(0.24, 0.17, p[0].abs()),
        _ => scalp(p),
    };
    let locks = (look.locks as f32 * detail * if solid { 1.0 } else { 1.5 }) as usize;
    let mut spots = scatter(head.base, head.quads(), locks, &mut chance, |p| {
        if p[1] < 6.5 { 0.0 } else { keep(p) }
    });
    if let Way::Part(x) = look.way {
        // Close-set roots along the line, or it would be a row of notches.
        let line = |p: V3| {
            let near = smooth(0.14, 0.05, (p[0] - parting(x, p[2])).abs());
            if p[1] < 7.6 { 0.0 } else { keep(p) * near * smooth(0.0, 0.3, p[2]) }
        };
        spots.extend(scatter(head.base, head.quads(), locks / 5, &mut chance, line));
    }
    spots.retain(|s| !s.at.iter().any(|i| off(usize::from(*i))));
    // The parting and the hairline are drawn last, over the rest.
    spots.sort_by(|a, b| a.of(head.base)[1].total_cmp(&b.of(head.base)[1]));
    let tie = head.carried(match look.tail {
        Tail::Braid => [0.0, 7.6, -0.45],
        _ => [0.0, 7.95, -0.42],
    });
    let tie = skin.outside(tie, 0.016 * head.size).0;
    let eye = head.carried([0.31, 7.285, 1.38]);
    for (n, spot) in spots.iter().enumerate() {
        let layer = chance.next();
        let grow = Grow { head, look, skin: &skin, tie, eye, ear, longer, layer, n };
        let path = grow.path(spot, &mut chance);
        let curled = if look.curl > 0.0 { 0.62 } else { 1.0 };
        let wide = look.wide * curled * head.size * mix(0.75, 1.25, chance.next());
        let lock = Strand {
            out: unit(spot.of(head.normals)),
            path,
            root: wide * if !solid { 0.7 } else { 0.55 },
            wide,
            flat: if look.name == "spiky" { 0.8 } else { 0.38 },
            taper: if look.name == "spiky" { 0.05 } else { 0.55 },
            stripe: (chance.next() * STRIPES as f32) as u32 % STRIPES,
            stripes: STRIPES,
        };
        if solid {
            lock.weave(&mut out);
        } else {
            lock.ribbon(&mut out);
        }
    }
    out
}

/// Where a parting runs (dm): nearly straight.
fn parting(x: f32, z: f32) -> f32 {
    x + (noise([z * 9.0, 1.0, 1.0]) - 0.5) * 0.03
}

struct Grow<'a> {
    head: &'a Head<'a>,
    look: &'a Look,
    skin: &'a Surface<'a>,
    tie: V3,
    eye: V3,
    /// How far out the ears reach, and their middle.
    ear: V3,
    longer: f32,
    /// How far out this lock lies, 0 to 1.
    layer: f32,
    n: usize,
}

impl Grow<'_> {
    fn path(&self, spot: &Spot, chance: &mut Chance) -> Vec<V3> {
        let (look, size) = (self.look, self.head.size);
        let base = spot.of(self.head.base);
        let root = spot.of(self.head.points);
        let out = unit(spot.of(self.head.normals));
        let on_top = smooth(7.65, 8.05, base[1]);
        let at_back = smooth(0.35, 0.0, base[2]);
        let low = mix(look.side, look.back, at_back);
        // Hair grown low lies closer than hair from the top.
        let lift = look.lift * if look.way == Way::Out { 1.0 } else { mix(0.25, 1.0, on_top) };
        let long = mix(low, look.top, on_top) * self.longer * size * mix(0.8, 1.08, chance.next());
        let gap = (0.0015 + look.full * self.layer) * size;
        let root = sub(root, mul(out, 0.001 * size));
        if look.tail != Tail::Loose {
            return self.tied(root, base, long, gap, chance);
        }
        let comb = match look.way {
            Way::Out => out,
            Way::Down => unit([base[0] * 1.2, -0.25, base[2] + 0.05]),
            Way::Back => unit([base[0] * 0.25, -0.1, -1.0]),
            Way::Forward => unit([base[0] * 0.5, -0.15, 1.0]),
            Way::Part(x) => {
                // Behind the crown hair falls all round; no line there.
                let round = unit([base[0] * 1.2, mix(-2.2, -0.3, on_top), base[2] - 0.35]);
                let side = if base[0] >= parting(x, base[2]) { 1.0 } else { -1.0 };
                let back = mix(-0.35, -0.15, smooth(0.8, 1.3, base[2]));
                let down = mix(-1.0, -0.15, on_top);
                let parted = unit([side * mix(0.25, 1.0, on_top), down, back]);
                unit(lerp(round, parted, smooth(0.15, 0.55, base[2])))
            }
        };
        let jitter = 0.07;
        let comb = unit(add(comb, [jitter * chance.both(), 0.0, jitter * chance.both()]));
        let flat = unit(sub(comb, mul(out, dot(comb, out))));
        let flat = if look.way == Way::Out { unit(add(out, mul(comb, 0.2))) } else { flat };
        // A curl needs some ten points a turn to be round.
        let step = if look.curl > 0.0 { 1.0 / (look.turns * 10.0) } else { 0.018 };
        let steps = ((long / size / step) as usize).clamp(3, 56);
        let each = long / steps as f32;
        let mut way = unit(add(mul(flat, 1.0 - lift * 0.6), mul(out, lift)));
        let heavy = match look.way {
            Way::Out => 0.0,
            Way::Forward => 0.35,
            Way::Back => 0.75 * (1.0 - lift * 0.5),
            _ => 0.9,
        };
        let mut path = vec![root];
        let mut p = root;
        for i in 0..steps {
            let t = i as f32 / steps as f32;
            let fall = look.fall * smooth(0.0, 0.35, t);
            // Combed over the head at first, then down along it: hair that
            // kept its first way would stand off like a hat.
            let down = heavy * smooth(0.1, 0.55, t * (long / size / 0.16).max(1.0));
            let goal = unit(add(mul(flat, 1.0 - down), [0.0, -down, 0.0]));
            way = unit(add(lerp(way, goal, mix(0.25, 0.6, down)), [0.0, -fall, 0.0]));
            p = add(p, mul(way, each));
            let rise = gap * smooth(0.0, 0.2, t + 0.04);
            let (kept, near) = self.skin.outside(p, rise);
            // Out of a fold little by little, not in one kick.
            let push = sub(kept, p);
            let kept = add(p, mul(push, (each * 0.6 / len(push).max(1e-6)).min(1.0)));
            if let Some(n) = near {
                // It slides along the skin rather than into it.
                let into = dot(way, n);
                if into < 0.0 {
                    way = unit(sub(way, mul(n, into)));
                }
            }
            p = self.over_the_ear(self.off_the_face(kept), smooth(0.0, 0.4, t));
            path.push(p);
        }
        self.curled(path, long, chance)
    }

    /// Long hair covers the ear in one smooth bulge.
    fn over_the_ear(&self, mut p: V3, much: f32) -> V3 {
        let size = self.head.size;
        if self.look.side * self.longer < 0.1 || self.look.way == Way::Out {
            return p;
        }
        let (y, z) = (p[1] - self.ear[1], p[2] - self.ear[2]);
        // Below the ear it hangs on straight.
        let y = if y < 0.0 { y * 0.35 } else { y };
        let near = smooth(0.075, 0.025, (y * y + z * z).sqrt() / size) * much;
        let want = self.ear[0] + (0.001 + 0.006 * self.layer) * size;
        if p[0].abs() < want {
            p[0] = mix(p[0], want.copysign(p[0]), near);
        }
        p
    }

    /// Long hair hangs beside the face, not over it.
    fn off_the_face(&self, mut p: V3) -> V3 {
        let size = self.head.size;
        let deep = p[2] - (self.eye[2] - 0.035 * size);
        let brow = self.eye[1] + 0.055 * size;
        if deep > 0.0 && p[1] < brow && p[1] > self.eye[1] - 0.13 * size {
            let side = (0.052 + 0.012 * self.layer) * size;
            let want = side * smooth(brow, brow - 0.05 * size, p[1]);
            if p[0].abs() < want {
                p[0] = want.copysign(p[0]);
            }
        }
        p
    }

    fn curled(&self, mut path: Vec<V3>, long: f32, chance: &mut Chance) -> Vec<V3> {
        let look = self.look;
        if look.curl > 0.0 {
            // Neighbours curl nearly together, which makes them locks.
            let start = (self.n % 7) as f32 * 0.9 + chance.next() * 1.4;
            let turn = if self.n.is_multiple_of(2) { 1.0 } else { -1.0 };
            let size = self.head.size;
            let count = path.len() as f32;
            let plain = path.clone();
            for i in 1..path.len() {
                let t = i as f32 / count;
                let way = unit(sub(plain[i], plain[i - 1]));
                let a = unit(cross(way, [0.31, 0.2, 0.93]));
                let b = cross(way, a);
                let angle = start + turn * t * long / size * look.turns * std::f32::consts::TAU;
                let r = look.curl * size * smooth(0.0, 0.3, t) * mix(0.8, 1.2, self.layer);
                path[i] = add(path[i], add(mul(a, angle.cos() * r), mul(b, angle.sin() * r)));
                path[i] = self.skin.outside(path[i], 0.002 * size).0;
            }
        }
        path
    }

    /// Combed back over the head to the tie, then what the tail does.
    fn tied(&self, root: V3, base: V3, long: f32, gap: f32, chance: &mut Chance) -> Vec<V3> {
        let size = self.head.size;
        let reach = len(sub(self.tie, root));
        let steps = ((reach / size / 0.016) as usize).clamp(3, 12);
        let mut path = vec![root];
        let spread = 0.006 * size;
        let bunch = [spread * chance.both(), spread * chance.both(), spread * chance.both()];
        let end = add(self.tie, bunch);
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let mut p = lerp(root, end, t);
            // Up over the head, not through it.
            p = add(p, mul([0.0, 0.25, 0.0], reach * t * (1.0 - t) * smooth(6.9, 8.0, base[1])));
            for _ in 0..3 {
                p = self.skin.outside(p, gap * smooth(0.0, 0.3, t) + 0.0015 * size).0;
            }
            // Over the top of the ear, not across it.
            let beside = smooth(0.04, 0.022, (p[2] - self.ear[2]).abs() / size);
            let top = self.ear[1] + 0.04 * size;
            if p[1] < top && p[1] > self.ear[1] - 0.02 * size {
                p[1] = mix(p[1], top, beside);
            }
            path.push(p);
        }
        let rest = (long - reach * 0.5).max(0.12 * size);
        let (a, b) = (chance.next() * std::f32::consts::TAU, chance.next());
        match self.look.tail {
            Tail::Bun => {
                let middle = add(self.tie, mul([0.0, 0.35, -1.0], 0.02 * size));
                // Great circles leaning differently: a wound knot.
                let up = unit([0.9 * chance.both(), 0.9 * chance.both(), -1.0]);
                let u = unit(cross(up, [0.0, 1.0, 0.1]));
                let v = cross(up, u);
                let r = 0.034 * size * mix(0.72, 1.0, b);
                for i in 0..12 {
                    let angle = a + i as f32 * 0.42;
                    let ring = add(mul(u, angle.cos() * r), mul(v, angle.sin() * r));
                    path.push(add(middle, add(ring, mul(up, r * 0.35 * (b * 2.0 - 1.0)))));
                }
            }
            Tail::Pony => {
                let (mut p, mut way) = (end, unit([0.25 * chance.both(), 0.35, -1.0]));
                let n = 12;
                for i in 0..n {
                    let t = i as f32 / n as f32;
                    way = unit(add(way, [0.0, -0.42, 0.0]));
                    p = add(p, mul(way, rest / n as f32));
                    let r = 0.02 * size * (t * 3.0).min(1.0) * (1.0 - t * 0.55);
                    let off = [a.cos() * r * b.sqrt(), 0.0, a.sin() * r * b.sqrt()];
                    path.push(self.skin.outside(add(p, off), 0.006 * size).0);
                }
            }
            _ => {
                // Three bundles, each over and under the others in turn.
                let bundle = (self.n % 3) as f32 * std::f32::consts::TAU / 3.0;
                let n = 26;
                let mut p = self.tie;
                for i in 0..n {
                    let t = i as f32 / n as f32;
                    p = add(p, [0.0, -rest / n as f32, 0.0]);
                    p = self.skin.outside(p, 0.02 * size).0;
                    let angle = t * rest / size * 34.0 + bundle;
                    let thin = (1.0 - t * 0.5) * size * smooth(0.0, 0.08, t);
                    let r = 0.0075 * thin * b.sqrt();
                    path.push(add(
                        p,
                        [
                            angle.sin() * 0.014 * thin + a.cos() * r,
                            a.sin() * r * 0.8,
                            (angle * 2.0).sin() * 0.0065 * thin + a.sin() * r,
                        ],
                    ));
                }
            }
        }
        path
    }
}

/// Two brows. `thick` 0 to 2, 1 as most have.
pub(crate) fn brows(head: &Head, thick: f32, detail: f32) -> (GlbAsset, Hold) {
    let mut hold = Vec::new();
    let mut out = GlbAsset { name: "brows".into(), ..GlbAsset::default() };
    let mut chance = Chance(head.seed ^ 0xB20);
    let each = (170.0 * thick.max(0.2) * detail) as usize;
    for side in [-1.0, 1.0] {
        for i in 0..each {
            let t = (i as f32 + chance.next()) / each as f32;
            let [x, y] = brow(t);
            let tall = 0.034 * thick.sqrt() * along(&[(0.0, 0.8), (0.4, 1.0), (1.0, 0.35)], t);
            let up = chance.both();
            let (x, y) = (x * side, y + up * tall);
            let Some(spot) = from_front(head.base, head.quads(), x, y) else { continue };
            let n = unit(spot.of(head.normals));
            // Up at the inner end, then outwards; the top row leans down.
            let rise = along(&[(0.0, 1.6), (0.2, 0.7), (0.6, 0.1), (1.0, -0.35)], t) - up * 0.45;
            let way = unit([side, rise + 0.25 * chance.both(), -0.1]);
            let way = unit(add(sub(way, mul(n, dot(way, n))), mul(n, 0.22)));
            let long = 0.0085 * head.size * mix(0.7, 1.1, chance.next()) * mix(1.0, 0.75, t);
            let root = spot.of(head.points);
            let path = (0..5).map(|k| {
                let s = k as f32 / 4.0;
                let lie = mul(n, -0.0011 * head.size * s * s);
                add(add(root, mul(way, long * s)), lie)
            });
            Strand {
                path: path.collect(),
                out: n,
                root: 0.00016 * head.size,
                wide: 0.00024 * head.size,
                flat: 0.8,
                taper: 0.3,
                stripe: i as u32 % STRIPES,
                stripes: STRIPES,
            }
            .weave(&mut out);
            rooted(&mut hold, &out, &spot);
        }
    }
    (out, Hold::Skin(hold))
}

/// Lashes along the data's four lash strips, which follow the lids.
pub(crate) fn lashes(head: &Head, longer: f32, detail: f32) -> (GlbAsset, Hold) {
    let mut hold = Vec::new();
    let mut out = GlbAsset { name: "lashes".into(), ..GlbAsset::default() };
    let mut chance = Chance(head.seed ^ 0x1A5);
    for (side, eye) in [("l", "helper-l-eye"), ("r", "helper-r-eye")] {
        let ball = middle(head, eye);
        for (strip, across, count) in [("2", 13, 80.0), ("1", 12, 46.0)] {
            let quads = head.human.quads(&format!("helper-{side}-eyelashes-{strip}"));
            let mut ids: Vec<usize> =
                quads.iter().flatten().map(|(p, _)| usize::from(*p)).collect();
            ids.sort_unstable();
            ids.dedup();
            // Five rows from the lid out: the nearest and the farthest.
            ids.sort_by(|a, b| {
                let far = |i: &usize| len(sub(head.base[*i], ball));
                far(a).total_cmp(&far(b))
            });
            if ids.len() < across * 2 {
                continue;
            }
            let row = |ids: &[usize]| {
                let mut r = ids.to_vec();
                r.sort_by(|a, b| head.base[*a][0].total_cmp(&head.base[*b][0]));
                r
            };
            let (near, far) = (row(&ids[..across]), row(&ids[ids.len() - across..]));
            let at = |row: &[usize], t: f32| {
                let x = t * (across - 1) as f32;
                let i = (x as usize).min(across - 2);
                lerp(head.points[row[i]], head.points[row[i + 1]], x - i as f32)
            };
            let count = (count * detail) as usize;
            for i in 0..count {
                let t = (i as f32 + 0.5 + 0.3 * chance.both()) / count as f32;
                let (root, tip) = (at(&near, t), at(&far, t));
                let long = longer * mix(0.75, 1.05, chance.next());
                let tip = add(root, mul(sub(tip, root), long));
                let bend = if strip == "2" { 1.0 } else { -1.0 };
                let sag = mul([0.0, -bend, 0.0], len(sub(tip, root)) * 0.18);
                let path = (0..5).map(|k| {
                    let s = k as f32 / 4.0;
                    add(lerp(root, tip, s), mul(sag, 4.0 * s * (1.0 - s)))
                });
                Strand {
                    path: path.collect(),
                    out: [0.0, bend, 0.0],
                    root: 0.00013 * head.size,
                    wide: 0.00015 * head.size,
                    flat: 0.9,
                    taper: 0.15,
                    stripe: 0,
                    stripes: STRIPES,
                }
                .weave(&mut out);
                // Along the lid with its near row, out with its far one.
                let x = t * (across - 1) as f32;
                let k = (x as usize).min(across - 2);
                let x = (x - k as f32).clamp(0.0, 1.0);
                for ring in 0..5 {
                    let s = ring as f32 / 4.0;
                    let on = [
                        (near[k] as u16, (1.0 - x) * (1.0 - s)),
                        (near[k + 1] as u16, x * (1.0 - s)),
                        (far[k] as u16, (1.0 - x) * s),
                        (far[k + 1] as u16, x * s),
                    ];
                    hold.extend([on; 3]);
                }
            }
        }
    }
    (out, Hold::Skin(hold))
}

/// The middle of a part of the data (dm).
fn middle(head: &Head, group: &str) -> V3 {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for (p, _) in head.human.quads(group).iter().flatten() {
        let p = head.base[usize::from(*p)];
        for k in 0..3 {
            (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k]));
        }
    }
    lerp(lo, hi, 0.5)
}

/// A beard of strands: `short` or `full`.
pub(crate) fn beard(head: &Head, full: bool, detail: f32) -> (GlbAsset, Hold) {
    let mut hold = Vec::new();
    let mut out = GlbAsset { name: "beard".into(), ..GlbAsset::default() };
    let mut chance = Chance(head.seed ^ 0xBEA);
    let skin = Surface::new(head.points, head.normals, head.used, 0.012 * head.size);
    let count = (if full { 3200.0 } else { 4200.0 } * detail) as usize;
    for (i, spot) in scatter(head.base, head.quads(), count, &mut chance, jaw).iter().enumerate() {
        let base = spot.of(head.base);
        let n = unit(spot.of(head.normals));
        let chin = smooth(0.45, 0.1, base[0].abs()) * smooth(1.0, 1.35, base[2]);
        let long = if full { mix(0.022, 0.05, chin) } else { mix(0.007, 0.01, chin) };
        let long = long * head.size * mix(0.75, 1.1, chance.next());
        let moustache = base[1] > 6.6 && base[0].abs() < 0.3 && base[2] > 1.3;
        let side = if moustache { base[0].signum() * 1.3 } else { base[0] * 0.3 };
        let long = if moustache { long.min(0.016 * head.size) } else { long };
        let mut way = unit(add([side + 0.2 * chance.both(), -1.0, 0.15], mul(n, 0.55)));
        let steps = if full { 5 } else { 2 };
        let mut p = sub(spot.of(head.points), mul(n, 0.0008 * head.size));
        let mut path = vec![p];
        for _ in 0..steps {
            way = unit(add(way, [0.12 * chance.both(), -0.18, 0.12 * chance.both()]));
            p = skin.outside(add(p, mul(way, long / steps as f32)), 0.0012 * head.size).0;
            path.push(p);
        }
        let wide = if full { 0.0012 } else { 0.00042 } * head.size;
        Strand {
            path,
            out: n,
            root: wide * 0.6,
            wide,
            flat: 0.5,
            taper: 0.3,
            stripe: i as u32 % STRIPES,
            stripes: STRIPES,
        }
        .weave(&mut out);
        rooted(&mut hold, &out, spot);
    }
    (out, Hold::Skin(hold))
}
