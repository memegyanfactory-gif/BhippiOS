//! What a building is, as its settings file says it. A style is the same sort
//! of file; the building's own words are laid over it.
//! `docs/buildings/GUIDE.md` explains it all.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{Map, Value};

pub type P2 = [f64; 2];

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Building {
    pub format: String,
    pub version: u32,
    pub name: String,
    /// What sort of building: "Town house".
    pub kind: String,
    /// The shelf it stands on.
    pub category: String,
    pub about: String,
    pub order: i64,
    pub style: String,
    /// Another number: other chance, the same house.
    pub seed: f64,

    // Measures.
    pub storey: Option<f64>,
    pub ground: Option<f64>,
    /// How high the ground floor lies.
    pub base: Option<f64>,
    pub bay: Option<f64>,
    pub thick: Option<f64>,

    pub blocks: Vec<Block>,
    pub walls: Walls,
    /// Names of modules: a kit and its values.
    pub cells: BTreeMap<String, Value>,
    /// What stands in a whole row, by its address: `front.0`,
    /// `main.back.1-3`, `*.*.top`.
    pub rows: BTreeMap<String, Value>,
    /// How a row is divided: a number of bays, or their widths.
    pub bays: BTreeMap<String, Floors>,
    /// Values that every module gets.
    pub vars: Map<String, Value>,
    pub bands: BTreeMap<String, Option<Band>>,
    pub corners: Option<Corner>,
    /// What hangs on the walls besides: air conditioners, pipes, lamps.
    pub extras: Vec<Extra>,
    pub roof: Roof,
    pub rooms: Rooms,

    /// Materials by what they are for: `"wall": "brick #8a4632/0.85 #b9b1a5"`.
    pub mats: BTreeMap<String, String>,

    // What the maker of the models takes as it is.
    pub colors: Map<String, Value>,
    pub skin: Map<String, Value>,
    pub wear: Value,
    pub paint: Value,
    pub paint2: Value,
    pub livery: Vec<Value>,
    pub parts: Vec<Value>,
    pub inside: Vec<Value>,
    pub nodes: Vec<Value>,
    pub views: Vec<Value>,
    /// Places a game can use: `{"n": "loot", "at": [x, y, z], "yaw": 0}`.
    pub places: Vec<Value>,

    /// What can be turned: `{"n": "Floors", "key": "blocks.0.floors", ...}`.
    pub knobs: Vec<Knob>,
}

/// So many alike, or each by itself.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum Floors {
    Many(f64),
    Each(Vec<f64>),
}

impl Default for Floors {
    fn default() -> Self {
        Floors::Many(1.0)
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Block {
    pub n: String,
    /// Its middle, seen from above: x to the right, z to the front.
    pub at: P2,
    /// How wide and how deep.
    pub size: P2,
    /// Degrees, against the clock as seen from above.
    pub turn: f64,
    pub shape: String,
    pub p: Vec<P2>,
    pub floors: Floors,
    pub storey: Option<f64>,
    pub ground: Option<f64>,
    pub base: Option<f64>,
    pub thick: Option<f64>,
    pub bay: Option<f64>,
    /// It does not stand on the ground but on this height.
    pub y: Option<f64>,
    /// Laid over the building's roof.
    pub roof: Option<Value>,
    pub walls: Option<Walls>,
    /// No walls at all: a roof on what stands under it.
    pub open: bool,
}

/// What the walls are made of, by floor: `"0"`, `"1-"`, `"*"`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Walls {
    pub m: BTreeMap<String, String>,
    /// Single sides, `main.back`: another material for all floors.
    pub sides: BTreeMap<String, String>,
}

/// A moulding round the building.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Band {
    /// `foot`, `base` (the ground floor), `floor` (every one above it),
    /// `floor2`, `eaves`, `top` (above a parapet), `gable` (up the gables).
    pub on: String,
    /// Metres above that.
    pub y: f64,
    pub sides: Vec<String>,
    /// Blocks it goes round; none said: all.
    pub blocks: Vec<String>,
    /// Its section, `[out, up]`.
    pub p: Vec<P2>,
    pub m: String,
    /// Openings cut it, this far beside them. Below 0 they do not.
    pub gap: f64,
    /// A module repeated along it: brackets, dentils, arches.
    pub kit: Option<Value>,
    pub step: f64,
    /// Room free at both ends of a side.
    pub ends: f64,
}

impl Default for Band {
    fn default() -> Self {
        Self {
            on: "eaves".into(),
            y: 0.0,
            sides: Vec::new(),
            blocks: Vec::new(),
            p: Vec::new(),
            m: "cornice".into(),
            gap: 0.0,
            kit: None,
            step: 0.6,
            ends: 0.0,
        }
    }
}

/// Something more on the walls, wherever its addresses say and by chance.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Extra {
    pub kit: Value,
    /// Addresses of cells: `["back.1-.odd"]`.
    pub on: Vec<String>,
    /// Which share of them has one, 0 to 1.
    pub share: f64,
    /// Another number: others of them.
    pub seed: f64,
    /// From the cell's middle: to the right, up, out.
    pub at: [f64; 3],
}

impl Default for Extra {
    fn default() -> Self {
        Self { kit: Value::Null, on: Vec::new(), share: 1.0, seed: 0.0, at: [0.0; 3] }
    }
}

/// What stands on the outer corners, storey by storey.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Corner {
    pub kit: Value,
    pub with: Value,
    /// Only on these floors: `"1-"`.
    pub floors: String,
    pub blocks: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Roof {
    /// flat, gable, hip, shed, mansard, gambrel, pyramid, cone, dome, barrel,
    /// saw, none.
    pub kind: String,
    /// Degrees, and of the lower part of a mansard or gambrel.
    pub pitch: f64,
    pub pitch2: f64,
    /// Which way its ridge runs: `x`, `z`, or by itself along the longer side.
    pub ridge: String,
    /// How far it reaches over the eaves, and over the gables.
    pub over: P2,
    pub thick: f64,
    /// Its skin, its edges, what one sees of it from below, and of a flat one
    /// what lies on top of its parapet.
    pub m: String,
    /// Of a mansard's upper part, where it is another one.
    pub upper: String,
    pub edge: String,
    pub under: String,
    pub coping: String,
    /// Boards along the eaves and up the gables: how high; 0: none.
    pub fascia: f64,
    pub barge: f64,
    /// Straw instead of boards: its edges are cut and rounded so far.
    pub soft: f64,
    /// Flat: how high the walls go above it, and how high the ridge is of
    /// what bends (dome, barrel): shares of its half width.
    pub parapet: f64,
    pub rise: f64,
    /// Of a mansard or gambrel: how high its lower, steep part is.
    pub knee: f64,
    /// How thick a parapet is.
    pub wall: f64,
    /// So many teeth of a saw.
    pub teeth: usize,
    /// Modules laid along the ridge and the hips, along the eaves, and along
    /// the gable's edges.
    pub ridge_kit: Option<Value>,
    pub hip_kit: Option<Value>,
    pub eaves_kit: Option<Value>,
    pub verge_kit: Option<Value>,
    /// Gutters with their pipes.
    pub gutter: Option<Gutter>,
    /// `{"kit": .., "side": "front", "n": 3, "up": 0.6, "with": {}}`: dormers
    /// and windows in the slope.
    pub dormers: Vec<Dormer>,
    /// `{"kit": .., "at": [x, z], "turn": 0}`: chimneys, tanks, lights.
    pub things: Vec<Thing>,
}

impl Default for Roof {
    fn default() -> Self {
        Self {
            kind: "flat".into(),
            pitch: 40.0,
            pitch2: 70.0,
            ridge: String::new(),
            over: [0.4, 0.3],
            thick: 0.16,
            m: "roof".into(),
            upper: String::new(),
            edge: "fascia".into(),
            under: String::new(),
            coping: "coping".into(),
            fascia: 0.16,
            barge: 0.2,
            soft: 0.0,
            parapet: 0.5,
            rise: 1.0,
            knee: 2.4,
            wall: 0.24,
            teeth: 3,
            ridge_kit: None,
            hip_kit: None,
            eaves_kit: None,
            verge_kit: None,
            gutter: None,
            dormers: Vec::new(),
            things: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Gutter {
    pub m: String,
    pub r: f64,
    /// Where its pipes come down: `[side, share of its length]`.
    pub pipes: Vec<(String, f64)>,
}

impl Default for Gutter {
    fn default() -> Self {
        Self { m: "gutter".into(), r: 0.06, pipes: Vec::new() }
    }
}

#[derive(Clone, Debug, Default, Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Dormer {
    pub kit: Value,
    /// `front right back left`.
    pub side: String,
    /// Which bays of the top floor they stand over: `odd`, `1`, `*`.
    pub bay: String,
    /// So many, evenly; or their places along the side, in metres.
    pub n: usize,
    pub at: Vec<f64>,
    /// How far up the slope their foot is, in metres of height.
    pub up: f64,
}

#[derive(Clone, Debug, Default, Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Thing {
    pub kit: Value,
    /// Its place on the block, from the middle: x to the right, z to the
    /// front. It stands as deep in the roof as its kit says.
    pub at: P2,
    pub turn: f64,
    /// The blocks it stands on, `*` for all of them. Without it that is the
    /// first block, or the one whose own roof it is written in.
    pub on: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rooms {
    /// home, flat, shop, cafe, office, school, hotel, ward, hall, barn, works,
    /// none.
    pub kind: String,
    /// How thick the floors are, from a ceiling to the boards above it.
    pub slab: Option<f64>,
    /// Rooms, doors and stairs, floor by floor. A floor that has none gets one
    /// room from wall to wall.
    pub plan: Vec<Value>,
    /// What rooms are made of, by their kind; `*` is every room.
    pub looks: BTreeMap<String, Finish>,
    pub vars: Map<String, Value>,
    /// The kit of all doors between rooms that name none of their own.
    pub door: Option<Value>,
}

/// What a room is made of.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Finish {
    pub floor: Option<String>,
    pub wall: Option<String>,
    pub ceiling: Option<String>,
    /// Linings of doors, skirting boards and cornices.
    pub trim: Option<String>,
    /// How high they are; 0: none.
    pub skirting: Option<f64>,
    pub cornice: Option<f64>,
    /// The lower part of the walls: how high, and of what.
    pub dado: Option<(f64, String)>,
}

/// An entry of a plan. Its numbers may be formulas: `W` and `D` are the width
/// and the depth of the whole floor from wall to wall, `H` its height.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Room {
    /// Which floors: `0`, `1-2`, `top`, `*`; `attic` is under the roof.
    pub floor: Option<Value>,
    pub block: String,
    pub n: String,
    pub kind: String,
    /// Its left front corner, from the left wall and from the front wall
    /// backwards, and how wide and deep it is.
    pub at: P2,
    pub size: P2,
    /// What stands in it: a kit that gets `w`, `d` and `h`. It is turned by
    /// quarters.
    pub kit: Option<Value>,
    pub turn: f64,
    pub look: Option<Finish>,
    /// Where one stands and what one looks at, from the room's middle: `[x, z,
    /// x, z]`; left out: from one corner to the other. Empty: no view.
    pub view: Option<Vec<f64>>,
    /// An opening between two rooms: `at` is its middle on the line between
    /// them, `w` and `h` its size, `kit` what stands in it.
    pub door: Option<P2>,
    /// Stairs: `size` is the opening they need, `kit` the stairs. They go up
    /// from their floor to the next.
    pub stairs: bool,
    /// Walls that are not there: `front right back left`.
    pub open: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Knob {
    pub n: String,
    /// Where its number or word lies: `blocks.0.floors`, `style`.
    pub key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
    /// Or one of these.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub of: Vec<Value>,
}
