//! The player's control protocol (engine plan G2.4, §5.2): the host (the
//! Bhippi app, or a test) and `bhippi-player` talk in JSON lines over the
//! player's stdin and stdout, one [`Command`] or [`Event`] per line.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::world::EngineError;

/// The load limit in percent, for the player (engine plan §5.6).
pub const LOAD_LIMIT_ENV: &str = "BHIPPI_LOAD_LIMIT";

/// How the player runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Inside Bhippi: plays in real time at the fixed step; frames go to the Game pane.
    Editor,
    /// For tests and agents: no window, time moves only on `step`.
    Headless,
    /// An exported game on its own.
    Standalone,
}

impl Mode {
    pub fn parse(s: &str) -> Option<Mode> {
        match s {
            "editor" => Some(Mode::Editor),
            "headless" => Some(Mode::Headless),
            "standalone" => Some(Mode::Standalone),
            _ => None,
        }
    }
}

/// Editor handles in normalised frame coordinates. The pivot and basis
/// follow the same projection as the published colour and ID buffers.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Gizmo {
    pub id: crate::world::StableId,
    pub transform: crate::world::Transform,
    pub pivot: [f32; 2],
    pub parent_axes: [[f32; 2]; 3],
    pub local_axes: [[f32; 2]; 3],
    /// The view `pivot` and the axes are in: the active one.
    #[serde(default)]
    pub view: usize,
    /// The pivot in metres of the world.
    #[serde(default)]
    pub world: [f32; 3],
    /// The columns of the parent's world matrix without its place, scale
    /// included; the identity for a root object.
    #[serde(default = "upright")]
    pub parent: [[f32; 3]; 3],
}

fn upright() -> [[f32; 3]; 3] {
    [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
}

/// The handles as one view shows them.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GizmoPlace {
    pub pivot: [f32; 2],
    pub parent_axes: [[f32; 2]; 3],
    pub local_axes: [[f32; 2]; 3],
    /// The pivot is in front of the camera and inside the view.
    pub visible: bool,
}

/// What a view looks through. Each kind has one camera, so a view made
/// large and small again shows the same place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewKind {
    #[default]
    Persp,
    /// Looks down -Y, -Z up on the picture.
    Top,
    /// Looks along -Z.
    Front,
    /// Looks along -X.
    Side,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shading {
    /// Edges only.
    Wire,
    /// Neutral grey in a studio light.
    Solid,
    /// See-through, with edges.
    Xray,
    /// The surfaces' colours in the studio light.
    Textured,
    /// The game's own picture.
    #[default]
    Lit,
}

/// One view of the editor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewState {
    pub kind: ViewKind,
    pub shading: Shading,
    /// Edges over the shaded picture.
    pub wire_over: bool,
    /// The grid, with marks where lights, cameras and empties stand.
    pub grid: bool,
}

/// Where a view is seen from. Directions are unit vectors of the world.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ViewCamera {
    pub kind: ViewKind,
    /// The view's part of the picture: x, y, width, height, each 0 to 1.
    pub rect: [f32; 4],
    pub right: [f32; 3],
    pub up: [f32; 3],
    pub forward: [f32; 3],
    pub position: [f32; 3],
    /// Metres from top to bottom; 0 in perspective.
    pub ortho_height: f32,
    /// Vertical, in degrees; 0 in the flat views.
    pub fov: f32,
    /// How far ahead the point is that orbiting turns around and zooming
    /// goes to.
    pub distance: f32,
}

/// How a selection joins the one before.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectMode {
    #[default]
    Replace,
    Add,
    Remove,
    Toggle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DragPhase {
    Start,
    Move,
    End,
    Cancel,
}

/// What a dragged object snaps to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Snap {
    #[default]
    None,
    /// Whole multiples of this many metres.
    Grid(f32),
    /// Stands on what is under the pointer.
    Surface,
    /// The nearest vertex of another object near the pointer.
    Vertex,
}

/// What `SceneCreate` makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Create {
    Cube,
    Sphere,
    Cylinder,
    Cone,
    Plane,
    Torus,
    Disc,
    Pipe,
    Capsule,
    DirectionalLight,
    PointLight,
    SpotLight,
    Camera,
    Empty,
}

impl Create {
    pub const ALL: [Create; 14] = [
        Create::Cube,
        Create::Sphere,
        Create::Cylinder,
        Create::Cone,
        Create::Plane,
        Create::Torus,
        Create::Disc,
        Create::Pipe,
        Create::Capsule,
        Create::DirectionalLight,
        Create::PointLight,
        Create::SpotLight,
        Create::Camera,
        Create::Empty,
    ];
}

/// A line of the scene tree, in tree order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TreeRow {
    pub id: crate::world::StableId,
    pub depth: u32,
    pub name: String,
    /// What it mostly is: a component name, or empty.
    pub kind: String,
    /// The prefab this is an instance of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefab: Option<String>,
    /// Part of an instance: it comes from the prefab.
    #[serde(default)]
    pub inherited: bool,
}

/// A HUD widget of the tree.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WidgetRow {
    pub id: String,
    pub depth: u32,
    pub kind: crate::files::kinds::UiKind,
}

/// The selected HUD widget, in pixels of the published picture.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Widget {
    pub id: String,
    pub kind: crate::files::kinds::UiKind,
    /// x, y, width, height.
    pub rect: [f32; 4],
    pub parent: [f32; 4],
    pub anchor: crate::files::kinds::Anchor,
    pub offset: [f32; 2],
    /// As the file has it: 0 fits the content.
    pub size: [f32; 2],
    pub text: Option<String>,
    /// Pixels to a point of the file.
    #[serde(default = "one")]
    pub scale: f32,
}

fn one() -> f32 {
    1.0
}

/// A prefab open for editing inside the scene.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scope {
    pub path: String,
    /// Instances of it in this scene; all show the change.
    pub instances: usize,
    pub changed: bool,
}

/// What the editor shows beside the selected object.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EditorState {
    pub widget: Option<Widget>,
    pub scope: Option<Scope>,
    /// The prefab the selected object is made from.
    pub prefab: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrefabStep {
    /// Edit the prefab behind the instance.
    Open {
        id: crate::world::StableId,
    },
    /// Save what changed, for every instance.
    Apply,
    Cancel,
}

/// What the host asks the player to do.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    /// Validate and open a project; `seed` fixes its randomness (default 0).
    Load {
        project: PathBuf,
        seed: Option<u64>,
    },
    /// Open another scene of the loaded project (`scenes/….scene.json`).
    OpenScene {
        file: String,
    },
    /// Run in real time (editor mode).
    Play,
    Pause,
    /// Run exactly `frames` fixed steps (paused or headless).
    Step {
        frames: u64,
    },
    /// Back to the scene exactly as it was before the first Play or Step.
    Stop,
    Query {
        what: Query,
    },
    /// A semantic input action ("jump", "move_x") with its value.
    Input {
        action: String,
        value: f32,
    },
    /// A raw device event, read through the game's action map.
    Device {
        event: crate::input::DeviceEvent,
    },
    /// The Game pane's viewport size in pixels (frames are drawn at it).
    Resize {
        width: u32,
        height: u32,
    },
    /// Reverse or reapply one committed editor operation.
    SceneHistory {
        redo: bool,
    },
    /// Previews are transient. A missing value cancels the gesture.
    SceneTransform {
        id: crate::world::StableId,
        original: crate::world::Transform,
        value: Option<crate::world::Transform>,
        commit: bool,
    },
    /// Asks for an entity's fields, answered with `SceneDetails`.
    SceneInspect {
        id: crate::world::StableId,
    },
    /// Sets fields of one component as one undoable edit. A refused value
    /// comes back as a `scene_field` error whose place is
    /// `<entity>/<component><path>`; nothing is written then.
    SceneFields {
        id: crate::world::StableId,
        component: String,
        changes: Vec<crate::inspect::Change>,
    },
    /// Lays a material of the library on an object as one undoable edit: on
    /// one part of its model, or on all of it. Without `look` it takes away
    /// what lies there. The host brings the material's pictures first.
    SceneLay {
        id: crate::world::StableId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        part: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        look: Option<String>,
    },
    /// Asks for the scene's objects and the HUD's widgets (`SceneTree`).
    SceneTree,
    /// Selects an object or a HUD widget; neither clears.
    SceneSelect {
        #[serde(default)]
        id: Option<crate::world::StableId>,
        #[serde(default)]
        widget: Option<String>,
        /// More objects. The last of `ids`, else `id`, leads.
        #[serde(default)]
        ids: Vec<crate::world::StableId>,
        #[serde(default)]
        mode: SelectMode,
    },
    /// The editor's views: one, or four in a 2 by 2 with a gap of 2 pixels,
    /// in reading order. A running game always has its own camera alone.
    Views {
        views: Vec<ViewState>,
        #[serde(default)]
        active: usize,
    },
    /// Moves the cameras to the selection, or to everything. No view: all.
    SceneFrame {
        #[serde(default)]
        all: bool,
        #[serde(default)]
        view: Option<usize>,
    },
    /// Moves the object by the point taken hold of at `Start`, with the rest
    /// of the selection when it is part of it. One undo step at `End`.
    SceneDrag {
        id: crate::world::StableId,
        pixel: [u32; 2],
        phase: DragPhase,
        #[serde(default)]
        snap: Snap,
    },
    /// Makes a new object on what is at the pixel, else in front of the
    /// camera, and selects it.
    SceneCreate {
        shape: Create,
        #[serde(default)]
        pixel: Option<[u32; 2]>,
    },
    /// Selects every object the rectangle (x, y, width, height in pixels of
    /// the picture with this sequence) touches in the view it starts in.
    ScenePickBox {
        sequence: u64,
        rect: [u32; 4],
        #[serde(default)]
        mode: SelectMode,
    },
    /// Copies an object with everything below it, and selects the copy.
    SceneDuplicate {
        id: crate::world::StableId,
    },
    /// Removes an object with everything below it. Refused while a camera
    /// or a script still needs it.
    SceneDelete {
        id: crate::world::StableId,
    },
    /// Where something dropped at the pixel would stand (`PlacePoint`).
    /// None ends the placing.
    PlacePreview {
        pixel: Option<[u32; 2]>,
    },
    /// Puts a model, picture or prefab of the project in the scene.
    /// `written` are the files just brought in for it, each with its text
    /// before (none when it is new): they are undone with the placing.
    ScenePlace {
        file: String,
        position: [f32; 3],
        #[serde(default)]
        written: Vec<(String, Option<String>)>,
    },
    /// Asks for a HUD widget's fields, answered with `SceneDetails`.
    HudInspect {
        id: String,
    },
    /// Changes a HUD widget: shown only, or saved with `commit`. No
    /// changes end a preview. Also works while the game is paused.
    HudFields {
        id: String,
        changes: Vec<crate::inspect::Change>,
        commit: bool,
    },
    ScenePrefab {
        step: PrefabStep,
    },
    /// Deletes assets nothing in the project uses (undoable).
    RemoveUnused {
        files: Vec<String>,
    },
    /// Editor-only camera increments, in radians and local metres. In the
    /// flat views `travel` is in parts of the view's height and nothing turns.
    Navigate {
        turn: [f32; 2],
        travel: [f32; 3],
        orbit: bool,
        #[serde(default)]
        view: usize,
        /// Multiplies the distance, or the height of a flat view.
        #[serde(default = "one")]
        zoom: f32,
        /// What stays in place while zooming, 0 to 1 over the whole picture.
        #[serde(default)]
        at: Option<[f32; 2]>,
    },
    /// A click on the picture with this sequence, also on the HUD while the
    /// game is paused. None frames the current selection.
    ScenePick {
        sequence: u64,
        pixel: Option<[u32; 2]>,
        #[serde(default)]
        mode: SelectMode,
    },
    /// Asks what is at a pixel of the picture with this sequence, answered
    /// with `Under`. Nothing is selected or drawn.
    SceneUnder {
        sequence: u64,
        pixel: [u32; 2],
    },
    /// The pointer over the viewport, in pixels from its top-left; `down`
    /// set when a button changed. HUD buttons take clicks first (a click
    /// fires the action `ui:<button id>` for one step); the rest reach the
    /// game as the mouse.
    Pointer {
        x: f32,
        y: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        down: Option<bool>,
    },
    /// Runs an acceptance test (`tests/*.test.ts`) from the scene as saved:
    /// its `frames` steps with its `inputs` (none when `no_input`), then its
    /// `check()`. The scene is restored afterwards.
    Test {
        file: String,
        #[serde(default)]
        no_input: bool,
    },
    /// Files may have changed on disk: a stopped editor reads the project
    /// again if something other than its own edits did (undo is kept).
    Refresh,
    /// A script changed on disk: transpile and swap it in, keeping its state.
    ReloadScript {
        file: String,
    },
    Quit,
    /// Ends the process at once, as a crash would (only when the player was
    /// started with `BHIPPI_PLAYER_ALLOW_ABORT=1`, for crash tests).
    Abort,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Query {
    /// Frame, playing and the state hash.
    State,
    /// The current scene as JSON text.
    Scene,
    /// What a picture of this many pixels shows besides the scene.
    Picture { width: u32, height: u32 },
}

/// What the player tells the host.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    SceneSelection {
        gizmo: Option<Gizmo>,
        #[serde(default)]
        can_undo: bool,
        #[serde(default)]
        can_redo: bool,
        /// What else is selected; the gizmo's object leads, selected last.
        #[serde(default)]
        others: Vec<crate::world::StableId>,
        /// The gizmo's handles in each view, in the views' order.
        #[serde(default)]
        places: Vec<GizmoPlace>,
        /// Only cameras moved since the last of these: the scene, what is
        /// selected and its fields are as they were.
        #[serde(default)]
        camera_only: bool,
    },
    Under {
        pixel: [u32; 2],
        id: Option<crate::world::StableId>,
        view: usize,
        /// It is what the rest stands on or before: land, water, a far
        /// hillside. A drag that begins on it means a rectangle.
        #[serde(default)]
        ground: bool,
    },
    /// A camera moved or the views changed; one for each view.
    Views {
        views: Vec<ViewCamera>,
    },
    SceneTree {
        rows: Vec<TreeRow>,
        widgets: Vec<WidgetRow>,
    },
    /// Sent when it changes.
    EditorState {
        state: Box<EditorState>,
    },
    /// The place under the pointer; none where nothing can stand. `at` is
    /// where it shows on the picture, 0 to 1.
    PlacePoint {
        position: Option<[f32; 3]>,
        at: [f32; 2],
    },
    /// The last edit left these assets without a use.
    Unused {
        files: Vec<String>,
    },
    /// The fields of the entity asked for; none when it is gone.
    SceneDetails {
        details: Option<Box<crate::inspect::Details>>,
    },
    /// Started and listening.
    Ready {
        version: String,
        mode: Mode,
    },
    /// A project is open.
    Loaded {
        name: String,
        scene: String,
        entities: usize,
    },
    /// The simulation's state now.
    State {
        frame: u64,
        playing: bool,
        hash: u64,
    },
    /// Stopped and restored.
    Stopped {
        frame: u64,
        hash: u64,
    },
    /// The scene as text (for `Query::Scene`).
    Scene {
        text: String,
    },
    /// The HUD laid out for the size asked for, and the particles
    /// (`Query::Picture`): with the scene, all there is to draw.
    Picture {
        hud: Vec<crate::hud::Placed>,
        particles: Vec<crate::particles::Sprite>,
    },
    /// An input action reached the game on this frame.
    InputSeen {
        action: String,
        value: f32,
        frame: u64,
    },
    /// A script was reloaded in `ms` milliseconds.
    Reloaded {
        file: String,
        ms: f64,
    },
    Error {
        error: EngineError,
    },
    /// A test's verdict: `check()` returned true, or the reason it did not.
    TestResult {
        file: String,
        no_input: bool,
        passed: bool,
        message: String,
        frames: u64,
        /// Input actions the test sends (0: nothing to remove for the no-input control).
        inputs: usize,
    },
    Log {
        text: String,
    },
    /// How the player draws to stay under the load limit (said when it
    /// changes): the GPU's load, all programs, in percent; pictures a second
    /// at most; and the drawn size as a part of the asked one.
    Load {
        gpu: f32,
        cap: f32,
        scale: f32,
        held: bool,
        limit: u32,
    },
    /// Quitting.
    Bye,
}

/// One message as a line of JSON (no newline inside).
pub fn to_line<T: Serialize>(message: &T) -> String {
    let mut s = serde_json::to_string(message).expect("protocol messages serialize");
    s.push('\n');
    s
}
