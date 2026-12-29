//! What the lamps of a vehicle can do, and where their light leaves it:
//! "Lamps" in `docs/vehicles/CONTRACT.md`. A file only says what there is;
//! which of it shines is up to who shows it (`lamps` in a game).

/// Something a lamp does. It gives its own light for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LampFunction {
    /// Daytime strips, position lights in front.
    Day,
    /// The dipped beam.
    Beam,
    /// The full beam.
    High,
    Fog,
    /// Red at the rear.
    Tail,
    Brake,
    /// White at the rear.
    Reverse,
    /// The indicators.
    Turn,
    /// Emergency lights, strobes and beacons.
    Flash,
    /// The glow in nozzles and thrusters.
    Engine,
}

impl LampFunction {
    pub const ALL: [Self; 10] = [
        Self::Day,
        Self::Beam,
        Self::High,
        Self::Fog,
        Self::Tail,
        Self::Brake,
        Self::Reverse,
        Self::Turn,
        Self::Flash,
        Self::Engine,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Beam => "beam",
            Self::High => "high",
            Self::Fog => "fog",
            Self::Tail => "tail",
            Self::Brake => "brake",
            Self::Reverse => "reverse",
            Self::Turn => "turn",
            Self::Flash => "flash",
            Self::Engine => "engine",
        }
    }
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.name() == name)
    }
}

/// Where on the vehicle a lamp is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum LampSide {
    /// One material for left and right.
    #[default]
    Both,
    /// +X.
    Left,
    Right,
}

impl LampSide {
    pub const ALL: [Self; 3] = [Self::Both, Self::Left, Self::Right];
    pub fn name(self) -> &'static str {
        match self {
            Self::Both => "both",
            Self::Left => "left",
            Self::Right => "right",
        }
    }
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }
}

/// The most light a file may ask for.
const BRIGHTEST: f32 = 10_000.0;

/// A material that gives light.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Lamp {
    pub side: LampSide,
    /// In the order of [`LampFunction::ALL`].
    gives: [Option<[f32; 3]>; LampFunction::ALL.len()],
}

impl Lamp {
    pub fn new(side: LampSide) -> Self {
        Self { side, ..Self::default() }
    }
    /// The same with a function more; `light` is linear RGB, already times
    /// its strength.
    #[must_use]
    pub fn with(mut self, function: LampFunction, light: [f32; 3]) -> Self {
        // What is not a number gives no light.
        let given = |v: f32| if v > 0.0 { v.min(BRIGHTEST) } else { 0.0 };
        self.gives[function as usize] = Some(light.map(given));
        self
    }
    /// The light it gives for a function; none when it does not have it.
    pub fn gives(&self, function: LampFunction) -> Option<[f32; 3]> {
        self.gives[function as usize]
    }
    /// It can do nothing.
    pub fn is_empty(&self) -> bool {
        self.gives.iter().all(Option::is_none)
    }
}

/// The form of a [`LampLight`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LampShape {
    /// Throws its light along `dir`.
    Beam,
    /// One point.
    Spot,
    /// A line of points.
    Strip,
}

impl LampShape {
    pub const ALL: [Self; 3] = [Self::Beam, Self::Spot, Self::Strip];
    pub fn name(self) -> &'static str {
        match self {
            Self::Beam => "beam",
            Self::Spot => "spot",
            Self::Strip => "strip",
        }
    }
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }
}

/// A place where light leaves the vehicle, for real lights in a scene.
#[derive(Debug, Clone, PartialEq)]
pub struct LampLight {
    pub shape: LampShape,
    /// What it shines for. Its side is the sign of x.
    pub function: LampFunction,
    /// At least one, where the file has them at rest, as a mesh's positions.
    pub points: Vec<[f32; 3]>,
    /// Half its width.
    pub radius: f32,
    /// One long.
    pub dir: [f32; 3],
    /// The bone (a node of the file) it is fixed to.
    pub node: Option<usize>,
}
