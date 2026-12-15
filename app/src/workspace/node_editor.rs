//! The node editor: a `*.graph.json` shown as boxes joined by lines (engine
//! plan §10.1a, G3.31), in the Files pane and the side view.
//!
//! Drag empty space to move around, the wheel zooms at the pointer; drag a
//! node to place it, drag from a socket to another to link them, drag a
//! linked input away to unlink it. The toolbar adds nodes, undoes, redoes,
//! arranges and fits; the card on the right edits the chosen node's values;
//! the card at the bottom shows what the graph (or the chosen node) makes.
//!
//! Every edit is `graph_*` commands through `bhippi_graph::Session` and is
//! written to the file at once, so an agent and the user work on the same
//! graph: a change an agent writes shows here (and can be undone). The
//! result is computed on a background thread; only nodes downstream of an
//! edit are computed again. Nothing is drawn while nothing changes.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use bhippi_graph::graph::split_end;
use bhippi_graph::layout::{self, HEADER_H, Hit, NODE_W, PAD, ROW_H};
use bhippi_graph::session::Session;
use bhippi_graph::value::CHANNELS;
use bhippi_graph::{
    Evaluator, Graph, GraphCommand, GraphError, Node, SocketType, Value, file, preview, spec, specs,
};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{self, Ellipsis as _};
use bhippi_ui::theme::{RADIUS_SM, SPACE_SM, SPACE_XS, TEXT_META, Theme, active_theme, with_alpha};
use bhippi_ui::{TextInput, TextInputEvent};
use gpui::{
    AnyElement, Bounds, Context, Entity, FocusHandle, FontWeight, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point, Render, RenderImage,
    Rgba, ScrollWheelEvent, Subscription, Window, canvas, div, img, point, prelude::*, px, rgb,
};

use super::model_view::{card, divider, icon_button, own_presses};

/// How often the file is looked at for a change made elsewhere.
const WATCH: Duration = Duration::from_millis(1500);
const ZOOM: std::ops::RangeInclusive<f32> = 0.08..=2.0;
/// Below this zoom only the titles are drawn, not the rows.
const ROWS_FROM: f32 = 0.5;
/// Below this zoom a box shows only its glyph, not its title.
const TITLES_FROM: f32 = 0.3;
/// How near the pointer takes a socket, in pixels on screen.
const REACH: f32 = 10.;
/// The result's picture: drawn at twice its size on screen.
const PICTURE: (f32, f32) = (216., 144.);
const SIDE_CARD: f32 = 252.;
const GRAPH_CARD: f32 = 190.;
/// Panes wider than this fit the graph between the cards.
const FIT_BESIDE_MIN_W: f32 = 860.;
/// Narrower panes leave the result card, then the values card, out.
const RESULT_MIN_W: f32 = 520.;
const VALUES_MIN_W: f32 = 340.;

/// What the pointer is dragging.
enum Drag {
    /// The view; the pointer's last place.
    Pan(MouseButton, Point<Pixels>),
    /// A node: where it was grabbed and where it is now (graph units).
    Node { id: String, grab: [f32; 2], at: [f32; 2], moved: bool },
    /// A link from a socket to the pointer (graph units).
    Link { end: String, output: bool, ty: SocketType, to: [f32; 2], taken: Option<String> },
}

/// A value being typed.
struct Typing {
    /// The input's name; `None` for the graph's seed.
    input: Option<String>,
    field: Entity<TextInput>,
    _changes: Subscription,
}

/// What the background thread made.
struct Made {
    picture: Option<preview::Picture>,
    facts: Vec<(&'static str, String)>,
    computed: usize,
    total: usize,
    took: Duration,
}

pub struct NodeEditor {
    path: PathBuf,
    session: Option<Session>,
    /// The file cannot be read as a graph, or an edit was refused.
    problem: Option<GraphError>,
    /// The file's time and size when it was last read or written here.
    seen: Option<(SystemTime, u64)>,
    evaluator: Arc<Mutex<Evaluator>>,
    made: Option<Made>,
    failed: Option<GraphError>,
    picture: Option<Arc<RenderImage>>,
    stale: Vec<Arc<RenderImage>>,
    busy: bool,
    again: bool,
    /// Show this node's own result instead of the output's.
    looking_at: Option<String>,
    /// Where the graph's origin is in the stage, and the zoom.
    pan: [f32; 2],
    zoom: f32,
    /// The whole graph is kept in view (until the user pans or zooms), and
    /// the stage size it was fitted to.
    follow: bool,
    fitted_to: Option<gpui::Size<Pixels>>,
    chosen: Option<String>,
    drag: Option<Drag>,
    typing: Option<Typing>,
    /// The input whose choices are listed.
    choosing: Option<String>,
    add: Option<(Entity<TextInput>, Subscription)>,
    stage: Rc<Cell<Option<Bounds<Pixels>>>>,
    focus: FocusHandle,
}

fn stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.modified().ok()?, m.len()))
}

fn socket_colour(ty: SocketType) -> Rgba {
    rgb(match ty {
        SocketType::Geometry => 0x4fc9a4,
        SocketType::Points => 0x6aa8ff,
        SocketType::Texture => 0xe0a94a,
        SocketType::Material => 0xd878c8,
        SocketType::Float => 0x9aa4b2,
        SocketType::Int => 0x7fae6b,
        SocketType::Bool => 0xc58fe0,
        SocketType::Vec3 => 0x7c83ff,
        SocketType::Color => 0xe5d45c,
        SocketType::Text => 0x6fc3df,
    })
}

/// A node family's glyph and colour.
fn family(category: &str) -> (Icon, Rgba) {
    match category {
        "geometry" => (Icon::Cube, socket_colour(SocketType::Geometry)),
        "points" => (Icon::Scatter, socket_colour(SocketType::Points)),
        "texture" => (Icon::Checker, socket_colour(SocketType::Texture)),
        "material" => (Icon::Shine, socket_colour(SocketType::Material)),
        _ => (Icon::CircleCheck, rgb(0x9aa4b2)),
    }
}

/// `uv_sphere` as `UV sphere`.
fn label(name: &str) -> String {
    let s = name.replace('_', " ");
    if let Some(rest) = s.strip_prefix("uv") {
        return format!("UV{rest}");
    }
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// A node's or input's help without the Markdown marks.
fn plain(doc: &str) -> String {
    doc.replace('`', "")
}

fn value_text(v: &Value) -> String {
    match v {
        Value::Float(f) => f.to_string(),
        Value::Int(i) => i.to_string(),
        Value::Bool(b) => if *b { "On" } else { "Off" }.into(),
        Value::Vec3(v) => v.map(|f| f.to_string()).join(", "),
        Value::Color(v) => v.map(|f| f.to_string()).join(", "),
        Value::Text(t) => t.clone(),
        _ => String::new(),
    }
}

/// What was typed for an input, as JSON: `1, 0, 2` is a list.
fn typed_json(ty: SocketType, text: &str) -> serde_json::Value {
    let text = text.trim();
    if ty == SocketType::Text {
        return text.into();
    }
    let bare = text.trim_start_matches('[').trim_end_matches(']');
    if bare.contains(',') {
        let parts: Vec<serde_json::Value> = bare.split(',').map(|p| number(p.trim())).collect();
        return parts.into();
    }
    number(bare)
}

fn number(text: &str) -> serde_json::Value {
    if let Ok(i) = text.parse::<i64>() {
        return i.into();
    }
    text.parse::<f64>().map(Into::into).unwrap_or_else(|_| text.into())
}

/// The node an evaluation error names (`node `id` (kind)`).
fn failed_node(e: &GraphError) -> Option<&str> {
    e.location.strip_prefix("node `")?.split('`').next()
}

fn group(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A value in numbers for the result card.
fn facts(v: &Value) -> Vec<(&'static str, String)> {
    match v {
        Value::Geometry(g) => {
            let (lo, hi) = g.bounds();
            let size: Vec<String> = (0..3).map(|k| format!("{:.1}", hi[k] - lo[k])).collect();
            vec![
                ("Vertices", group(g.points.len())),
                ("Faces", group(g.faces.len())),
                ("Size", format!("{} m", size.join(" \u{d7} "))),
            ]
        }
        Value::Points(p) => vec![("Points", group(p.points.len()))],
        Value::Texture(t) => vec![("Texture", format!("{} \u{d7} {}", t.width, t.height))],
        Value::Material(m) => {
            let maps = CHANNELS
                .iter()
                .filter(|c| m.channel(c).is_some_and(|t| t.pixels.len() > 1))
                .count();
            vec![("Texture maps", format!("{maps} of {}", CHANNELS.len()))]
        }
        _ => vec![],
    }
}

/// Computes the graph (or one node of it) and draws it.
fn make(ev: &mut Evaluator, g: &Graph, node: Option<&str>) -> Result<Made, GraphError> {
    let start = Instant::now();
    let (w, h) = (PICTURE.0 as u32 * 2, PICTURE.1 as u32 * 2);
    let (picture, numbers) = match node {
        Some(id) => {
            let values = ev.evaluate_node(g, id)?;
            (
                values.iter().find_map(|v| preview::of_value(v, w, h)),
                values.iter().flat_map(facts).collect(),
            )
        }
        None => {
            let out = ev.evaluate(g)?;
            let mut f = facts(&Value::Geometry(out.geometry.clone()));
            if let Some(m) = &out.material {
                f.extend(facts(&Value::Material(m.clone())));
            }
            (Some(preview::render(&out, w, h, 50.)), f)
        }
    };
    let computed = ev.stats.computed.len();
    let total = computed + ev.stats.reused.len();
    Ok(Made { picture, facts: numbers, computed, total, took: start.elapsed() })
}

impl NodeEditor {
    pub fn new(path: PathBuf, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            evaluator: Arc::new(Mutex::new(Evaluator::with_base_dir(file::base_dir_for(&path)))),
            path,
            session: None,
            problem: None,
            seen: None,
            made: None,
            failed: None,
            picture: None,
            stale: Vec::new(),
            busy: false,
            again: false,
            looking_at: None,
            pan: [0.; 2],
            zoom: 1.,
            follow: true,
            fitted_to: None,
            chosen: None,
            drag: None,
            typing: None,
            choosing: None,
            add: None,
            stage: Rc::new(Cell::new(None)),
            focus: cx.focus_handle(),
        };
        this.read(cx);
        // Changes made elsewhere (an agent's graph_run): look at the file's
        // time now and then, off the UI thread; redraw only when it changed.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(WATCH).await;
                let Ok(path) = this.update(cx, |this, _| this.path.clone()) else { break };
                let now = cx.background_executor().spawn(async move { stamp(&path) }).await;
                let read = this.update(cx, |this, cx| {
                    if now.is_some() && now != this.seen {
                        this.read(cx);
                    }
                });
                if read.is_err() {
                    break;
                }
            }
        })
        .detach();
        this
    }

    /// Reads the file; a graph already shown takes it as a step to undo.
    fn read(&mut self, cx: &mut Context<Self>) {
        self.seen = stamp(&self.path);
        match file::load(&self.path) {
            Ok(g) => {
                self.problem = None;
                let changed = match &mut self.session {
                    Some(s) => s.replace(g),
                    None => {
                        self.session = Some(Session::new(g));
                        true
                    }
                };
                if changed {
                    self.forget_missing();
                    self.compute(cx);
                }
            }
            Err(e) => self.problem = Some(e),
        }
        cx.notify();
    }

    fn graph(&self) -> Option<&Graph> {
        self.session.as_ref().map(Session::graph)
    }

    /// Drops what pointed at nodes that are gone.
    fn forget_missing(&mut self) {
        let has = |id: &Option<String>| {
            id.as_ref().is_none_or(|id| self.graph().is_some_and(|g| g.node(id).is_some()))
        };
        let (chosen, looking) = (has(&self.chosen), has(&self.looking_at));
        if !chosen {
            self.chosen = None;
            self.typing = None;
        }
        if !looking {
            self.looking_at = None;
        }
        self.drag = None;
    }

    /// Runs commands as one step and saves; a refusal is shown, not applied.
    fn run(&mut self, cmds: &[GraphCommand], cx: &mut Context<Self>) -> bool {
        let Some(s) = &mut self.session else { return false };
        let done = match s.run(cmds) {
            Ok(_) => {
                self.problem = None;
                self.after_edit(cx);
                true
            }
            Err(e) => {
                self.problem = Some(e);
                false
            }
        };
        cx.notify();
        done
    }

    fn after_edit(&mut self, cx: &mut Context<Self>) {
        self.forget_missing();
        if let Some(g) = self.graph()
            && let Err(e) = file::save(&self.path, g)
        {
            self.problem = Some(e);
        }
        self.seen = stamp(&self.path);
        self.compute(cx);
        cx.notify();
    }

    fn step(&mut self, back: bool, cx: &mut Context<Self>) {
        self.typing = None;
        let Some(s) = &mut self.session else { return };
        let moved = if back { s.undo() } else { s.redo() };
        if moved {
            self.problem = None;
            self.after_edit(cx);
        }
    }

    /// Computes the result in the background; an edit made meanwhile is
    /// computed right after.
    fn compute(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            self.again = true;
            return;
        }
        let Some(g) = self.graph().cloned() else { return };
        self.busy = true;
        let (ev, node) = (self.evaluator.clone(), self.looking_at.clone());
        let task = cx.background_spawn(async move {
            let mut ev = ev.lock().unwrap_or_else(|e| e.into_inner());
            make(&mut ev, &g, node.as_deref())
        });
        cx.spawn(async move |this, cx| {
            let made = task.await;
            this.update(cx, |this, cx| {
                this.busy = false;
                match made {
                    Ok(mut m) => {
                        let picture = m.picture.take().and_then(|p| {
                            let mut bgra = p.rgba;
                            bgra.as_chunks_mut::<4>().0.iter_mut().for_each(|c| c.swap(0, 2));
                            let buf = image::RgbaImage::from_raw(p.width, p.height, bgra)?;
                            Some(Arc::new(RenderImage::new(vec![image::Frame::new(buf)])))
                        });
                        this.stale.extend(std::mem::replace(&mut this.picture, picture));
                        this.made = Some(m);
                        this.failed = None;
                    }
                    Err(e) => this.failed = Some(e),
                }
                if std::mem::take(&mut this.again) {
                    this.compute(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ----- places -----

    /// A window point in graph units.
    fn at(&self, p: Point<Pixels>) -> [f32; 2] {
        let o = self.stage.get().map(|b| b.origin).unwrap_or_default();
        [
            (f32::from(p.x - o.x) - self.pan[0]) / self.zoom,
            (f32::from(p.y - o.y) - self.pan[1]) / self.zoom,
        ]
    }

    /// Shows the whole graph, clear of the toolbar.
    fn fit(&mut self, cx: &mut Context<Self>) {
        let Some(b) = self.stage.get() else { return };
        let Some((lo, hi)) = self.graph().and_then(layout::bounds) else { return };
        let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
        let (top, edge) = (56., 20.);
        // Beside the cards where there is room for that, else under them.
        let (left, right) = if w > FIT_BESIDE_MIN_W {
            (PICTURE.0 + 40., if self.chosen.is_some() { SIDE_CARD } else { GRAPH_CARD } + 24.)
        } else {
            (edge, edge)
        };
        let room = [(w - left - right).max(40.), (h - top - edge).max(40.)];
        let size = [(hi[0] - lo[0]).max(1.), (hi[1] - lo[1]).max(1.)];
        self.zoom = (room[0] / size[0]).min(room[1] / size[1]).clamp(*ZOOM.start(), 1.);
        self.pan = [
            left + (room[0] - size[0] * self.zoom) / 2. - lo[0] * self.zoom,
            top + (room[1] - size[1] * self.zoom) / 2. - lo[1] * self.zoom,
        ];
        self.follow = true;
        self.fitted_to = Some(b.size);
        cx.notify();
    }

    /// Zooms by `k` keeping the point under (x, y) of the stage still.
    fn zoom_by(&mut self, k: f32, x: f32, y: f32, cx: &mut Context<Self>) {
        let z = (self.zoom * k).clamp(*ZOOM.start(), *ZOOM.end());
        let k = z / self.zoom;
        self.pan = [x - (x - self.pan[0]) * k, y - (y - self.pan[1]) * k];
        self.zoom = z;
        self.follow = false;
        cx.notify();
    }

    fn zoom_middle(&mut self, k: f32, cx: &mut Context<Self>) {
        if let Some(b) = self.stage.get() {
            self.zoom_by(k, f32::from(b.size.width) / 2., f32::from(b.size.height) / 2., cx);
        }
    }

    // ----- the pointer -----

    fn mouse_down(
        &mut self,
        button: MouseButton,
        e: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.finish_typing(cx);
        window.focus(&self.focus);
        self.add = None;
        self.choosing = None;
        if button != MouseButton::Left {
            self.drag = Some(Drag::Pan(button, e.position));
            return;
        }
        let at = self.at(e.position);
        let Some(g) = self.graph() else { return };
        let ty = |node: &str, socket: &str, out: bool| {
            let s = spec(&g.node(node)?.kind)?;
            Some(if out { s.output(socket)?.ty } else { s.input(socket)?.ty })
        };
        let drag = match layout::hit(g, at, REACH / self.zoom) {
            Hit::Output(node, socket) => ty(&node, &socket, true).map(|ty| Drag::Link {
                end: format!("{node}.{socket}"),
                output: true,
                ty,
                to: at,
                taken: None,
            }),
            // A linked input: its link comes off and follows the pointer.
            Hit::Input(node, socket) => match g.link_into(&node, &socket) {
                Some(l) => {
                    split_end(&l.from).and_then(|(n, s)| ty(n, s, true)).map(|ty| Drag::Link {
                        end: l.from.clone(),
                        output: true,
                        ty,
                        to: at,
                        taken: Some(l.to.clone()),
                    })
                }
                None => ty(&node, &socket, false).map(|ty| Drag::Link {
                    end: format!("{node}.{socket}"),
                    output: false,
                    ty,
                    to: at,
                    taken: None,
                }),
            },
            Hit::Node(id) => {
                let pos = g.node(&id).map(|n| n.pos).unwrap_or_default();
                let grab = [at[0] - pos[0], at[1] - pos[1]];
                self.chosen = Some(id.clone());
                Some(Drag::Node { id, grab, at: pos, moved: false })
            }
            Hit::Nothing => {
                self.chosen = None;
                Some(Drag::Pan(button, e.position))
            }
        };
        self.drag = drag;
        cx.notify();
    }

    fn mouse_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        // A divider being dragged, or a button let go outside: no drag here.
        let held = match &self.drag {
            None => return,
            Some(Drag::Pan(b, _)) => *b,
            Some(_) => MouseButton::Left,
        };
        if cx.has_active_drag() || e.pressed_button != Some(held) {
            self.drag = None;
            cx.notify();
            return;
        }
        let p = self.at(e.position);
        match &mut self.drag {
            Some(Drag::Pan(_, last)) => {
                self.pan[0] += f32::from(e.position.x - last.x);
                self.pan[1] += f32::from(e.position.y - last.y);
                *last = e.position;
                self.follow = false;
            }
            Some(Drag::Node { grab, at, moved, .. }) => {
                let to = [(p[0] - grab[0]).round(), (p[1] - grab[1]).round()];
                // A click that shakes a little is not a move.
                let far = (to[0] - at[0]).hypot(to[1] - at[1]) * self.zoom > 3.;
                if *moved || far {
                    *moved = true;
                    self.follow = false;
                    *at = to;
                }
            }
            Some(Drag::Link { to, .. }) => *to = p,
            None => {}
        }
        cx.notify();
    }

    fn mouse_up(&mut self, e: &MouseUpEvent, cx: &mut Context<Self>) {
        let p = self.at(e.position);
        match self.drag.take() {
            Some(Drag::Node { id, at, moved: true, .. }) => {
                self.run(&[GraphCommand::MoveNode { node: id, pos: at }], cx);
            }
            Some(Drag::Link { end, output, taken, .. }) => {
                let Some(g) = self.graph() else { return };
                let over = layout::hit(g, p, REACH * 1.6 / self.zoom);
                let link = match (&over, output) {
                    (Hit::Input(n, s), true) => Some((end.clone(), format!("{n}.{s}"))),
                    (Hit::Output(n, s), false) => Some((format!("{n}.{s}"), end.clone())),
                    _ => None,
                };
                // Put back where it came from: nothing changed.
                if link.as_ref().is_some_and(|(_, to)| Some(to) == taken.as_ref()) {
                    cx.notify();
                    return;
                }
                let mut cmds: Vec<GraphCommand> =
                    taken.map(|to| GraphCommand::Disconnect { to }).into_iter().collect();
                cmds.extend(link.map(|(from, to)| GraphCommand::Connect { from, to }));
                if !cmds.is_empty() {
                    self.run(&cmds, cx);
                }
            }
            _ => {}
        }
        cx.notify();
    }

    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        match (k.key.as_str(), k.modifiers.secondary()) {
            ("z", true) => self.step(!k.modifiers.shift, cx),
            ("y", true) => self.step(false, cx),
            ("a", false) if k.modifiers.shift => self.open_add(window, cx),
            ("delete" | "backspace", false) => self.remove_chosen(cx),
            ("f", false) => self.fit(cx),
            ("escape", _) => {
                self.drag = None;
                self.add = None;
                self.chosen = None;
                cx.notify();
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn remove_chosen(&mut self, cx: &mut Context<Self>) {
        if let Some(node) = self.chosen.clone() {
            self.run(&[GraphCommand::RemoveNode { node }], cx);
        }
    }

    // ----- adding and typing -----

    fn open_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.add.take().is_some() {
            cx.notify();
            return;
        }
        let field = cx.new(|cx| {
            let mut f = TextInput::new(cx);
            f.set_placeholder("Search nodes", cx);
            f.set_max_lines(1, cx);
            f
        });
        field.read(cx).focus(window);
        let events = cx.subscribe(&field, |this, field, e: &TextInputEvent, cx| match e {
            TextInputEvent::Changed => cx.notify(),
            TextInputEvent::Submit(_) => {
                let text = field.read(cx).text().to_string();
                if let Some(s) = Self::matching(&text).first() {
                    this.add_node(s.kind, cx);
                }
            }
            TextInputEvent::PasteImage { .. } => {}
        });
        self.add = Some((field, events));
        cx.notify();
    }

    fn matching(text: &str) -> Vec<&'static bhippi_graph::NodeSpec> {
        let want = text.trim().to_lowercase().replace(' ', "_");
        specs().iter().filter(|s| s.kind.contains(&want) || s.category.contains(&want)).collect()
    }

    /// Adds a node in the middle of what is shown, clear of other boxes.
    fn add_node(&mut self, kind: &str, cx: &mut Context<Self>) {
        self.add = None;
        let (Some(g), Some(b)) = (self.graph(), self.stage.get()) else { return };
        let id = g.fresh_id(kind);
        let mid = self.at(b.center());
        let mut pos = [(mid[0] - NODE_W / 2.).round(), (mid[1] - 60.).round()];
        while g.nodes.iter().any(|n| (n.pos[0] - pos[0]).hypot(n.pos[1] - pos[1]) < 24.) {
            pos = [pos[0] + 28., pos[1] + 28.];
        }
        let add = GraphCommand::AddNode { kind: kind.into(), id: Some(id.clone()), pos: Some(pos) };
        if self.run(&[add], cx) {
            self.chosen = Some(id);
        }
    }

    fn start_typing(
        &mut self,
        input: Option<String>,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.finish_typing(cx);
        let field = cx.new(|cx| {
            let mut f = TextInput::new(cx);
            f.set_max_lines(1, cx);
            f.set_text(text, cx);
            f
        });
        field.read(cx).focus(window);
        let changes = cx.subscribe_in(&field, window, |this, _, e: &TextInputEvent, window, cx| {
            if let TextInputEvent::Submit(_) = e {
                this.finish_typing(cx);
                window.focus(&this.focus);
            }
        });
        self.typing = Some(Typing { input, field, _changes: changes });
        cx.notify();
    }

    /// Puts in what was typed (if it changed).
    fn finish_typing(&mut self, cx: &mut Context<Self>) {
        let Some(t) = self.typing.take() else { return };
        let text = t.field.read(cx).text().to_string();
        let Some(g) = self.graph() else { return };
        let cmd = match (&t.input, &self.chosen) {
            (None, _) => match text.trim().parse() {
                Ok(seed) if seed != g.seed => GraphCommand::SetSeed { seed },
                Ok(_) => return cx.notify(),
                Err(_) => {
                    self.problem =
                        Some(GraphError::new("wrong_type", "seed", "The seed is a whole number."));
                    return cx.notify();
                }
            },
            (Some(input), Some(id)) => {
                let Some(n) = g.node(id) else { return };
                let Some(ty) = spec(&n.kind).and_then(|s| s.input(input)).map(|s| s.ty) else {
                    return;
                };
                if g.param_value(n, input).is_some_and(|v| value_text(&v) == text.trim()) {
                    return cx.notify();
                }
                let value = if text.trim().is_empty() {
                    serde_json::Value::Null
                } else {
                    typed_json(ty, &text)
                };
                GraphCommand::SetParam { node: id.clone(), input: input.clone(), value }
            }
            _ => return,
        };
        self.run(&[cmd], cx);
    }

    fn set_value(&mut self, input: &str, value: serde_json::Value, cx: &mut Context<Self>) {
        self.choosing = None;
        if let Some(node) = self.chosen.clone() {
            self.run(&[GraphCommand::SetParam { node, input: input.into(), value }], cx);
        }
    }

    /// Smoke screenshots: a node chosen, or the list of nodes open.
    pub fn demo(&mut self, what: &str, window: &mut Window, cx: &mut Context<Self>) {
        match what {
            "add" => self.open_add(window, cx),
            "node" => {
                self.chosen = Some("small_points".into());
                self.looking_at = Some("small_points".into());
                self.compute(cx);
            }
            "close" => {
                self.chosen = Some("relief".into());
                self.zoom = 1.;
                self.follow = false;
                let pos = self.graph().and_then(|g| g.node("relief")).map(|n| n.pos);
                let pos = pos.unwrap_or_default();
                self.pan = [300. - pos[0], 120. - pos[1]];
            }
            _ => {}
        }
        cx.notify();
    }
}

// ----- drawing -----

impl NodeEditor {
    /// Where a node is drawn: its own place, or the drag's.
    fn shown_pos(&self, n: &Node) -> [f32; 2] {
        match &self.drag {
            Some(Drag::Node { id, at, .. }) if *id == n.id => *at,
            _ => n.pos,
        }
    }

    /// A socket's dot in the stage, in pixels.
    fn dot(&self, g: &Graph, end: &str, output: bool) -> Option<([f32; 2], SocketType)> {
        let (id, socket) = split_end(end)?;
        let n = g.node(id)?;
        let s = spec(&n.kind)?;
        let ty = if output { s.output(socket)?.ty } else { s.input(socket)?.ty };
        let p = layout::socket_pos(n, socket, output)?;
        let shown = self.shown_pos(n);
        let p = [p[0] - n.pos[0] + shown[0], p[1] - n.pos[1] + shown[1]];
        Some(([p[0] * self.zoom + self.pan[0], p[1] * self.zoom + self.pan[1]], ty))
    }

    /// The links, behind the nodes.
    fn links(
        &self,
        g: &Graph,
        view: gpui::WeakEntity<Self>,
        theme: &Theme,
    ) -> impl IntoElement + use<> {
        let taken = match &self.drag {
            Some(Drag::Link { taken, .. }) => taken.as_deref(),
            _ => None,
        };
        let mut lines: Vec<([f32; 2], [f32; 2], Rgba, f32)> = g
            .links
            .iter()
            .filter(|l| Some(l.to.as_str()) != taken)
            .filter_map(|l| {
                let (a, ty) = self.dot(g, &l.from, true)?;
                let (b, _) = self.dot(g, &l.to, false)?;
                let touches = self.chosen.as_deref().is_none_or(|c| {
                    split_end(&l.from).is_some_and(|e| e.0 == c)
                        || split_end(&l.to).is_some_and(|e| e.0 == c)
                });
                let c = with_alpha(socket_colour(ty), if touches { 0.9 } else { 0.35 });
                Some((a, b, c, (1.8 * self.zoom).max(1.2)))
            })
            .collect();
        if let Some(Drag::Link { end, output, ty, to, .. }) = &self.drag
            && let Some((a, _)) = self.dot(g, end, *output)
        {
            let b = [to[0] * self.zoom + self.pan[0], to[1] * self.zoom + self.pan[1]];
            let (a, b) = if *output { (a, b) } else { (b, a) };
            lines.push((a, b, socket_colour(*ty), 2.));
        }
        let placed = self.stage.clone();
        let (pan, zoom) = (self.pan, self.zoom);
        let grid = with_alpha(theme.text_faint, 0.22);
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let first = placed.get() != Some(bounds);
                placed.set(Some(bounds));
                let o = bounds.origin;
                let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                    // A quiet dot grid, spaced so that it never gets dense.
                    let mut step = 32. * zoom;
                    while step < 28. {
                        step *= 2.;
                    }
                    let mut y = pan[1].rem_euclid(step);
                    while y < h {
                        let mut x = pan[0].rem_euclid(step);
                        while x < w {
                            let at = point(o.x + px(x), o.y + px(y));
                            window.paint_quad(gpui::fill(
                                Bounds::new(at, gpui::size(px(1.5), px(1.5))),
                                grid,
                            ));
                            x += step;
                        }
                        y += step;
                    }
                    for (a, b, colour, width) in &lines {
                        let (lo, hi) = (a[1].min(b[1]), a[1].max(b[1]));
                        if hi < -20.
                            || lo > h + 20.
                            || b[0].max(a[0]) < -200.
                            || a[0].min(b[0]) > w + 200.
                        {
                            continue;
                        }
                        let p = |x: f32, y: f32| point(o.x + px(x), o.y + px(y));
                        let bend = ((b[0] - a[0]).abs() * 0.5).clamp(24. * zoom, 160. * zoom);
                        let mut line = PathBuilder::stroke(px(*width));
                        line.move_to(p(a[0], a[1]));
                        line.cubic_bezier_to(
                            p(b[0], b[1]),
                            p(a[0] + bend, a[1]),
                            p(b[0] - bend, b[1]),
                        );
                        if let Ok(path) = line.build() {
                            window.paint_path(path, *colour);
                        }
                    }
                });
                // Laid out at a new size: draw once more, fitted to it.
                if first {
                    let view = view.clone();
                    window.on_next_frame(move |_, cx| {
                        view.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
            },
        )
        .absolute()
        .size_full()
    }

    fn node_box(&self, g: &Graph, n: &Node, theme: &Theme) -> Option<AnyElement> {
        let s = spec(&n.kind)?;
        let z = self.zoom;
        let at = self.shown_pos(n);
        let (x, y) = (at[0] * z + self.pan[0], at[1] * z + self.pan[1]);
        let (w, h) = (NODE_W * z, layout::node_height(&n.kind) * z);
        let view = self.stage.get()?.size;
        if x + w < -20.
            || y + h < -20.
            || x > f32::from(view.width) + 20.
            || y > f32::from(view.height) + 20.
        {
            return None;
        }
        let chosen = self.chosen.as_deref() == Some(n.id.as_str());
        let failed = self.failed.as_ref().and_then(failed_node) == Some(n.id.as_str());
        let (glyph, tint) = family(s.category);
        let rows = z >= ROWS_FROM;
        let text = (11.5 * z).max(8.5);
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(5. * z))
            .h(px(HEADER_H * z))
            .px(px(8. * z))
            .rounded_t(px(7. * z))
            .bg(with_alpha(tint, 0.16))
            .when(z < TITLES_FROM, |d| d.justify_center().px_0())
            .child(icon(glyph).flex_none().size(px((13. * z).max(6.))).text_color(tint))
            .children((z >= TITLES_FROM).then(|| {
                div()
                    .flex_1()
                    .min_w_0()
                    .ellipsis()
                    .text_size(px(text))
                    .line_height(px(text * 1.3))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child(label(&n.id))
            }))
            .when(self.looking_at.as_deref() == Some(n.id.as_str()), |d| {
                d.child(icon(Icon::Eye).flex_none().size(px(12. * z)).text_color(theme.accent))
            });
        let body = rows.then(|| {
            let line = |left: AnyElement, right: AnyElement| {
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8. * z))
                    .h(px(ROW_H * z))
                    .px(px(11. * z))
                    .child(left)
                    .child(right)
            };
            let name = |t: &str, bright: bool| {
                div()
                    .flex_none()
                    .text_color(if bright { theme.text } else { theme.text_muted })
                    .child(label(t))
                    .into_any_element()
            };
            let outs = s.outputs.iter().map(|o| line(div().into_any_element(), name(o.name, true)));
            let ins = s.inputs.iter().map(|i| {
                let linked = g.link_into(&n.id, i.name).is_some();
                let value = match g.param_value(n, i.name) {
                    Some(v) if !linked => value_text(&v),
                    _ => String::new(),
                };
                let swatch = match (linked, g.param_value(n, i.name)) {
                    (false, Some(Value::Color(c))) => Some(seen_colour(c)),
                    _ => None,
                };
                let typed = n.params.contains_key(i.name);
                let value = div()
                    .min_w_0()
                    .ellipsis()
                    .text_color(if typed { theme.text } else { theme.text_faint })
                    .map(|d| match swatch {
                        Some(c) => {
                            d.w(px(26. * z)).h(px(10. * z)).flex_none().rounded(px(3. * z)).bg(c)
                        }
                        None => d.child(value),
                    });
                line(name(i.name, linked), value.into_any_element())
            });
            div()
                .flex()
                .flex_col()
                .py(px(PAD * z))
                .text_size(px(10.5 * z))
                .line_height(px(13. * z))
                .children(outs)
                .children(ins)
        });
        // The dots, over the edges.
        let dots = rows.then(|| {
            let wants = match &self.drag {
                Some(Drag::Link { ty, output, end, .. }) => {
                    Some((*ty, *output, split_end(end).map(|e| e.0) == Some(n.id.as_str())))
                }
                _ => None,
            };
            let outs = s.outputs.iter().map(|o| (o, true));
            let all: Vec<_> = outs.chain(s.inputs.iter().map(|i| (i, false))).collect();
            all.into_iter().filter_map(move |(socket, out)| {
                let p = layout::socket_pos(n, socket.name, out)?;
                // While linking, only sockets that fit stay bright.
                let fits = wants.is_none_or(|(ty, from_output, own)| {
                    !own && from_output != out
                        && if out { ty.accepts(socket.ty) } else { socket.ty.accepts(ty) }
                });
                let big = wants.is_some() && fits;
                let d = if big { 12. } else { 9. } * z;
                let colour = socket_colour(socket.ty);
                Some(
                    div()
                        .absolute()
                        .left(px((p[0] - n.pos[0]) * z - d / 2. - 1.))
                        .top(px((p[1] - n.pos[1]) * z - d / 2. - 1.))
                        .size(px(d))
                        .rounded_full()
                        .border_1()
                        .border_color(theme.bg)
                        .bg(if fits { colour } else { with_alpha(colour, 0.25) }),
                )
            })
        });
        Some(
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(w))
                .h(px(h))
                .flex()
                .flex_col()
                .rounded(px(8. * z))
                .border_1()
                .border_color(if failed {
                    theme.danger
                } else if chosen {
                    theme.accent
                } else {
                    theme.border
                })
                .bg(theme.bg_raised)
                .when(chosen, |d| d.shadow_md())
                .child(header)
                .children(body)
                .children(dots.into_iter().flatten())
                .into_any_element(),
        )
    }

    fn toolbar(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let (undo, redo) =
            self.session.as_ref().map_or((false, false), |s| (s.can_undo(), s.can_redo()));
        let faded = |b: gpui::Stateful<gpui::Div>, on: bool| if on { b } else { b.opacity(0.4) };
        own_presses(card(theme).id("nodes-toolbar"))
            .flex()
            .items_center()
            .p(px(3.))
            .child(
                icon_button("nodes-add", Icon::Plus, self.add.is_some(), theme)
                    .tooltip(kit::tooltip("Add a node (Shift+A)"))
                    .on_click(cx.listener(|this, _, window, cx| this.open_add(window, cx))),
            )
            .child(divider(theme))
            .child(
                faded(icon_button("nodes-undo", Icon::Undo, false, theme), undo)
                    .tooltip(kit::tooltip("Undo (Ctrl+Z)"))
                    .on_click(cx.listener(|this, _, _, cx| this.step(true, cx))),
            )
            .child(
                faded(icon_button("nodes-redo", Icon::Redo, false, theme), redo)
                    .tooltip(kit::tooltip("Redo (Ctrl+Y)"))
                    .on_click(cx.listener(|this, _, _, cx| this.step(false, cx))),
            )
            .child(divider(theme))
            .child(
                icon_button("nodes-arrange", Icon::Arrange, false, theme)
                    .tooltip(kit::tooltip("Arrange the nodes in columns"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let Some(g) = this.graph() else { return };
                        let cmds: Vec<GraphCommand> = layout::arranged(g)
                            .into_iter()
                            .map(|(node, pos)| GraphCommand::MoveNode { node, pos })
                            .collect();
                        this.run(&cmds, cx);
                        this.fit(cx);
                    })),
            )
            .child(
                icon_button("nodes-fit", Icon::FitScreen, false, theme)
                    .tooltip(kit::tooltip("Show the whole graph (F)"))
                    .on_click(cx.listener(|this, _, _, cx| this.fit(cx))),
            )
            .child(divider(theme))
            .child(
                icon_button("nodes-out", Icon::ZoomOut, false, theme)
                    .tooltip(kit::tooltip("Zoom out"))
                    .on_click(cx.listener(|this, _, _, cx| this.zoom_middle(1. / 1.25, cx))),
            )
            .child(
                icon_button("nodes-in", Icon::ZoomIn, false, theme)
                    .tooltip(kit::tooltip("Zoom in"))
                    .on_click(cx.listener(|this, _, _, cx| this.zoom_middle(1.25, cx))),
            )
    }

    /// The searchable list of node types, by family.
    fn add_menu(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (field, _) = self.add.as_ref()?;
        let found = Self::matching(field.read(cx).text());
        let hover = theme.bg_hover;
        let mut rows: Vec<AnyElement> = Vec::new();
        for category in ["geometry", "points", "texture", "material", "output"] {
            let of: Vec<_> = found.iter().filter(|s| s.category == category).collect();
            if of.is_empty() {
                continue;
            }
            let (glyph, tint) = family(category);
            rows.push(
                div()
                    .px(px(SPACE_SM))
                    .pt(px(SPACE_SM))
                    .pb(px(2.))
                    .text_color(theme.text_faint)
                    .child(label(category))
                    .into_any_element(),
            );
            for s in of {
                let kind = s.kind;
                rows.push(
                    div()
                        .id(kind)
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(SPACE_SM))
                        .px(px(SPACE_SM))
                        .h(px(26.))
                        .rounded(px(RADIUS_SM))
                        .cursor_pointer()
                        .hover(move |d| d.bg(hover))
                        .child(icon(glyph).flex_none().size(px(13.)).text_color(tint))
                        .child(div().text_color(theme.text).child(label(kind)))
                        .tooltip(kit::tooltip(plain(s.doc)))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.add_node(kind, cx);
                            window.focus(&this.focus);
                        }))
                        .into_any_element(),
                );
            }
        }
        if rows.is_empty() {
            rows.push(
                div()
                    .p(px(SPACE_SM))
                    .text_color(theme.text_muted)
                    .child("No node has this name")
                    .into_any_element(),
            );
        }
        Some(
            own_presses(card(theme).id("nodes-add-menu"))
                .w(px(210.))
                .flex()
                .flex_col()
                .text_size(px(TEXT_META))
                .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                    if e.keystroke.key == "escape" {
                        this.add = None;
                        window.focus(&this.focus);
                        cx.stop_propagation();
                        cx.notify();
                    }
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE_SM))
                        .px(px(SPACE_SM + 2.))
                        .py(px(SPACE_SM))
                        .border_b_1()
                        .border_color(theme.border)
                        .child(icon(Icon::Search).size(px(13.)).text_color(theme.text_muted))
                        .child(div().flex_1().min_w_0().child(field.clone())),
                )
                .child(
                    div()
                        .id("nodes-add-list")
                        .flex()
                        .flex_col()
                        .p(px(SPACE_XS))
                        .max_h(px(320.))
                        .overflow_y_scroll()
                        .children(rows),
                ),
        )
    }

    /// One label / value row of the values card.
    fn value_row(
        &self,
        g: &Graph,
        n: &Node,
        i: &'static bhippi_graph::registry::SocketSpec,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = i.name;
        let hover = theme.bg_hover;
        let set = n.params.contains_key(name);
        let value = g.param_value(n, name).unwrap_or(Value::None);
        let shown = value_text(&value);
        let field = || {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(SPACE_XS))
                .h(px(24.))
                .px(px(SPACE_SM))
                .rounded(px(RADIUS_SM))
                .bg(theme.bg_active)
                .text_color(theme.text)
        };
        let typing = self.typing.as_ref().filter(|t| t.input.as_deref() == Some(name));
        let control = if let Some(l) = g.link_into(&n.id, name) {
            let from = split_end(&l.from).map_or(String::new(), |e| label(e.0));
            let to = l.to.clone();
            field()
                .bg(with_alpha(socket_colour(i.ty), 0.14))
                .child(icon(Icon::Nodes).flex_none().size(px(12.)).text_color(socket_colour(i.ty)))
                .child(div().flex_1().min_w_0().ellipsis().child(from))
                .child(
                    kit::icon_button_sm(format!("nodes-unlink-{name}"), Icon::Close, theme)
                        .size(px(18.))
                        .tooltip(kit::tooltip("Remove this link"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.run(&[GraphCommand::Disconnect { to: to.clone() }], cx);
                        })),
                )
                .into_any_element()
        } else if !i.ty.is_param() {
            field()
                .bg(gpui::transparent_black())
                .text_color(theme.text_faint)
                .child("Not linked")
                .into_any_element()
        } else if let Some(t) = typing {
            field()
                .border_1()
                .border_color(theme.accent)
                .child(div().flex_1().min_w_0().child(t.field.clone()))
                .into_any_element()
        } else if let Value::Bool(on) = value {
            div()
                .flex_1()
                .flex()
                .child(kit::pill_toggle(format!("nodes-switch-{name}"), on, theme).on_click(
                    cx.listener(move |this, _, _, cx| this.set_value(name, (!on).into(), cx)),
                ))
                .into_any_element()
        } else if i.choices.is_some() {
            field()
                .id(("nodes-choice", i.name.as_ptr() as usize))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child(div().flex_1().min_w_0().ellipsis().child(label(&shown)))
                .child(icon(Icon::ChevronDown).size(px(12.)).text_color(theme.text_muted))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let open = this.choosing.as_deref() == Some(name);
                    this.choosing = (!open).then(|| name.to_string());
                    cx.notify();
                }))
                .into_any_element()
        } else {
            let swatch = match &value {
                Value::Color(c) => Some(seen_colour(*c)),
                _ => None,
            };
            let none = shown.is_empty();
            let text = if none { "Not set".to_string() } else { shown.clone() };
            field()
                .id(("nodes-value", i.name.as_ptr() as usize))
                .cursor_text()
                .hover(move |s| s.bg(hover))
                .children(swatch.map(|c| div().flex_none().size(px(12.)).rounded(px(3.)).bg(c)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .ellipsis()
                        .when(none, |d| d.text_color(theme.text_faint))
                        .child(text),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.start_typing(Some(name.to_string()), shown.clone(), window, cx)
                }))
                .into_any_element()
        };
        let mut help = plain(i.doc);
        if let Some((lo, hi)) = i.range {
            help.push_str(&format!(" ({lo} to {hi})"));
        }
        let row = div()
            .flex()
            .items_center()
            .gap(px(SPACE_SM))
            .child(
                div()
                    .id(("nodes-label", i.name.as_ptr() as usize))
                    .w(px(84.))
                    .flex_none()
                    .ellipsis()
                    .text_color(theme.text_muted)
                    .tooltip(kit::tooltip(help))
                    .child(label(name)),
            )
            .child(control)
            .child(div().flex_none().w(px(20.)).when(set, |d| {
                d.child(
                    kit::icon_button_sm(format!("nodes-reset-{name}"), Icon::Rewind, theme)
                        .size(px(20.))
                        .tooltip(kit::tooltip("Back to the default"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_value(name, serde_json::Value::Null, cx)
                        })),
                )
            }));
        let list = (self.choosing.as_deref() == Some(name)).then(|| {
            div().flex().flex_col().pl(px(84. + SPACE_SM)).pr(px(20. + SPACE_SM)).children(
                i.choices.unwrap_or_default().iter().enumerate().map(|(k, choice)| {
                    let chosen = matches!(&value, Value::Text(t) if t == choice);
                    div()
                        .id(("nodes-choice-row", k))
                        .flex()
                        .items_center()
                        .justify_between()
                        .h(px(24.))
                        .px(px(SPACE_SM))
                        .rounded(px(RADIUS_SM))
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .text_color(theme.text)
                        .child(label(choice))
                        .children(
                            chosen
                                .then(|| icon(Icon::Check).size(px(12.)).text_color(theme.accent)),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_value(name, (*choice).into(), cx)
                        }))
                }),
            )
        });
        div().flex().flex_col().gap(px(2.)).child(row).children(list).into_any_element()
    }

    /// The chosen node's values, or the graph's own when none is chosen.
    fn values_card(&self, g: &Graph, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let chosen = self.chosen.as_ref().and_then(|id| g.node(id));
        let shell = own_presses(card(theme).id("nodes-values"))
            .w(px(SIDE_CARD))
            .max_h_full()
            .flex()
            .flex_col()
            .text_size(px(TEXT_META))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" && this.typing.take().is_some() {
                    window.focus(&this.focus);
                    cx.stop_propagation();
                    cx.notify();
                }
            }));
        let Some((n, s)) = chosen.and_then(|n| Some((n, spec(&n.kind)?))) else {
            let seed = g.seed.to_string();
            let typing = self.typing.as_ref().filter(|t| t.input.is_none());
            let hover = theme.bg_hover;
            let seed_field = div()
                .id("nodes-seed")
                .w(px(96.))
                .h(px(22.))
                .flex()
                .items_center()
                .px(px(SPACE_SM))
                .rounded(px(RADIUS_SM))
                .bg(theme.bg_active)
                .text_color(theme.text)
                .tooltip(kit::tooltip("One number that varies everything random in the graph"))
                .map(|d| match typing {
                    Some(t) => d
                        .border_1()
                        .border_color(theme.accent)
                        .child(div().flex_1().min_w_0().child(t.field.clone())),
                    None => {
                        d.cursor_text().hover(move |s| s.bg(hover)).child(seed.clone()).on_click(
                            cx.listener(move |this, _, window, cx| {
                                this.start_typing(None, seed.clone(), window, cx)
                            }),
                        )
                    }
                });
            return shell
                .w(px(GRAPH_CARD))
                .gap(px(SPACE_XS))
                .p(px(SPACE_SM + 2.))
                .child(fact("Nodes", group(g.nodes.len()), theme))
                .child(fact("Links", group(g.links.len()), theme))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_color(theme.text_muted).child("Seed"))
                        .child(seed_field),
                )
                .into_any_element();
        };
        let (glyph, tint) = family(s.category);
        let looking = self.looking_at.as_deref() == Some(n.id.as_str());
        let rows: Vec<AnyElement> =
            s.inputs.iter().map(|i| self.value_row(g, n, i, theme, cx)).collect();
        shell
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(SPACE_SM))
                    .pl(px(SPACE_SM + 2.))
                    .pr(px(SPACE_XS))
                    .h(px(36.))
                    .border_b_1()
                    .border_color(theme.border)
                    .child(icon(glyph).flex_none().size(px(14.)).text_color(tint))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .ellipsis()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            .child(label(&n.id)),
                    )
                    .when(s.category != "output", |d| {
                        d.child(
                            kit::icon_button_sm(
                                "nodes-look",
                                if looking { Icon::EyeOff } else { Icon::Eye },
                                theme,
                            )
                            .tooltip(kit::tooltip(if looking {
                                "Show the whole result again"
                            } else {
                                "Show what this node makes"
                            }))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.looking_at = if this.looking_at == this.chosen {
                                    None
                                } else {
                                    this.chosen.clone()
                                };
                                this.compute(cx);
                                cx.notify();
                            })),
                        )
                    })
                    .child(
                        kit::icon_button_sm("nodes-remove", Icon::Trash, theme)
                            .tooltip(kit::tooltip("Remove this node (Delete)"))
                            .on_click(cx.listener(|this, _, _, cx| this.remove_chosen(cx))),
                    ),
            )
            .child(
                div()
                    .id("nodes-values-list")
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .gap(px(SPACE_XS))
                    .p(px(SPACE_SM + 2.))
                    .overflow_y_scroll()
                    .child(
                        div()
                            .pb(px(SPACE_XS))
                            .text_color(theme.text_muted)
                            .line_height(px(16.))
                            .child(plain(s.doc)),
                    )
                    .children(rows),
            )
            .into_any_element()
    }

    /// The result: a picture and its numbers.
    fn result_card(&self, theme: &Theme) -> impl IntoElement + use<> {
        let what = self.looking_at.as_ref().map_or("Result".to_string(), |id| label(id));
        let mut rows: Vec<AnyElement> = Vec::new();
        if let Some(m) = &self.made {
            rows.extend(m.facts.iter().map(|(l, v)| fact(l, v.clone(), theme).into_any_element()));
            rows.push(
                fact("Computed", format!("{} of {} nodes", m.computed, m.total), theme)
                    .into_any_element(),
            );
            let ms = m.took.as_millis();
            rows.push(fact("Time", format!("{ms} ms"), theme).into_any_element());
        }
        own_presses(card(theme).id("nodes-result"))
            .w(px(PICTURE.0 + 2. * SPACE_SM))
            .flex()
            .flex_col()
            .gap(px(SPACE_XS))
            .p(px(SPACE_SM))
            .text_size(px(TEXT_META))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(18.))
                    .child(
                        div()
                            .ellipsis()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text)
                            .child(what),
                    )
                    .children(self.busy.then(|| {
                        icon(Icon::Loader).flex_none().size(px(13.)).text_color(theme.accent)
                    })),
            )
            .child(
                div()
                    .w(px(PICTURE.0))
                    .h(px(PICTURE.1))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(RADIUS_SM))
                    .overflow_hidden()
                    .bg(rgb(0x181a1e))
                    .map(|d| match &self.picture {
                        Some(p) => d.child(
                            img(p.clone())
                                .size_full()
                                .object_fit(gpui::ObjectFit::Contain)
                                .rounded(px(RADIUS_SM)),
                        ),
                        None => d.child(icon(Icon::Cube).size(px(22.)).text_color(rgb(0x5a606a))),
                    }),
            )
            .child(div().flex().flex_col().gap(px(2.)).px(px(2.)).children(rows))
    }

    /// What went wrong, with the fix.
    fn problem_card(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let e = self.problem.as_ref().or(self.failed.as_ref())?;
        let mut text = e.message.clone();
        if !e.did_you_mean.is_empty() {
            text.push_str(&format!(". Did you mean {}?", e.did_you_mean.join(" or ")));
        }
        Some(
            own_presses(card(theme).id("nodes-problem"))
                .max_w(px(420.))
                .flex()
                .items_start()
                .gap(px(SPACE_SM))
                .px(px(SPACE_SM + 2.))
                .py(px(SPACE_SM))
                .text_size(px(TEXT_META))
                .child(
                    icon(Icon::AlertTriangle)
                        .flex_none()
                        .mt(px(2.))
                        .size(px(13.))
                        .text_color(theme.warn),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_color(theme.text).child(text))
                        .child(
                            div()
                                .text_color(theme.text_muted)
                                .child(format!("{}. {}", e.location, e.fix)),
                        ),
                )
                .children(self.problem.is_some().then(|| {
                    kit::icon_button_sm("nodes-problem-close", Icon::Close, theme)
                        .size(px(18.))
                        .tooltip(kit::tooltip("Close"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.problem = None;
                            cx.notify();
                        }))
                })),
        )
    }
}

/// A linear colour as it is seen.
fn seen_colour(c: [f32; 4]) -> Rgba {
    let f = |x: f32| {
        let x = x.clamp(0., 1.);
        if x <= 0.003_130_8 { x * 12.92 } else { 1.055 * x.powf(1. / 2.4) - 0.055 }
    };
    Rgba { r: f(c[0]), g: f(c[1]), b: f(c[2]), a: 1. }
}

fn fact(label: &'static str, value: String, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .justify_between()
        .gap(px(SPACE_SM * 2.))
        .child(div().flex_none().text_color(theme.text_muted).child(label))
        .child(div().text_color(theme.text).font_weight(FontWeight::MEDIUM).child(value))
}

impl Render for NodeEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        for old in self.stale.drain(..) {
            cx.drop_image(old, Some(window));
        }
        if self.follow && self.stage.get().is_some_and(|b| Some(b.size) != self.fitted_to) {
            self.fit(cx);
        }
        let width = self.stage.get().map_or(f32::MAX, |b| f32::from(b.size.width));
        let gap = px(SPACE_SM);
        let root = div().relative().size_full().overflow_hidden().bg(theme.bg);
        let Some(g) = self.graph().cloned() else {
            let e = self.problem.as_ref();
            return root.child(bhippi_ui::empty::empty_state(
                Icon::AlertCircle,
                "This graph cannot be shown",
                &e.map_or(String::new(), |e| {
                    plain(&format!("{} ({}). {}", e.message, e.location, e.fix))
                }),
                &theme,
            ));
        };
        let mut nodes: Vec<&Node> = g.nodes.iter().collect();
        // The one being handled is on top.
        nodes.sort_by_key(|n| self.chosen.as_deref() == Some(n.id.as_str()));
        let boxes: Vec<AnyElement> =
            nodes.into_iter().filter_map(|n| self.node_box(&g, n, &theme)).collect();
        let empty = g.nodes.is_empty().then(|| {
            div()
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(SPACE_SM))
                .text_size(px(TEXT_META))
                .text_color(theme.text_muted)
                .child(icon(Icon::Nodes).size(px(22.)).text_color(theme.text_faint))
                .child("Empty graph. Press Shift+A to add a node.")
        });
        let up = |this: &mut Self, e: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>| {
            this.mouse_up(e, cx)
        };
        let stage = div()
            .id("nodes-stage")
            .track_focus(&self.focus)
            .absolute()
            .inset_0()
            .overflow_hidden()
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, w, cx| this.key(e, w, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, w, cx| {
                    this.mouse_down(MouseButton::Left, e, w, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, e: &MouseDownEvent, w, cx| {
                    this.mouse_down(MouseButton::Right, e, w, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|this, e: &MouseDownEvent, w, cx| {
                    this.mouse_down(MouseButton::Middle, e, w, cx)
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| this.mouse_move(e, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(up))
            .on_mouse_up(MouseButton::Right, cx.listener(up))
            .on_mouse_up(MouseButton::Middle, cx.listener(up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(up))
            .on_scroll_wheel(cx.listener(|this, e: &ScrollWheelEvent, _, cx| {
                let Some(b) = this.stage.get() else { return };
                let dy = f32::from(e.delta.pixel_delta(px(16.)).y);
                let p = e.position - b.origin;
                this.zoom_by((dy * 0.0022).exp(), p.x.into(), p.y.into(), cx);
                cx.stop_propagation();
            }))
            .child(self.links(&g, cx.weak_entity(), &theme))
            .children(boxes)
            .children(empty);
        root.child(stage)
            .child(
                div()
                    .absolute()
                    .top(gap)
                    .left(gap)
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(SPACE_XS))
                    .child(self.toolbar(&theme, cx))
                    .children(self.add_menu(&theme, cx)),
            )
            .when(width >= VALUES_MIN_W, |d| {
                // Below the toolbar where they would meet.
                let top = if width < 560. { 48. } else { SPACE_SM };
                d.child(
                    div()
                        .absolute()
                        .top(px(top))
                        .bottom(gap)
                        .right(gap)
                        .flex()
                        .flex_col()
                        .child(self.values_card(&g, &theme, cx)),
                )
            })
            .child(
                div()
                    .absolute()
                    .bottom(gap)
                    .left(gap)
                    .flex()
                    .items_end()
                    .gap(gap)
                    .children((width >= RESULT_MIN_W).then(|| self.result_card(&theme)))
                    .children(self.problem_card(&theme, cx)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_values_become_what_the_input_takes() {
        assert_eq!(typed_json(SocketType::Float, " 0.5 "), serde_json::json!(0.5));
        assert_eq!(typed_json(SocketType::Int, "7"), serde_json::json!(7));
        assert_eq!(typed_json(SocketType::Vec3, "[1, 0, 2.5]"), serde_json::json!([1, 0, 2.5]));
        assert_eq!(typed_json(SocketType::Text, "a, b"), serde_json::json!("a, b"));
        // Not a number: passed on as text, so the graph names what it wants.
        assert_eq!(typed_json(SocketType::Float, "big"), serde_json::json!("big"));
        assert_eq!(value_text(&Value::Color([0.1, 0.2, 0.3, 1.])), "0.1, 0.2, 0.3, 1");
        assert_eq!(label("uv_sphere"), "UV sphere");
    }

    #[test]
    fn a_failure_names_its_node_and_one_node_can_be_looked_at() {
        let mut g = bhippi_graph::recipes::ground();
        let mut ev = Evaluator::new();
        let all = make(&mut ev, &g, None).unwrap();
        assert!(all.picture.is_some() && all.total == g.nodes.len());
        let one = make(&mut ev, &g, Some("bumps")).unwrap();
        assert_eq!((one.computed, one.facts[0].0), (0, "Texture"));
        let bad =
            GraphCommand::AddNode { kind: "image".into(), id: Some("photo".into()), pos: None };
        bad.apply(&mut g).unwrap();
        let e = make(&mut ev, &g, Some("photo")).err().unwrap();
        assert_eq!(failed_node(&e), Some("photo"));
    }
}
