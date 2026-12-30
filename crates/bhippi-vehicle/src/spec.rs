//! What a vehicle is, as its settings file says it. Lengths are metres:
//! x to the vehicle's left, y up, z to its front, the origin on the ground
//! half way between the axles. `docs/vehicles/SETTINGS.md` explains it all.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub(crate) type P2 = [f64; 2];
pub(crate) type P3 = [f64; 3];

/// Which side a thing is drawn from: the left side (z, y), the top (x, z),
/// the front (x, y) or the rear (x, y).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    #[default]
    S,
    T,
    F,
    R,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Spec {
    pub format: String,
    pub version: u32,
    pub name: String,
    /// What sort of vehicle: "Sports sedan".
    pub kind: String,
    /// The shelf it stands on: sports, cars, offroad, trucks, bikes, army,
    /// planes, jets, helicopters, space, flying, boats, ships, machines.
    pub category: String,
    pub about: String,
    /// Its place in a list, and a word it shares with a car made to the
    /// same wish.
    pub order: i64,
    pub pair: Option<String>,
    pub paint: Paint,
    /// The second colour: roof, stripes, cab.
    pub paint2: Option<Paint>,
    /// Other materials' colours by the material's name: "#rrggbb", or
    /// "#rrggbb/0.4/1" with how rough and how much a metal it is.
    pub colors: BTreeMap<String, String>,
    pub masters: BTreeMap<String, MasterSpec>,
    pub press: Vec<Press>,
    pub curves: BTreeMap<String, Curve>,
    pub panels: Vec<Panel>,
    /// Pairs of panels that are one piece of metal: no gap where they meet.
    pub join: Vec<[String; 2]>,
    pub axles: Vec<Axle>,
    pub wheels: BTreeMap<String, Wheel>,
    pub cabin: Option<Cabin>,
    pub parts: Vec<Part>,
    /// The pieces of an aircraft, which become curves, panels, parts, nodes.
    pub air: Vec<crate::air::Air>,
    /// What stands inside, beside what `cabin` makes: seats of an airliner,
    /// a bridge, a hold.
    pub inside: Vec<Part>,
    /// Rooms lined along the bodywork from within: a sleeper, a box, a bus.
    pub lined: Vec<Lined>,
    /// Parts that move by themselves: turrets, rotors, flaps, hatches.
    pub nodes: Vec<Node>,
    /// Longer, wider or higher between two places.
    pub stretch: Stretch,
    /// Fine relief on a material, by its name: rivets, plates, cast, tread,
    /// corrugated, planks, tiles, panels, canvas; `rivets:1.5` is one and a
    /// half times as large.
    pub skin: BTreeMap<String, String>,
    /// Places to look from, inside and out.
    pub views: Vec<Look>,
    /// Places a game can use: `loot`, `sit`, `lie`, `cover`, `climb`.
    pub places: Vec<PlaceAt>,
    /// How high the water reaches; boats and ships are drawn with it at 0.
    pub water: Option<f64>,
    /// It stands on its tail wheel: drawn level, and at the end turned nose
    /// up by so many degrees about its main wheels' axle (height, z).
    pub stand: Option<P3>,
    pub livery: Vec<Layer>,
    /// It is drawn lying down, its nose to the front, and then stood on its
    /// tail: what was its top looks ahead. Rockets, capsules, saucers.
    pub upright: bool,
    /// What years of use left on it.
    pub wear: Wear,
    /// Size of a panel's quads.
    pub quad: f64,
    /// Gap at the shut lines.
    pub gap: f64,
}

/// Something that moves by itself.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Node {
    pub n: String,
    /// What it is fixed to: another node, or the body.
    pub of: String,
    /// Where it turns.
    pub at: P3,
    /// Drawn in its own measures, seen from `at`, with its own masters and
    /// curves. Otherwise its parts are drawn where they stand on the
    /// vehicle, and lie on the vehicle's masters.
    pub local: bool,
    /// Turned about the upright axis, in degrees (`local` only).
    pub yaw: f64,
    /// And before that about x, y and z, as a part is (`local` only).
    pub rot: P3,
    /// The same on the other side; the names get `_l` and `_r`.
    pub both: bool,
    #[serde(rename = "move")]
    pub motion: Option<Motion>,
    /// It turns about `at` so that it keeps pointing at a place on another
    /// node, drawn as both stand at rest: each half of a cylinder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aim: Option<Aim>,
    /// Its motion goes by where another node is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub follow: Option<Follow>,
    /// It goes far from where it is drawn (a crane's boom, a ladder): it and
    /// what it stands over do not shade each other.
    pub free: bool,
    /// Panels of the vehicle that belong to it: a canopy, a hatch.
    pub take: Vec<String>,
    /// It is only seen from inside or while something is open: no wear, and
    /// no shade painted into it.
    pub inside: bool,
    pub parts: Vec<Part>,
    pub masters: BTreeMap<String, MasterSpec>,
    pub press: Vec<Press>,
    pub curves: BTreeMap<String, Curve>,
    pub panels: Vec<Panel>,
    pub join: Vec<[String; 2]>,
    /// A thing made like a whole vehicle (`local` only): its own hull and
    /// lids, moving parts and what stands inside. Their nodes are called
    /// `n_…` after it.
    pub air: Vec<crate::air::Air>,
    pub nodes: Vec<Node>,
    pub room: Vec<Part>,
    /// An earlier node once more, with all that is fixed to it: it stands
    /// at `at`, turned by `rot` and `yaw`, and lies on the same places in the
    /// pictures. Nothing else is asked for then.
    pub like: String,
}

/// A place on another node, where it is at rest: on the vehicle, or as seen
/// from where that node stands when the one that points is `local`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Aim {
    pub node: String,
    pub at: P3,
}

/// Pairs: where the other node is, rising, and where this one is then.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Follow {
    pub node: String,
    pub table: Vec<P2>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Motion {
    /// `turn` (degrees), `slide` (metres), `spin` (turns by itself), `run`
    /// (a belt: each of the node's parts is one link, in their order).
    pub kind: String,
    pub axis: P3,
    /// Its ends; it is drawn as it stands at 0. For `spin` the turns a
    /// second at rest and at full speed, for `run` metres a second.
    pub range: P2,
    /// What the page calls it: "Turret".
    pub name: String,
    /// How far it has to turn until it is shut, if it is drawn open: its
    /// livery is painted as it lies then.
    pub shut: f64,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            kind: "turn".into(),
            axis: [0.0, 1.0, 0.0],
            range: [-30.0, 30.0],
            shut: 0.0,
            name: String::new(),
        }
    }
}

/// [from, to, by how much] along each way; what lies beyond moves along.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Stretch {
    pub x: Vec<P3>,
    pub y: Vec<P3>,
    pub z: Vec<P3>,
}

/// Walls or a roof seen from within, along the bodywork and round its doors
/// and windows.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Lined {
    /// The panels it lies behind.
    pub panels: Vec<String>,
    pub m: String,
    /// How far under their skin.
    pub deep: f64,
    /// Nothing below this height; nothing before and behind these places.
    pub from: f64,
    pub ends: P2,
    /// The size of its quads.
    pub q: f64,
}

impl Default for Lined {
    fn default() -> Self {
        Self {
            panels: Vec::new(),
            m: "lining".into(),
            deep: 0.03,
            from: -99.0,
            ends: [99.0, -99.0],
            q: 0.07,
        }
    }
}

/// A place to look from.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Look {
    /// "Bridge", "Cockpit".
    pub n: String,
    pub at: P3,
    /// What it looks at.
    pub to: P3,
}

/// Yes or no, also as what a formula gives: 1 or 0.
pub fn flag<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Flag {
        Word(bool),
        Number(f64),
    }
    Ok(match Flag::deserialize(d)? {
        Flag::Word(b) => b,
        Flag::Number(n) => n != 0.0,
    })
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PlaceAt {
    pub n: String,
    pub at: P3,
    pub yaw: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Paint {
    pub color: String,
    /// How much metal flake, 0 to 1.
    pub flakes: f32,
    pub flake_mm: f32,
    pub roughness: f32,
    /// Clear coat: 1 gloss, 0 bare; and how rough it is (satin 0.35).
    pub coat: f32,
    pub coat_roughness: f32,
}

impl Default for Paint {
    fn default() -> Self {
        Self {
            color: "#8a1016".into(),
            flakes: 0.5,
            flake_mm: 0.35,
            roughness: 0.42,
            coat: 1.0,
            coat_roughness: 0.03,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum MasterSpec {
    Body(Body),
    Loft(Loft),
    Ship(ShipShape),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Key {
    At(f64),
    Name(String),
}

/// A section of the side: [y, inset, sharpness] from the bottom up.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Section {
    /// `f` front middle, `fc` front corner, a z, `rc` rear corner, `r`.
    pub at: Key,
    pub s: Vec<Vec<f64>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Body {
    /// Half the outline from above, [x, z], front middle to rear middle.
    pub plan: Vec<P2>,
    /// The front and rear corners on it.
    pub corners: [P2; 2],
    /// Where the columns of front and rear stand, as shares of the way.
    pub front: Vec<f64>,
    pub rear: Vec<f64>,
    pub rows: Vec<Section>,
    /// Lines across the top: z at the shoulder, foot of the glass x y, rail
    /// x y z, middle y z, then sharpness across, along the rail, at the foot.
    pub top: Vec<Vec<f64>>,
    pub crown: f64,
    /// How closely the smooth surface goes through the points, 0 to 1.
    pub fit: f64,
}

impl Default for Body {
    fn default() -> Self {
        Self {
            plan: Vec::new(),
            corners: [[0.0; 2]; 2],
            front: Vec::new(),
            rear: Vec::new(),
            rows: Vec::new(),
            top: Vec::new(),
            crown: 2.0,
            fit: 0.8,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LoftSection {
    pub z: f64,
    /// [x, y, dz] from the bottom up; x 0 is the middle.
    pub p: Vec<Vec<f64>>,
    pub sharp: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Loft {
    pub sections: Vec<LoftSection>,
    /// Or rounds, from front to rear: z, height of the widest place, half
    /// the width there, how far it reaches up and down, how full it is above
    /// and below (2 is an ellipse, 4 a box, 1 a diamond). `n` points each.
    pub ovals: Vec<Vec<f64>>,
    pub n: usize,
    /// Sharpness along each line.
    pub sharp: Vec<f64>,
    pub fit: f64,
    /// Both its ends are closed: a nose or a tail one can cut an opening into.
    pub close: bool,
    /// An open loft whose edges lie on this other master, for sections
    /// between these two z: an engine's trunk that grows out of a fuselage.
    pub on: Option<String>,
    pub hold: P2,
}

impl Default for Loft {
    fn default() -> Self {
        Self {
            sections: Vec::new(),
            ovals: Vec::new(),
            n: 9,
            sharp: Vec::new(),
            fit: 0.8,
            close: false,
            on: None,
            hold: [0.0; 2],
        }
    }
}

/// A ship's hull from a shipwright's lines, each `[z, value]` from the
/// stern to the bow; the water is at y 0.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShipShape {
    /// Its lowest point. Above the water it is the stem, or an overhanging
    /// stern.
    pub keel: Vec<P2>,
    /// How high the side reaches, and half the breadth up there.
    pub deck: Vec<P2>,
    pub wide: Vec<P2>,
    /// Half the breadth at the waterline, and of the flat bottom.
    pub water: Vec<P2>,
    pub flat: Vec<P2>,
    /// How hollow the side is above the water: 1 straight, 2 a flared bow,
    /// 0.6 round.
    pub flare: Vec<P2>,
    /// How boxy the side is below it: 2 a round bilge, 4 a tanker's, 1 a V.
    pub full: Vec<P2>,
    /// How far the deck lies below the side's upper edge, where it does: a
    /// bulwark, a boat's sole.
    pub sunk: Vec<P2>,
    /// How thick such a bulwark is.
    pub thick: f64,
    /// How much higher the deck is in the middle, as a share of its breadth.
    pub round: f64,
    /// The stripe at the waterline.
    pub boot: P2,
    /// Half the thickness of the stem.
    pub stem: f64,
    /// How far the stern's upper edge lies behind its foot.
    pub over: f64,
    /// Columns along it, rows below the water and above.
    pub n: [usize; 3],
}

impl Default for ShipShape {
    fn default() -> Self {
        Self {
            keel: Vec::new(),
            deck: Vec::new(),
            wide: Vec::new(),
            water: Vec::new(),
            flat: Vec::new(),
            flare: Vec::new(),
            full: Vec::new(),
            sunk: Vec::new(),
            thick: 0.12,
            round: 0.012,
            boot: [-0.15, 0.25],
            stem: 0.02,
            over: 0.0,
            n: [96, 9, 8],
        }
    }
}

/// A deckhouse: walls round a plan, storeys, windows, doors, a roof.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct House {
    pub at: P3,
    pub rot: P3,
    /// Its corners at the foot, [x, z] or [x, z, radius]: the left half from
    /// the front middle to the rear middle, or with `whole` all the way round.
    pub plan: Vec<Vec<f64>>,
    pub whole: bool,
    /// Height of a storey, how many, and how far each stands back behind the
    /// one below: front, sides, rear.
    pub h: f64,
    pub levels: usize,
    pub back: P3,
    /// How far the wall's top leans in: front, sides, rear.
    pub lean: P3,
    pub m: String,
    /// Its material; `none`: something else lies on the walls.
    pub roof: String,
    /// How far the roof sticks out, and how thick it is.
    pub over: P2,
    /// How round its edge is.
    pub edge: f64,
    /// Windows, one entry for each row.
    pub rows: Vec<Row>,
    /// Doors: [x, z] of a place at the wall, then width and height.
    pub doors: Vec<Vec<f64>>,
    pub door_m: String,
    /// Height of a railing round the roof; 0 for none.
    pub rail: f64,
    pub rail_m: String,
    /// Thickness of walls that have openings.
    pub thick: f64,
    pub lining: String,
    /// The ceiling's material; the lining's by itself.
    pub ceiling: String,
    /// `none`: no floor of its own, for a hall over two storeys.
    pub floor: String,
    /// Closed below: a turret, whatever does not stand on a deck.
    pub base: bool,
    pub both: bool,
}

impl Default for House {
    fn default() -> Self {
        Self {
            at: [0.0; 3],
            rot: [0.0; 3],
            plan: Vec::new(),
            whole: false,
            h: 2.5,
            levels: 1,
            back: [0.0; 3],
            lean: [0.0; 3],
            m: "paint".into(),
            roof: String::new(),
            over: [0.0, 0.06],
            edge: 0.02,
            rows: Vec::new(),
            doors: Vec::new(),
            door_m: "paint".into(),
            rail: 0.0,
            rail_m: "tone1".into(),
            thick: 0.08,
            lining: "tone1".into(),
            ceiling: String::new(),
            floor: "carpet".into(),
            base: false,
            both: false,
        }
    }
}

/// A row of windows along a wall.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Row {
    /// Walls it is on: front, side, rear, left, right; empty is all.
    pub on: String,
    /// Storeys it is on, from 0: [first, last].
    pub levels: Vec<usize>,
    /// The middle's height above the storey's floor.
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// From one to the next; their number follows from it.
    pub step: f64,
    /// Or just here: places [x, z], each on the wall it is nearest to.
    pub at: Vec<P2>,
    /// Radius of the corners; `round`: portholes.
    pub r: f64,
    pub round: bool,
    /// Part of the wall they stand on, 0 to 1, and room at its ends.
    pub from: f64,
    pub to: f64,
    pub margin: f64,
    /// Width of the frame and how far it stands out.
    pub frame: f64,
    pub deep: f64,
    /// Glass (`none`: just a hole), and frame.
    pub m: String,
    pub fm: String,
    /// One can look in: the wall is cut, and lined inside.
    pub open: bool,
    /// Share of the lit windows (`lamp_window`) in a long row whose rooms are
    /// dark at night.
    pub dark: f64,
}

impl Default for Row {
    fn default() -> Self {
        Self {
            on: String::new(),
            levels: Vec::new(),
            y: 1.5,
            w: 0.6,
            h: 0.6,
            step: 1.5,
            at: Vec::new(),
            r: 0.04,
            round: false,
            from: 0.0,
            to: 1.0,
            margin: 0.15,
            frame: 0.05,
            deep: 0.03,
            m: "lamp_window".into(),
            fm: "tone2".into(),
            open: false,
            dark: 0.35,
        }
    }
}

/// A shape worked into a master surface.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Press {
    pub v: Side,
    /// A line; the shape falls off to both sides of it. `c` takes a curve
    /// that is drawn from a side, so that panels can follow it as a guide.
    pub p: Vec<P2>,
    pub c: Option<String>,
    /// Or an area, with soft borders `w[0]` wide.
    pub area: Vec<P2>,
    /// Or a flare round an axle's arch.
    pub arch: Option<usize>,
    /// How far it reaches to the left and right of the line.
    pub w: P2,
    /// How high it is at the line; below zero is inwards.
    pub h: f64,
    /// A sharp ridge instead of a round one.
    pub edge: bool,
    /// Shares of the line over which it fades in and out.
    pub ends: P2,
    /// An area grows from the first to the second place along the first way.
    pub ramp: Option<P2>,
    /// The same along the second way.
    pub fade: Option<P2>,
    /// The master it is for; and only the version called `only`.
    pub on: String,
    pub only: Option<String>,
}

impl Default for Press {
    fn default() -> Self {
        Self {
            v: Side::S,
            p: Vec::new(),
            c: None,
            area: Vec::new(),
            arch: None,
            w: [0.1, 0.1],
            h: 0.01,
            edge: false,
            ends: [0.15, 0.15],
            ramp: None,
            fade: None,
            on: "body".into(),
            only: None,
        }
    }
}

/// A line drawn from one side (or in space) and laid on a master.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Curve {
    /// Left out: the points are x, y, z.
    pub v: Option<Side>,
    /// A further number on a point makes a corner there, with that radius.
    pub p: Vec<Vec<f64>>,
    pub closed: bool,
    /// Straight from point to point.
    pub lin: bool,
    pub on: Option<String>,
    /// Or the outline these curves enclose, going round; its corners get the
    /// radius `r`, and each curve is moved inwards by its number in `in`.
    #[serde(rename = "loop")]
    pub around: Vec<String>,
    pub r: f64,
    #[serde(rename = "in")]
    pub inset: Vec<f64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Panel {
    pub n: String,
    pub m: String,
    /// Four curves going round. `@c`: the middle. `-`: straight across.
    /// `~` or `~0.013`: across the tip where its neighbours run together,
    /// there where they are that far apart.
    pub s: Vec<String>,
    /// How each side ends: `g` gap, `j` joined to the next panel, `f` free:
    /// rolled in like a gap, but nothing dark lies behind it (a spoiler's edge).
    pub e: String,
    pub holes: Vec<HoleSpec>,
    pub guides: Vec<String>,
    pub q: Option<f64>,
    /// Width of a border, and its material.
    pub rim: Option<(f64, String)>,
    pub lift: f64,
    /// What its other side is made of, where that can be seen: open tubs,
    /// load beds, separate wings.
    pub back: Option<String>,
    pub on: Option<String>,
    pub gap: Option<f64>,
    pub roll: Option<P2>,
    /// `l` or `r`: made for that side alone, as with a bus, whose doors are
    /// all on one side. Its curves are drawn on the left one all the same.
    pub only: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HoleSpec {
    pub c: String,
    pub roll: P2,
    /// How deep the wall behind it goes, which way (by itself square to the
    /// skin) and of what.
    pub deep: f64,
    pub dir: Option<P3>,
    pub m: String,
}

impl Default for HoleSpec {
    fn default() -> Self {
        Self { c: String::new(), roll: [0.004, 0.02], deep: 0.0, dir: None, m: "dark".into() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Axle {
    pub z: f64,
    /// Half the track: the middle of the tyre.
    pub x: f64,
    /// The tyre's radius and width, and the rim's radius.
    pub r: f64,
    pub w: f64,
    pub rim: f64,
    pub wheel: String,
    /// The arch: radius, how far its middle is above the hub, how square
    /// it is (2 is round).
    pub arch: f64,
    pub arch_up: f64,
    pub square: f64,
    /// Two tyres on each side.
    pub dual: bool,
    /// Radius of the brake disc; 0 for none.
    pub disc: f64,
    /// Where the caliper sits, degrees from the front over the top.
    pub caliper: f64,
    /// No curve or opening is made for it.
    pub open: bool,
    /// The vehicle brings its own axle and springs: none are put in the
    /// arch.
    pub beam: bool,
    pub steer: f64,
    /// Its well has room for the tyre turned this far, in degrees.
    pub lock: f64,
}

impl Default for Axle {
    fn default() -> Self {
        Self {
            z: 0.0,
            x: 0.8,
            r: 0.34,
            w: 0.245,
            rim: 0.24,
            wheel: "a".into(),
            arch: 0.385,
            arch_up: 0.01,
            square: 2.0,
            dual: false,
            disc: 0.17,
            caliper: 200.0,
            open: false,
            beam: false,
            steer: 0.0,
            lock: 0.0,
        }
    }
}

/// One spoke of a wheel's repeat.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Arm {
    /// Degrees from the repeat's start, and how far it leans to the rim.
    pub at: f64,
    pub lean: f64,
    /// Width and depth at the hub and at the rim.
    pub w: P2,
    pub d: P2,
    /// Where along it starts and ends, 0 hub to 1 rim.
    pub from: f64,
    pub to: f64,
}

impl Default for Arm {
    fn default() -> Self {
        Self { at: 0.0, lean: 0.0, w: [0.045, 0.03], d: [0.045, 0.03], from: 0.0, to: 1.0 }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Wheel {
    /// How many times the arms repeat round the hub.
    pub n: usize,
    pub arms: Vec<Arm>,
    /// How far the hub lies behind the rim's face.
    pub dish: f64,
    /// How far the arms' outer ends lie behind it: a deep dish, with a broad
    /// lip in the lip's own material.
    pub step: f64,
    pub hub: f64,
    pub nuts: usize,
    /// One central nut, as on race cars.
    pub lock: bool,
    /// Face and sides.
    pub m: String,
    pub m2: String,
    /// slick, sport, road, all, mud, truck, rain; for work machines tractor,
    /// loader, rock, turf, solid
    pub tread: String,
    /// On the tyre's side.
    pub text: String,
    /// The letter on the hub's cap; left out: the first of the vehicle's name.
    pub cap: String,
    /// A white band on the tyre's side, from and to as shares of the wall's
    /// height, and what it is made of.
    pub white: P2,
    pub white_m: String,
    /// A pressed cover over the middle instead of nuts: its radius as a share
    /// of the rim's, how far it bulges, ribs round it.
    pub cover: P2,
    pub cover_m: String,
    pub ribs: usize,
    /// Colour of the outer edge of the rim, by material.
    pub lip: Option<String>,
    /// A plain steel wheel with round holes.
    pub steel: bool,
    /// The wheel of a work machine: broad rim, lock ring, thick disc `dish`
    /// deep on `nuts` nuts, the final drive's case of radius `hub` standing
    /// `step` out of it.
    pub heavy: bool,
}

impl Default for Wheel {
    fn default() -> Self {
        Self {
            n: 5,
            arms: vec![Arm::default()],
            dish: 0.045,
            step: 0.0,
            hub: 0.075,
            nuts: 5,
            lock: false,
            m: "rim".into(),
            m2: "rim".into(),
            tread: "road".into(),
            text: "STEEL BELTED RADIAL".into(),
            cap: String::new(),
            white: [0.0, 0.0],
            white_m: "tone12".into(),
            cover: [0.0, 0.0],
            cover_m: "chrome".into(),
            ribs: 0,
            lip: None,
            steel: false,
            heavy: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Cabin {
    /// `sport`, `lux`, `work`, `race`; `classic` for old cars.
    pub style: String,
    /// The floor's height, and the seat's hip point.
    pub floor: f64,
    pub hip: f64,
    /// Rows of seats: z of the hip point, how many side by side.
    pub rows: Vec<(f64, usize)>,
    /// Half the distance between the front seats.
    pub seat_x: f64,
    /// The dashboard's edge: z, height; its half width.
    pub dash: P3,
    /// Front and rear end of the tub.
    pub ends: P2,
    /// Half width at the belt, and the belt's height.
    pub belt: P2,
    /// Height of the lining under the roof; 0 for none.
    pub roof: f64,
    /// Ends of the lining.
    pub roof_ends: P2,
    pub roof_x: f64,
    /// Seat and accent materials.
    pub m: String,
    pub m2: String,
    /// What its trims are made of; each style has its own.
    pub decor: Option<String>,
    pub cage: bool,
    /// On the steering wheel; empty: the first of the vehicle's name.
    pub letter: String,
    /// A classic's steering wheel: `ring` with a horn ring, `three` slotted
    /// spokes and a wooden rim, `pad`.
    pub helm: String,
    pub right_hand: bool,
    /// It drives itself: no steering wheel, no pedals.
    pub alone: bool,
    /// Seats of the old kind, without headrests.
    pub low: bool,
    /// The master it sits in, if that is not `body`: what lies on it is
    /// lined, round its doors and windows too.
    pub on: Option<String>,
    /// Boxes over wheels that reach into it, on both sides: the wheel's z and
    /// height, the box's radius, x of its inner side. Floor, walls, door
    /// linings and mats go round them.
    pub wells: Vec<[f64; 4]>,
}

impl Default for Cabin {
    fn default() -> Self {
        Self {
            style: "sport".into(),
            floor: 0.2,
            hip: 0.36,
            rows: vec![(-0.15, 2)],
            seat_x: 0.36,
            dash: [0.62, 0.80, 0.66],
            ends: [0.95, -0.7],
            belt: [0.76, 0.84],
            roof: 0.0,
            roof_ends: [0.2, -0.6],
            roof_x: 0.5,
            m: "leather".into(),
            m2: "leather2".into(),
            decor: None,
            cage: false,
            letter: String::new(),
            helm: String::new(),
            right_hand: false,
            alone: false,
            low: false,
            on: None,
            wells: Vec::new(),
        }
    }
}

/// Something inside a lamp, placed in the lamp's own (u, v) from lower left
/// to upper right, `d` behind the cover.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Item {
    /// projector, bulb, ring, led, cells, block, fins
    pub i: String,
    /// What its light does, when it is not what lamps like it usually do:
    /// day, beam, high, fog, tail, brake, third, reverse, turn, marker; or
    /// day+turn, tail+turn, tail+brake, tail+brake+turn, brake+turn.
    pub f: String,
    pub at: P2,
    pub p: Vec<P2>,
    pub r: f64,
    pub w: f64,
    pub d: f64,
    pub n: usize,
    pub size: P2,
    pub m: String,
}

impl Default for Item {
    fn default() -> Self {
        Self {
            i: "led".into(),
            f: String::new(),
            at: [0.5, 0.5],
            p: Vec::new(),
            r: 0.03,
            w: 0.01,
            d: 0.03,
            n: 5,
            size: [0.03, 0.03],
            m: "led_white".into(),
        }
    }
}

/// Everything that is not a panel. `both`: on the other side as well.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase", deny_unknown_fields)]
pub enum Part {
    /// A bar laid along a curve of a master.
    Strip {
        c: String,
        #[serde(default)]
        from: f64,
        #[serde(default = "one")]
        to: f64,
        #[serde(default = "strip_w")]
        w: f64,
        #[serde(default = "strip_h")]
        h: f64,
        #[serde(default)]
        off: f64,
        #[serde(default)]
        lift: f64,
        #[serde(default = "gloss")]
        m: String,
        #[serde(default = "yes")]
        both: bool,
        #[serde(default)]
        on: Option<String>,
    },
    /// A round tube through points.
    Tube {
        p: Vec<P3>,
        r: f64,
        #[serde(default = "plastic")]
        m: String,
        #[serde(default = "ten")]
        n: usize,
        #[serde(default)]
        lin: bool,
        #[serde(default)]
        both: bool,
    },
    /// A flat bar through points; `up` is the way its height goes.
    Bar {
        p: Vec<P3>,
        w: f64,
        h: f64,
        #[serde(default = "edge_r")]
        r: f64,
        #[serde(default = "up")]
        up: P3,
        #[serde(default = "plastic")]
        m: String,
        #[serde(default)]
        lin: bool,
        #[serde(default)]
        both: bool,
        /// Its ends are round and run out over this much.
        #[serde(default)]
        cap: f64,
        /// Or they run out into the surface it stands on, over this much.
        #[serde(default)]
        taper: f64,
        /// Measured points: waves of up to this much are left out.
        #[serde(default)]
        even: f64,
        /// It lies this far beside its points: a rubber strip on a bumper has
        /// the bumper's own points.
        #[serde(default)]
        off: f64,
        /// And ends this much earlier at both ends.
        #[serde(default)]
        short: f64,
    },
    Box {
        at: P3,
        size: P3,
        #[serde(default = "edge_r")]
        r: f64,
        #[serde(default)]
        rot: P3,
        #[serde(default = "plastic")]
        m: String,
        /// The top's size as a share of the bottom's, across and along.
        #[serde(default = "ones")]
        top: P2,
        #[serde(default)]
        both: bool,
    },
    /// A display with one page of the picture `readout`; it looks ahead (+z)
    /// until `rot` turns it.
    Screen {
        at: P3,
        size: P2,
        #[serde(default)]
        rot: P3,
        show: String,
        /// Width of its frame.
        #[serde(default = "edge_r")]
        edge: f64,
        #[serde(default)]
        both: bool,
    },
    Blob {
        at: P3,
        size: P3,
        #[serde(default = "round")]
        pow: f64,
        #[serde(default)]
        rot: P3,
        #[serde(default = "plastic")]
        m: String,
        #[serde(default = "eight")]
        n: usize,
        #[serde(default)]
        both: bool,
    },
    /// Turned about its own X axis: [x, radius] from end to end.
    Lathe {
        at: P3,
        p: Vec<P2>,
        #[serde(default)]
        rot: P3,
        #[serde(default = "steel")]
        m: String,
        #[serde(default = "twenty")]
        n: usize,
        /// Only from this angle to that one, in degrees from its own up
        /// towards its own front: half a fairing, a sector of a shell.
        #[serde(default)]
        arc: Option<P2>,
        #[serde(default)]
        both: bool,
    },
    /// Rounded rectangles joined one to the next: middle, size, corner.
    Loft {
        /// [x, y, z, width, height, corner radius]
        s: Vec<Vec<f64>>,
        /// The way the sections look: `x`, `y` or `z`.
        #[serde(default = "axis_z")]
        along: String,
        #[serde(default = "plastic")]
        m: String,
        #[serde(default)]
        smooth: usize,
        /// Steps round each corner; 3 by itself, more for large round ones.
        #[serde(default)]
        n: usize,
        #[serde(default)]
        both: bool,
    },
    /// A sheet between four corners, with a thickness; `round`: the radius
    /// of its corners. With `row` it goes through a net of points, so many
    /// side by side: bent plates, funnels, bands round a drum, heaps.
    /// Without a thickness it has an upper side only.
    Sheet {
        p: Vec<P3>,
        #[serde(default)]
        row: usize,
        #[serde(default = "sheet_t")]
        thick: f64,
        #[serde(default)]
        bulge: f64,
        #[serde(default)]
        round: f64,
        #[serde(default = "plastic")]
        m: String,
        #[serde(default)]
        both: bool,
    },
    Lamp {
        c: String,
        /// The way it shines.
        dir: P3,
        #[serde(default = "lamp_d")]
        depth: f64,
        #[serde(default = "lens")]
        cover: String,
        #[serde(default = "gloss")]
        house: String,
        #[serde(default)]
        items: Vec<Item>,
        /// It stands free in a wider opening: it gets walls outside too.
        #[serde(default)]
        shell: bool,
        #[serde(default)]
        on: Option<String>,
        #[serde(default = "yes")]
        both: bool,
    },
    Grille {
        c: String,
        #[serde(default = "front")]
        dir: P3,
        /// hex, slats, louvres, bars, mesh, cells, none (a recess, of `m`),
        /// frame (nothing but its frame)
        #[serde(default = "hex")]
        style: String,
        /// Size of a cell, or distance between bars.
        #[serde(default = "cell")]
        size: f64,
        #[serde(default = "thin")]
        w: f64,
        /// How deep the bars are, and how far behind the surface they lie.
        #[serde(default = "bar_d")]
        d: f64,
        #[serde(default = "set_back")]
        back: f64,
        /// How far the dark behind the bars goes in: less above a wheel.
        #[serde(default = "room")]
        room: f64,
        /// Degrees that louvres are turned.
        #[serde(default)]
        turn: f64,
        #[serde(default = "gloss")]
        m: String,
        /// A frame of this width round it.
        #[serde(default)]
        frame: f64,
        #[serde(default = "gloss")]
        frame_m: String,
        #[serde(default)]
        on: Option<String>,
        #[serde(default = "yes")]
        both: bool,
    },
    /// A door mirror: its middle, size, and where its arm meets the body.
    Mirror {
        at: P3,
        size: P3,
        foot: P3,
        #[serde(default = "paint")]
        m: String,
        /// Slim, as on race cars.
        #[serde(default)]
        slim: bool,
    },
    /// A door handle at (z, y): `pull`, `flush` or `bar`.
    Handle {
        at: P2,
        #[serde(default = "pull")]
        style: String,
        #[serde(default = "paint")]
        m: String,
        #[serde(default = "handle_l")]
        l: f64,
        #[serde(default)]
        on: Option<String>,
    },
    /// A wiper resting on the glass: foot and tip as (x, z).
    Wiper {
        foot: P2,
        tip: P2,
        #[serde(default)]
        blade: f64,
        #[serde(default)]
        on: Option<String>,
    },
    /// A wing across the vehicle.
    Wing {
        at: P3,
        span: f64,
        chord: f64,
        #[serde(default)]
        angle: f64,
        #[serde(default = "thick")]
        thick: f64,
        /// How far the ends hang down (below zero) or rise.
        #[serde(default)]
        sweep: f64,
        #[serde(default)]
        plate: P2,
        /// Feet: x of the uprights and the height they stand on.
        #[serde(default)]
        feet: Vec<P3>,
        #[serde(default)]
        flap: bool,
        /// Its ends are round over so many metres.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tip: Option<f64>,
        #[serde(default = "carbon")]
        m: String,
        #[serde(default = "carbon")]
        plate_m: String,
    },
    /// An aerofoil carried along a line from the middle outwards: wing
    /// elements, vanes. It leans with the line, so its end may turn up.
    Blade {
        /// [x, y, z, chord, angle, thickness]: the middle of the chord, and
        /// how far the tail is lifted, in degrees.
        s: Vec<Vec<f64>>,
        #[serde(default = "carbon")]
        m: String,
        #[serde(default)]
        both: bool,
    },
    Exhaust {
        at: P3,
        r: f64,
        #[serde(default = "tip_l")]
        l: f64,
        /// Width as a share of the height.
        #[serde(default = "one")]
        wide: f64,
        #[serde(default)]
        rot: P3,
        #[serde(default = "chrome")]
        m: String,
        #[serde(default = "yes")]
        both: bool,
    },
    Plate {
        at: P3,
        #[serde(default)]
        rot: P3,
        text: String,
        #[serde(default = "plate_size")]
        size: P2,
        #[serde(default)]
        both: bool,
        /// A black block behind it, this deep, that fills up to the body.
        #[serde(default)]
        plinth: f64,
        /// It lies on the body at this place, wherever that is along z.
        #[serde(default)]
        seat: bool,
    },
    /// A plate cut to an outline, `[a, b]` or `[a, b, corner radius]` as seen
    /// from `v`: frames, gussets, booms, armour, the sides of a bucket.
    Slab {
        p: Vec<Vec<f64>>,
        #[serde(default)]
        v: Side,
        /// Where its middle lies on the way through it: x seen from the
        /// side, y from the top, z from the front.
        #[serde(default)]
        at: f64,
        #[serde(default = "sheet_t")]
        thick: f64,
        /// Radius of its edges.
        #[serde(default = "slab_r")]
        r: f64,
        /// Size of its quads.
        #[serde(default = "slab_q")]
        q: f64,
        /// Which four points are the corners of its grid; the sharpest when
        /// it does not say.
        #[serde(default)]
        c: Vec<usize>,
        /// Holes that go through: `[a, b, radius]`.
        #[serde(default)]
        holes: Vec<Vec<f64>>,
        #[serde(default = "steel")]
        m: String,
        #[serde(default)]
        both: bool,
    },
    /// Raised letters. Drawn on a master from a side, at two of its
    /// coordinates, or in space with `at3` and `rot`.
    Text {
        text: String,
        #[serde(default)]
        v: Side,
        #[serde(default)]
        at: P2,
        #[serde(default)]
        at3: Option<P3>,
        #[serde(default)]
        rot: P3,
        h: f64,
        #[serde(default = "stroke")]
        w: f64,
        /// How wide its letters are; 1 is wide, 0.7 narrow.
        #[serde(default = "whole")]
        wide: f64,
        #[serde(default = "raise")]
        d: f64,
        /// Printed instead of raised: a few quads for a letter.
        #[serde(default)]
        flat: bool,
        #[serde(default = "chrome")]
        m: String,
        #[serde(default)]
        on: Option<String>,
        #[serde(default)]
        both: bool,
    },
    /// A disc or a ring of foil laid on a master; `r`: inner and outer
    /// radius.
    Decal {
        #[serde(default)]
        v: Side,
        at: P2,
        r: P2,
        #[serde(default = "foil")]
        d: f64,
        #[serde(default = "gloss")]
        m: String,
        #[serde(default)]
        on: Option<String>,
        #[serde(default)]
        both: bool,
    },
    /// The underside: height, front and rear end, half width.
    Floor {
        y: f64,
        ends: P2,
        x: f64,
        #[serde(default)]
        fins: usize,
    },
    /// A seat by itself (open vehicles, race cars).
    Seat {
        at: P3,
        #[serde(default = "sport")]
        style: String,
        #[serde(default = "leather")]
        m: String,
        #[serde(default = "leather2")]
        m2: String,
        #[serde(default)]
        both: bool,
    },
    /// Parts drawn once and put up many times: `n` times along each way,
    /// `step` apart; and `round` times about `axis`.
    Group {
        parts: Vec<Part>,
        #[serde(default)]
        at: P3,
        #[serde(default)]
        rot: P3,
        #[serde(default = "one")]
        scale: f64,
        #[serde(default = "once")]
        n: [usize; 3],
        #[serde(default)]
        step: P3,
        #[serde(default)]
        round: usize,
        #[serde(default = "up")]
        axis: P3,
        #[serde(default)]
        both: bool,
        /// Drawn on the left, put up on the right alone: its mirror image.
        #[serde(default)]
        flip: bool,
    },
    /// A wheel in its own measures, for what has no axle: landing gear,
    /// bikes, trailers. It looks to the left.
    Wheel {
        at: P3,
        r: f64,
        w: f64,
        rim: f64,
        #[serde(default)]
        rot: P3,
        /// One of `wheels`.
        #[serde(default)]
        wheel: String,
        #[serde(default)]
        disc: f64,
        #[serde(default)]
        both: bool,
    },
    /// A railing along points: posts, and `rails` bars between them.
    Rail {
        p: Vec<P3>,
        #[serde(default = "rail_h")]
        h: f64,
        #[serde(default = "rail_r")]
        r: f64,
        #[serde(default = "rail_step")]
        step: f64,
        #[serde(default = "three")]
        rails: usize,
        #[serde(default = "yes")]
        lin: bool,
        /// Which way the posts stand.
        #[serde(default = "up")]
        up: P3,
        #[serde(default = "tone")]
        m: String,
        #[serde(default)]
        both: bool,
    },
    /// Two uprights from `from` to `to` with rungs between; `out` is where
    /// one stands who climbs it.
    Ladder {
        from: P3,
        to: P3,
        #[serde(default = "ladder_w")]
        w: f64,
        #[serde(default = "rail_r")]
        r: f64,
        #[serde(default = "rung")]
        step: f64,
        #[serde(default = "front")]
        out: P3,
        /// Hoops round whoever climbs it.
        #[serde(default)]
        cage: bool,
        #[serde(default = "tone")]
        m: String,
        #[serde(default)]
        both: bool,
    },
    /// The hull of a ship master, with its deck, transom and railing.
    Hull {
        /// The master of kind `ship`.
        on: String,
        #[serde(default = "paint")]
        m: String,
        /// Below the water, and the stripe at it.
        #[serde(default = "tone4")]
        under: String,
        #[serde(default = "tone2")]
        boot: String,
        #[serde(default = "tone1")]
        deck: String,
        /// The inner side of its bulwark or cockpit, and the edge on top of
        /// it; empty: like the side.
        #[serde(default)]
        wall: String,
        #[serde(default)]
        cap: String,
        /// Where it has a deck of its own, [from z, to z]; empty: everywhere.
        #[serde(default)]
        decks: Vec<P2>,
        /// Railings along the side's edge: [from z, to z].
        #[serde(default)]
        rails: Vec<P2>,
        #[serde(default = "rail_h")]
        rail_h: f64,
        #[serde(default = "tone1")]
        rail_m: String,
    },
    House(House),
    /// Something filled: a pillow, a cushion, a mattress, a soft panel.
    Pillow(crate::parts::cloth::Pillow),
    /// Cloth laid over something or hung up: quilt, throw, towel, curtain.
    Drape(crate::parts::cloth::Drape),
    /// A wall of a building or a plane of its roof, with openings.
    Wall(crate::parts::wall::Wall),
    /// A moulding along the walls: cornice, plinth, gutter, skirting.
    Mold(crate::parts::wall::Mold),
    /// A frame round an opening, and what fills it: windows, panes, panels.
    Rim(crate::parts::wall::Rim),
    /// Grown stone: boulders, blocks, beds, basalt, pebbles, cliffs, arches,
    /// heaps.
    Rock(crate::parts::rock::Rock),
    /// The same parts at many places, `[x, y, z, yaw]`. More than eight of
    /// them share their places in the pictures.
    Many {
        parts: Vec<Part>,
        at: Vec<[f64; 4]>,
        #[serde(default = "one")]
        scale: f64,
    },
    /// A piece of an aircraft (`air.rs`): `i` says which.
    Air(crate::air::Air),
    /// Parts put up along a line, upright on the place each stands on. On a
    /// master, seen from `v`: on a wall z looks out of it, on a deck y does
    /// and z looks forward. In space: y is `up`, x runs along the line, z
    /// looks to its right.
    Along {
        parts: Vec<Part>,
        p: Vec<Vec<f64>>,
        #[serde(default)]
        v: Option<Side>,
        #[serde(default)]
        on: Option<String>,
        /// How many, or how far apart.
        #[serde(default)]
        n: usize,
        #[serde(default = "one")]
        step: f64,
        #[serde(default)]
        lin: bool,
        #[serde(default = "up")]
        up: P3,
        #[serde(default)]
        both: bool,
    },
    /// A round lamp by itself, with its case, ring, glass and mirror.
    Spot(crate::parts::spot::Spot),
    /// A frame along a panel's borders, as round an open car's windscreen.
    Surround(crate::parts::onto::Surround),
    /// Slats over a sloping window.
    Slats(crate::parts::onto::Slats),
    /// The net behind a race car's side window.
    Net(crate::parts::onto::Net),
    /// A small wing that grows out of the body.
    Fin(crate::parts::onto::Fin),
    /// A lip that grows out of the body: a boot's ducktail.
    Lip(crate::parts::onto::Lip),
    /// A rise along a line on the body: a hump behind a headrest, a tail fin.
    Hump(crate::parts::onto::Hump),
    /// A piece of a motorcycle, a scooter or a bicycle.
    Cycle(crate::parts::cycle::Cycle),
    /// A wheel that is carried along: its middle, and which axle's wheel.
    /// It looks to the left until `rot` turns it.
    Spare {
        at: P3,
        #[serde(default)]
        rot: P3,
        #[serde(default)]
        axle: usize,
        #[serde(default)]
        both: bool,
    },
    Steering {
        at: P3,
        #[serde(default = "tilt")]
        tilt: f64,
        #[serde(default = "wheel_r")]
        r: f64,
        #[serde(default)]
        race: bool,
    },
}

/// A layer of a livery, painted into the colour picture.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Layer {
    /// Seen from: `s`, `t`, `f`, `r`; left out: from everywhere.
    pub v: Option<Side>,
    pub color: String,
    /// An area.
    pub area: Vec<P2>,
    /// A line of width `w`.
    pub p: Vec<P2>,
    pub w: f64,
    /// Letters: text, place of the lower left corner, height, stroke.
    pub text: String,
    pub at: P2,
    pub h: f64,
    pub lean: f64,
    /// Letters turned by so many degrees, against the clock as seen from the
    /// left; on the right side the other way, so that both are alike.
    pub turn: f64,
    /// A disc round `at`.
    pub disc: f64,
    /// Checks of this size within the area.
    pub check: f64,
    /// Stripes within the area: width and slant in degrees.
    pub stripe: P2,
    /// Camouflage within the area, or everywhere: size of the patches, share
    /// of the surface they cover, and any number to vary them.
    pub camo: P3,
    /// Splinters with straight edges instead of clouds, drawn out this way;
    /// as many times longer as the arrow is long.
    pub shard: P3,
    /// Its edge is blurred this wide.
    pub soft: f64,
    /// How strongly it covers what is under it: 1 (or left out) wholly.
    pub share: f64,
    /// Made of squares this large.
    pub pixel: f64,
    /// A star with this many points, `disc` its radius.
    pub star: usize,
    /// Only on one side: 1 left, -1 right.
    pub only: f64,
    /// Only between these two along the look: z seen from the front or the
    /// back, y seen from above, x from the middle seen from a side.
    pub depth: P2,
    /// Seen from below instead: the lower side of wings and a belly.
    pub under: bool,
    /// Letters on top are read from behind instead, as on a wing.
    pub aft: bool,
    /// Which material it lies on (paint by default).
    pub on: String,
    /// Metal shine and roughness of the layer are the paint's own.
    pub lin: bool,
    /// Whole quads get this material instead of a colour in the picture:
    /// sharp from ever so near. The area's edges have to run along guides.
    pub m: String,
    /// And only on these panels.
    pub panels: Vec<String>,
}

/// How used a vehicle is. What is left out follows from its category: little
/// on cars, much on ships, tanks and work machines.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Wear {
    /// Times all of the shares below: 0 is fresh from the factory, 1 (or left
    /// out) as usual for its category.
    pub level: Option<f64>,
    /// Each 0 to 1. A film of road dirt and dust.
    pub film: Option<f64>,
    /// Dark dirt in corners and joints.
    pub grime: Option<f64>,
    /// Streaks below everything water runs off; along the wind on aircraft.
    pub streaks: Option<f64>,
    pub rust: Option<f64>,
    /// Paint gone from edges, chips from stones.
    pub chips: Option<f64>,
    /// Bleached and dull where the sun falls, and uneven all over.
    pub fade: Option<f64>,
    /// Scratches and smears.
    pub scuffs: Option<f64>,
    /// Behind exhausts, engines and the places in `smoke`.
    pub soot: Option<f64>,
    /// Materials that never rust nor let rust run over them, being light metal
    /// or plastic: the aircraft on a carrier, a boat of glass fibre.
    pub alloy: Vec<String>,
    /// The colours of its dirt, and of what is under its paint: "#rrggbb".
    pub dirt: String,
    pub primer: String,
    /// Any number: the same wear in other places.
    pub seed: f64,
    /// Smoke that blackens what is near: x, y, z, its way x, y, z, how wide
    /// the outlet is, how far it reaches.
    pub smoke: Vec<[f64; 8]>,
    pub marks: Vec<Mark>,

    /// It is a building and has stood in the rain for years: `streaks`,
    /// `soot`, `grime`, `rust`, `fade`, `film` and `chips` are then those of a
    /// house, and there are these besides, each 0 to 1.
    pub house: bool,
    /// Uneven all over: clouds of lighter and darker, warmer and colder.
    pub tone: Option<f64>,
    /// Damp and splashed earth at the foot of its walls.
    pub damp: Option<f64>,
    /// Moss and lichen on what looks up and dries late.
    pub moss: Option<f64>,
    /// White bloom that dries out of brick and stone.
    pub salt: Option<f64>,
    pub cracks: Option<f64>,
    /// Places mended with something newer.
    pub patches: Option<f64>,
    /// Materials that crack: plaster, concrete.
    pub brittle: Vec<String>,
    /// Materials that stay as they are: cloth, leaves.
    pub spare: Vec<String>,
    /// What colours the water that runs off it: a material, and `rust`,
    /// `copper` or `lead`.
    pub bleeds: Vec<(String, String)>,
    /// How high the ground lies at its foot.
    pub foot: f64,
    /// It has a road: what traffic, frost and repairs left of its asphalt.
    pub road: Option<RoadWear>,
}

/// What years of traffic leave of asphalt: of all that looks up and whose
/// skin is `asphalt`, `asphalt_fine`, `asphalt_coarse` or `road_paint`. With
/// 0 for the first five values it is as new.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RoadWear {
    /// Each 0 to 1. Uneven and bleached, darker where wheels roll, its paint
    /// worn off there.
    pub age: f64,
    /// Along its joints, across its lanes, crazed under the wheels.
    pub cracks: f64,
    /// How many of the long cracks were filled with bitumen.
    pub sealed: f64,
    /// Places that were dug up and mended.
    pub patches: f64,
    /// Sand along its edges and in its cracks.
    pub dirt: f64,
    /// Any number: all of it in other places.
    pub seed: f64,
    /// The middles of its lanes as one drives, seen from above (x, z), and
    /// how wide a lane is.
    pub lanes: Vec<Vec<P2>>,
    pub lane: f64,
    /// Where two strips of asphalt meet.
    pub joints: Vec<Vec<P2>>,
    /// Kerbs or verges: where it ends.
    pub edges: Vec<Vec<P2>>,
}

impl Default for RoadWear {
    fn default() -> Self {
        RoadWear {
            age: 0.5,
            cracks: 0.35,
            sealed: 0.25,
            patches: 0.35,
            dirt: 0.5,
            seed: 0.0,
            lanes: Vec::new(),
            lane: 3.25,
            joints: Vec::new(),
            edges: Vec::new(),
        }
    }
}

/// Marks on what looks up: decks, ramps, roofs, load beds.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Mark {
    /// `skid` (black rubber), `oil`, `scorch`, `rust`, or `walk` (worn by
    /// feet).
    pub t: String,
    /// Along this way, seen from above (x, z): for tyres the way they roll.
    pub p: Vec<P2>,
    /// Or round this place, and how large.
    pub at: P3,
    pub r: f64,
    /// How many of them, strewn this far to all sides.
    pub n: usize,
    pub spread: f64,
    /// Width of one tyre or path, and between the two wheels of an axle (0:
    /// one wheel).
    pub w: f64,
    pub track: f64,
    /// How far they swerve.
    pub bend: f64,
    /// How dark.
    pub k: f64,
    /// Only between these heights.
    pub y: P2,
}

impl Default for Mark {
    fn default() -> Self {
        Mark {
            t: "skid".into(),
            p: Vec::new(),
            at: [0.0; 3],
            r: 0.4,
            n: 1,
            spread: 0.0,
            w: 0.25,
            track: 0.0,
            bend: 0.0,
            k: 0.5,
            y: [0.0; 2],
        }
    }
}

fn one() -> f64 {
    1.0
}
fn rail_h() -> f64 {
    1.0
}
fn rail_r() -> f64 {
    0.018
}
fn rail_step() -> f64 {
    1.5
}
fn three() -> usize {
    3
}
fn ladder_w() -> f64 {
    0.42
}
fn rung() -> f64 {
    0.3
}
fn once() -> [usize; 3] {
    [1; 3]
}
fn ones() -> P2 {
    [1.0, 1.0]
}
fn yes() -> bool {
    true
}
fn strip_w() -> f64 {
    0.012
}
fn strip_h() -> f64 {
    0.006
}
fn edge_r() -> f64 {
    0.006
}
fn up() -> P3 {
    [0.0, 1.0, 0.0]
}
fn ten() -> usize {
    10
}
fn eight() -> usize {
    8
}
fn twenty() -> usize {
    24
}
fn round() -> f64 {
    2.0
}
fn sheet_t() -> f64 {
    0.008
}
fn slab_r() -> f64 {
    0.003
}
fn slab_q() -> f64 {
    0.10
}
fn lamp_d() -> f64 {
    0.12
}
fn cell() -> f64 {
    0.03
}
fn thin() -> f64 {
    0.004
}
fn bar_d() -> f64 {
    0.012
}
fn set_back() -> f64 {
    0.02
}
fn room() -> f64 {
    0.05
}
fn handle_l() -> f64 {
    0.2
}
fn thick() -> f64 {
    0.03
}
fn tip_l() -> f64 {
    0.14
}
fn plate_size() -> P2 {
    [0.52, 0.112]
}
fn whole() -> f64 {
    1.0
}
fn stroke() -> f64 {
    0.16
}
fn foil() -> f64 {
    0.0006
}
fn raise() -> f64 {
    0.003
}
fn tilt() -> f64 {
    24.0
}
fn wheel_r() -> f64 {
    0.182
}
fn front() -> P3 {
    [0.0, 0.0, 1.0]
}
macro_rules! words {
    ($($f:ident = $t:literal),*) => { $(fn $f() -> String { $t.into() })* };
}
words!(
    gloss = "gloss",
    tone = "tone1",
    tone1 = "tone1",
    tone2 = "tone2",
    tone4 = "tone4",
    plastic = "plastic",
    steel = "steel",
    paint = "paint",
    chrome = "chrome",
    carbon = "carbon",
    lens = "lens",
    hex = "hex",
    pull = "pull",
    axis_z = "z",
    sport = "sport",
    leather = "leather",
    leather2 = "leather2"
);
