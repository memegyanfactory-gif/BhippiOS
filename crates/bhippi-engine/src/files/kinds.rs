//! The typed shape (version 1) of each project file kind other than scenes
//! and prefabs (whose components come from the registry, see
//! [`super::scene_schema`]). Every struct refuses unknown fields, so a typo
//! is an error, not a silently ignored key.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `game.json` at the project root: what the game is and where it runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GameFile {
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    pub version: u64,
    /// The game's name, shown in windows and stores.
    pub name: String,
    pub dimension: Dimension,
    /// The scene the game starts in, relative to the project root.
    pub start_scene: String,
    pub targets: Vec<Target>,
    #[serde(default)]
    pub quality: Quality,
    /// The engine version the project was made with.
    pub engine: String,
    /// Input actions and what triggers them (keys, mouse, gamepad, touch).
    #[serde(default, skip_serializing_if = "crate::input::ActionMap::is_empty")]
    pub actions: crate::input::ActionMap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum Dimension {
    #[serde(rename = "2d")]
    TwoD,
    #[serde(rename = "3d")]
    ThreeD,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    Windows,
    Android,
    Web,
    Ios,
    Macos,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    Low,
    #[default]
    Medium,
    High,
}

/// `materials/*.mat.json`: a physically based (metallic-roughness) material.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MaterialFile {
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    pub version: u64,
    /// Linear RGBA, 0 to 1.
    #[serde(default = "white")]
    pub base_color: [f32; 4],
    /// An image in `assets/textures/`, relative to the project root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_color_texture: Option<String>,
    #[serde(default)]
    pub metallic: f32,
    #[serde(default = "half")]
    pub roughness: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal_texture: Option<String>,
    /// Linear RGB light the surface gives off.
    #[serde(default)]
    pub emissive: [f32; 3],
    #[serde(default)]
    pub alpha: AlphaMode,
    /// For `mask`: pixels below this alpha are not drawn.
    #[serde(default = "half")]
    pub alpha_cutoff: f32,
}

fn white() -> [f32; 4] {
    [1.0; 4]
}

fn half() -> f32 {
    0.5
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum AlphaMode {
    #[default]
    Opaque,
    Mask,
    Blend,
}

/// `ui/*.ui.json`: a HUD or menu as a tree of widgets.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UiFile {
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    pub version: u64,
    /// The screen the HUD was laid out for, such as [1920, 1080]: on another
    /// one everything grows or shrinks to fit. Without it a point is a pixel,
    /// and a HUD for a large screen overlaps in a small window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<[f32; 2]>,
    pub root: UiNode,
}

/// One widget. Position is an offset from its anchor on the parent, in
/// points; `size` of 0 on an axis means "fit the content".
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UiNode {
    /// Lowercase, hyphenated; unique in the file (scripts find widgets by it).
    pub id: String,
    pub kind: UiKind,
    #[serde(default)]
    pub anchor: Anchor,
    #[serde(default)]
    pub offset: [f32; 2],
    #[serde(default)]
    pub size: [f32; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// An image in `assets/`, relative to the project root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f32>,
    /// A font in the project: a .ttf or .otf file, or the folder of a family,
    /// such as `assets/fonts/orbitron`. Without it, Inter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// 100 thin to 900 black, as far as the font has it; 400 without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_weight: Option<u16>,
    /// sRGB RGBA, 0 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[f32; 4]>,
    /// For buttons: the script function to call, as `file#function`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_click: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<UiNode>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum UiKind {
    Panel,
    Text,
    Image,
    Button,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Anchor {
    TopLeft,
    Top,
    TopRight,
    Left,
    #[default]
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
    /// Fills the parent (offset and size then act as margins).
    Stretch,
}

/// `plan.json`: the plan ledger (engine plan §7.2–§7.3). Every
/// requirement, task and test has an id and a status; only the engine's
/// verifier sets `passed` (enforced by the plan tools, G2.17–G2.19).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanFile {
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    pub version: u64,
    /// Three sentences: the game, its platforms, its controls.
    pub summary: String,
    pub size: PlanSize,
    /// Whether the user approved the plan (M and L wait for it).
    #[serde(default)]
    pub approved: bool,
    pub requirements: Vec<Requirement>,
    #[serde(default)]
    pub content: Vec<ContentItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub art: Option<Art>,
    /// The exact folder tree and file names, one path per entry.
    #[serde(default)]
    pub structure: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budgets: Option<Budgets>,
    pub phases: Vec<Phase>,
    /// Items still marked NEEDS CLARIFICATION.
    #[serde(default)]
    pub open_questions: Vec<String>,
    /// Items the agent could not finish, and why (`game_blocker`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blockers: Vec<Blocker>,
    /// Changes to the plan, newest last (`game_plan_amend`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub amendments: Vec<Amendment>,
}

/// An item the agent is stuck on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Blocker {
    /// The requirement, phase, task or test.
    pub id: String,
    pub reason: String,
    /// Cleared when the item moves on.
    #[serde(default)]
    pub resolved: bool,
}

/// A change to the plan with its reason; waits for the user when it
/// touches an approved plan or a locked test.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Amendment {
    pub reason: String,
    /// One line per change ("G-R4 added", "tests/jump.test.ts changed").
    pub changes: Vec<String>,
    pub state: AmendmentState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AmendmentState {
    /// Applied at once (nothing approved or locked was touched).
    Applied,
    /// Waiting for the user's OK; the new plan is in `.bhippi/plan.pending.json`.
    Waiting,
    Approved,
    Declined,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum PlanSize {
    S,
    M,
    L,
}

/// A testable sentence, numbered `G-R1`, `G-R2`, ….
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Requirement {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub status: Status,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    #[default]
    Todo,
    Doing,
    Done,
    /// Set only by the engine's verifier.
    Passed,
    Failed,
    Blocked,
    NeedsClarification,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ContentItem {
    /// Require an explicit owner decision for this asset and reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_reference: Option<String>,
    /// Minimum score out of 100, in addition to the owner's approval.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_min: Option<u8>,
    pub name: String,
    pub kind: String,
    pub source: ContentSource,
    /// A 3D model's file (`assets/models/chair.glb`): the asset gate checks
    /// it against the fields below.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Its size in metres: across, up, deep.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_m: Option<[f32; 3]>,
    /// The most triangles it may have.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub triangles: Option<u64>,
    #[serde(default, skip_serializing_if = "Pivot::is_base")]
    pub pivot: Pivot,
    /// It has open borders on purpose: leaves, cloth, terrain.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub open: bool,
    /// Mirrored or tiling parts share their place in the texture.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shared_uvs: bool,
}

/// Where an asset's origin is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Pivot {
    /// Under it, at its lowest point: things that stand.
    #[default]
    Base,
    /// At its middle: pickups, projectiles, things that spin.
    Center,
    /// Anywhere: lamps that hang, doors on their hinge.
    Any,
}

impl Pivot {
    fn is_base(&self) -> bool {
        *self == Pivot::Base
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ContentSource {
    Library,
    Make,
    Provided,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Art {
    pub style: String,
    #[serde(default)]
    pub palette: Vec<String>,
    #[serde(default)]
    pub lighting: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Budgets {
    pub fps: u32,
    pub triangles: u64,
    pub texture_mb: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Phase {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub status: Status,
    /// The requirement ids this phase serves.
    #[serde(default)]
    pub requirements: Vec<String>,
    #[serde(default)]
    pub tasks: Vec<Task>,
    #[serde(default)]
    pub tests: Vec<TestEntry>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Task {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub status: Status,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TestEntry {
    pub id: String,
    /// The test file, such as `tests/coins.test.ts`.
    pub file: String,
    /// The requirement ids it checks.
    #[serde(default)]
    pub requirements: Vec<String>,
    #[serde(default)]
    pub status: Status,
    /// Locked after the user approved it (read-only to the agent).
    #[serde(default)]
    pub locked: bool,
    /// The file's SHA-256 when it was locked; the gate fails if it changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}
