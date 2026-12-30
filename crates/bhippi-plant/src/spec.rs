//! What a settings file says: `docs/plants/GUIDE.md` explains each word.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::math::{mix, smooth};

pub type P2 = [f64; 2];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Spec {
    pub format: String,
    pub version: u32,
    pub name: String,
    pub kind: String,
    pub category: String,
    pub order: i64,
    pub about: String,
    /// How it grows: `spread` `tiers` `palm` `tuft` `canes` `cactus` `fill`
    /// `climb` `log`.
    pub habit: String,
    pub seed: u64,
    /// 0 a sapling, 1 as old as it gets.
    pub age: f64,
    pub height: f64,
    pub crown: Crown,
    pub trunk: Trunk,
    /// Main limbs, then what grows on them, then the shoots.
    pub branches: Vec<Order>,
    pub bark: String,
    pub leaf: Leaves,
    /// Flowers, set out like leaves: `kind` names petals in `leaves/`.
    pub flower: Option<Leaves>,
    /// Flower heads built of petals.
    pub head: Option<Head>,
    pub fruit: Option<Extra>,
    pub season: String,
    pub wind: f64,
    /// Share of the leaves that is there.
    pub full: f64,
    pub tuft: Option<Tuft>,
    pub log: Option<Log>,
    pub cactus: Option<Cactus>,
    /// Share of its limbs that is broken off (dead trees).
    pub broken: f64,
    /// Palms and ferns.
    pub frond: Option<Frond>,
    /// Hedges, clipped balls and cones.
    pub fill: Option<Fill>,
    /// Another bark at its foot (old birch): which, and up to how many metres.
    pub foot: Option<(String, f64)>,
    /// Another bark higher up (Scots pine): which, and from which share of
    /// the height.
    pub upper: Option<(String, f64)>,
}

impl Default for Spec {
    fn default() -> Self {
        Self {
            format: "bhippi-plant".into(),
            version: 1,
            name: String::new(),
            kind: String::new(),
            category: "broadleaf".into(),
            order: 49_000,
            about: String::new(),
            habit: "spread".into(),
            seed: 1,
            age: 0.8,
            height: 12.0,
            crown: Crown::default(),
            trunk: Trunk::default(),
            branches: vec![Order::default(); 3],
            bark: "oak".into(),
            leaf: Leaves::default(),
            flower: None,
            head: None,
            fruit: None,
            season: "summer".into(),
            wind: 1.0,
            full: 1.0,
            tuft: None,
            log: None,
            cactus: None,
            broken: 0.0,
            frond: None,
            fill: None,
            foot: None,
            upper: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Crown {
    /// `dome` `ball` `egg` `cone` `column` `vase` `umbrella` `weep` `flat`.
    pub shape: String,
    /// Metres across.
    pub width: f64,
    /// Where it begins, as a share of the height.
    pub from: f64,
    /// 0 airy, 1 closed.
    pub full: f64,
    /// 0 an even outline, 1 billows with gaps between them.
    pub lumps: f64,
    /// How many billows.
    pub billows: usize,
    /// How much of it, from the outside, bears leaves.
    pub shell: f64,
    /// Pushed to one side, by the wind or the light: metres.
    pub shift: P2,
}

impl Default for Crown {
    fn default() -> Self {
        Self {
            shape: "dome".into(),
            width: 9.0,
            from: 0.25,
            full: 0.8,
            lumps: 0.5,
            billows: 14,
            shell: 0.5,
            shift: [0.0; 2],
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Trunk {
    /// Its radius a metre above the ground, in metres.
    pub r: f64,
    /// 0 a post, 1 comes to a point where it ends.
    pub taper: f64,
    /// Degrees.
    pub lean: f64,
    /// How far it wanders from a straight line, in degrees.
    pub bend: f64,
    /// How much wider its foot is.
    pub flare: f64,
    pub roots: usize,
    /// Where it ends and parts into limbs, as a share of the height; 1: it
    /// runs through to the top.
    pub fork: f64,
    /// More than one from the same root, and how far they lean apart.
    pub stems: usize,
    pub apart: f64,
    /// Swollen (baobab, bottle tree): how much wider half way up.
    pub belly: f64,
    /// Fluted and twisted (olive, hornbeam).
    pub flutes: f64,
    pub twist: f64,
}

impl Default for Trunk {
    fn default() -> Self {
        Self {
            r: 0.25,
            taper: 0.6,
            lean: 1.0,
            bend: 6.0,
            flare: 0.5,
            roots: 5,
            fork: 0.45,
            stems: 1,
            apart: 25.0,
            belly: 0.0,
            flutes: 0.0,
            twist: 0.0,
        }
    }
}

/// One order of branches.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Order {
    pub n: usize,
    /// Away from what it grows on, in degrees: of the upper ones and of the
    /// lower ones.
    pub angle: P2,
    /// Main limbs: how far they reach towards the crown's edge; others: as a
    /// share of what they grow on.
    pub length: f64,
    /// 1: grows towards the sky; below 0 it droops.
    pub up: f64,
    /// 0 smooth, 1 crooked.
    pub gnarl: f64,
    /// Distance from one fork to the next, in metres.
    pub step: f64,
    /// Main limbs: how much thicker they are near the trunk than what they
    /// bear needs (baobab).
    pub thick: f64,
}

impl Default for Order {
    fn default() -> Self {
        Self { n: 9, angle: [35.0, 75.0], length: 0.7, up: 0.2, gnarl: 0.3, step: 0.0, thick: 1.0 }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Leaves {
    /// A file in `leaves/`; empty: none.
    pub kind: String,
    /// Its length in metres.
    pub size: f64,
    pub n: usize,
    /// How many on a shoot.
    pub per: usize,
    /// How long a shoot is, in metres.
    pub shoot: f64,
    /// Side twigs on it, each with leaves of its own, and how far they stand
    /// away from it in degrees.
    pub twigs: usize,
    pub fork: f64,
    /// How they sit on it: `alternate`, `opposite` (pairs, each across the
    /// last), `flat` (left and right), `rosette` (at the end), `brush` (long
    /// needles), `tufts` (whorls on short knobs), `bloom` (the petals of one
    /// flower).
    pub way: String,
    /// Away from the shoot, in degrees.
    pub angle: f64,
    /// 0 held up, 1 hanging.
    pub droop: f64,
    /// 0 any way, 1 all face the sky.
    pub sky: f64,
    /// Long shoots that hang from the crown (willow, birch): metres.
    pub hang: f64,
    /// How many of those.
    pub hangs: usize,
    /// Share of the shoots whose leaves are cut out of quads: those one may
    /// stand beside. The others are pictures of such shoots, with holes.
    pub fine: f64,
    /// Flowers: 1 upright, 0 as their shoot, -1 hanging.
    pub stand: f64,
    /// The way `bloom`: how closed the inner petals are, 0 shut to 1 as open
    /// as the outer ones.
    pub inner: f64,
    /// How many are gone in spring, summer, autumn, late autumn and winter,
    /// if not as usual for their kind.
    pub gone: Option<[f64; 5]>,
    /// Each is one flat picture with holes: small florets of which there are
    /// many.
    pub card: bool,
    /// The ways `panicle` (a cone of florets along the shoot) and `ball`
    /// (round its end): how far from the middle they sit, in metres.
    pub wide: f64,
}

impl Default for Leaves {
    fn default() -> Self {
        Self {
            kind: "oak".into(),
            size: 0.1,
            n: 9000,
            per: 6,
            shoot: 0.2,
            twigs: 0,
            fork: 48.0,
            way: "alternate".into(),
            angle: 55.0,
            droop: 0.25,
            sky: 0.7,
            hang: 0.0,
            hangs: 0,
            fine: 0.04,
            stand: 0.0,
            inner: 0.2,
            gone: None,
            card: false,
            wide: 0.03,
        }
    }
}

/// A shape that leaves close.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Fill {
    /// Boxes that run into one another: from x, y, z to x, y, z in metres.
    pub boxes: Vec<[f64; 6]>,
    /// Or something round that stands on the ground: half its width, half its
    /// height, half its length.
    pub ball: Option<[f64; 3]>,
    /// It comes to a point.
    pub cone: bool,
    /// How deep the leaves go, in metres.
    pub deep: f64,
    /// How uneven the shears left it, in metres.
    pub rough: f64,
    /// From one stem to the next, in metres.
    pub gap: f64,
}

impl Default for Fill {
    fn default() -> Self {
        Self { boxes: Vec::new(), ball: None, cone: false, deep: 0.22, rough: 0.05, gap: 0.33 }
    }
}

/// The long leaves of palms and ferns.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Frond {
    pub n: usize,
    /// Metres.
    pub long: f64,
    /// How far they lean from upright, in degrees: the youngest, the oldest.
    pub up: P2,
    /// How far each bends down along its length, in degrees.
    pub bow: f64,
    /// Share of its stalk that bears nothing.
    pub bare: f64,
    /// Pairs of leaflets, or half the rays of a fan.
    pub pairs: usize,
    /// Leaflets away from the stalk, in degrees, at its foot and at its tip;
    /// of a fan, how far it opens to each side.
    pub angle: P2,
    /// Both rows raised like a V (1), level (0), hanging (below 0).
    pub lift: f64,
    /// Leaflets stand in several planes (date palm).
    pub many: bool,
    pub fan: bool,
    /// Radius of the stalk at its foot, in metres.
    pub r: f64,
    /// Dead ones that hang below the others.
    pub dead: usize,
    /// Stubs of older ones on the stem, and on which share of it.
    pub stubs: usize,
    pub stub_share: f64,
    /// How wide, how long and how thick one is, in metres.
    pub stub: [f64; 3],
    /// Not leaflets but one sheet along the stalk (banana): how wide, in
    /// metres, and how many tears it has.
    pub sheet: f64,
    pub tears: usize,
}

impl Default for Frond {
    fn default() -> Self {
        Self {
            n: 24,
            long: 4.0,
            up: [12.0, 105.0],
            bow: 60.0,
            bare: 0.18,
            pairs: 60,
            angle: [62.0, 28.0],
            lift: 0.1,
            many: false,
            fan: false,
            r: 0.035,
            dead: 0,
            stubs: 0,
            stub_share: 0.4,
            stub: [0.10, 0.14, 0.03],
            sheet: 0.0,
            tears: 0,
        }
    }
}

/// Flowers or fruit on the shoots.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Extra {
    pub kind: String,
    pub n: usize,
    pub size: f64,
    pub color: String,
    pub second: String,
    /// How much longer than wide.
    pub long: f64,
    pub rough: f64,
    /// So many together.
    pub bunch: usize,
}

impl Default for Extra {
    fn default() -> Self {
        Self {
            kind: "ball".into(),
            n: 40,
            size: 0.07,
            color: "#a03024".into(),
            second: String::new(),
            long: 1.0,
            rough: 0.4,
            bunch: 1,
        }
    }
}

/// Grasses, reeds and flowers: long leaves from the ground and stems.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tuft {
    /// Long leaves from the ground: how many, how long and how wide.
    pub blades: usize,
    pub blade: P2,
    /// Quads across and along one.
    pub quads: [usize; 2],
    /// Where one is widest, as a share of its length; how pointed: 0 blunt to
    /// 1 a needle; how far its halves are folded up.
    pub widest: f64,
    pub point: f64,
    pub fold: f64,
    /// How thick one is against its width, for blades full of water (agave).
    pub thick: f64,
    /// Share of them that is dry.
    pub dry: f64,
    /// Half the width of its foot, or the length and the width of a bed.
    pub spread: f64,
    pub bed: P2,
    /// How far the outer ones lean, in degrees, and how far they bow over.
    pub lean: f64,
    pub bow: f64,
    /// How far the stems lean against that.
    pub upright: f64,
    /// Stems: how many, how high, how thick (radius), how unlike one another,
    /// how far their ends hang over, in degrees.
    pub stems: usize,
    pub stem: P2,
    pub differs: f64,
    pub sag: f64,
    /// Leaves on each stem, between which shares of it, and how large the
    /// upper ones are against the lower ones.
    pub on: usize,
    pub on_from: P2,
    pub on_top: f64,
}

impl Default for Tuft {
    fn default() -> Self {
        Self {
            blades: 0,
            blade: [0.4, 0.008],
            quads: [1, 5],
            widest: 0.3,
            point: 0.9,
            fold: 0.35,
            thick: 0.0,
            dry: 0.05,
            spread: 0.08,
            bed: [0.0; 2],
            lean: 28.0,
            bow: 0.9,
            upright: 0.5,
            stems: 0,
            stem: [0.5, 0.002],
            differs: 0.2,
            sag: 10.0,
            on: 0,
            on_from: [0.1, 0.8],
            on_top: 0.5,
        }
    }
}

impl Tuft {
    /// How wide a leaf is at a share of its length.
    pub fn form(&self, t: f64) -> f64 {
        let low = 0.45 + 0.55 * smooth(0.0, self.widest.max(0.02), t);
        let u = ((t - self.widest) / (1.0 - self.widest).max(0.05)).clamp(0.0, 1.0);
        low * mix((1.0 - u.powi(4)).max(0.0).sqrt(), 1.0 - u.powf(1.3), self.point).max(0.05)
    }
}

/// A stump, or a trunk that lies on the ground.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Log {
    /// How long the trunk is that lies there, in metres; 0: a stump.
    pub long: f64,
    /// Its thin end against its thick one.
    pub thin: f64,
    /// Which ends broke and are not sawn: the thick one, the thin one.
    pub torn: [bool; 2],
    /// What is left of limbs.
    pub stubs: usize,
    /// Share of the bark that has come off.
    pub bare: f64,
    /// Cut wood, its heart, how grey it has become, cracks from its middle.
    pub wood: String,
    pub heart: String,
    pub weather: f64,
    pub cracks: usize,
}

impl Default for Log {
    fn default() -> Self {
        Self {
            long: 0.0,
            thin: 0.85,
            torn: [false; 2],
            stubs: 0,
            bare: 0.0,
            wood: "#c9a878".into(),
            heart: "#a47a4c".into(),
            weather: 0.5,
            cracks: 7,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Cactus {
    /// Ribs round its trunk, and how deep the furrows are against its radius.
    pub ribs: usize,
    pub deep: f64,
    pub arms: usize,
    /// Places for flowers on each tip.
    pub crown: usize,
    /// Flat pads instead of columns: how many, and how long, wide and thick.
    pub pads: usize,
    pub pad: [f64; 3],
    /// Spines in one tuft, how long and how wide they are, and from one tuft
    /// to the next along a rib, in metres.
    pub spines: usize,
    pub spine: P2,
    pub gap: f64,
    pub color: String,
    pub second: String,
    pub felt: String,
    pub spine_color: String,
}

impl Default for Cactus {
    fn default() -> Self {
        Self {
            ribs: 16,
            deep: 0.18,
            arms: 0,
            crown: 0,
            pads: 0,
            pad: [0.26, 0.18, 0.024],
            spines: 5,
            spine: [0.035, 0.0013],
            gap: 0.0333,
            color: "#7d955f".into(),
            second: "#33502f".into(),
            felt: "#a5967a".into(),
            spine_color: "#cfc2a0".into(),
        }
    }
}

/// One round of petals of a flower head.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Petals {
    pub n: usize,
    /// How long and how wide, in metres.
    pub size: P2,
    /// Where it is widest, as a share of its length; how wide its foot is
    /// against that; its tip: 0 pointed, 1 round, 2 cut off.
    pub widest: f64,
    pub narrow: f64,
    pub blunt: f64,
    /// Away from the stalk in degrees at its foot (0 upright, 90 flat), and
    /// how far it bends outwards from there to its tip.
    pub open: f64,
    pub bend: f64,
    /// 0 flat, 1 hollow like a spoon.
    pub cup: f64,
    /// Waves in its rim.
    pub wave: f64,
    /// How unlike one another they are, in degrees.
    pub wild: f64,
    /// Where it sits: from the middle, and above the foot of the head.
    pub at: P2,
    /// Set in a spiral, not side by side.
    pub spiral: bool,
    pub color: String,
    /// At its foot, which ends between these shares of its length; at its rim.
    pub foot: String,
    pub stain: P2,
    pub rim: String,
    /// Quads across half of it and along it.
    pub quads: [usize; 2],
}

impl Default for Petals {
    fn default() -> Self {
        Self {
            n: 5,
            size: [0.04, 0.03],
            widest: 0.6,
            narrow: 0.3,
            blunt: 1.0,
            open: 40.0,
            bend: 30.0,
            cup: 0.4,
            wave: 0.1,
            wild: 5.0,
            at: [0.003, 0.0],
            spiral: false,
            color: "#c02838".into(),
            foot: String::new(),
            stain: [0.05, 0.25],
            rim: String::new(),
            quads: [1, 4],
        }
    }
}

/// What stands on the middle of a flower: stamens, the florets of a sunflower.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Seeds {
    pub n: usize,
    /// From which distance to which from the middle.
    pub r: P2,
    /// Above the foot of the head, and how much higher the middle is.
    pub up: f64,
    pub high: f64,
    /// How wide and how long one is, and how wide its end is against that.
    pub size: P2,
    pub tip: f64,
    /// How far the outer ones lean out, in degrees.
    pub lean: f64,
    pub color: String,
    pub second: String,
}

impl Default for Seeds {
    fn default() -> Self {
        Self {
            n: 60,
            r: [0.0, 0.01],
            up: 0.0,
            high: 0.0,
            size: [0.002, 0.006],
            tip: 0.7,
            lean: 30.0,
            color: "#d8b13a".into(),
            second: String::new(),
        }
    }
}

/// A flower head: rounds of petals, a turned body, what stands on it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Head {
    /// On a bush: how many. A tuft has one on each stem.
    pub n: usize,
    /// On a bush: 1 upright, 0 as their shoot, -1 hanging.
    pub stand: f64,
    /// Against the sizes below, and how unlike one another they are.
    pub scale: f64,
    pub differs: f64,
    /// How far it nods, in degrees.
    pub nod: f64,
    /// A short stalk of its own, and its radius.
    pub stalk: f64,
    pub stalk_r: f64,
    pub petals: Vec<Petals>,
    /// Up to four colours for the first two rounds, one for each head.
    pub mixed: Vec<String>,
    /// Radius and height from below, in metres.
    pub body: Vec<P2>,
    pub sides: usize,
    pub body_color: String,
    pub body_top: String,
    /// Between which shares of its outline one colour goes over into the
    /// other.
    pub body_edge: P2,
    pub seeds: Option<Seeds>,
    pub rough: f64,
    pub through: [f64; 3],
    /// How many are gone in spring, summer, autumn, late autumn and winter.
    pub gone: [f64; 5],
}

impl Default for Head {
    fn default() -> Self {
        Self {
            n: 20,
            stand: 0.6,
            scale: 1.0,
            differs: 0.15,
            nod: 12.0,
            stalk: 0.0,
            stalk_r: 0.0015,
            petals: Vec::new(),
            mixed: Vec::new(),
            body: Vec::new(),
            sides: 10,
            body_color: "#4a6a2c".into(),
            body_top: String::new(),
            body_edge: [0.62, 1.0],
            seeds: None,
            rough: 0.6,
            through: [0.3, 0.2, 0.1],
            gone: [0.0, 0.0, 0.6, 1.0, 1.0],
        }
    }
}

/// One leaf: `leaves/<name>.leaf.json`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LeafSpec {
    pub format: String,
    pub name: String,
    /// Quads of its right half; the left one is the same. x across, y from
    /// the foot (0) to the tip (1).
    pub half: Vec<[P2; 4]>,
    /// Quads over the middle, not doubled.
    pub whole: Vec<[P2; 4]>,
    /// How long its stalk is and how thick, as shares of its length.
    pub stalk: P2,
    /// Leaflets: place on the stalk, turn in degrees, size. None: one blade.
    pub parts: Vec<[f64; 4]>,
    /// How far its halves are folded up, in degrees.
    pub fold: f64,
    /// How far it bends down towards its tip, in degrees.
    pub curl: f64,
    /// `feather` (side veins from a midrib), `hand` (from one point), `line`.
    pub veins: String,
    pub vein_n: f64,
    pub vein_angle: f64,
    /// Two colours for each season, from one leaf to the other.
    pub spring: [String; 2],
    pub summer: [String; 2],
    pub autumn: [String; 2],
    pub late: [String; 2],
    pub vein: String,
    /// The light that comes through, beside what falls back from it.
    pub through: [f64; 3],
    /// How much paler its underside is.
    pub under: f64,
    pub rough: f64,
    /// Stays in winter.
    pub evergreen: bool,
    /// The petals of a flower: there in spring only, and its colour at the
    /// foot.
    pub petal: bool,
    pub foot: String,
}

impl Default for LeafSpec {
    fn default() -> Self {
        let two = |a: &str, b: &str| [a.to_string(), b.to_string()];
        Self {
            format: "bhippi-leaf".into(),
            name: String::new(),
            half: Vec::new(),
            whole: Vec::new(),
            stalk: [0.0, 0.012],
            parts: Vec::new(),
            fold: 16.0,
            curl: 28.0,
            veins: "feather".into(),
            vein_n: 7.0,
            vein_angle: 42.0,
            spring: two("#8fae4a", "#7ea23c"),
            summer: two("#4f7330", "#3c5f26"),
            autumn: two("#c79a35", "#a8742c"),
            late: two("#8a5a2e", "#6b4526"),
            vein: "#9db56a".into(),
            through: [0.42, 0.55, 0.12],
            under: 0.25,
            rough: 0.5,
            evergreen: false,
            petal: false,
            foot: String::new(),
        }
    }
}

/// Bark, as it is a metre above the ground. Up the tree and along its boughs
/// it gets finer by itself.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BarkSpec {
    pub format: String,
    pub name: String,
    /// How it grows: `furrowed` (oak, linden, willow), `plated` (pine),
    /// `scaly` (spruce, apple), `smooth` (beech), `banded` (birch, cherry),
    /// `flaking` (plane, gum), `ringed` (palms) or `stringy` (cedar, cypress).
    pub kind: String,
    /// From one furrow, plate, scale, patch or ring to the next: across and
    /// along the stem, in metres.
    pub gap: P2,
    /// How deep it is cut, in metres.
    pub deep: f64,
    /// Share of a gap that lies in the furrow.
    pub furrow: f64,
    /// How many furrows are closed, so that ridges join: 0 to 1.
    pub join: f64,
    /// 0 ridges with flat backs, 1 round ones.
    pub round: f64,
    /// How far ridges wander to the side, in metres.
    pub wander: f64,
    /// How ragged edges are, 1 as usual.
    pub rag: f64,
    /// How much ridges run aslant and meet in points: 0 straight, 1 as usual.
    pub slant: f64,
    /// Cracks across the ridges: how many are open, 0 to 1, and how far from
    /// one to the next, in metres.
    pub cross: f64,
    pub block: f64,
    /// How far pieces stand out, each at its own angle.
    pub tilt: f64,
    /// How many layers show in the side of a plate, and how large the flakes
    /// on it are, in metres.
    pub layers: usize,
    pub flake: f64,
    /// Share of pieces that came off, so that the fresh colour shows.
    pub bare: f64,
    /// Fine cracks, crumbs, fibres, wrinkles round the stem, soft lumps: 0
    /// none, 1 as usual.
    pub fine: f64,
    pub grain: f64,
    pub fibre: f64,
    pub wrinkle: f64,
    pub lumps: f64,
    /// How much longer than wide crumbs are.
    pub tall: f64,
    /// Knot holes that fibres flow round, 0 to 1.
    pub knots: f64,
    /// Weathered backs, their second tone, the bottom of furrows, and where
    /// it broke or came off not long ago.
    pub color: String,
    pub second: String,
    pub inner: String,
    pub fresh: String,
    /// How much pieces differ in tone, how much grains are worn light, how
    /// dark it is where little sky comes in.
    pub motley: f64,
    pub wear: f64,
    pub shade: f64,
    /// `flaking`: the colours of patches, youngest first. `banded`: of the
    /// rough places.
    pub patches: Vec<String>,
    /// `banded`: share of rough black places, how wide and how high.
    pub black: [f64; 3],
    /// Pores, short lines across: how many on a metre of height, how long and
    /// how high in metres, how clear.
    pub marks: [f64; 4],
    pub marks_color: String,
    /// What grows on it, each 0 to 1. Algae and moss keep to the damp side
    /// and to the foot.
    pub lichen: f64,
    pub lichen_color: String,
    pub algae: f64,
    pub algae_color: String,
    pub moss: f64,
    pub moss_color: String,
    pub rough: f64,
    /// The bark of its boughs, when it is another one; none: its own, finer.
    pub young: String,
    /// The colour of thin shoots.
    pub twig: String,
}

impl Default for BarkSpec {
    fn default() -> Self {
        Self {
            format: "bhippi-bark".into(),
            name: String::new(),
            kind: "furrowed".into(),
            gap: [0.04, 0.22],
            deep: 0.014,
            furrow: 0.45,
            join: 0.3,
            round: 0.5,
            wander: 0.02,
            rag: 1.0,
            slant: 1.0,
            cross: 0.4,
            block: 0.07,
            tilt: 0.6,
            layers: 4,
            flake: 0.035,
            bare: 0.15,
            fine: 0.6,
            grain: 0.5,
            fibre: 0.0,
            wrinkle: 0.0,
            lumps: 1.0,
            tall: 1.7,
            knots: 0.0,
            color: "#8a8076".into(),
            second: "#6e6257".into(),
            inner: "#2e2219".into(),
            fresh: "#8a6248".into(),
            motley: 0.5,
            wear: 1.0,
            shade: 1.0,
            patches: Vec::new(),
            black: [0.0; 3],
            marks: [0.0; 4],
            marks_color: "#2a2622".into(),
            lichen: 0.0,
            lichen_color: "#a3aa98".into(),
            algae: 0.0,
            algae_color: "#6f7a44".into(),
            moss: 0.0,
            moss_color: "#4e5c22".into(),
            rough: 0.9,
            young: String::new(),
            twig: "#6a5d4e".into(),
        }
    }
}

impl BarkSpec {
    /// On a young stem it is finer and hardly cracked, on an old one coarser.
    pub fn aged(&self, age: f64) -> BarkSpec {
        let k = size_at(age);
        if (k - 1.0).abs() < 1e-9 {
            return self.clone();
        }
        BarkSpec {
            gap: self.gap.map(|g| g * k.powf(0.7).max(0.35)),
            deep: self.deep * k.powf(1.3),
            block: self.block * k.powf(0.7),
            flake: self.flake * k.powf(0.7),
            moss: self.moss * k.powi(2).min(1.3),
            lichen: self.lichen * k.min(1.3),
            ..self.clone()
        }
    }

    /// The same bark on wood that is still young: finer and not as deep.
    pub fn finer(&self) -> BarkSpec {
        BarkSpec {
            gap: self.gap.map(|g| g * 0.48),
            deep: self.deep * 0.32,
            wander: self.wander * 0.42,
            block: self.block * 0.45,
            flake: self.flake * 0.5,
            grain: self.grain * 0.6,
            furrow: self.furrow * 0.8,
            join: mix_up(self.join),
            moss: self.moss * 0.4,
            ..self.clone()
        }
    }
}

/// How large a plant is at an age, against its settings, which describe it
/// grown up (age 0.8).
fn size_at(age: f64) -> f64 {
    let a = age.clamp(0.02, 1.0) / 0.8;
    if a <= 1.0 { 0.10 + 0.90 * a.powf(0.85) } else { 1.0 + 0.45 * (a - 1.0) }
}

/// The plant at its age: a young one is slimmer, an old one thicker.
pub fn aged(s: &Spec) -> Spec {
    let k = size_at(s.age);
    if (k - 1.0).abs() < 1e-9 || s.habit == "fill" || s.habit == "climb" {
        return s.clone();
    }
    let mut o = s.clone();
    o.height *= k;
    o.crown.width *= k.powf(1.1);
    o.trunk.r *= k.powf(1.35);
    o.trunk.flare *= k.min(1.0);
    o.trunk.flutes *= k.powi(2);
    let area = k.powf(2.0);
    o.leaf.n = (s.leaf.n as f64 * area) as usize;
    o.leaf.hang *= k;
    o.leaf.hangs = (s.leaf.hangs as f64 * area.min(1.2)) as usize;
    if let Some(f) = &mut o.flower {
        f.n = (f.n as f64 * area) as usize;
    }
    if let Some(f) = &mut o.fruit {
        f.n = if k < 0.4 { 0 } else { (f.n as f64 * area) as usize };
    }
    for b in &mut o.branches {
        b.step *= k;
        b.n = ((b.n as f64 * k.powf(0.35)).round() as usize).max(b.n.min(2));
    }
    if k < 0.75 {
        o.foot = None;
        o.upper = None;
    }
    if let Some(f) = &mut o.frond {
        f.long *= k.powf(0.5);
        f.stubs = (f.stubs as f64 * k) as usize;
    }
    o
}

fn mix_up(join: f64) -> f64 {
    (join + 0.2).min(0.8)
}

/// How a maker gets at files beside the one it reads: `leaves/oak.leaf.json`.
pub type Fetch<'a> = &'a dyn Fn(&str) -> Result<String, String>;

/// `b` over `a`: things in things are laid over one by one, all else is
/// exchanged.
fn over(a: &mut Value, b: Value) {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in b {
                match a.get_mut(&k) {
                    Some(old) => over(old, v),
                    None => {
                        a.insert(k, v);
                    }
                }
            }
        }
        (a, b) => *a = b,
    }
}

/// A file's settings with those of the ones it comes `from` below them.
pub fn whole(text: &str, kind: &str, fetch: Fetch<'_>) -> Result<Value, String> {
    let mut own: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let from = own.as_object_mut().and_then(|o| o.remove("from"));
    let Some(from) = from else { return Ok(own) };
    let from = from.as_str().ok_or("`from` is the name of another file")?.to_string();
    let base = fetch(&place(kind, &from))?;
    let mut all = whole(&base, kind, fetch).map_err(|e| format!("{from}: {e}"))?;
    over(&mut all, own);
    Ok(all)
}

pub fn load<T: serde::de::DeserializeOwned>(
    name: &str,
    kind: &str,
    fetch: Fetch<'_>,
) -> Result<T, String> {
    let text = fetch(&place(kind, name))?;
    let all = whole(&text, kind, fetch).map_err(|e| format!("{kind} {name}: {e}"))?;
    serde_json::from_value(all).map_err(|e| format!("{kind} {name}: {e}"))
}

/// `#aabbcc` as linear red, green and blue.
pub fn hex(s: &str) -> Result<[f64; 3], String> {
    let n = s.strip_prefix('#').filter(|h| h.len() == 6);
    let n = n.and_then(|h| u32::from_str_radix(h, 16).ok());
    let n = n.ok_or_else(|| format!("`{s}` is no colour like #aabbcc"))?;
    Ok([n >> 16, n >> 8, n].map(|c| {
        let c = f64::from(c & 255) / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    }))
}

/// Where the file of one kind with this name lies.
fn place(kind: &str, name: &str) -> String {
    let dir = if kind == "leaf" { "leaves".to_string() } else { format!("{kind}s") };
    format!("{dir}/{name}.{kind}.json")
}
