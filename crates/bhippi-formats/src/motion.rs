//! The parts of a vehicle that move by themselves, and the places to look
//! from: "Parts that move" in `docs/vehicles/CONTRACT.md`. A model shows its
//! parts at rest; moving them is up to who shows it (`moves` in a game).

/// How a part moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MoveKind {
    /// About its axis, in degrees, right-hand rule.
    Turn,
    /// Along its axis, in metres.
    Slide,
    /// About its axis by itself, on and on.
    Spin,
}

impl MoveKind {
    pub const ALL: [Self; 3] = [Self::Turn, Self::Slide, Self::Spin];
    pub fn name(self) -> &'static str {
        match self {
            Self::Turn => "turn",
            Self::Slide => "slide",
            Self::Spin => "spin",
        }
    }
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.name() == name)
    }
}

/// A part that moves: a node of the file, about its own origin.
#[derive(Debug, Clone, PartialEq)]
pub struct Move {
    /// The bone it moves. What hangs on that comes along.
    pub node: usize,
    pub kind: MoveKind,
    /// Of length 1, in the node's own coordinates.
    pub axis: [f32; 3],
    /// Its ends, seen from 0, where the file has it. For a spin: turns a
    /// second at rest and at full speed.
    pub range: [f32; 2],
    /// What to call it: "Turret".
    pub name: String,
}

/// A part that keeps pointing at a place on another one while either of them
/// moves: each half of a hydraulic cylinder. It turns about its own origin.
#[derive(Debug, Clone, PartialEq)]
pub struct Aim {
    /// The bone that points.
    pub node: usize,
    /// What it points at, and where on that, in that one's own coordinates.
    pub to: usize,
    pub at: [f32; 3],
}

/// A part that goes by where another one is, not by itself: the links of a
/// bucket, the sections of a telescope.
#[derive(Debug, Clone, PartialEq)]
pub struct Follow {
    pub node: usize,
    pub lead: usize,
    /// Pairs: where the other one is, rising, and where this one is then.
    pub table: Vec<[f32; 2]>,
}

impl Follow {
    /// Where it is while the other one is at `v`: by the table, straight
    /// between its pairs and at its ends beyond them.
    pub fn at(&self, v: f32) -> f32 {
        let t = &self.table;
        let next = t.iter().position(|p| p[0] >= v).unwrap_or(t.len());
        match (next.checked_sub(1).map(|i| t[i]), t.get(next)) {
            (Some(a), Some(b)) => a[1] + (b[1] - a[1]) * (v - a[0]) / (b[0] - a[0]),
            (None, Some(end)) => end[1],
            (Some(end), None) => end[1],
            (None, None) => 0.0,
        }
    }
}

/// A place to look from, in the model's coordinates: "Bridge".
#[derive(Debug, Clone, PartialEq)]
pub struct Viewpoint {
    pub name: String,
    pub at: [f32; 3],
    /// What it looks at.
    pub to: [f32; 3],
    /// The bone it moves with.
    pub node: usize,
}
