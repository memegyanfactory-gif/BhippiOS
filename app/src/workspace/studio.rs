//! Model mode and Paint mode (engine plan G3.13): one asset of the game in
//! one view or four, chosen and edited as in Maya, with tools that write
//! the same command lists agents write (`bhippi_game::studio`).
//!
//! `stage` has the views, the mouse and the keys; `acts` the tools and the
//! menus; `panels` what floats on the picture and the side panel; this
//! file the asset and its edits.

mod acts;
mod cutting;
mod modifiers;
mod panels;
mod points;
mod posing;
mod stage;

use std::cell::Cell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bhippi_engine::world::EngineError;
use bhippi_game::studio::{
    self, After, Chosen, Deform, Facts, Kind, Marks, Mode, Model, Renderer, Shape, Side, Stamp,
    Studio, geom,
};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::tooltip;
use bhippi_ui::marking::{Marked, MarkingMenu};
use bhippi_ui::theme::{
    RADIUS_SM, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_META, TEXT_UI, Theme, active_theme,
};
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{
    Bounds, ClickEvent, Context, Corners, Div, Entity, EventEmitter, FocusHandle, Hsla,
    KeyDownEvent, KeyUpEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PathBuilder, Pixels, Point, Render, RenderImage, ScrollWheelEvent, SharedString, Window,
    canvas, div, point, prelude::*, px, size,
};

use super::game_pane::{button, card, divider, fact, menu_row, own_presses};
use super::manip::{self, Held, Lens, Manip, Part, Tool, V2};
use acts::{ADD, Dial, Make, Number, SHADINGS, Second, act, tip, tools_for};
use stage::{Holds, LoopAt, Pane, Press};

/// The asset opened first in a project that has none.
const FIRST: &str = "workpiece";
/// How often the lists are looked at for an agent's edits.
const WATCH: Duration = Duration::from_millis(800);
/// The checks run when nothing was edited for this long.
const REST: Duration = Duration::from_millis(700);
/// How long a short message stays.
const NOTE: Duration = Duration::from_millis(2600);

/// Fill colours: name, colour, roughness.
const FILLS: [(&str, [f32; 3], f32); 6] = [
    ("clay", [0.70, 0.30, 0.18], 0.7),
    ("sand", [0.80, 0.70, 0.50], 0.8),
    ("leaf", [0.28, 0.50, 0.22], 0.6),
    ("sky", [0.18, 0.42, 0.72], 0.45),
    ("chalk", [0.88, 0.87, 0.84], 0.65),
    ("coal", [0.10, 0.10, 0.11], 0.55),
];

/// The starter smart materials (`material_apply`).
const MATERIALS: [(&str, &str); 6] = [
    ("painted_metal_worn", "Worn painted metal"),
    ("rusty_iron", "Rusty iron"),
    ("worn_plastic", "Worn plastic"),
    ("dusty_stone", "Dusty stone"),
    ("polished_gold", "Polished gold"),
    ("rubber", "Rubber"),
];

/// Where the stage was last laid out, and the window's scale.
type Area = Rc<Cell<Option<(Bounds<Pixels>, f32)>>>;

/// The user went back to the scene.
pub struct StudioClosed;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    Assets,
    Materials,
}

/// An edit that can be taken back: how many steps it wrote, and what was
/// chosen before it.
struct Past {
    steps: usize,
    chosen: Chosen,
    mode: Mode,
}

/// An edit taken back, to be made again.
struct Future {
    paint: bool,
    lines: Vec<String>,
    chosen: Chosen,
    mode: Mode,
}

/// What one edit has to leave behind when it is done.
enum Trace {
    /// A new edit.
    New(Option<Box<Dial>>),
    /// One that had been taken back.
    Redo,
}

type Later = Box<dyn FnOnce(&mut StudioView, &mut Context<StudioView>)>;

pub struct StudioView {
    root: PathBuf,
    studio: Option<Arc<Studio>>,
    paint: bool,
    facts: Facts,
    /// What the checks found the last time the hand rested.
    problems: Vec<String>,
    /// The lists as last read; another stamp means an agent wrote them.
    stamp: Stamp,
    error: Option<String>,
    /// A short message, gone by itself.
    note: Option<(SharedString, Instant)>,

    model: Option<Arc<Model>>,
    /// The model's points with the drags that are not commands yet.
    shape: Option<Arc<Shape>>,
    /// The drag going on: one drag, or with soft selection and symmetry
    /// up to three (direct, mirrored, on the plane).
    live: Vec<Deform>,
    settling: VecDeque<Vec<Deform>>,
    marks: Arc<Marks>,
    rig_open: bool,
    bone_index: usize,
    bone_name: Entity<TextInput>,
    joint_start: Option<[f32; 3]>,
    /// A bone or IK ring held by the mouse (G5.2).
    pose_drag: Option<posing::PoseDrag>,
    /// The shape key that vertex drags sculpt, while one is chosen.
    shape_edit: Option<String>,
    /// The other bone a new constraint copies or looks at.
    bone_source: usize,
    /// The rig panel's page: skeleton, weights, pose, shape keys.
    rig_tab: usize,
    renderer: Arc<Mutex<Renderer>>,
    /// The Modifiers panel (G4.26).
    stack: modifiers::StackUi,

    chosen: Chosen,
    mode: Mode,
    /// The kind F8 goes back to.
    component: Mode,
    /// The middle of what is chosen.
    pivot: Option<manip::V3>,
    /// Choosing takes what is hidden too.
    through: bool,

    editing: bool,
    /// The edit going on numbers the mesh afresh.
    renumbering: bool,
    queue: VecDeque<Later>,
    past: Vec<Past>,
    future: Vec<Future>,
    dial: Option<Dial>,
    /// The mode before the tool now running changed it.
    mode_before: Option<Mode>,
    /// Drags at the front of the queue.
    waiting_drags: usize,
    /// What G does again.
    last: Option<&'static str>,

    views: [Pane; 4],
    active: usize,
    quad: bool,
    grid: bool,
    /// The grid's spacing and reach, kept while the model is edited so
    /// the floor stays still; set again when the model is framed whole.
    grid_at: Option<(f32, i32)>,
    /// The whole stage, and the window's scale.
    area: Area,
    /// Pictures no longer shown, still in the window's atlas.
    stale: Vec<Arc<RenderImage>>,
    /// A model not yet framed.
    fresh: bool,

    manip_tool: Tool,
    /// The manipulator's, in pixels.
    size: f32,
    holds: Holds,
    press: Option<Press>,
    pointer: Point<Pixels>,
    hot: Option<(Kind, u32)>,
    hot_part: Option<Part>,
    hot_view: usize,
    /// Inserting an edge loop, and where it would go.
    looping: bool,
    /// Target weld (G4.23): a vertex dragged onto another is welded to it.
    welding: bool,
    hot_edge: Option<LoopAt>,
    /// The cutting tools (G4.22).
    cut: cutting::Cuts,
    last_pick: Option<(Kind, u32)>,
    before_double: Option<(Kind, u32)>,
    wheeled: Option<Instant>,
    space: Option<Instant>,
    space_menu: bool,

    /// The whole editor's width and height.
    room: Rc<Cell<(f32, f32)>>,
    /// The side panel of a wide editor, and its width.
    side_open: bool,
    side_width: f32,
    /// The command line is open, and gets the keys at the next draw.
    typing: bool,
    to_command: bool,

    menu: Option<Menu>,
    marking: Entity<MarkingMenu>,
    command: Entity<TextInput>,
    new_name: Entity<TextInput>,
    focus: FocusHandle,
    focused: bool,
    /// Soft selection, symmetry, snapping, pivot and hiding (G4.24/25).
    points: points::Points,
}

impl EventEmitter<StudioClosed> for StudioView {}

fn line_input(hint: &'static str, cx: &mut Context<StudioView>) -> Entity<TextInput> {
    cx.new(|cx| {
        let mut input = TextInput::new(cx);
        input.set_placeholder(hint, cx);
        input.set_max_lines(1, cx);
        input
    })
}

/// These keep every id, so what is chosen stays so.
fn keeps(line: &str) -> bool {
    let name = line.split_whitespace().next().unwrap_or("");
    let name = name.strip_prefix("soft_").unwrap_or(name);
    let point_tools = ["sphere_", "push_", "pull_", "smooth_", "randomize_"];
    ["move_", "turn_", "scale_", "average_"].iter().chain(&point_tools).any(|k| name.starts_with(k))
        && (name.ends_with("_points") || name.ends_with("_faces"))
}

impl StudioView {
    pub fn new(root: PathBuf, paint: bool, cx: &mut Context<Self>) -> Self {
        let command = line_input("Type a command", cx);
        cx.subscribe(&command, |this, _, event, cx| {
            if let TextInputEvent::Submit(text) = event {
                let text = text.trim().to_string();
                if !text.is_empty() {
                    this.typed(text, cx);
                }
            }
        })
        .detach();
        let new_name = line_input("Name of a new asset", cx);
        cx.subscribe(&new_name, |this, input, event, cx| {
            if let TextInputEvent::Submit(text) = event
                && let Some(name) = studio::file_name(text)
            {
                input.update(cx, |input, cx| input.clear(cx));
                this.open(&name, cx);
            }
        })
        .detach();
        let marking = cx.new(MarkingMenu::new);
        cx.subscribe(&marking, |this, _, m: &Marked, cx| this.act(&m.id, cx)).detach();
        let first = studio::assets(&root).into_iter().next().unwrap_or_else(|| FIRST.into());
        let mut this = Self {
            root,
            studio: None,
            paint,
            facts: Facts::default(),
            problems: Vec::new(),
            stamp: Stamp::default(),
            error: None,
            note: None,
            model: None,
            shape: None,
            live: Vec::new(),
            settling: VecDeque::new(),
            marks: Arc::default(),
            rig_open: false,
            bone_index: 0,
            bone_name: line_input("Bone name", cx),
            joint_start: None,
            pose_drag: None,
            shape_edit: None,
            bone_source: 0,
            rig_tab: 0,
            renderer: Arc::default(),
            stack: modifiers::StackUi::default(),
            chosen: Chosen::default(),
            mode: Mode::Object,
            component: Mode::Face,
            pivot: None,
            through: true,
            editing: false,
            renumbering: false,
            queue: VecDeque::new(),
            past: Vec::new(),
            future: Vec::new(),
            dial: None,
            mode_before: None,
            waiting_drags: 0,
            last: None,
            views: Side::ALL.map(Pane::new),
            active: 1,
            quad: false,
            grid: true,
            grid_at: None,
            area: Rc::new(Cell::new(None)),
            stale: Vec::new(),
            fresh: true,
            manip_tool: Tool::Move,
            size: manip::SIZE,
            holds: Holds::default(),
            press: None,
            pointer: Point::default(),
            hot: None,
            hot_part: None,
            hot_view: 1,
            looping: false,
            welding: false,
            hot_edge: None,
            cut: cutting::Cuts::default(),
            last_pick: None,
            before_double: None,
            wheeled: None,
            space: None,
            space_menu: false,
            room: Rc::default(),
            side_open: true,
            side_width: panels::SIDE.usual,
            typing: false,
            to_command: false,
            menu: None,
            marking,
            command,
            new_name,
            focus: cx.focus_handle(),
            focused: false,
            points: points::Points::default(),
        };
        this.open(&first, cx);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(WATCH).await;
                let Ok(studio) = this.read_with(cx, |this, _| this.studio.clone()) else { break };
                let Some(studio) = studio else { continue };
                let asked = studio.clone();
                let stamp = cx.background_spawn(async move { asked.stamp() }).await;
                let seen = this.update(cx, |this, cx| this.written(&studio, stamp, cx));
                if seen.is_err() {
                    break;
                }
            }
        })
        .detach();
        this
    }

    /// For the smoke run's scripted hands.
    pub(super) fn smoke_facts(&self) -> serde_json::Value {
        let c = &self.chosen;
        serde_json::json!({
            "ready": self.model.is_some() && self.views[self.active].frame.is_some(),
            "mode": format!("{:?}", self.mode),
            "vertices": c.vertices.len(), "edges": c.edges.len(), "faces": c.faces.len(),
            "pivot": self.pivot,
            "through": self.goes_through(self.active),
            "eye": format!("{:?}", self.views[self.active].eye),
            "quad": self.quad, "steps": self.past.len(), "error": self.error,
        })
    }

    pub(super) fn open_for_edit(&mut self, name: &str, cx: &mut Context<Self>) {
        self.open(name, cx);
        self.mode = Mode::Face;
    }

    /// Opens another asset, or a new one.
    pub fn open(&mut self, name: &str, cx: &mut Context<Self>) {
        self.bone_index = 0;
        self.joint_start = None;
        self.bone_name.update(cx, |input, cx| input.clear(cx));
        self.menu = None;
        self.error = None;
        self.press = None;
        self.live.clear();
        self.settling.clear();
        self.points.hidden = Default::default();
        self.queue.clear();
        self.waiting_drags = 0;
        self.fresh = true;
        self.grid_at = None;
        self.forget();
        self.chosen = Chosen::default();
        match Studio::open(&self.root, name) {
            Ok(s) => self.studio = Some(Arc::new(s)),
            Err(e) => self.error = Some(e.message),
        }
        self.reload(cx);
    }

    /// What was edited before does not fit any more.
    fn forget(&mut self) {
        self.past.clear();
        self.future.clear();
        self.dial = None;
        self.stack.reset();
    }

    /// The lists on disk are these now: an agent's edit is shown, and what
    /// was chosen before it may not be there any more.
    fn written(&mut self, studio: &Arc<Studio>, stamp: Stamp, cx: &mut Context<Self>) {
        let open = self.studio.as_ref().is_some_and(|s| Arc::ptr_eq(s, studio));
        if open && !self.editing && self.press.is_none() && stamp != self.stamp {
            self.forget();
            self.chosen = Chosen::default();
            self.reload(cx);
        }
    }

    /// Reads the asset again, with no edit.
    fn reload(&mut self, cx: &mut Context<Self>) {
        self.job(|_| Ok(()), |_, _, _| {}, cx);
    }

    /// The smoke run: a block with a face chosen, or a material on it.
    /// `BHIPPI_STUDIO_DEMO` opens a menu or a state the run cannot reach
    /// with posted keys.
    pub fn demo(&mut self, paint: bool, cx: &mut Context<Self>) {
        self.job(
            move |s| {
                if s.facts()?.faces == 0 {
                    s.add("cube")?;
                    let top = Chosen::one(Kind::Face, [2]);
                    let inset = ["inset faces=[2] fraction=0.3".to_string()];
                    s.model_edit(0, &inset, &top, After::Faces)?;
                }
                if paint {
                    s.run(true, &[fill("clay", FILLS[0].1, FILLS[0].2)])?;
                    s.run(true, &["material_apply name=painted_metal_worn".into()])?;
                }
                if !paint
                    && std::env::var("BHIPPI_STUDIO_DEMO").as_deref() == Ok("rig")
                    && s.model()?.is_some_and(|m| m.mesh().rig.bones().is_empty())
                {
                    s.run(
                        false,
                        &[
                            "bone index=0 label=Base parent=0 head=[0,0,0] tail=[0,0,0.5]".into(),
                            "bone index=1 label=Spine parent=1 head=[0,0,0.5] tail=[0,0,1]".into(),
                            "bind_weights".into(),
                            "ik_chain index=0 label=IK_Spine tip=1 length=2 target=[0,0,1] pole=[0,1,0.5]"
                                .into(),
                            "shape_key label=Lean value=0".into(),
                        ],
                    )?;
                }
                let stacked = std::env::var("BHIPPI_STUDIO_DEMO").as_deref() == Ok("modifiers");
                if !paint && stacked && s.facts()?.stack.is_empty() {
                    s.run(
                        false,
                        &[
                            "modifier_bevel at=0 width=0.06".into(),
                            "modifier_subdivision at=1 levels=2".into(),
                            "modifier_array at=2 count=2 offset=[1.4, 0, 0] merge=0".into(),
                            "modifier_switch at=2 on=0".into(),
                        ],
                    )?;
                }
                Ok(())
            },
            move |this, done, cx| {
                if !paint && done.is_some() {
                    this.mode = Mode::Face;
                    this.chosen = Chosen::one(Kind::Face, [2]);
                }
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_millis(900)).await;
                    let _ = this.update(cx, |this, cx| {
                        let what = std::env::var("BHIPPI_STUDIO_DEMO").unwrap_or_default();
                        this.demo_state(&what, cx);
                    });
                })
                .detach();
            },
            cx,
        );
    }

    /// Something to look at: `create`, `edit`, `mode`, `convert` and `view`
    /// open the menus; `edges` marks a seam and opens the Edges menu;
    /// anything else is a tool's name.
    fn demo_state(&mut self, what: &str, cx: &mut Context<Self>) {
        let Some((area, _)) = self.area.get() else { return };
        let menu = match what {
            "rig" => {
                self.bone_index = 1;
                // The page shown: BHIPPI_STUDIO_RIG_TAB=0..3 (skeleton, weights, pose, keys).
                self.rig_tab = std::env::var("BHIPPI_STUDIO_RIG_TAB")
                    .ok()
                    .and_then(|t| t.parse().ok())
                    .unwrap_or(2usize)
                    .min(3);
                return self.rig_action("rig-toggle", cx);
            }
            "modifiers" => return self.demo_modifiers(cx),
            "" => return,
            "edges" => {
                // G4.23: the top's rim marked as a seam, the Edges menu open.
                let Some(model) = self.model.clone() else { return };
                let rim: Vec<u32> =
                    model.mesh().face_halfedges(geom::FaceId(2)).map(|h| h.edge().0).collect();
                self.mode = Mode::Edge;
                self.chosen = Chosen::one(Kind::Edge, rim);
                self.remark(cx);
                self.act("mark-seam", cx);
                self.shift_menu()
            }
            "create" => {
                self.put(Chosen::default());
                self.remark(cx);
                self.shift_menu()
            }
            "edit" => self.shift_menu(),
            "mode" => self.mode_menu(),
            "convert" => self.convert_menu(),
            "view" => self.view_menu(),
            tools => return tools.split(',').for_each(|id| self.act(id, cx)),
        };
        self.open_menu(menu, area.center(), true, cx);
    }

    /// The pictures held, for the window to let go of.
    pub fn take_pictures(&mut self) -> Vec<Arc<RenderImage>> {
        self.stale.extend(self.views.iter_mut().filter_map(|v| v.picture.take()));
        std::mem::take(&mut self.stale)
    }

    // ------------------------------------------------------------- edits

    /// For when the edit going on is done.
    fn later(&mut self, what: impl FnOnce(&mut Self, &mut Context<Self>) + 'static) {
        self.queue.push_back(Box::new(what));
    }

    /// The next thing that waited; not while the hand holds points whose
    /// numbers it could change.
    fn go_on(&mut self, cx: &mut Context<Self>) {
        while !self.editing && !self.press.as_ref().is_some_and(Press::holds) {
            let Some(next) = self.queue.pop_front() else { break };
            next(self, cx);
        }
    }

    /// Work on the asset off the UI thread, one piece at a time; then what
    /// is shown follows. `done` gets nothing when the work was refused.
    fn job<T: Send + 'static>(
        &mut self,
        work: impl FnOnce(&Studio) -> Result<T, EngineError> + Send + 'static,
        done: impl FnOnce(&mut Self, Option<T>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.editing {
            return self.later(move |this, cx| this.job(work, done, cx));
        }
        let Some(studio) = self.studio.clone() else { return };
        self.editing = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let asked = studio.clone();
            let (result, stamp, facts, model) = cx
                .background_spawn(async move {
                    let result = work(&studio);
                    // Before the facts: what is written after it is new.
                    let stamp = studio.stamp();
                    (result, stamp, studio.facts(), studio.model())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.editing = false;
                // Another asset was opened meanwhile; its turn is next.
                if !this.studio.as_ref().is_some_and(|s| Arc::ptr_eq(s, &asked)) {
                    this.renumbering = false;
                    return this.go_on(cx);
                }
                this.stamp = stamp;
                match facts {
                    Ok(f) => this.facts = f,
                    Err(e) => this.error = Some(e.message),
                }
                match model {
                    Ok(m) => {
                        this.fresh |= this.model.is_none() && m.is_some();
                        this.model = m;
                    }
                    Err(e) => this.error = Some(e.message),
                }
                let result = result.map_err(|e| this.error = Some(e.message)).ok();
                done(this, result, cx);
                if let Some(model) = &this.model {
                    this.bone_index =
                        this.bone_index.min(model.mesh().rig.bones().len().saturating_sub(1));
                }
                if let Some(m) = &this.model {
                    this.chosen.keep(m.mesh());
                }
                this.keep_hidden();
                (this.hot, this.hot_edge) = (None, None);
                this.cut_model_changed();
                this.reshape();
                this.remark(cx);
                this.check_later(cx);
                this.go_on(cx);
                // A drag that waited for new faces to hold.
                if !this.renumbering && this.press.as_ref().is_some_and(Press::waits) {
                    this.pull(cx);
                }
            });
        })
        .detach();
    }

    /// One edit of the model, which can be taken back as one.
    fn edit(
        &mut self,
        work: impl FnOnce(&Studio) -> Result<Chosen, EngineError> + Send + 'static,
        trace: Trace,
        (chosen, mode): (Chosen, Mode),
        cx: &mut Context<Self>,
    ) {
        let before = self.facts.model_steps;
        self.renumbering = true;
        self.job(
            work,
            move |this, now, _| {
                this.renumbering = false;
                let Some(now) = now else {
                    this.mode = mode;
                    return;
                };
                let steps = this.facts.model_steps.saturating_sub(before);
                this.chosen = now;
                match trace {
                    Trace::New(dial) => {
                        this.future.clear();
                        this.dial = dial.map(|d| *d);
                    }
                    Trace::Redo => this.dial = None,
                }
                if steps > 0 {
                    this.past.push(Past { steps, chosen, mode });
                }
            },
            cx,
        );
    }

    /// Runs a tool on what is chosen. With a number, that can be changed
    /// right after.
    fn tool(
        &mut self,
        label: &'static str,
        number: Option<Number>,
        make: Make,
        after: After,
        second: Option<Second>,
        cx: &mut Context<Self>,
    ) {
        let before = (self.chosen.clone(), self.mode_before.take().unwrap_or(self.mode));
        self.renumbering = true;
        if self.editing {
            return self.later(move |this, cx| {
                this.mode_before = Some(before.1);
                this.tool(label, number, make, after, second, cx);
            });
        }
        let value = number.map_or(0., |n| n.2);
        let lines = make(value);
        let chosen = before.0.clone();
        let dial = number.map(|(name, unit, value, range, fine)| Dial {
            label,
            name,
            unit,
            value,
            range,
            fine,
            make,
            before: chosen.clone(),
            after,
            held: None,
            wanted: None,
            second,
        });
        self.dial = None;
        self.edit(
            move |s| s.model_edit(0, &lines, &chosen, after),
            Trace::New(dial.map(Box::new)),
            before,
            cx,
        );
    }

    /// The last tool again, with the number its dial has now.
    fn run_dial(&mut self, cx: &mut Context<Self>) {
        let (Some(d), Some(past)) = (&mut self.dial, self.past.last()) else { return };
        d.wanted = None;
        let (lines, chosen, after, back) =
            ((d.make)(d.value), d.before.clone(), d.after, past.steps);
        let mode = self.mode;
        self.renumbering = true;
        self.job(
            move |s| s.model_edit(back, &lines, &chosen, after),
            move |this, now, cx| {
                this.renumbering = false;
                if let Some(now) = now {
                    this.chosen = now;
                    this.mode = mode;
                }
                if this.dial.as_ref().is_some_and(|d| d.wanted.is_some()) {
                    // First in line: nothing else can have run yet.
                    this.queue.push_front(Box::new(|this, cx| this.run_dial(cx)));
                }
                cx.notify();
            },
            cx,
        );
    }

    /// A drag's command. Its points are shown moved already.
    fn moved_points(&mut self, line: String, cx: &mut Context<Self>) {
        // Sculpting a shape key (G5.2): a move goes into the key.
        let line = match (&self.shape_edit, line.strip_prefix("move_points ")) {
            (Some(key), Some(rest)) => format!("shape_key_move label={key} {rest}"),
            (Some(_), None) => {
                self.settling.pop_back();
                self.reshape();
                self.redraw_all(cx);
                return self
                    .say("Only moving (W, without soft selection) goes into a shape key", cx);
            }
            (None, _) => line,
        };
        let settles = self.settling.len();
        let run = move |this: &mut Self, cx: &mut Context<Self>| {
            let before = this.facts.model_steps;
            let (chosen, mode) = (this.chosen.clone(), this.mode);
            let same = chosen.clone();
            this.dial = None;
            this.job(
                move |s| s.model_edit(0, &[line], &same, After::Same),
                move |this, now, _| {
                    if settles > 0 {
                        this.settling.pop_front();
                    }
                    if now.is_some() && this.facts.model_steps > before {
                        this.future.clear();
                        let steps = this.facts.model_steps - before;
                        this.past.push(Past { steps, chosen, mode });
                    }
                },
                cx,
            );
        };
        if self.editing {
            // Before what may number the points afresh.
            let place = self.waiting_drags;
            self.waiting_drags += 1;
            self.queue.insert(
                place.min(self.queue.len()),
                Box::new(move |this, cx| {
                    this.waiting_drags = this.waiting_drags.saturating_sub(1);
                    run(this, cx)
                }),
            );
        } else {
            run(self, cx);
            self.go_on(cx);
        }
    }

    /// Adds a solid and chooses it.
    fn add(&mut self, solid: &'static str, cx: &mut Context<Self>) {
        self.dial = None;
        let before = (self.chosen.clone(), self.mode_before.take().unwrap_or(self.mode));
        self.edit(move |s| s.add(solid), Trace::New(None), before, cx);
    }

    /// A typed command, in the mode in front. It leaves the box when it ran;
    /// refused, it stays to be put right.
    fn typed(&mut self, line: String, cx: &mut Context<Self>) {
        let typed = line.clone();
        let clear = move |this: &mut Self, cx: &mut Context<Self>| {
            this.command.update(cx, |input, cx| {
                if input.text().trim() == typed {
                    input.clear(cx);
                }
            });
        };
        if self.paint {
            return self.paint_run(vec![line], clear, cx);
        }
        let after = if keeps(&line) { After::Same } else { After::Nothing };
        let (chosen, mode, before) = (self.chosen.clone(), self.mode, self.facts.model_steps);
        let same = chosen.clone();
        self.dial = None;
        self.job(
            move |s| s.model_edit(0, &[line], &same, after),
            move |this, now, cx| {
                let Some(now) = now else { return };
                this.chosen = now;
                this.future.clear();
                let steps = this.facts.model_steps.saturating_sub(before);
                this.past.push(Past { steps, chosen, mode });
                clear(this, cx);
            },
            cx,
        );
    }

    /// Runs painting commands.
    fn run(&mut self, commands: Vec<String>, cx: &mut Context<Self>) {
        self.paint_run(commands, |_, _| {}, cx);
    }

    fn paint_run(
        &mut self,
        commands: Vec<String>,
        done: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.job(
            move |s| s.run(true, &commands),
            move |this, ran, cx| {
                if ran.is_some() {
                    this.future.clear();
                    done(this, cx);
                }
            },
            cx,
        );
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        if self.editing {
            return self.later(|this, cx| this.undo(cx));
        }
        let paint = self.paint;
        let steps = if paint { self.facts.paint_steps } else { self.facts.model_steps };
        if steps == 0 {
            return self.say("Nothing to undo", cx);
        }
        let last = if paint { None } else { self.past.pop() };
        let back = last.as_ref().map_or(1, |p| p.steps).max(1);
        self.dial = None;
        self.renumbering = !paint;
        let (chosen, mode) = (self.chosen.clone(), self.mode);
        self.job(
            move |s| {
                let mut lines = Vec::new();
                for _ in 0..back {
                    let mut taken = s.undo(paint)?;
                    taken.append(&mut lines);
                    lines = taken;
                }
                Ok(lines)
            },
            move |this, lines, _| {
                this.renumbering = false;
                let Some(lines) = lines else { return };
                this.future.push(Future { paint, lines, chosen, mode });
                if !paint {
                    this.chosen = last.as_ref().map(|p| p.chosen.clone()).unwrap_or_default();
                    this.mode = last.map_or(this.mode, |p| p.mode);
                }
            },
            cx,
        );
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        if self.editing {
            return self.later(|this, cx| this.redo(cx));
        }
        let Some(next) = self.future.pop_if(|f| f.paint == self.paint) else {
            return self.say("Nothing to redo", cx);
        };
        if next.paint {
            return self.job(move |s| s.run(true, &next.lines), |_, _, _| {}, cx);
        }
        let before = (self.chosen.clone(), self.mode);
        self.mode = next.mode;
        let Future { lines, chosen, .. } = next;
        // The same commands on the same mesh give the same numbers.
        let work = move |s: &Studio| {
            s.model_edit(0, &lines, &Chosen::default(), After::Nothing).map(|_| chosen)
        };
        self.edit(work, Trace::Redo, before, cx);
    }

    /// A short message over the stage.
    fn say(&mut self, what: impl Into<SharedString>, cx: &mut Context<Self>) {
        let since = Instant::now();
        self.note = Some((what.into(), since));
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NOTE).await;
            let _ = this.update(cx, |this, cx| {
                if this.note.as_ref().is_some_and(|n| n.1 == since) {
                    this.note = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Checks the mesh once the hand rests: they replay the whole list.
    fn check_later(&mut self, cx: &mut Context<Self>) {
        let (stamp, Some(studio)) = (self.stamp, self.studio.clone()) else { return };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REST).await;
            let rests = this.read_with(cx, |this, _| !this.editing && this.stamp == stamp);
            if !rests.unwrap_or(false) {
                return;
            }
            let found = cx.background_spawn(async move { studio.problems() }).await;
            let _ = this.update(cx, |this, cx| {
                let found = found.unwrap_or_default();
                if this.stamp == stamp && this.problems != found {
                    this.problems = found;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn set_mode(&mut self, paint: bool, cx: &mut Context<Self>) {
        if self.paint == paint {
            return;
        }
        self.paint = paint;
        self.menu = None;
        self.error = None;
        self.dial = None;
        self.looping = false;
        self.welding = false;
        self.cut.tool = None;
        self.command.update(cx, |input, cx| input.clear(cx));
        self.remark(cx);
    }

    /// A layer name that is not taken.
    fn free_name(&self, base: &str) -> String {
        let taken = |n: &str| self.facts.layers.iter().any(|l| l.name == n);
        if !taken(base) {
            return base.to_string();
        }
        (2..).map(|i| format!("{base}_{i}")).find(|n| !taken(n)).unwrap_or_default()
    }

    // ------------------------------------------------------------ panels

    fn menu(&self, menu: Menu, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = div().flex().flex_col().p(px(SPACE_XS)).w(px(220.));
        match menu {
            Menu::Assets => {
                for (id, glyph, label, paint) in [
                    ("to-shape", Icon::Pencil, "Shape", false),
                    ("to-paint", Icon::Palette, "Paint", true),
                ] {
                    list = list.child(
                        menu_row(id, glyph, label, self.paint == paint, theme)
                            .on_click(cx.listener(move |this, _, _, cx| this.set_mode(paint, cx))),
                    );
                }
                list =
                    list.child(div().h(px(1.)).my(px(SPACE_XS)).mx(px(SPACE_XS)).bg(theme.border));
                let mut names = div()
                    .id("studio-assets-list")
                    .flex()
                    .flex_col()
                    .max_h(px(240.))
                    .overflow_y_scroll();
                let open = self.studio.as_ref().map(|s| s.name().to_string());
                for name in studio::assets(&self.root) {
                    let on = open.as_deref() == Some(name.as_str());
                    let id = gpui::SharedString::from(format!("asset-{name}"));
                    names = names.child(
                        menu_row(id, Icon::Cube, &name, on, theme)
                            .on_click(cx.listener(move |this, _, _, cx| this.open(&name, cx))),
                    );
                }
                list = list.child(names).child(
                    div()
                        .mt(px(SPACE_XS))
                        .h(px(30.))
                        .px(px(SPACE_SM))
                        .flex()
                        .items_center()
                        .gap(px(SPACE_XS))
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.bg)
                        .text_size(px(TEXT_UI))
                        .child(icon(Icon::Plus).size(px(13.)).text_color(theme.text_muted))
                        .child(div().flex_1().min_w_0().child(self.new_name.clone())),
                );
            }
            Menu::Materials => {
                for (name, label) in MATERIALS {
                    list = list.child(menu_row(name, Icon::Palette, label, false, theme).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.menu = None;
                            let folder = this.free_name(name);
                            this.run(vec![format!("material_apply name={name} as={folder}")], cx)
                        }),
                    ));
                }
            }
        }
        own_presses(card(theme).id("studio-menu").child(list))
    }

    /// The layers, the top one first.
    fn layers(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = div()
            .id("studio-layers")
            .flex()
            .flex_col()
            .p(px(SPACE_XS))
            .w(px(200.))
            .max_h(px(200.))
            .overflow_y_scroll()
            .child(
                div()
                    .px(px(SPACE_XS))
                    .pb(px(2.))
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child("Layers"),
            );
        for (i, l) in self.facts.layers.iter().enumerate().rev() {
            let (shown, name, gone) = (l.visible, l.name.clone(), l.name.clone());
            let (eye, tip) = if shown { (Icon::Eye, "Hide") } else { (Icon::EyeOff, "Show") };
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .pl(px(SPACE_XS))
                    .text_size(px(TEXT_UI))
                    .when(!shown, |d| d.text_color(theme.text_muted))
                    .child(div().flex_1().min_w_0().truncate().child(l.name.clone()))
                    .child(
                        button(("layer-eye", i), eye, false, theme).tooltip(tooltip(tip)).on_click(
                            cx.listener(move |this, _, _, cx| {
                                let line = format!("layer_set layer={name} visible={}", !shown);
                                this.run(vec![line], cx)
                            }),
                        ),
                    )
                    .child(
                        button(("layer-trash", i), Icon::Trash, false, theme)
                            .tooltip(tooltip("Remove"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.run(vec![format!("layer_remove layer={gone}")], cx)
                            })),
                    ),
            );
        }
        own_presses(card(theme).id("studio-layers-card").child(list))
    }

    /// What lies over the picture of one view: what the pointer is on, the
    /// loop about to be cut, and the manipulator.
    fn over(&self, view: usize, rect: Bounds<Pixels>) -> Over {
        let pane = &self.views[view];
        let lens = pane.frame.as_ref().map(|f| stage::lens(&f.camera, rect));
        let mut over = Over {
            rect,
            picture: pane.picture.clone(),
            fills: Vec::new(),
            lines: Vec::new(),
            dots: Vec::new(),
            manip: self.manip(),
            hover: (self.hot_view == view).then_some(self.hot_part).flatten(),
            held: self.press.as_ref().filter(|p| p.is_in(view)).and_then(|_| self.held()),
            lens,
        };
        let (Some(lens), Some(model), Some(shape)) = (lens, &self.model, &self.shape) else {
            return over;
        };
        self.cut_over(view, &lens, &mut over.lines, &mut over.dots);
        if self.hot_view != view {
            return over;
        }
        let mesh = model.mesh();
        let at = |v: geom::VertexId| lens.project(*shape.pos.get(v.index())?);
        match self.hot {
            Some((Kind::Vertex, v)) => over.dots.extend(at(geom::VertexId(v))),
            Some((Kind::Edge, e)) if mesh.has_edge(geom::EdgeId(e)) => {
                let (a, b) = mesh.edge_vertices(geom::EdgeId(e));
                over.lines.extend(at(a).zip(at(b)).map(|(a, b)| [a, b]));
            }
            Some((Kind::Face, f)) if mesh.has_face(geom::FaceId(f)) => {
                let ring: Option<Vec<V2>> = mesh.face_vertices(geom::FaceId(f)).map(at).collect();
                over.fills.extend(ring);
            }
            _ => {}
        }
        if let Some((edge, t)) = self.hot_edge.filter(|h| mesh.has_edge(geom::EdgeId(h.0))) {
            for [a, b] in self.loop_preview(edge, t) {
                over.lines.extend(lens.project(a).zip(lens.project(b)).map(|(a, b)| [a, b]));
            }
        }
        over
    }

    fn stage(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let area = self.area.clone();
        let me = cx.entity();
        let overs: Vec<Over> = self.rects().into_iter().map(|(i, r)| self.over(i, r)).collect();
        let origin = self.area.get().map_or(Point::default(), |a| a.0.origin);
        let mut stage = div()
            .id("studio-stage")
            .key_context("Studio")
            .track_focus(&self.focus)
            .flex_1()
            .min_w_0()
            .h_full()
            .relative()
            .overflow_hidden()
            .when(self.looping || self.welding || self.cut.tool.is_some(), |d| {
                d.cursor(gpui::CursorStyle::Crosshair)
            })
            .on_hover(cx.listener(|this, on: &bool, _, cx| {
                if !on {
                    this.left(cx);
                }
            }))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                this.hovered(e.position, cx);
            }))
            .on_scroll_wheel(cx.listener(|this, e: &ScrollWheelEvent, _, cx| this.wheel(e, cx)))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                // Not what is typed into the boxes.
                if this.focus.is_focused(window) && this.key(e, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_key_up(
                cx.listener(|this, e: &KeyUpEvent, _, cx| this.key_up(&e.keystroke.key, cx)),
            );
        for b in [MouseButton::Left, MouseButton::Middle, MouseButton::Right] {
            stage = stage.on_mouse_down(b, cx.listener(Self::pressed));
        }
        stage = stage.child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let now = Some((bounds, window.scale_factor()));
                    if area.replace(now) != now {
                        // A refresh asked for while painting is ignored.
                        let view = me.entity_id();
                        window.on_next_frame(move |_, cx| cx.notify(view));
                    }
                    follow(&me, window);
                    window.paint_quad(gpui::fill(bounds, back()));
                    for over in &overs {
                        over.paint(window);
                    }
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        );
        if self.model.is_some() {
            for (i, rect) in self.rects() {
                stage = stage.children(self.view_label(i, rect, origin, theme, cx));
                stage = stage.children(self.pose_rings(i, rect, origin, theme));
            }
        }
        if let Some(b) = self.marquee() {
            let tint = Hsla::from(theme.accent);
            stage =
                stage.child(placed(b, origin).border_1().border_color(tint).bg(tint.opacity(0.12)));
        }
        if let Some((text, p)) = self.drag_text() {
            let at = p - origin;
            stage = stage.child(
                pill(theme)
                    .absolute()
                    .left(at.x + px(18.))
                    .top(at.y + px(20.))
                    .text_color(theme.text)
                    .child(text),
            );
        }
        let empty = self.facts.faces == 0 && !self.editing;
        stage.when(empty, |d| d.child(self.nothing_yet(theme, cx)))
    }

    /// The name of a view with how it is drawn, and the edge of the one in
    /// use.
    fn view_label(
        &self,
        view: usize,
        rect: Bounds<Pixels>,
        origin: Point<Pixels>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let pane = &self.views[view];
        let active = view == self.active;
        let mut out = Vec::new();
        if self.quad {
            let edge = if active { theme.accent } else { theme.border };
            out.push(placed(rect, origin).border_1().border_color(edge).into_any_element());
        }
        let glyph = SHADINGS.iter().find(|s| s.0 == pane.shading).map_or(Icon::Sun, |s| s.1);
        let hover = theme.bg_hover;
        let ink = if active { theme.accent } else { theme.text_muted };
        let name = match pane.eye.side {
            Side::Top => "Top",
            Side::Persp => "Perspective",
            Side::Front => "Front",
            Side::Side => "Side",
        };
        out.push(
            own_presses(
                pill(theme)
                    .id(("view-name", view))
                    .absolute()
                    .right(
                        self.area.get().map_or(px(0.), |a| a.0.size.width)
                            - (rect.origin.x - origin.x)
                            - rect.size.width
                            + px(SPACE_SM),
                    )
                    .top(rect.origin.y - origin.y + rect.size.height - px(24. + SPACE_SM))
                    .hover(move |s| s.bg(hover))
                    .cursor_pointer()
                    .when(active, |d| d.text_color(theme.text))
                    .child(icon(glyph).size(px(13.)).text_color(ink))
                    .child(name),
            )
            .tooltip(tooltip("Views and shading (hold Space)"))
            .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                this.active = view;
                let menu = this.view_menu();
                this.open_menu(menu, e.position(), true, cx);
            }))
            .into_any_element(),
        );
        out
    }

    /// An empty asset: how to begin.
    fn nothing_yet(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let mut solids = div().flex().gap(px(2.));
        for (i, id) in ADD.into_iter().enumerate().filter(|_| !self.paint) {
            solids =
                solids.child(div().id(("first", i)).child(self.tool_button(id, false, theme, cx)));
        }
        let hint = if self.paint {
            "Model something first, then paint it"
        } else {
            "Add a solid to start, or hold Shift and the right mouse button"
        };
        div().absolute().inset_0().flex().items_center().justify_center().child(
            card(theme)
                .flex()
                .flex_col()
                .items_center()
                .gap(px(SPACE_SM))
                .px(px(SPACE_MD))
                .py(px(SPACE_MD))
                .text_size(px(TEXT_UI))
                .text_color(theme.text_muted)
                .child(hint)
                .when(!self.paint, |d| d.child(solids)),
        )
    }
}

/// Follows a held button anywhere in the window.
fn follow(me: &Entity<StudioView>, window: &mut Window) {
    let view = me.clone();
    window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
        if phase == gpui::DispatchPhase::Capture {
            view.update(cx, |this, cx| {
                this.pointer = e.position;
                this.stack_follow(e, cx);
                let dial = this.dial.as_ref().and_then(|d| Some((d.held?, d.fine)));
                if let Some(((from, value), fine)) = dial {
                    if e.pressed_button.is_none() {
                        this.drop_dial(cx);
                    } else {
                        this.turn_dial(value + f32::from(e.position.x - from) * fine, cx);
                    }
                }
                this.dragged(e, cx);
            });
        }
    });
    let view = me.clone();
    window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
        if phase == gpui::DispatchPhase::Capture {
            view.update(cx, |this, cx| {
                this.drop_dial(cx);
                this.stack_let_go(cx);
                if e.button == MouseButton::Left && this.pose_drag.is_some() {
                    this.pose_release(cx);
                }
                if this.press.as_ref().is_some_and(|p| p.button == e.button) {
                    this.released(e.position, cx);
                    this.go_on(cx);
                }
            });
        }
    });
}

/// One view as painted.
struct Over {
    rect: Bounds<Pixels>,
    picture: Option<Arc<RenderImage>>,
    lens: Option<Lens>,
    fills: Vec<Vec<V2>>,
    lines: Vec<[V2; 2]>,
    dots: Vec<V2>,
    manip: Option<Manip>,
    hover: Option<Part>,
    held: Option<Held>,
}

impl Over {
    fn paint(&self, window: &mut Window) {
        let mask = gpui::ContentMask { bounds: self.rect };
        window.with_content_mask(Some(mask), |window| {
            if let Some(picture) = &self.picture {
                // One of another size, until the next is drawn: as high as
                // the view, from its middle, as the camera sees it.
                let s = picture.size(0);
                let high = self.rect.size.height;
                let wide = high * (s.width.0 as f32 / s.height.0.max(1) as f32);
                let wide = if (wide - self.rect.size.width).abs() < px(1.5) {
                    self.rect.size.width
                } else {
                    wide
                };
                let x = self.rect.origin.x + (self.rect.size.width - wide) / 2.;
                let at = Bounds::new(point(x, self.rect.origin.y), size(wide, high));
                let _ = window.paint_image(at, Corners::all(px(0.)), picture.clone(), 0, false);
            }
            let ink: Hsla = gpui::rgb(0xffe08a).into();
            for ring in &self.fills {
                shape(ring, PathBuilder::fill(), ink.opacity(0.3), window);
                let mut round = ring.clone();
                round.extend(ring.first());
                shape(&round, PathBuilder::stroke(px(1.5)), ink, window);
            }
            for line in &self.lines {
                shape(line, PathBuilder::stroke(px(2.5)), ink, window);
            }
            for [x, y] in &self.dots {
                let at = Bounds::new(point(px(x - 4.5), px(y - 4.5)), size(px(9.), px(9.)));
                window.paint_quad(gpui::fill(at, ink));
            }
        });
        if let (Some(manip), Some(lens)) = (&self.manip, &self.lens) {
            manip.paint(lens, self.hover, self.held, self.rect, window);
        }
    }
}

fn shape(points: &[V2], mut path: PathBuilder, ink: Hsla, window: &mut Window) {
    let Some((first, rest)) = points.split_first() else { return };
    path.move_to(point(px(first[0]), px(first[1])));
    for p in rest {
        path.line_to(point(px(p[0]), px(p[1])));
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, ink);
    }
}

fn back() -> gpui::Rgba {
    let [r, g, b] = stage::BACK;
    gpui::Rgba { r, g, b, a: 1. }
}

/// Something lying at a place of the window, inside the stage.
fn placed(b: Bounds<Pixels>, origin: Point<Pixels>) -> Div {
    let at = b.origin - origin;
    div().absolute().left(at.x).top(at.y).w(b.size.width).h(b.size.height)
}

/// A small label over the picture.
fn pill(theme: &Theme) -> Div {
    div()
        .h(px(24.))
        .px(px(SPACE_SM))
        .flex()
        .items_center()
        .gap(px(SPACE_XS))
        .rounded(px(RADIUS_SM))
        .bg(Hsla::from(theme.bg_raised).opacity(0.9))
        .border_1()
        .border_color(theme.border)
        .text_size(px(TEXT_META))
        .text_color(theme.text_muted)
}

fn fill(name: &str, c: [f32; 3], rough: f32) -> String {
    format!("layer_add_fill name={name} base_color={c:?} roughness={rough} metallic=0")
}

fn group(theme: &Theme) -> Div {
    card(theme).flex().items_center().p(px(SPACE_XS)).gap(px(2.))
}

impl Render for StudioView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        for old in std::mem::take(&mut self.stale) {
            cx.drop_image(old, Some(window));
        }
        if !std::mem::replace(&mut self.focused, true) {
            window.focus(&self.focus);
        }
        if self.fresh && self.model.is_some() && self.area.get().is_some() {
            self.fresh = false;
            self.frame(true, true, cx);
        }
        self.keep_up(cx);
        if std::mem::take(&mut self.to_command) {
            self.command.update(cx, |input, _| input.focus(window));
        }
        self.laid_out(&theme, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn dir(tag: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("bhippi-studio-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    /// Every paint button's command is one the asset tools take.
    #[test]
    fn every_fill_and_material_runs() {
        let root = dir("ui-paint");
        let s = Studio::open(&root.0, "block").unwrap();
        s.add("cube").unwrap();
        for (name, c, rough) in FILLS {
            s.run(true, &[fill(name, c, rough)]).unwrap();
        }
        for (name, _) in MATERIALS {
            s.run(true, &[format!("material_apply name={name} as={name}")]).unwrap();
        }
        assert_eq!(s.facts().unwrap().layers.len(), FILLS.len() + MATERIALS.len());
    }

    #[test]
    fn rig_selection_reopens_and_undoes_as_one_stroke() {
        let root = dir("rig-stroke");
        let s = Studio::open(&root.0, "block").unwrap();
        s.add("cube").unwrap();
        let selection = Chosen::one(Kind::Vertex, [0, 1]);
        s.run(
            false,
            &[
                "bone index=0 label=Base parent=0 head=[0,0,0] tail=[0,0,0.5]".into(),
                "bone index=1 label=Spine parent=1 head=[0,0,0.5] tail=[0,0,1]".into(),
                "bind_weights".into(),
            ],
        )
        .unwrap();
        let rest = s.model().unwrap().unwrap();
        let line = format!(
            "weight_paint vertices={} index=1 delta=0.25",
            studio::listed(&selection.vertices)
        );
        let kept = s.model_edit(0, &[line], &selection, After::Same).unwrap();
        assert_eq!(kept.vertices, selection.vertices);
        let reopened = Studio::open(&root.0, "block").unwrap();
        let painted = reopened.model().unwrap().unwrap();
        assert_ne!(rest.mesh().rig, painted.mesh().rig);
        let redo = reopened.undo(false).unwrap();
        assert_eq!(reopened.model().unwrap().unwrap().mesh().rig, rest.mesh().rig);
        reopened.run(false, &redo).unwrap();
        assert_eq!(reopened.model().unwrap().unwrap().mesh().rig, painted.mesh().rig);
    }

    #[test]
    fn typed_moves_keep_what_is_chosen() {
        assert!(keeps("move_points vertices=[1] by=[0, 0, 1]"));
        assert!(keeps(
            "soft_move_points vertices=[1] by=[0, 0, 1] radius=1 falloff=smooth symmetry=x"
        ));
        assert!(keeps("sphere_points vertices=[1] strength=1"));
        assert!(keeps("randomize_points vertices=[1] amount=0.1 seed=1"));
        assert!(keeps("turn_faces faces=[1]"));
        assert!(!keeps("merge vertices=[1, 2]"));
        assert!(!keeps("extrude faces=[1] distance=1"));
    }
}
