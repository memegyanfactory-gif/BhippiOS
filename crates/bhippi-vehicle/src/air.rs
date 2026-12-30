//! What aircraft are made of, as a settings file says it: `air` is a list of
//! hulls, wings, windows, doors, canopies, gear, engines, rotors, cockpits.
//! Each becomes curves, panels, parts and moving nodes before anything is
//! modelled ([`expanded`]). The same pieces can stand in a node's parts as
//! `{"t": "air", "i": "..."}`; their shapes are in `parts/air`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::math::*;
use crate::spec::*;

mod grow;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "i", rename_all = "lowercase", deny_unknown_fields)]
pub enum Air {
    Hull(Hull),
    Row(Row),
    Lid(Lid),
    Vent(Vent),
    Canopy(Canopy),
    Foil(Foil),
    Prop(Prop),
    Rotor(Rotor),
    Nacelle(Nacelle),
    Nozzle(Nozzle),
    Fan(Fan),
    Gear(Gear),
    Pit(Pit),
    Seat(Eject),
    Cabin(Rows),
    Store(Store),
    Light(Light),
    Duct(Duct),
    Aerial(Aerial),
    Lining(Lining),
    Shelf(Shelf),
    // Made by the others.
    End(End),
    Walls(Walls),
    Reveal(Reveal),
    Whirl(Fan),
    Flap(Flap),
    Cover(Cover),
    Pane(Pane),
    Door(Door),
    Bay(Bay),
    Wheel(Tyre),
    Leg(Leg),
    Link(Link),
    Blades(Rotor),
    Turning(Prop),
}

impl Loft {
    /// With its rounds worked out as sections: equal steps along the skin,
    /// the widest place in the middle.
    pub(crate) fn drawn(&self) -> Loft {
        if self.ovals.is_empty() {
            return self.clone();
        }
        let n = (self.n.max(5) / 2) * 2 + 1;
        let sections = (self.ovals.iter())
            .map(|o| {
                let get = |k: usize, or: f64| o.get(k).copied().unwrap_or(or);
                let (y, w, up) = (get(1, 0.0), get(2, 0.1), get(3, 0.1));
                let down = get(4, up);
                let quarter = |h: f64, full: f64| -> Vec<V> {
                    let e = 2.0 / full.max(0.4);
                    let p = (0..=160)
                        .map(|k| {
                            let a = f64::from(k) / 160.0 * std::f64::consts::FRAC_PI_2;
                            let (s, c) = (a.sin().max(0.0).powf(e), a.cos().max(0.0).powf(e));
                            v(w * s, y + h * c, 0.0)
                        })
                        .collect();
                    // From the middle to the widest place.
                    Line::new(p).even(n / 2)
                };
                let mut p = quarter(-down, get(6, 2.0));
                p.pop();
                p.extend(quarter(up, get(5, 2.0)).into_iter().rev());
                let k = p.len() - 1;
                p[0].x = 0.0;
                p[k].x = 0.0;
                let p = p.iter().map(|q| vec![q.x, q.y]).collect();
                LoftSection { z: get(0, 0.0), p, sharp: get(7, 0.0) }
            })
            .collect();
        Loft { sections, ovals: Vec::new(), ..self.clone() }
    }
}

fn body() -> String {
    "body".into()
}
fn paint() -> String {
    "paint".into()
}

/// The skin of a loft master, cut into panels by rings and by its lines.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Hull {
    /// Its panels are `n0a`, `n0b`, … `n1a`: rings from the front, lines
    /// from the bottom up.
    pub n: String,
    pub on: String,
    /// Where it is cut, from front to rear.
    pub rings: Vec<f64>,
    /// The loft's lines it is cut along, by number from the bottom; by
    /// itself the widest one.
    pub lines: Option<Vec<f64>>,
    pub m: String,
    pub q: f64,
    pub gap: f64,
    pub roll: P2,
    /// Gaps at the rings, and at the lines: `g`, or `j` for one piece; a
    /// third letter for its outer edges (`f`: they lie on another skin), a
    /// fourth for the first and the last ring (`f`, or `c` where a part
    /// follows), a fifth if the last one is otherwise.
    pub e: String,
    /// The front and the rear end are closed.
    pub cap: [bool; 2],
    /// What is different about single panels, by the name's end: `2b`.
    pub set: BTreeMap<String, Patch>,
    pub back: Option<String>,
}

impl Default for Hull {
    fn default() -> Self {
        Self {
            n: "f".into(),
            on: body(),
            rings: Vec::new(),
            lines: None,
            m: paint(),
            q: 0.045,
            gap: 0.0030,
            roll: [0.0016, 0.006],
            e: "gj".into(),
            cap: [false; 2],
            set: BTreeMap::new(),
            back: None,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Patch {
    pub m: Option<String>,
    pub q: Option<f64>,
    pub skip: bool,
    pub e: Option<String>,
    pub holes: Vec<HoleSpec>,
    pub guides: Vec<String>,
    pub rim: Option<(f64, String)>,
    pub lift: f64,
}

/// A row of windows (or of one) in a hull.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Row {
    pub n: String,
    /// The hull they are in, and which of its rows of panels.
    pub hull: String,
    pub row: String,
    /// The middle of the first (z, y), the step to the next, how many.
    pub at: P2,
    pub step: P2,
    pub count: usize,
    pub size: P2,
    pub r: f64,
    /// Those left out, from 0.
    pub skip: Vec<usize>,
    pub m: String,
    /// How far the pane lies behind the skin.
    pub back: f64,
    /// Leaning, in degrees.
    pub lean: f64,
    /// The smooth border round each, outside.
    pub frame: Option<String>,
}

impl Default for Row {
    fn default() -> Self {
        Self {
            n: "w".into(),
            hull: "f".into(),
            row: "b".into(),
            at: [0.0; 2],
            step: [-0.53, 0.0],
            count: 1,
            size: [0.24, 0.34],
            r: 0.09,
            skip: Vec::new(),
            m: "glass".into(),
            back: 0.010,
            lean: 0.0,
            frame: Some("paint".into()),
        }
    }
}

/// A door, a hatch, a gear door: a piece of the skin that opens.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Lid {
    pub n: String,
    /// What the page calls it; without a name it stays shut: a plate with
    /// its screws.
    pub name: String,
    /// The hull and the panel it is cut out of (found by itself).
    pub hull: String,
    pub panel: String,
    /// Seen from: `s`, `t`, `b` from below, or along the hull: `f`, `r`.
    pub v: String,
    /// Its middle (z, y), (x, z) or (x, y), its size, how round its corners
    /// are.
    pub at: P2,
    pub size: P2,
    pub r: f64,
    /// Or its outline.
    pub p: Vec<Vec<f64>>,
    /// The side it hangs on: `f`, `r`, `u`, `d`, or `i` and `o` for the one
    /// nearer to the middle or farther from it; `x` for two halves that
    /// open to both sides.
    pub hinge: String,
    /// How far it stands open, and how far it goes.
    pub open: f64,
    pub range: P2,
    /// It slides instead: this way.
    pub slide: Option<P3>,
    pub thick: f64,
    pub m: String,
    pub back: String,
    pub both: bool,
    pub gap: f64,
    /// A window in it: middle (as `at`), size, corners.
    pub pane: Option<[f64; 5]>,
    /// Or windows of any shape: their outlines, seen as `p` is.
    pub panes: Vec<Vec<Vec<f64>>>,
    /// The room behind it: how deep, and what its walls are made of.
    pub bay: Option<(f64, String)>,
    /// Which way the room goes in.
    pub dir: Option<P3>,
    /// Left out: only the opening is there.
    pub bare: bool,
    /// `l` or `r`: it is on that side alone, like an airliner's cargo doors.
    /// Its panel may not reach the middle.
    pub only: Option<String>,
}

impl Default for Lid {
    fn default() -> Self {
        Self {
            n: "lid".into(),
            name: String::new(),
            hull: "f".into(),
            panel: String::new(),
            v: "s".into(),
            at: [0.0; 2],
            size: [0.5, 0.5],
            r: 0.04,
            p: Vec::new(),
            hinge: "f".into(),
            open: 0.0,
            range: [0.0, 90.0],
            slide: None,
            thick: 0.03,
            m: paint(),
            back: "tone1".into(),
            both: true,
            gap: 0.004,
            pane: None,
            panes: Vec::new(),
            bay: None,
            dir: None,
            bare: false,
            only: None,
        }
    }
}

/// An opening with louvres, bars or a grid in it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Vent {
    pub n: String,
    pub hull: String,
    pub panel: String,
    /// Seen from: `s`, `t`, or `b` from below.
    pub v: String,
    pub at: P2,
    pub size: P2,
    pub r: f64,
    /// Or its outline.
    pub p: Vec<Vec<f64>>,
    /// Leaning, in degrees.
    pub lean: f64,
    /// A grille's: `louvres`, `slats`, `bars`, `mesh`, `hex`, `cells`.
    pub style: String,
    /// How far its bars are apart, how thick and how deep they are, how far
    /// they are turned, how far behind the skin they lie.
    pub step: f64,
    pub w: f64,
    pub d: f64,
    pub turn: f64,
    pub back: f64,
    pub m: String,
    pub both: bool,
}

impl Default for Vent {
    fn default() -> Self {
        Self {
            n: "vent".into(),
            hull: "f".into(),
            panel: String::new(),
            v: "s".into(),
            at: [0.0; 2],
            size: [0.3, 0.15],
            r: 0.02,
            p: Vec::new(),
            lean: 0.0,
            style: "louvres".into(),
            step: 0.03,
            w: 0.0025,
            d: 0.02,
            turn: 35.0,
            back: 0.004,
            m: "tone2".into(),
            both: true,
        }
    }
}

/// A canopy that rises from its sill on the fuselage.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Canopy {
    pub n: String,
    pub on: String,
    /// The fuselage's panel under it, which gets the opening.
    pub hull: String,
    pub panel: String,
    /// Half the sill seen from above: x, z from the front to the rear.
    pub sill: Vec<P2>,
    /// Its middle line: z, y.
    pub top: Vec<P2>,
    /// How full its sections are above (2 is round), and how far they swell
    /// out over the sill.
    pub full: f64,
    pub swell: f64,
    /// Where its frames are, and which of the parts between open.
    pub frames: Vec<f64>,
    pub opens: Vec<usize>,
    /// Hinge: y, z; degrees. Or it slides back this far.
    pub hinge: P2,
    pub range: P2,
    pub slide: f64,
    /// It hangs on its side instead (1 left, -1 right).
    pub side: f64,
    pub open: f64,
    pub m: String,
    /// Parts of metal instead of glass, by number.
    pub solid: Vec<usize>,
    pub frame_m: String,
    pub wide: f64,
    pub q: f64,
    /// How deep the opening's walls go down.
    pub deep: f64,
    /// A wavy cord under the glass that breaks it when the seat goes up.
    pub cord: bool,
    /// Mirrors behind the front frame of the part that opens: 1 or 3.
    pub mirrors: usize,
}

impl Default for Canopy {
    fn default() -> Self {
        Self {
            n: "can".into(),
            on: body(),
            hull: "f".into(),
            panel: String::new(),
            sill: Vec::new(),
            top: Vec::new(),
            full: 2.2,
            swell: 0.0,
            frames: Vec::new(),
            opens: Vec::new(),
            hinge: [0.0; 2],
            range: [0.0, 40.0],
            slide: 0.0,
            side: 0.0,
            open: 0.0,
            m: "canopy".into(),
            solid: Vec::new(),
            frame_m: paint(),
            wide: 0.045,
            q: 0.05,
            deep: 0.12,
            cord: false,
            mirrors: 0,
        }
    }
}

/// A wing, a fin, a tailplane.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Foil {
    pub n: String,
    /// From the root outwards: x, y, z of the leading edge, chord, thickness
    /// (share of the chord), twist, camber.
    pub s: Vec<Vec<f64>>,
    /// `naca`, `sym`, `thin`, `super`, `lift`, `flat`.
    pub shape: String,
    /// Smooth through its stations instead of straight between them.
    pub smooth: bool,
    pub m: String,
    /// Its lower side.
    pub m2: Option<String>,
    /// What its leading edge is made of, and how wide that is (share of the
    /// chord).
    pub edge: Option<(f64, String)>,
    pub both: bool,
    /// Panel lines: shares of the span, shares of the chord; their width.
    pub ribs: Vec<f64>,
    pub spars: Vec<f64>,
    pub line: f64,
    pub q: f64,
    /// `round`, `square`, `sharp`.
    pub tip: String,
    /// The master it stands on, and how wide the fillet to it is.
    pub root: Option<String>,
    pub fillet: f64,
    /// What the fillet is made of, if not of the wing's own material.
    pub fillet_m: Option<String>,
    pub surf: Vec<Surf>,
    /// Openings in its skin with their covers: gear doors, spoilers.
    pub lids: Vec<Hatch>,
    /// Fairings of the flap tracks: share of the span, length, height.
    pub tracks: Vec<P3>,
    /// Lights at the tip.
    pub nav: bool,
    /// Static wicks: how many on the trailing edge, from which share out.
    pub wicks: Option<(usize, f64)>,
    /// Lines drawn on its skin: from (span, chord) to (span, chord), and 1
    /// above or -1 below.
    pub marks: Vec<[f64; 5]>,
}

impl Default for Foil {
    fn default() -> Self {
        Self {
            n: "wing".into(),
            s: Vec::new(),
            shape: "naca".into(),
            smooth: false,
            m: paint(),
            m2: None,
            edge: None,
            both: true,
            ribs: Vec::new(),
            spars: Vec::new(),
            line: 0.0032,
            q: 0.22,
            tip: "round".into(),
            root: None,
            fillet: 0.0,
            fillet_m: None,
            surf: Vec::new(),
            lids: Vec::new(),
            tracks: Vec::new(),
            nav: false,
            wicks: None,
            marks: Vec::new(),
        }
    }
}

/// A moving surface: a flap, an aileron, a slat, a rudder.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Surf {
    pub n: String,
    pub name: String,
    /// Shares of the span it reaches over, and where it is cut off from the
    /// chord, inside and outside.
    pub a: P2,
    pub c: P2,
    /// It is in front instead: a slat, a leading edge that droops.
    pub lead: bool,
    /// Degrees; the trailing edge goes down (a slat's front too).
    pub range: P2,
    /// How far its hinge lies under the wing (share of the chord).
    pub low: f64,
    pub m: Option<String>,
    pub gap: f64,
}

impl Default for Surf {
    fn default() -> Self {
        Self {
            n: "flap".into(),
            name: "Flap".into(),
            a: [0.1, 0.6],
            c: [0.75, 0.75],
            lead: false,
            range: [-20.0, 30.0],
            low: 0.0,
            m: None,
            gap: 0.006,
        }
    }
}

/// A piece of a foil's skin that opens: a gear door, a spoiler, an air brake.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Hatch {
    pub n: String,
    /// Without a name there is no cover: only the opening.
    pub name: String,
    /// Shares of the span and of the chord it reaches over.
    pub a: P2,
    pub c: P2,
    /// In the upper side: a spoiler.
    pub top: bool,
    /// The side it hangs on: `f`, `r`, or `i` and `o` for the end nearer to
    /// the root or to the tip.
    pub hinge: String,
    /// How far it stands open, and how far it goes.
    pub open: f64,
    pub range: P2,
    /// So many side by side that move together.
    pub count: usize,
    pub thick: f64,
    /// How deep the room behind it is, what it is made of, and which of its
    /// walls are there.
    pub deep: f64,
    pub room: String,
    pub walls: String,
    pub m: Option<String>,
    pub back: String,
    pub gap: f64,
    /// What folds into the room behind it: found by itself.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stowed: Vec<Stowed>,
}

impl Default for Hatch {
    fn default() -> Self {
        Self {
            n: "hatch".into(),
            name: String::new(),
            a: [0.1, 0.3],
            c: [0.3, 0.5],
            top: false,
            hinge: "f".into(),
            open: 0.0,
            range: [0.0, 80.0],
            count: 1,
            thick: 0.016,
            deep: 0.2,
            room: "tone1".into(),
            walls: "frio".into(),
            m: None,
            back: "tone1".into(),
            gap: 0.003,
            stowed: Vec::new(),
        }
    }
}

/// The cover of one of a foil's openings.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Cover {
    pub of: Foil,
    pub k: usize,
}

/// One moving surface of a foil.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Flap {
    pub of: Foil,
    pub k: usize,
}

/// A propeller and its spinner, looking forward.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Prop {
    pub n: String,
    pub name: String,
    pub at: P3,
    pub rot: P3,
    pub r: f64,
    pub blades: usize,
    pub chord: f64,
    /// Degrees at three quarters of the radius.
    pub pitch: f64,
    /// `metal`, `paddle`, `scimitar`, `wood`, `fan`.
    pub style: String,
    /// Radius and length of the spinner.
    pub spinner: P2,
    pub m: String,
    /// The blades' tips.
    pub tip: String,
    pub cone: String,
    /// 1: turns to the right seen from behind; -1 the other way.
    pub way: f64,
    pub both: bool,
}

impl Default for Prop {
    fn default() -> Self {
        Self {
            n: "prop".into(),
            name: "Propeller".into(),
            at: [0.0; 3],
            rot: [0.0; 3],
            r: 0.95,
            blades: 3,
            chord: 0.17,
            pitch: 22.0,
            style: "metal".into(),
            spinner: [0.16, 0.30],
            m: "tone2".into(),
            tip: "tone3".into(),
            cone: paint(),
            way: 1.0,
            both: false,
        }
    }
}

/// A helicopter's rotor. Its axis is up; `rot` turns it over.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rotor {
    pub n: String,
    pub name: String,
    /// The middle of its hub.
    pub at: P3,
    pub rot: P3,
    pub r: f64,
    pub blades: usize,
    pub chord: f64,
    pub twist: f64,
    /// How far the tips hang down while it stands.
    pub droop: f64,
    /// `star`, `plate`, `teeter`, `tail`.
    pub hub: String,
    /// `square`, `swept`, `paddle`.
    pub tip: String,
    pub m: String,
    pub tip_m: String,
    pub hub_m: String,
    /// The hub's size, and the mast's length down to the roof.
    pub size: f64,
    pub mast: f64,
    pub swash: bool,
    /// Turns a second at full speed.
    pub speed: f64,
    pub way: f64,
    /// Turned round the axis as it stands, in degrees.
    pub phase: f64,
    pub both: bool,
}

impl Default for Rotor {
    fn default() -> Self {
        Self {
            n: "rotor".into(),
            name: "Main rotor".into(),
            at: [0.0; 3],
            rot: [0.0; 3],
            r: 7.0,
            blades: 4,
            chord: 0.5,
            twist: -9.0,
            droop: 0.25,
            hub: "star".into(),
            tip: "swept".into(),
            m: "tone2".into(),
            tip_m: "tone3".into(),
            hub_m: "steel".into(),
            size: 1.0,
            mast: 0.6,
            swash: true,
            speed: 4.5,
            way: 1.0,
            phase: 0.0,
            both: false,
        }
    }
}

/// A turbofan in its cowling.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Nacelle {
    pub n: String,
    /// The middle of its lip, its largest radius, its length.
    pub at: P3,
    pub r: f64,
    pub l: f64,
    /// Degrees: nose up, nose in.
    pub rot: P3,
    pub blades: usize,
    /// How flat its lower side is, how much the lip droops.
    pub flat: f64,
    pub droop: f64,
    pub m: String,
    pub lip: String,
    /// `mixed`: one long nozzle; `split`: the core stands out behind.
    pub kind: String,
    pub chevrons: usize,
    /// The pylon: from the cowl up (or in) to these two places on the wing:
    /// front and rear end of its upper edge, how thick it is.
    pub pylon: Vec<P3>,
    pub thick: f64,
    pub both: bool,
    pub name: String,
}

impl Default for Nacelle {
    fn default() -> Self {
        Self {
            n: "engine".into(),
            at: [0.0; 3],
            r: 1.0,
            l: 3.4,
            rot: [0.0; 3],
            blades: 22,
            flat: 0.05,
            droop: 3.0,
            m: paint(),
            lip: "satin".into(),
            kind: "split".into(),
            chevrons: 0,
            pylon: Vec::new(),
            thick: 0.30,
            both: true,
            name: "Fan".into(),
        }
    }
}

/// The nozzle of a jet with an afterburner, looking back.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Nozzle {
    pub n: String,
    /// The middle of its front end.
    pub at: P3,
    pub rot: P3,
    /// Radius at its front end, at its lip; its length.
    pub r: f64,
    pub exit: f64,
    pub l: f64,
    pub petals: usize,
    pub m: String,
    pub inner: String,
    /// `round`, or `flat` with paddles above and below, `ring` without petals.
    pub kind: String,
    /// Width against height.
    pub wide: f64,
    /// How far in one can see.
    pub deep: f64,
    pub both: bool,
}

impl Default for Nozzle {
    fn default() -> Self {
        Self {
            n: "nozzle".into(),
            at: [0.0; 3],
            rot: [0.0; 3],
            r: 0.55,
            exit: 0.42,
            l: 0.75,
            petals: 15,
            m: "hot".into(),
            inner: "steel".into(),
            kind: "round".into(),
            wide: 1.0,
            deep: 1.8,
            both: false,
        }
    }
}

/// The face of a fan or a compressor, looking forward.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Fan {
    pub n: String,
    pub name: String,
    pub at: P3,
    pub rot: P3,
    pub r: f64,
    /// The hub's share of the radius.
    pub hub: f64,
    pub blades: usize,
    pub m: String,
    pub cone: String,
    /// Blades that stand still behind it.
    pub vanes: usize,
    /// A wall round it, this long.
    pub wall: f64,
    /// A spiral on its nose.
    pub mark: bool,
    pub spins: bool,
    pub both: bool,
}

impl Default for Fan {
    fn default() -> Self {
        Self {
            n: "fan".into(),
            name: String::new(),
            at: [0.0; 3],
            rot: [0.0; 3],
            r: 0.8,
            hub: 0.32,
            blades: 22,
            m: "satin".into(),
            cone: "tone2".into(),
            vanes: 0,
            wall: 0.0,
            mark: true,
            spins: true,
            both: false,
        }
    }
}

/// A leg of the landing gear with its wheels.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Gear {
    pub n: String,
    pub name: String,
    /// Where it hangs, and the middle of its wheels.
    pub at: P3,
    pub to: P3,
    /// Radius of its cylinder.
    pub r: f64,
    /// A wheel: radius, width, the rim's radius.
    pub tyre: P3,
    /// Wheels side by side, how far their middles are apart; axles one
    /// behind the other and how far.
    pub wheels: usize,
    pub apart: f64,
    pub axles: usize,
    pub pace: f64,
    /// `oleo` (straight), `lever` (the wheel on a trailing arm), `spring`
    /// (a leaf of steel), `strut` (with wheel spats), `fork`.
    pub kind: String,
    /// Which way it folds: axis and degrees.
    pub axis: P3,
    pub range: P2,
    /// Where its braces go: one end each on the leg (share of the way
    /// down), the other in the bay.
    pub braces: Vec<[f64; 4]>,
    /// Braces that fold in their middle: how far down the leg they hold it
    /// (a share), and how far beside it along its axis.
    pub stays: Vec<P2>,
    /// A door fixed to it: beside the leg, this wide, long, and down from
    /// the hinge.
    pub door: Option<P3>,
    /// A landing light on it.
    pub lamp: bool,
    pub m: String,
    pub rim: String,
    pub both: bool,
    /// Covers over the wheels.
    pub spat: Option<String>,
    /// How far a bogie turns against its leg (degrees) until that is up: -90
    /// or so keeps it level when the leg folds to the front or the rear.
    pub trim: f64,
}

impl Default for Gear {
    fn default() -> Self {
        Self {
            n: "gear".into(),
            name: "Landing gear".into(),
            at: [0.0; 3],
            to: [0.0; 3],
            r: 0.06,
            tyre: [0.35, 0.2, 0.18],
            wheels: 1,
            apart: 0.34,
            axles: 1,
            pace: 0.9,
            kind: "oleo".into(),
            axis: [1.0, 0.0, 0.0],
            range: [0.0, 0.0],
            braces: Vec::new(),
            stays: Vec::new(),
            door: None,
            lamp: false,
            m: "tone1".into(),
            rim: "tone1".into(),
            both: true,
            spat: None,
            trim: 0.0,
        }
    }
}

/// A place for a pilot, or several.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Pit {
    pub n: String,
    /// `fighter`, `wide` (one large screen), `trainer`, `heli`, `liner`,
    /// `classic` (round dials), `glider`.
    pub kind: String,
    /// The hip points of the seats: x, y, z.
    pub seats: Vec<P3>,
    /// Half the tub's width, the floor under the hip point, the height of
    /// its walls over it.
    pub wide: f64,
    pub floor: f64,
    pub wall: f64,
    /// How far the instrument panel is in front of the hip point, its half
    /// width, its height (edge over the hip point).
    pub dash: P3,
    /// Ends of the tub: z in front, z behind.
    pub ends: P2,
    /// The master its walls stay inside of, where that is narrower.
    pub on: String,
    /// `stick`, `side`, `yoke`, `cyclic`.
    pub stick: String,
    pub hud: bool,
    /// Switches over the heads at this height.
    pub over: f64,
    pub m: String,
    pub m2: String,
    pub trim: String,
    /// How wide it still is at its front end, behind its last seat, and how
    /// far the hood over the panel rises.
    pub taper: f64,
    pub tail: f64,
    pub rise: f64,
}

impl Default for Pit {
    fn default() -> Self {
        Self {
            n: "pit".into(),
            kind: "fighter".into(),
            seats: Vec::new(),
            wide: 0.42,
            floor: 0.32,
            wall: 0.42,
            dash: [0.78, 0.36, 0.36],
            ends: [0.0; 2],
            on: String::new(),
            stick: "stick".into(),
            hud: true,
            over: 0.0,
            m: "fabric".into(),
            m2: "tone6".into(),
            trim: "tone2".into(),
            taper: 0.6,
            tail: 1.0,
            rise: 0.03,
        }
    }
}

/// A pilot's seat by itself.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Eject {
    /// The hip point.
    pub at: P3,
    /// `eject`, `armour`, `liner`, `bucket`, `sling`.
    pub kind: String,
    pub lean: f64,
    pub m: String,
    pub m2: String,
    pub yaw: f64,
}

impl Default for Eject {
    fn default() -> Self {
        Self {
            at: [0.0; 3],
            kind: "eject".into(),
            lean: 14.0,
            m: "fabric".into(),
            m2: "tone2".into(),
            yaw: 0.0,
        }
    }
}

/// The cabin of an airliner, a transport, a business jet.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rows {
    pub on: String,
    /// The floor's height, its ends (front, rear).
    pub floor: f64,
    pub ends: P2,
    /// Blocks: z of the first row, how many rows, the step, the kind (0
    /// economy, 1 business, 2 benches along the walls, 3 freight, 4
    /// litters).
    pub blocks: Vec<[f64; 4]>,
    /// Seats in a row, by groups between the aisles.
    pub across: Vec<usize>,
    pub aisle: f64,
    /// Width of a seat.
    pub seat: f64,
    /// Height of the ceiling over the floor; how big the bins are, 0 for
    /// none.
    pub ceiling: f64,
    pub bins: f64,
    /// The hull whose skin is lined, which of its rows of panels, and how
    /// far in the lining lies.
    pub hull: String,
    pub line: Vec<String>,
    pub deep: f64,
    /// Ends without a wall: `front`, `rear`; `door`: the front one has a
    /// door to the cockpit.
    pub open: Vec<String>,
    /// Lit signs over the ways out: z.
    pub exits: Vec<f64>,
    /// Kitchens and washrooms: z of the front, length, side (1 left, -1
    /// right, 0 both). A length below zero: z is the rear, and its ovens look
    /// that way.
    pub blocks_wc: Vec<P3>,
    /// Walls across: z.
    pub walls: Vec<f64>,
    pub m: String,
    pub m2: String,
    pub wall_m: String,
    pub floor_m: String,
}

impl Default for Rows {
    fn default() -> Self {
        Self {
            on: body(),
            floor: 0.0,
            ends: [0.0; 2],
            blocks: Vec::new(),
            across: vec![3, 3],
            aisle: 0.5,
            seat: 0.45,
            ceiling: 2.1,
            bins: 1.0,
            hull: "f".into(),
            line: vec!["b".into()],
            deep: 0.09,
            open: Vec::new(),
            exits: Vec::new(),
            blocks_wc: Vec::new(),
            walls: Vec::new(),
            m: "fabric".into(),
            m2: "leather2".into(),
            wall_m: "tone1".into(),
            floor_m: "carpet".into(),
        }
    }
}

/// Something carried outside: a missile, a tank, a pod.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Store {
    /// `missile`, `short`, `anti`, `tank`, `bomb`, `guided`, `rockets`,
    /// `pod`, `ball`, `gun`, `rail`.
    pub kind: String,
    /// The middle of its front end.
    pub at: P3,
    pub rot: P3,
    pub r: f64,
    pub l: f64,
    pub m: String,
    pub m2: String,
    /// How many side by side and one above the other.
    pub n: [usize; 2],
    pub step: P2,
    /// A pylon up to this height, this long, starting this far behind the
    /// front end.
    pub pylon: Option<P3>,
    pub both: bool,
}

impl Default for Store {
    fn default() -> Self {
        Self {
            kind: "missile".into(),
            at: [0.0; 3],
            rot: [0.0; 3],
            r: 0.09,
            l: 3.0,
            m: "tone1".into(),
            m2: "tone2".into(),
            n: [1, 1],
            step: [0.0; 2],
            pylon: None,
            both: true,
        }
    }
}

/// A light on the skin: `nav`, `tail`, `strobe`, `beacon`, `land`, `form`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Light {
    pub kind: String,
    pub at: P3,
    /// The way it looks.
    pub dir: P3,
    /// Length, width, height.
    pub size: P3,
    pub m: Option<String>,
    pub both: bool,
}

impl Default for Light {
    fn default() -> Self {
        Self {
            kind: "beacon".into(),
            at: [0.0; 3],
            dir: [0.0, 1.0, 0.0],
            size: [0.10, 0.07, 0.06],
            m: None,
            both: false,
        }
    }
}

/// The way in from an opening of the skin to an engine.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Duct {
    /// The opening's curve.
    pub c: String,
    /// Where it ends: the middle and the radius of the round end.
    pub to: P3,
    pub r: f64,
    /// How thick its lip is.
    pub lip: f64,
    pub m: String,
    pub lip_m: String,
    pub both: bool,
}

impl Default for Duct {
    fn default() -> Self {
        Self {
            c: String::new(),
            to: [0.0; 3],
            r: 0.45,
            lip: 0.012,
            m: "tone1".into(),
            lip_m: paint(),
            both: true,
        }
    }
}

/// Aerials, probes and other small things that stand on the skin.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Aerial {
    /// `blade`, `probe`, `vane`, `drain`, `dome`, `wire`, `wick`, `pitot`.
    pub kind: String,
    pub on: String,
    pub at: P3,
    /// The way out of the skin; by itself as the skin faces there.
    pub dir: Option<P3>,
    pub size: f64,
    pub m: String,
    pub both: bool,
    /// The other end of a wire.
    pub to: Option<P3>,
}

impl Default for Aerial {
    fn default() -> Self {
        Self {
            kind: "blade".into(),
            on: body(),
            at: [0.0; 3],
            dir: None,
            size: 0.2,
            m: "tone1".into(),
            both: false,
            to: None,
        }
    }
}

/// The closed end of a hull, before its first or behind its last ring.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct End {
    pub on: String,
    pub z: f64,
    /// Half its rings from the shut line to the tip, from the bottom up.
    pub rings: Vec<Vec<P3>>,
    pub m: String,
    pub front: bool,
    pub gap: f64,
}

/// Walls inside along the skin of a hull, its windows left open: a cockpit's.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Lining {
    pub hull: String,
    /// Which of its rows of panels.
    pub line: Vec<String>,
    pub m: String,
    pub deep: f64,
    pub floor: f64,
    pub ends: P2,
}

impl Default for Lining {
    fn default() -> Self {
        Self {
            hull: "f".into(),
            line: vec!["b".into()],
            m: "tone1".into(),
            deep: 0.05,
            floor: 0.0,
            ends: [0.0; 2],
        }
    }
}

/// A deck across a hull that reaches its skin: between the instruments and
/// the windscreen, over a baggage hold.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Shelf {
    pub on: String,
    /// Its height at both ends, and where they are (front, rear).
    pub y: P2,
    pub ends: P2,
    pub deep: f64,
    pub m: String,
}

impl Default for Shelf {
    fn default() -> Self {
        Self { on: body(), y: [0.0; 2], ends: [0.0; 2], deep: 0.03, m: "trim".into() }
    }
}

/// The skin's panels once more, further in: the walls of a cabin.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Walls {
    pub panels: Vec<Panel>,
    pub m: String,
    pub deep: f64,
    pub q: f64,
    /// Nothing below this height, or beyond these ends.
    pub floor: f64,
    pub ends: P2,
}

/// What frames a cabin's window inside, from the pane to the wall, and the
/// share of it that its shade covers, left and right.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Reveal {
    pub c: String,
    pub on: String,
    pub back: f64,
    pub deep: f64,
    pub shade: P2,
    pub m: String,
}

/// A pane in an opening.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Pane {
    pub c: String,
    pub on: String,
    pub back: f64,
    pub m: String,
    /// A smooth border over the edge of its opening.
    pub frame: Option<String>,
    pub both: bool,
}

/// The moving part of a lid.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Door {
    pub of: Lid,
    pub on: String,
    /// Half of it: 1 the left, -1 the right one.
    pub half: f64,
    /// Where it hangs and how it is turned already.
    pub at: P3,
    pub axis: P3,
    /// `out`, its outer skin alone, or `in`, what one sees of it from inside.
    pub part: String,
}

/// The room behind an opening.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Bay {
    pub c: String,
    pub on: String,
    pub deep: f64,
    pub dir: P3,
    pub m: String,
    pub both: bool,
    /// What folds into it: found by itself.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stowed: Vec<Stowed>,
}

/// What needs space in a room once the landing gear is up: a tyre or a leg,
/// as a round bar from one end to the other.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Stowed {
    pub a: P3,
    pub b: P3,
    pub r: f64,
}

impl Stowed {
    /// Whether a place lies in one of them, or nearer than that.
    pub(crate) fn holds(all: &[Self], p: V, near: f64) -> bool {
        all.iter().any(|s| {
            let (a, b) = (V::of(s.a), V::of(s.b));
            let (way, long) = ((b - a).unit(), (b - a).len());
            let t = (p - a).dot(way);
            t > -near && t < long + near && (p - a - way * t).len() < s.r + near
        })
    }

    /// The stretches of a line from `a` to `b` that keep clear of all.
    pub(crate) fn clear(all: &[Self], a: V, b: V, near: f64, least: f64) -> Vec<(V, V)> {
        if all.is_empty() {
            return vec![(a, b)];
        }
        let n = ((b - a).len() / 0.015).ceil().max(2.0) as usize;
        let mut out = Vec::new();
        let mut from: Option<V> = None;
        for k in 0..=n {
            let p = a.lerp(b, k as f64 / n as f64);
            let free = !Self::holds(all, p, near);
            match (free, from) {
                (true, None) => from = Some(p),
                (false, Some(f)) => {
                    out.push((f, a.lerp(b, (k as f64 - 1.0) / n as f64)));
                    from = None;
                }
                _ => {}
            }
        }
        out.extend(from.map(|f| (f, b)));
        out.retain(|s| (s.1 - s.0).len() > least);
        out
    }
}

/// An aircraft's wheel, its axle along x.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tyre {
    pub at: P3,
    pub size: P3,
    pub m: String,
    /// Which side its hub cap is on: 1 left, -1 right.
    pub side: f64,
}

/// The leg by itself; `truck`: only its bogie, or all but that.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Leg {
    pub of: Gear,
    pub truck: Option<bool>,
}

/// Half of a brace that folds.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Link {
    pub a: P3,
    pub b: P3,
    pub r: f64,
    pub m: String,
}

pub(crate) use grow::{Way, expanded, places};
