//! What a settings file says: `docs/plants/GUIDE.md` explains each word.

use serde::{Deserialize, Serialize};
use serde_json::Value;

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
    pub fruit: Option<Extra>,
    pub season: String,
    pub wind: f64,
    /// Share of the leaves that is there.
    pub full: f64,
    pub tuft: Option<Tuft>,
    /// Palms and ferns.
    pub frond: Option<Frond>,
    /// Hedges, clipped balls and cones.
    pub fill: Option<Fill>,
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
            fruit: None,
            season: "summer".into(),
            wind: 1.0,
            full: 1.0,
            tuft: None,
            frond: None,
            fill: None,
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
}

impl Default for Order {
    fn default() -> Self {
        Self { n: 9, angle: [35.0, 75.0], length: 0.7, up: 0.2, gnarl: 0.3, step: 0.0 }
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

/// Grasses, reeds and flowers: many stems from one foot.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tuft {
    pub blades: usize,
    pub blade: P2,
    pub spread: f64,
    pub bow: f64,
    pub stems: usize,
    pub stem_r: f64,
    /// What stands on the stems: `wheat` `sunflower` `tulip` `poppy` `reed`
    /// `plume` `daisy` `spike`.
    pub head: String,
    pub head_size: f64,
    pub colors: Vec<String>,
}

impl Default for Tuft {
    fn default() -> Self {
        Self {
            blades: 60,
            blade: [0.4, 0.008],
            spread: 0.12,
            bow: 0.5,
            stems: 0,
            stem_r: 0.002,
            head: String::new(),
            head_size: 0.08,
            colors: Vec::new(),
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

/// One bark: `barks/<name>.bark.json`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BarkSpec {
    pub format: String,
    pub name: String,
    /// How many metres one picture covers.
    pub wide: f64,
    /// Plates or ridges: across and along, in metres; none: smooth.
    pub plates: P2,
    /// How far they wander, in metres.
    pub wander: f64,
    /// How much of a plate its cracks take.
    pub crack: f64,
    /// How deep the cracks are, in metres.
    pub deep: f64,
    /// Short cracks across the ridges.
    pub cross: f64,
    /// Thin layers that come off the plates.
    pub flakes: f64,
    pub color: String,
    /// Its second colour, in soft patches.
    pub second: String,
    /// In the cracks.
    pub crack_color: String,
    /// Dark or pale marks across: how many on a metre of height, how long and
    /// how high in metres, how clear.
    pub marks: [f64; 4],
    pub marks_color: String,
    /// Large smooth patches where bark fell off: size in metres, share.
    pub peel: P2,
    pub peel_colors: Vec<String>,
    /// Rings round the stem: how many on a metre, how deep.
    pub rings: P2,
    /// Fibres along the stem.
    pub fibre: f64,
    /// Green on the shady side and in the cracks.
    pub moss: f64,
    pub moss_color: String,
    pub rough: f64,
    /// How coarse its finest grain is.
    pub grain: f64,
    /// The colour of thin shoots.
    pub twig: String,
}

impl Default for BarkSpec {
    fn default() -> Self {
        Self {
            format: "bhippi-bark".into(),
            name: String::new(),
            wide: 1.0,
            plates: [0.0; 2],
            wander: 0.02,
            crack: 0.3,
            deep: 0.012,
            cross: 0.0,
            flakes: 0.0,
            color: "#7d7265".into(),
            second: "#665c50".into(),
            crack_color: "#2a231c".into(),
            marks: [0.0; 4],
            marks_color: "#2a2622".into(),
            peel: [0.0; 2],
            peel_colors: Vec::new(),
            rings: [0.0; 2],
            fibre: 0.0,
            moss: 0.0,
            moss_color: "#5f6b3a".into(),
            rough: 0.9,
            grain: 1.0,
            twig: "#6a5d4e".into(),
        }
    }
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
