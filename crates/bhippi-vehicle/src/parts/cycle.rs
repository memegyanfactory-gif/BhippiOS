//! What motorcycles, scooters and bicycles are made of: round tyres, cast and
//! wire wheels, brake discs with real holes, chains, forks, welded frames,
//! finned cylinders, covers with their screws, springs, saddles, grips and
//! levers, dials. In a settings file: `{"t": "cycle", "i": "…"}`.

use serde::{Deserialize, Serialize};

use crate::math::*;
use crate::mats::Mat;
use crate::mesh::*;
use crate::parts::trim::outward;
use crate::spec::{P2, P3};

mod frame;
mod motor;
mod roll;
mod shell;
mod touch;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "i", rename_all = "lowercase", deny_unknown_fields)]
pub enum Cycle {
    Wheel(Wheel),
    Disc(Disc),
    Caliper(Caliper),
    Sprocket(Sprocket),
    Chain(Chain),
    Frame(Frame),
    Beam(Beam),
    Fork(Fork),
    Shock(Shock),
    Cylinder(Cylinder),
    Cover(Cover),
    Pipe(Pipe),
    Can(Can),
    Radiator(Radiator),
    Bolts(Bolts),
    Saddle(Saddle),
    Guard(Guard),
    Grip(Grip),
    Tape(Tape),
    Dial(Dial),
    Dash(Dash),
    Peg(Peg),
    Crank(Crank),
    Mech(Mech),
    Mirror(Mirror),
    Shell(Shell),
}

/// A piece with what its fields are when a file does not say.
macro_rules! piece {
    ($(#[$d:meta])* $name:ident { $($(#[$fd:meta])* $f:ident: $t:ty = $v:expr,)* }) => {
        $(#[$d])*
        #[derive(Clone, Debug, Serialize, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        pub struct $name { $($(#[$fd])* pub $f: $t,)* }
        impl Default for $name {
            fn default() -> Self {
                Self { $($f: $v,)* }
            }
        }
    };
}

piece! {
    /// A wheel, its axle along X, its hub at `at`.
    Wheel {
        at: P3 = [0.0; 3],
        /// The tyre: outer radius, width, radius of the rim it sits on, the
        /// rim's own width (0: what suits it), and how far its tread falls
        /// off to the edge, as a share of its width.
        r: f64 = 0.30,
        w: f64 = 0.12,
        rim: f64 = 0.216,
        rim_w: f64 = 0.0,
        crown: f64 = 0.36,
        /// `sport cruiser city knob trail slick bicycle`.
        tread: String = "sport".into(),
        text: String = String::new(),
        /// `cast`: `n` spokes, in pairs that part by `fork` degrees, slanting
        /// by `lean`. `wire`: `n` wires, `cross` of them passed. `disc`.
        style: String = "cast".into(),
        n: usize = 5,
        fork: f64 = 0.0,
        lean: f64 = 0.0,
        cross: f64 = 3.0,
        /// A spoke's width at the hub and the rim, its depth at both.
        spoke: [f64; 4] = [0.030, 0.022, 0.040, 0.026],
        /// How far the rim reaches in towards the axle.
        deep: f64 = 0.028,
        /// The hub's radius and half its width.
        hub: P2 = [0.042, 0.055],
        axle: f64 = 0.0125,
        m: String = "rim".into(),
        m2: String = "rim".into(),
        hub_m: String = "rim".into(),
        /// A thin ring of colour on the rim's edge.
        line: String = String::new(),
        side: String = "tire".into(),
    }
}

piece! {
    /// A brake disc on its carrier, drilled through.
    Disc {
        at: P3 = [0.0; 3],
        r: f64 = 0.16,
        inner: f64 = 0.122,
        thick: f64 = 0.0048,
        /// Slanting rows of holes: how many, how many in each, their radius.
        holes: [f64; 3] = [24.0, 3.0, 0.0034],
        /// Waves of its edge: how many, how deep.
        wave: P2 = [0.0; 2],
        /// The carrier: arms, radius of its foot, how far it stands off.
        arms: usize = 10,
        hub: f64 = 0.045,
        step: f64 = 0.010,
        m: String = "disc".into(),
        m2: String = "gloss".into(),
        both: bool = false,
    }
}

piece! {
    /// A brake caliper that reaches over a disc of radius `r` whose middle is
    /// at `at`, `turn` degrees from the front over the top.
    Caliper {
        at: P3 = [0.0; 3],
        r: f64 = 0.16,
        turn: f64 = 200.0,
        /// How long it is (degrees), how far it reaches in, half its width.
        size: P3 = [44.0, 0.046, 0.030],
        pistons: usize = 2,
        m: String = "caliper".into(),
        text: String = String::new(),
        both: bool = false,
    }
}

piece! {
    /// A chain wheel with real teeth.
    Sprocket {
        at: P3 = [0.0; 3],
        teeth: usize = 42,
        pitch: f64 = 0.015875,
        thick: f64 = 0.006,
        hub: f64 = 0.045,
        /// Holes in its web: how many, their radius.
        holes: P2 = [6.0, 0.013],
        bolts: usize = 6,
        m: String = "steel".into(),
        m2: String = String::new(),
        both: bool = false,
    }
}

piece! {
    /// A chain round two wheels: for each (z, y) and its teeth.
    Chain {
        x: f64 = 0.075,
        a: P3 = [0.0; 3],
        b: P3 = [0.0; 3],
        pitch: f64 = 0.015875,
        /// Its rollers' width, the plates' height and thickness.
        size: P3 = [0.0064, 0.0148, 0.0020],
        sag: f64 = 0.006,
        m: String = "steel".into(),
        m2: String = "steel".into(),
        /// Over jockey wheels on its way back (z, y, teeth), from the front.
        jockey: Vec<P3> = Vec::new(),
    }
}

/// One tube of a frame.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Bar {
    pub p: Vec<P3>,
    pub r: f64,
    /// Radius at its other end; 0: the same.
    pub r2: f64,
    /// How much flatter it is across than high.
    pub flat: f64,
    pub lin: bool,
    pub both: bool,
    pub m: String,
}

piece! {
    /// Tubes welded together: a bead runs round every end that meets
    /// another tube.
    Frame {
        tubes: Vec<Bar> = Vec::new(),
        weld: f64 = 0.0030,
        weld_m: String = String::new(),
        m: String = "gloss".into(),
        n: usize = 16,
    }
}

piece! {
    /// A beam along a path, `s` its width and height at each point.
    Beam {
        p: Vec<P3> = Vec::new(),
        s: Vec<P2> = Vec::new(),
        r: f64 = 0.010,
        up: P3 = [0.0, 1.0, 0.0],
        lin: bool = false,
        m: String = "satin".into(),
        both: bool = false,
    }
}

piece! {
    /// A fork with both its legs, clamps and stem. `top`: the upper end of
    /// the left leg, `foot`: the axle there.
    Fork {
        top: P3 = [0.10, 0.90, 0.40],
        foot: P3 = [0.10, 0.30, 0.70],
        /// `usd`: thick tubes above, `tele`: thick sliders below.
        style: String = "usd".into(),
        /// Radius of the thick tube and of the thin one.
        r: P2 = [0.0265, 0.0215],
        /// How long the thick part is, from its own end.
        long: f64 = 0.40,
        /// The axle stands this far before the legs' line.
        lead: f64 = 0.028,
        /// Where the two clamps sit, from the top, and how far behind the
        /// legs the stem is.
        clamps: P2 = [0.030, 0.215],
        stem: f64 = 0.030,
        m: String = "brass".into(),
        m2: String = "chrome".into(),
        clamp_m: String = "gloss".into(),
        foot_m: String = "gloss".into(),
        cap_m: String = "tone5".into(),
        /// Rubber bellows over the thin tubes.
        boots: bool = false,
        /// Covers over the upper tubes, of this material.
        cans: String = String::new(),
        /// Eyes for calipers of this disc radius; 0: none.
        eyes: f64 = 0.0,
    }
}

piece! {
    /// A damper in its spring, between two eyes.
    Shock {
        a: P3 = [0.0; 3],
        b: P3 = [0.0; 3],
        r: f64 = 0.028,
        coils: f64 = 7.0,
        wire: f64 = 0.0055,
        /// Where the spring begins and ends, as shares of the way.
        span: P2 = [0.20, 0.86],
        m: String = "caliper".into(),
        m2: String = "satin".into(),
        /// A gas reservoir beside it, this far out along X.
        tank: f64 = 0.0,
        both: bool = false,
    }
}

piece! {
    /// A finned cylinder with its head and cover, standing on `at`, going
    /// `dir`. Its width across X, its depth.
    Cylinder {
        at: P3 = [0.0; 3],
        dir: P3 = [0.0, 1.0, 0.0],
        w: f64 = 0.17,
        d: f64 = 0.15,
        corner: f64 = 0.035,
        /// Heights: barrel, head, cover.
        h: P3 = [0.10, 0.065, 0.045],
        /// Fins on the barrel and on the head.
        fins: [usize; 2] = [10, 5],
        thick: f64 = 0.0024,
        /// `rocker`: a domed cover with ribs; `cam`: one with two round
        /// ends; `flat`.
        cover: String = "rocker".into(),
        m: String = "rim_dark".into(),
        edge: String = "satin".into(),
        m2: String = "chrome".into(),
        /// The side a plug stands out on: 1 left, -1 right, 0 none.
        plug: f64 = 1.0,
    }
}

piece! {
    /// A round cover with screws round its edge, looking along `dir`.
    Cover {
        at: P3 = [0.0; 3],
        dir: P3 = [1.0, 0.0, 0.0],
        r: f64 = 0.07,
        h: f64 = 0.022,
        n: usize = 6,
        screw: f64 = 0.0045,
        /// `dome flat step ribs`.
        style: String = "step".into(),
        /// Drawn out into an oval: how far, and which way.
        long: f64 = 0.0,
        turn: f64 = 0.0,
        m: String = "rim_dark".into(),
        m2: String = String::new(),
        text: String = String::new(),
        both: bool = false,
    }
}

piece! {
    /// A pipe through points; `r` at each of them (the last one goes on).
    Pipe {
        p: Vec<P3> = Vec::new(),
        r: Vec<f64> = vec![0.02],
        lin: bool = false,
        /// Clamps, as shares of the way.
        clamps: Vec<f64> = Vec::new(),
        /// The far end is open, the near end has a flange with two nuts.
        open: bool = false,
        flange: bool = false,
        n: usize = 24,
        m: String = "steel".into(),
        clamp_m: String = "satin".into(),
        both: bool = false,
    }
}

piece! {
    /// A silencer from `a` to `b`: width, height, and how square it is.
    Can {
        a: P3 = [0.0; 3],
        b: P3 = [0.0; 3],
        w: f64 = 0.10,
        h: f64 = 0.10,
        pow: f64 = 2.0,
        up: P3 = [0.0, 1.0, 0.0],
        /// Shares of its length: the cone in front, the cap behind.
        ends: P2 = [0.16, 0.12],
        /// Radius of the pipe before and of the opening.
        r: P2 = [0.022, 0.026],
        /// `round`, `slash` (cut on the slant), `twin`.
        tip: String = "round".into(),
        band: bool = true,
        m: String = "satin".into(),
        m2: String = "carbon".into(),
        text: String = String::new(),
        both: bool = false,
    }
}

piece! {
    /// A cooler, its face along `dir`.
    Radiator {
        at: P3 = [0.0; 3],
        dir: P3 = [0.0, 0.0, 1.0],
        w: f64 = 0.30,
        h: f64 = 0.22,
        d: f64 = 0.026,
        /// How far its middle lies behind its ends.
        bend: f64 = 0.0,
        m: String = "gloss".into(),
        core: String = "rim_dark".into(),
        cap: bool = true,
    }
}

piece! {
    /// Screws at these places, all looking along `dir`.
    Bolts {
        p: Vec<P3> = Vec::new(),
        dir: P3 = [1.0, 0.0, 0.0],
        r: f64 = 0.005,
        /// `allen`, `hex`, `dome`.
        style: String = "allen".into(),
        m: String = "steel".into(),
        both: bool = false,
    }
}

piece! {
    /// A padded seat: from the front z, the height of its middle, its width,
    /// how much its middle lies above (or below) its edges, how thick it is.
    Saddle {
        s: Vec<[f64; 5]> = Vec::new(),
        /// How round its edges are, and how its skirt draws in.
        round: f64 = 0.022,
        tuck: f64 = 0.012,
        /// Seams across, every so far from `ribs[0]` to `ribs[1]`.
        ribs: P3 = [0.0; 3],
        piping: String = String::new(),
        m: String = "leather".into(),
        m2: String = "leather".into(),
        base: String = "plastic".into(),
    }
}

piece! {
    /// A mudguard round an axle at (z, y), from one angle to another
    /// (degrees from the front over the top).
    Guard {
        x: f64 = 0.0,
        c: P2 = [0.0; 2],
        r: f64 = 0.32,
        w: f64 = 0.13,
        span: P2 = [20.0, 170.0],
        /// How far its edges come down, how flat it is across.
        drop: f64 = 0.035,
        pow: f64 = 2.4,
        /// The ends draw in over this many degrees; its edge is rolled this
        /// thick.
        tips: P2 = [14.0, 14.0],
        lip: f64 = 0.0035,
        thick: f64 = 0.0022,
        /// It opens up towards its rear end by so much.
        flare: f64 = 0.0,
        m: String = "paint".into(),
        inner: String = "plastic".into(),
    }
}

piece! {
    /// Grip, switches and lever at one end of a bar: from `at` (inner end of
    /// the grip) out to `to`.
    Grip {
        at: P3 = [0.0; 3],
        to: P3 = [0.0; 3],
        r: f64 = 0.0165,
        /// `rubber`, `tape`, `chrome`.
        style: String = "rubber".into(),
        /// How far before the grip the lever is, and where: degrees down
        /// from straight ahead; 0: no lever.
        lever: P2 = [0.062, 24.0],
        /// `sport`: a cup for the fluid on an arm; `box`: a square one; empty:
        /// none.
        cup: String = String::new(),
        switches: bool = true,
        m: String = "gloss".into(),
        lever_m: String = "satin".into(),
        end: String = "satin".into(),
        both: bool = false,
    }
}

piece! {
    /// A bar wound with tape.
    Tape {
        p: Vec<P3> = Vec::new(),
        r: f64 = 0.0155,
        turn: f64 = 0.026,
        m: String = "rubber".into(),
        both: bool = false,
    }
}

piece! {
    /// A round instrument, looking along `dir`.
    Dial {
        at: P3 = [0.0; 3],
        dir: P3 = [0.0, 0.8, -0.6],
        up: P3 = [0.0, 1.0, 0.0],
        r: f64 = 0.045,
        deep: f64 = 0.045,
        /// From, to and step of its numbers; where the hand stands.
        scale: P3 = [0.0, 200.0, 20.0],
        hand: f64 = 0.0,
        text: String = "km/h".into(),
        m: String = "chrome".into(),
        face: String = "gloss".into(),
        ink: String = "plate".into(),
        hand_m: String = "caliper".into(),
    }
}

piece! {
    /// A flat instrument with a lit picture.
    Dash {
        at: P3 = [0.0; 3],
        dir: P3 = [0.0, 0.8, -0.6],
        up: P3 = [0.0, 1.0, 0.0],
        w: f64 = 0.15,
        h: f64 = 0.085,
        d: f64 = 0.022,
        style: String = "race".into(),
        m: String = "gloss".into(),
        ink: String = "glow".into(),
        ink2: String = "lamp_marker".into(),
    }
}

piece! {
    /// A foot rest out along X, with a pedal if `arm` says where its pivot
    /// (z, y) and its tip (z, y) are.
    Peg {
        at: P3 = [0.0; 3],
        long: f64 = 0.085,
        r: f64 = 0.011,
        /// `sport`: knurled metal; `rubber`; `dirt`: a wide one with teeth;
        /// `board`: a long tread plate.
        style: String = "sport".into(),
        w: f64 = 0.05,
        arm: Vec<P2> = Vec::new(),
        m: String = "satin".into(),
        both: bool = false,
    }
}

piece! {
    /// Bicycle cranks with their pedals; the axle at `at`.
    Crank {
        at: P3 = [0.0; 3],
        r: f64 = 0.1725,
        /// Where the left arm points, degrees from the front over the top.
        turn: f64 = 180.0,
        /// Half the way between the arms.
        x: f64 = 0.066,
        pedals: String = "clip".into(),
        m: String = "gloss".into(),
        m2: String = "satin".into(),
    }
}

piece! {
    /// A bicycle's gear mechanism: its bolt and its two jockey wheels (z, y).
    Mech {
        x: f64 = -0.045,
        at: P2 = [0.0; 2],
        up: P2 = [0.0; 2],
        low: P2 = [0.0; 2],
        r: P2 = [0.022, 0.024],
        m: String = "gloss".into(),
        m2: String = "satin".into(),
    }
}

piece! {
    /// A mirror on a stalk: the middle of its glass at `at`, which looks
    /// along `dir`; the stalk goes from `foot` over the points `by`.
    Mirror {
        at: P3 = [0.0; 3],
        dir: P3 = [0.0, 0.0, -1.0],
        foot: P3 = [0.0; 3],
        by: Vec<P3> = Vec::new(),
        /// Width, height, depth.
        size: P3 = [0.13, 0.085, 0.036],
        /// 2: round, 5: nearly a rectangle; `drop`: wider above than below.
        pow: f64 = 2.8,
        drop: f64 = 0.0,
        r: f64 = 0.0048,
        m: String = "gloss".into(),
        m2: String = String::new(),
        both: bool = false,
    }
}

piece! {
    /// A thin skin through rows of points: mudguards, shrouds, leg shields.
    Shell {
        p: Vec<Vec<P3>> = Vec::new(),
        /// Its first column lies on the middle; the other half is its image.
        mid: bool = false,
        /// Rows and columns with a crease, counted from 0.
        cut: Vec<Vec<usize>> = Vec::new(),
        /// How round its corners are: first row and first column, first row
        /// and last column, last and last, last and first.
        round: [f64; 4] = [0.0; 4],
        /// Where its outer side looks.
        face: P3 = [0.0, 1.0, 0.0],
        thick: f64 = 0.0028,
        /// How large its quads are; 0: what suits it.
        q: f64 = 0.0,
        /// Bends sharper than this stay sharp.
        soft: f64 = 30.0,
        m: String = "paint".into(),
        inner: String = "plastic".into(),
        both: bool = false,
    }
}

/// The shape of a piece.
pub(crate) fn cycle(c: &Cycle) -> Result<Geo, String> {
    match c {
        Cycle::Wheel(a) => roll::wheel(a),
        Cycle::Disc(a) => roll::disc(a),
        Cycle::Caliper(a) => roll::caliper(a),
        Cycle::Sprocket(a) => roll::sprocket(a),
        Cycle::Chain(a) => roll::chain(a),
        Cycle::Frame(a) => frame::frame(a),
        Cycle::Beam(a) => frame::beam(a),
        Cycle::Fork(a) => frame::fork(a),
        Cycle::Shock(a) => frame::shock(a),
        Cycle::Cylinder(a) => motor::cylinder(a),
        Cycle::Cover(a) => motor::cover(a),
        Cycle::Pipe(a) => motor::pipe(a),
        Cycle::Can(a) => motor::can(a),
        Cycle::Radiator(a) => motor::radiator(a),
        Cycle::Bolts(a) => motor::bolts(a),
        Cycle::Saddle(a) => touch::saddle(a),
        Cycle::Guard(a) => touch::guard(a),
        Cycle::Grip(a) => touch::grip(a),
        Cycle::Tape(a) => touch::tape(a),
        Cycle::Dial(a) => touch::dial(a),
        Cycle::Dash(a) => touch::dash(a),
        Cycle::Peg(a) => touch::peg(a),
        Cycle::Crank(a) => roll::crank(a),
        Cycle::Mech(a) => roll::mech(a),
        Cycle::Mirror(a) => shell::mirror(a),
        Cycle::Shell(a) => shell::shell(a),
    }
}

/// Its places on the vehicle, so that a stretched one takes them along.
pub(crate) fn places(c: &mut Cycle) -> Vec<&mut P3> {
    match c {
        Cycle::Wheel(a) => vec![&mut a.at],
        Cycle::Disc(a) => vec![&mut a.at],
        Cycle::Caliper(a) => vec![&mut a.at],
        Cycle::Sprocket(a) => vec![&mut a.at],
        Cycle::Frame(a) => a.tubes.iter_mut().flat_map(|t| &mut t.p).collect(),
        Cycle::Beam(a) => a.p.iter_mut().collect(),
        Cycle::Fork(a) => vec![&mut a.top, &mut a.foot],
        Cycle::Shock(a) => vec![&mut a.a, &mut a.b],
        Cycle::Cylinder(a) => vec![&mut a.at],
        Cycle::Cover(a) => vec![&mut a.at],
        Cycle::Pipe(a) => a.p.iter_mut().collect(),
        Cycle::Can(a) => vec![&mut a.a, &mut a.b],
        Cycle::Radiator(a) => vec![&mut a.at],
        Cycle::Bolts(a) => a.p.iter_mut().collect(),
        Cycle::Grip(a) => vec![&mut a.at, &mut a.to],
        Cycle::Tape(a) => a.p.iter_mut().collect(),
        Cycle::Dial(a) => vec![&mut a.at],
        Cycle::Dash(a) => vec![&mut a.at],
        Cycle::Peg(a) => vec![&mut a.at],
        Cycle::Crank(a) => vec![&mut a.at],
        Cycle::Mirror(a) => [&mut a.at, &mut a.foot].into_iter().chain(&mut a.by).collect(),
        Cycle::Shell(a) => a.p.iter_mut().flatten().collect(),
        Cycle::Chain(_) | Cycle::Saddle(_) | Cycle::Guard(_) | Cycle::Mech(_) => Vec::new(),
    }
}

/// From the front (+Z) over the top.
fn polar(x: f64, r: f64, a: f64) -> V {
    v(x, r * a.sin(), r * a.cos())
}

/// Drawn along +X, put up at `at` along `dir`, its y as near `up` as it can.
fn set(g: Geo, at: V, dir: V, up: V) -> Geo {
    let x = dir.unit();
    let other = if x.y.abs() < 0.9 { Y } else { Z };
    let up = if x.cross(up).len() < 1e-3 { other } else { up };
    let z = x.cross(up).unit();
    let y = z.cross(x);
    g.moved(|p| at + x * p.x + y * p.y + z * p.z)
}

/// A circle, an oval or, with a high power, nearly a rectangle.
fn oval(w: f64, h: f64, pow: f64, n: usize) -> Vec<[f64; 2]> {
    (0..n)
        .map(|i| {
            let a = i as f64 / n as f64 * std::f64::consts::TAU;
            let (s, c) = a.sin_cos();
            let k = (c.abs().powf(pow) + s.abs().powf(pow)).powf(-1.0 / pow);
            [c * k * w / 2.0, s * k * h / 2.0]
        })
        .collect()
}

/// A rectangle about the origin with round corners of `per` steps.
fn plate(w: f64, h: f64, r: f64, per: usize) -> Vec<[f64; 2]> {
    let r = r.min(w * 0.49).min(h * 0.49).max(1e-5);
    let (a, b) = (w / 2.0 - r, h / 2.0 - r);
    let mut out = Vec::new();
    for (k, (x, y)) in [(a, b), (-a, b), (-a, -b), (a, -b)].into_iter().enumerate() {
        for i in 0..=per {
            let t = (k as f64 + i as f64 / per as f64) * std::f64::consts::FRAC_PI_2;
            out.push([x + r * t.cos(), y + r * t.sin()]);
        }
    }
    out
}

/// A section that changes along a path: `f` gives it at a share of the way.
/// Its first number goes to the side, its second along `up`.
fn swept(path: &[V], up: V, f: impl Fn(f64) -> Vec<[f64; 2]>, m: Mat) -> Geo {
    let line = Line::new(path.to_vec());
    let n = path.len();
    let mut last = X;
    let mut rings = Vec::with_capacity(n);
    for (i, p) in path.iter().enumerate() {
        let t = (path[(i + 1).min(n - 1)] - path[i.saturating_sub(1)]).unit();
        let side = up.cross(t);
        let side = if side.len() < 1e-3 { last } else { side.unit() };
        // Where the path passes `up` it does not turn round.
        let side = if i > 0 && side.dot(last) < 0.0 { -side } else { side };
        last = side;
        let u = t.cross(side);
        let ring = f(line.at[i] / line.length().max(1e-9));
        rings.push(ring.iter().map(|s| *p + side * s[0] + u * s[1]).collect::<Vec<V>>());
    }
    outward(loft(&rings, [true, true], m))
}

/// A screw's head along +X, a hexagon sunk in it.
fn allen(r: f64, m: Mat) -> Geo {
    let h = r * 0.95;
    let mut g = lathe(&[(0.0, r), (h * 0.82, r), (h, r * 0.86), (h, r * 0.56)], 12, m);
    let hole = [(h, r * 0.62), (h * 0.35, r * 0.60), (h * 0.35, 0.0002)];
    g.add(lathe(&hole, 6, Mat::Dark));
    g
}

/// A hexagon nut on its washer, the thread's end standing out.
fn nut(r: f64, m: Mat) -> Geo {
    let h = r * 0.95;
    let mut g = lathe(&[(0.0, r * 1.30), (r * 0.16, r * 1.30), (r * 0.17, r * 0.8)], 20, m);
    let hex = [(r * 0.16, r * 1.08), (h * 0.86, r * 1.08), (h, r * 0.94), (h, r * 0.55)];
    g.add(lathe(&hex, 6, m));
    let end = [(h * 0.9, r * 0.56), (h + r * 0.28, r * 0.56), (h + r * 0.34, r * 0.48)];
    g.add(lathe(&end, 12, m));
    g.add(lathe(&[(h + r * 0.34, r * 0.48), (h + r * 0.35, 0.0002)], 12, m));
    g
}

/// A screw with a domed head.
fn dome(r: f64, m: Mat) -> Geo {
    lathe(&[(0.0, r), (r * 0.28, r * 0.93), (r * 0.52, r * 0.62), (r * 0.62, 0.0002)], 12, m)
}

/// Takes in one more of many that are alike: they share their places in the
/// unwrap, from island `first` on.
fn alike(g: &mut Geo, mut o: Geo, first: u32) {
    o.isl.iter_mut().for_each(|i| *i += first);
    g.add_same(o);
}

fn pair(g: Geo, both: bool) -> Geo {
    if both { g.both() } else { g }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every piece, in the few words a file has to say about it.
    const ALL: &str = r#"[
        {"i":"wheel"}, {"i":"wheel","style":"wire","n":36,"tread":"knob"},
        {"i":"wheel","style":"disc","tread":"bicycle","r":0.34,"w":0.028,"rim":0.311},
        {"i":"disc"}, {"i":"disc","wave":[8,0.004]}, {"i":"caliper"}, {"i":"sprocket"},
        {"i":"chain","a":[0,0.3,15],"b":[-0.6,0.3,42]},
        {"i":"frame","tubes":[{"p":[[0,0.8,0.4],[0,0.8,-0.2]],"r":0.02},{"p":[[0,0.8,-0.2],[0,0.4,-0.1]],"r":0.015,"r2":0.01}]},
        {"i":"beam","p":[[0,0,0],[0,0.1,0.3],[0,0,0.6]],"s":[[0.03,0.05],[0.04,0.08],[0.03,0.05]]},
        {"i":"fork"}, {"i":"fork","style":"tele","boots":true,"cans":"paint"},
        {"i":"shock","a":[0,0.6,0],"b":[0,0.3,-0.1]}, {"i":"cylinder"}, {"i":"cylinder","cover":"cam"},
        {"i":"cover"}, {"i":"cover","style":"ribs","long":0.05}, {"i":"cover","style":"dome"},
        {"i":"pipe","p":[[0,0.5,0.3],[0,0.3,0.4],[0,0.2,0]],"flange":true,"clamps":[0.5],"open":true},
        {"i":"can","a":[0,0.4,-0.3],"b":[0,0.5,-0.8]}, {"i":"can","a":[0,0.4,-0.3],"b":[0,0.5,-0.8],"tip":"twin","pow":3},
        {"i":"radiator"}, {"i":"radiator","bend":0.02}, {"i":"bolts","p":[[0,0,0],[0,0.1,0]]},
        {"i":"saddle","s":[[0,0.8,0.15,0.01,0.05],[-0.2,0.8,0.25,0,0.06],[-0.5,0.85,0.2,0,0.05]],"piping":"paint","ribs":[-0.1,-0.4,0.03]},
        {"i":"guard"}, {"i":"grip","at":[0.2,0.9,0.4],"to":[0.33,0.9,0.36],"cup":"sport","both":true},
        {"i":"grip","at":[0.2,0.9,0.4],"to":[0.33,0.9,0.36],"cup":"box","style":"chrome"},
        {"i":"tape","p":[[0.05,0.9,0.4],[0.2,0.9,0.42],[0.21,0.8,0.5]]}, {"i":"dial"}, {"i":"dash"},
        {"i":"dash","style":"round"}, {"i":"dash","style":"small"}, {"i":"peg"}, {"i":"peg","style":"dirt"},
        {"i":"peg","style":"rubber","arm":[[0,0.4],[0.15,0.42]]}, {"i":"peg","style":"board"},
        {"i":"crank"}, {"i":"mech","at":[-0.4,0.3],"up":[-0.4,0.25],"low":[-0.36,0.17]},
        {"i":"mirror","at":[0.4,1.2,0.2],"foot":[0.3,1.1,0.3],"by":[[0.36,1.16,0.28]],"both":true},
        {"i":"shell","p":[[[0,1,0],[0.2,1,0]],[[0,1,0.3],[0.2,1.05,0.3]]]},
        {"i":"shell","p":[[[0,1,0],[0.1,1,0],[0.2,0.9,0]],[[0,1,0.3],[0.1,1.05,0.3],[0.2,0.9,0.3]]],"mid":true,"cut":[[],[1]],"round":[0,0.04,0.04,0]}
    ]"#;

    #[test]
    fn every_piece_is_made_of_sound_quads() {
        let all: Vec<Cycle> = serde_json::from_str(ALL).unwrap();
        for c in &all {
            let g = cycle(c).unwrap_or_else(|e| panic!("{c:?}: {e}"));
            assert!(g.q.len() > 10, "{c:?}: only {} quads", g.q.len());
            assert!(
                g.p.iter().all(|p| p.len().is_finite() && p.len() < 3.0),
                "{c:?}: a point far away"
            );
            for q in &g.q {
                let mut k = q.to_vec();
                k.sort_unstable();
                k.dedup();
                assert!(k.len() == 4 && (k[3] as usize) < g.p.len(), "{c:?}: {q:?} is no quad");
            }
        }
    }

    /// A stretched vehicle takes its pieces along.
    #[test]
    fn places_are_those_of_the_piece() {
        let mut c: Cycle =
            serde_json::from_str(r#"{"i":"shock","a":[0,0.6,0],"b":[0,0.3,-0.1]}"#).unwrap();
        places(&mut c).into_iter().for_each(|p| p[2] += 1.0);
        let Cycle::Shock(s) = c else { panic!("another piece") };
        assert_eq!((s.a, s.b), ([0.0, 0.6, 1.0], [0.0, 0.3, 0.9]));
    }
}
