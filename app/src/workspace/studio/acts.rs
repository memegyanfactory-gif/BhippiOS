//! What can be done to a model: every tool with its icon, key and what it
//! needs chosen, the marking menus that hold them (places as in Maya), and
//! the commands they run. A tool is listed only when it exists.

use std::rc::Rc;

use bhippi_game::studio::geom::{EdgeId, FaceId, Mesh, VertexId, ops};
use bhippi_game::studio::{
    After, Chosen, How, Ids, Kind, Mode, Model, Shading, Side, listed, modelling, select,
};
use bhippi_ui::icons::Icon;
use bhippi_ui::marking::{self, Mark, MarkMenu, MarkRow};
use gpui::{Context, Pixels, Point, px};

use super::super::manip::{self, Tool};
use super::StudioView;

/// What has to be chosen first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Need {
    Nothing,
    /// A model to work on.
    Model,
    /// Anything.
    Some,
    /// This many vertices.
    Points(usize),
    Edges(usize),
    /// Edges on the border of a hole.
    Rim(usize),
    Faces(usize),
}

pub(super) struct Act {
    pub id: &'static str,
    pub label: &'static str,
    pub icon: Icon,
    pub key: &'static str,
    pub need: Need,
}

const fn a(
    id: &'static str,
    label: &'static str,
    icon: Icon,
    key: &'static str,
    need: Need,
) -> Act {
    Act { id, label, icon, key, need }
}

pub(super) const ACTS: &[Act] = &[
    // Solids.
    a("cube", "Cube", Icon::Cube, "", Need::Nothing),
    a("sphere", "Sphere", Icon::Sphere, "", Need::Nothing),
    a("cylinder", "Cylinder", Icon::Cylinder, "", Need::Nothing),
    a("cone", "Cone", Icon::Cone, "", Need::Nothing),
    a("torus", "Torus", Icon::Torus, "", Need::Nothing),
    a("plane", "Plane", Icon::PlaneMesh, "", Need::Nothing),
    a("disc", "Disc", Icon::Disc, "", Need::Nothing),
    a("pyramid", "Pyramid", Icon::Pyramid, "", Need::Nothing),
    a("prism", "Prism", Icon::Prism, "", Need::Nothing),
    a("pipe", "Pipe", Icon::Pipe, "", Need::Nothing),
    a("helix", "Helix", Icon::Helix, "", Need::Nothing),
    // The whole model.
    a("smooth", "Smooth", Icon::Smooth, "", Need::Model),
    a("mirror-x", "Mirror left to right", Icon::Mirror, "", Need::Model),
    a("mirror-y", "Mirror top to bottom", Icon::Mirror, "", Need::Model),
    a("mirror-z", "Mirror front to back", Icon::Mirror, "", Need::Model),
    a("union", "Union of overlapping parts", Icon::Union, "", Need::Model),
    a("weld", "Merge all close vertices", Icon::MergePoints, "", Need::Model),
    // Parts and faces.
    a("extrude", "Extrude", Icon::Extrude, "Ctrl+E", Need::Faces(1)),
    a("extrude-each", "Extrude each face", Icon::ExtrudeEach, "", Need::Faces(1)),
    a("inset", "Inset", Icon::Inset, "", Need::Faces(1)),
    a("bevel", "Bevel", Icon::Bevel, "Ctrl+B", Need::Faces(1)),
    a("poke", "Poke", Icon::Poke, "", Need::Faces(1)),
    a("divide", "Add divisions", Icon::Divide, "", Need::Faces(1)),
    a("triangulate", "Triangulate", Icon::Triangles, "", Need::Faces(1)),
    a("bridge-faces", "Bridge two faces", Icon::Bridge, "", Need::Faces(2)),
    a("extract", "Extract", Icon::Extract, "", Need::Faces(1)),
    a("duplicate", "Duplicate", Icon::Copy, "Ctrl+D", Need::Faces(1)),
    a("merge-faces", "Merge to centre", Icon::MergePoints, "", Need::Faces(1)),
    a("reverse", "Reverse normals", Icon::Normals, "", Need::Faces(1)),
    a("fill-part", "Fill holes", Icon::FillHole, "", Need::Faces(1)),
    // Edges.
    a("bevel-edges", "Bevel", Icon::Bevel, "Ctrl+B", Need::Edges(1)),
    a("loop", "Insert edge loop", Icon::InsertLoop, "", Need::Model),
    a("bridge", "Bridge", Icon::Bridge, "", Need::Rim(2)),
    a("fill", "Fill hole", Icon::FillHole, "", Need::Rim(1)),
    a("extrude-edges", "Extrude border", Icon::Extrude, "Ctrl+E", Need::Rim(1)),
    a("collapse", "Collapse to centre", Icon::CollapseEdge, "", Need::Edges(1)),
    a("delete-edges", "Delete edges", Icon::Trash, "Del", Need::Edges(1)),
    // Vertices.
    a("merge", "Merge to centre", Icon::CollapseEdge, "", Need::Points(2)),
    a("merge-near", "Merge by distance", Icon::MergePoints, "", Need::Points(2)),
    a("average", "Average vertices", Icon::EvenOut, "", Need::Points(1)),
    a("chamfer", "Chamfer", Icon::Chamfer, "Ctrl+B", Need::Points(1)),
    a("connect", "Connect", Icon::Connect, "", Need::Points(2)),
    a("delete-vertices", "Delete vertices", Icon::Trash, "Del", Need::Points(1)),
    // G4.23: edge and vertex tools.
    a("subdivide-edges", "Subdivide edges", Icon::SubdivideEdge, "", Need::Edges(1)),
    a("offset-loop", "Offset edge loop", Icon::OffsetLoop, "", Need::Edges(1)),
    a("connect-edges", "Connect edges", Icon::ConnectEdges, "", Need::Edges(2)),
    a("edge-split", "Split along edges", Icon::EdgeSplit, "", Need::Edges(1)),
    a("dissolve-edges", "Dissolve edges", Icon::Dissolve, "", Need::Edges(1)),
    a("bridge-loops", "Bridge loops", Icon::BridgeLoops, "", Need::Rim(2)),
    a("grid-fill", "Grid fill", Icon::GridFill, "", Need::Rim(1)),
    a("spin", "Spin", Icon::Spin, "", Need::Rim(1)),
    a("screw", "Screw", Icon::Screw, "", Need::Rim(1)),
    a("mark-sharp", "Mark sharp", Icon::MarkSharp, "", Need::Edges(1)),
    a("clear-sharp", "Clear sharp", Icon::ClearMark, "", Need::Edges(1)),
    a("mark-seam", "Mark seam", Icon::MarkSeam, "", Need::Edges(1)),
    a("clear-seam", "Clear seam", Icon::ClearMark, "", Need::Edges(1)),
    a("crease", "Crease", Icon::Crease, "", Need::Edges(1)),
    a("rip", "Rip vertices", Icon::Rip, "", Need::Points(1)),
    a("dissolve-vertices", "Dissolve vertices", Icon::DissolveVertex, "", Need::Points(1)),
    a("target-weld", "Target weld (drag onto a vertex)", Icon::TargetWeld, "", Need::Model),
    a("unsubdivide", "Un-subdivide", Icon::Unsubdivide, "", Need::Model),
    // Whatever is chosen.
    a("delete", "Delete", Icon::Trash, "Del", Need::Some),
    // Choosing.
    a("mode-object", "Object Mode", Icon::WholePart, "Tab / F8", Need::Nothing),
    a("mode-vertex", "Vertex", Icon::PickVertex, "1 / F9", Need::Nothing),
    a("mode-edge", "Edge", Icon::PickEdge, "2 / F10", Need::Nothing),
    a("mode-face", "Face", Icon::PickFace, "3 / F11", Need::Nothing),
    a("mode-multi", "Multi", Icon::PickAny, "F7", Need::Nothing),
    a("all", "Select all", Icon::Marquee, "Ctrl+Shift+A", Need::Model),
    a("none", "Deselect all", Icon::CircleDashed, "Alt+D", Need::Some),
    a("invert", "Invert selection", Icon::Invert, "Ctrl+Shift+I", Need::Model),
    a("grow", "Grow selection", Icon::GrowPick, ">", Need::Some),
    a("shrink", "Shrink selection", Icon::ShrinkPick, "<", Need::Some),
    a("to-vertices", "To vertices", Icon::PickVertex, "Ctrl+F9", Need::Some),
    a("to-edges", "To edges", Icon::PickEdge, "Ctrl+F10", Need::Some),
    a("to-faces", "To faces", Icon::PickFace, "Ctrl+F11", Need::Some),
    a("to-loop", "To edge loop", Icon::EdgeLoop, "", Need::Some),
    a("to-ring", "To edge ring", Icon::EdgeRing, "", Need::Some),
    a("to-part", "To whole part", Icon::WholePart, "", Need::Some),
    a("to-perimeter", "To outline", Icon::Perimeter, "", Need::Some),
    a("to-border", "To borders of holes", Icon::FillHole, "", Need::Some),
    a("in-edges", "To edges inside", Icon::PickEdge, "", Need::Some),
    a("in-faces", "To faces inside", Icon::PickFace, "", Need::Some),
    a("through", "Select through the model", Icon::SeeThrough, "", Need::Nothing),
    // G4.25: choosing more cleverly.
    a("linked-under", "Select linked under the pointer", Icon::WholePart, "L", Need::Model),
    a("like-normal", "Select similar: facing the same way", Icon::PickSimilar, "", Need::Some),
    a("like-area", "Select similar: same area", Icon::PickSimilar, "", Need::Some),
    a("like-length", "Select similar: same length", Icon::PickSimilar, "", Need::Some),
    a("checker", "Checker deselect", Icon::Checker, "", Need::Some),
    a("sharp-edges", "Select sharp edges", Icon::SharpEdge, "", Need::Model),
    a("hide", "Hide selected", Icon::EyeOff, "H", Need::Some),
    a("hide-rest", "Hide unselected", Icon::EyeOff, "Shift+H", Need::Some),
    a("reveal", "Reveal hidden", Icon::Eye, "Alt+H", Need::Model),
    // G4.24: moving many points.
    a("sphere-points", "To sphere", Icon::Sphere, "", Need::Some),
    a("fatten", "Shrink / fatten along normals", Icon::Expand, "", Need::Some),
    a("push-pull", "Push / pull from the centre", Icon::PushPull, "", Need::Some),
    a("smooth-points", "Smooth vertices", Icon::EvenOut, "", Need::Some),
    a("randomize", "Randomize vertices", Icon::Sparkles, "", Need::Some),
    // ----- G4.22 cutting tools -----
    a("knife", "Knife", Icon::Knife, "K", Need::Model),
    a("multi-cut", "Multi-cut", Icon::MultiCut, "", Need::Model),
    a("bisect", "Bisect", Icon::Bisect, "", Need::Model),
    a("edge-slide", "Edge slide", Icon::EdgeSlide, "", Need::Edges(1)),
    a("edge-slide-even", "Edge slide, even", Icon::EvenOut, "", Need::Edges(1)),
    a("vertex-slide", "Vertex slide", Icon::VertexSlide, "", Need::Points(1)),
    // The view.
    a("frame", "Frame selection", Icon::FitScreen, "F", Need::Nothing),
    a("frame-all", "Frame all", Icon::Maximize, "A", Need::Nothing),
];

pub(super) fn act(id: &str) -> Option<&'static Act> {
    ACTS.iter().find(|a| a.id == id)
}

/// The solids an empty model offers.
pub(super) const ADD: [&str; 6] = ["cube", "sphere", "cylinder", "cone", "torus", "plane"];

/// Every tool for what is being chosen; `""` is a divider.
pub(super) fn tools_for(mode: Mode) -> &'static [&'static str] {
    match mode {
        Mode::Object => &[
            "duplicate",
            "extrude",
            "bevel",
            "fill-part",
            "",
            "smooth",
            "unsubdivide",
            "mirror-x",
            "union",
            "",
            "knife",
            "bisect",
            "",
            "delete",
        ],
        Mode::Vertex => &[
            "merge",
            "merge-near",
            "target-weld",
            "connect",
            "chamfer",
            "average",
            "",
            "rip",
            "dissolve-vertices",
            "vertex-slide",
            "knife",
            "",
            "sphere-points",
            "fatten",
            "push-pull",
            "smooth-points",
            "randomize",
            "",
            "delete-vertices",
        ],
        Mode::Edge => &[
            "bevel-edges",
            "loop",
            "offset-loop",
            "subdivide-edges",
            "connect-edges",
            "",
            "extrude-edges",
            "bridge",
            "bridge-loops",
            "fill",
            "grid-fill",
            "spin",
            "screw",
            "",
            "collapse",
            "dissolve-edges",
            "edge-split",
            "",
            "mark-sharp",
            "clear-sharp",
            "mark-seam",
            "clear-seam",
            "crease",
            "",
            "knife",
            "multi-cut",
            "bisect",
            "edge-slide",
            "edge-slide-even",
            "",
            "to-loop",
            "to-ring",
            "sharp-edges",
            "",
            "fatten",
            "smooth-points",
            "",
            "delete-edges",
        ],
        Mode::Face => &[
            "extrude",
            "extrude-each",
            "inset",
            "bevel",
            "",
            "divide",
            "poke",
            "triangulate",
            "bridge-faces",
            "",
            "knife",
            "multi-cut",
            "bisect",
            "loop",
            "",
            "duplicate",
            "extract",
            "merge-faces",
            "",
            "fatten",
            "sphere-points",
            "smooth-points",
            "",
            "delete",
        ],
        Mode::Multi => &["to-vertices", "to-edges", "to-faces", "", "delete"],
    }
}

/// Those at hand under the picture; the rest are behind its last button.
pub(super) fn at_hand(mode: Mode) -> &'static [&'static str] {
    match mode {
        Mode::Object => &["duplicate", "bevel", "smooth", "mirror-x", "union", "delete"],
        Mode::Vertex => &["merge", "connect", "chamfer", "average", "delete-vertices"],
        Mode::Edge => &["bevel-edges", "loop", "bridge", "fill", "to-loop", "delete-edges"],
        Mode::Face => &["extrude", "inset", "bevel", "divide", "duplicate", "delete"],
        Mode::Multi => &["to-vertices", "to-edges", "to-faces", "delete"],
    }
}

/// The last number of a tool, changed after it ran: the same command again
/// with another value in place of the last step.
pub(super) struct Dial {
    pub label: &'static str,
    pub name: &'static str,
    pub unit: &'static str,
    pub value: f32,
    pub range: (f32, f32),
    /// How much one pixel of a drag changes.
    pub fine: f32,
    pub make: Make,
    pub before: Chosen,
    pub after: After,
    /// Where the pointer took it and its value then.
    pub held: Option<(Pixels, f32)>,
    /// Asked for while the last value was still being made.
    pub wanted: Option<f32>,
    /// A second whole number some tools have (bridge loops' twist).
    pub second: Option<Second>,
}

pub(super) type Make = Rc<dyn Fn(f32) -> Vec<String>>;

/// A tool's second whole number. Its `make` reads `value`, so changing it
/// and running the dial again makes the tool with both numbers.
#[derive(Clone)]
pub(super) struct Second {
    pub name: &'static str,
    pub value: Rc<std::cell::Cell<f32>>,
    pub range: (f32, f32),
}

/// A tool's number: what it is called, its unit, first value, limits, and
/// the change a pixel makes.
pub(super) type Number = (&'static str, &'static str, f32, (f32, f32), f32);

/// A round length near a tenth of `size`.
pub(super) fn handy(size: f32) -> f32 {
    let v = (size * 0.1).clamp(0.001, 1000.);
    let ten = 10f32.powf(v.log10().floor());
    let step = [1., 2., 5., 10.].into_iter().find(|s| s * ten >= v * 0.999).unwrap_or(10.);
    step * ten
}

/// A tool as commands: what its number is, and what is chosen after it, in
/// which mode.
pub(super) struct Recipe {
    pub label: &'static str,
    pub number: Option<Number>,
    pub make: Make,
    pub after: After,
    pub mode: Mode,
    pub second: Option<Second>,
}

/// The commands of a tool for what is chosen; `None` for one that is no
/// command, and why not when there is nothing to do.
pub(super) fn recipe(
    id: &'static str,
    model: &Model,
    c: &Chosen,
    mode: Mode,
) -> Result<Option<Recipe>, &'static str> {
    let mesh = model.mesh();
    let (lo, hi) = (model.geometry.lo, model.geometry.hi);
    let length = handy((0..3).map(|k| hi[k] - lo[k]).fold(0., f32::max));
    let far: Number = ("Distance", "m", length, (-1000., 1000.), length * 0.02);
    let wide: Number = ("Width", "m", length * 0.5, (1e-4, 1000.), length * 0.01);
    let (v, e, f) = (listed(&c.vertices), listed(&c.edges), listed(&c.faces));
    let part = |name, value, most| -> Number { (name, "", value, (0.01, most), 0.005) };
    let once = |line: String| -> Make { Rc::new(move |_| vec![line.clone()]) };
    let with = |line: String, key: &'static str| -> Make {
        Rc::new(move |x| vec![format!("{line} {key}={x}")])
    };
    let made = |label, number, make, after| (label, number, make, after);
    let mut next = mode;
    let mut second = None;
    let (label, number, make, after) = match id {
        "extrude" => {
            let make = with(format!("extrude faces={f}"), "distance");
            made("Extrude", Some(far), make, After::Faces)
        }
        "extrude-each" => {
            let make = with(format!("extrude_each faces={f}"), "distance");
            made("Extrude each", Some(far), make, After::Faces)
        }
        "inset" => {
            let make = with(format!("inset faces={f}"), "fraction");
            made("Inset", Some(part("Amount", 0.2, 0.99)), make, After::Faces)
        }
        "bevel" => {
            // In object mode the part's hard corners; else the outline.
            let edges = if mode == Mode::Object { hard_edges(mesh, c) } else { c.perimeter(mesh) };
            let make = with(format!("bevel edges={}", listed(&edges)), "width");
            made("Bevel", Some(wide), make, After::Faces)
        }
        "bevel-edges" => {
            let make = with(format!("bevel edges={e}"), "width");
            next = if mode == Mode::Multi { mode } else { Mode::Face };
            made("Bevel", Some(wide), make, After::NewFaces(0))
        }
        "poke" => made("Poke", None, once(format!("poke_faces faces={f}")), After::Nothing),
        "divide" => {
            let n: Number = ("Divisions", "", 1., (1., 4.), 0.02);
            let line = format!("divide_faces faces={f}");
            let make: Make = Rc::new(move |x| vec![format!("{line} levels={}", x.round().max(1.))]);
            made("Add divisions", Some(n), make, After::Nothing)
        }
        "triangulate" => {
            let make = once(format!("triangulate_faces faces={f}"));
            made("Triangulate", None, make, After::Nothing)
        }
        "bridge-faces" => {
            let rims = listed(&c.perimeter(mesh));
            let lines =
                vec![format!("remove_faces faces={f}"), format!("bridge_edges edges={rims}")];
            let make: Make = Rc::new(move |_| lines.clone());
            made("Bridge", None, make, After::NewFaces(c.faces.len()))
        }
        "extract" => {
            let make = once(format!("detach_faces faces={f}"));
            made("Extract", None, make, After::Faces)
        }
        "duplicate" => {
            let make = once(format!("duplicate_faces faces={f} by=[0, 0, 0]"));
            made("Duplicate", None, make, After::NewFaces(0))
        }
        "merge-faces" => {
            let sides = listed(&c.to(Kind::Edge, mesh));
            let make = once(format!("collapse_edges edges={sides}"));
            made("Merge to centre", None, make, After::Nothing)
        }
        "reverse" => {
            let parts = listed(&c.parts(mesh));
            let make = once(format!("flip_faces faces={parts}"));
            made("Reverse normals", None, make, After::Faces)
        }
        "fill" | "fill-part" => {
            let rim = select::borders(mesh, &c.in_mode(mode));
            if rim.is_empty() {
                return Err("There is no hole to fill");
            }
            let make = once(format!("fill_holes edges={}", listed(&rim)));
            next = if id == "fill" { Mode::Face } else { mode };
            let after = if id == "fill" { After::NewFaces(0) } else { After::Faces };
            made("Fill hole", None, make, after)
        }
        "bridge" => {
            next = Mode::Face;
            let make = once(format!("bridge_edges edges={e}"));
            made("Bridge", None, make, After::NewFaces(0))
        }
        "extrude-edges" => {
            // Up, or outwards when the border stands upright.
            let way = border_way(mesh, c);
            let line = format!("extrude_edges edges={e}");
            let make: Make = Rc::new(move |x| {
                let by = way.map(|w| ((w * x) * 1e5).round() / 1e5);
                vec![format!("{line} by={by:?}")]
            });
            made("Extrude border", Some(far), make, After::NewEdges)
        }
        "collapse" => {
            let make = once(format!("collapse_edges edges={e}"));
            made("Collapse", None, make, After::Nothing)
        }
        "delete-edges" => {
            let make = once(format!("delete_edges edges={e}"));
            made("Delete edges", None, make, After::Nothing)
        }
        "merge" => {
            let make = once(format!("merge vertices={v}"));
            made("Merge to centre", None, make, After::Nothing)
        }
        "merge-near" => {
            // At least the two nearest: refused, there would be no number
            // to change.
            let reach = nearest(mesh, c).map_or(length, |d| (d * 1.01).max(length));
            let n: Number = ("Distance", "m", reach, (0., 1000.), length * 0.01);
            let make = with(format!("merge_near vertices={v}"), "distance");
            made("Merge", Some(n), make, After::Nothing)
        }
        "weld" => {
            let n: Number = ("Distance", "m", length * 0.02, (0., 1000.), length * 0.001);
            let make = with("merge_by_distance".into(), "distance");
            made("Merge close vertices", Some(n), make, After::Nothing)
        }
        "average" => {
            let make = with(format!("average_points vertices={v}"), "strength");
            made("Average", Some(part("Strength", 0.5, 1.)), make, After::Same)
        }
        "chamfer" => {
            let make = with(format!("chamfer_vertices vertices={v}"), "fraction");
            made("Chamfer", Some(part("Amount", 0.25, 0.49)), make, After::Nothing)
        }
        "connect" => {
            let make = once(format!("connect vertices={v}"));
            made("Connect", None, make, After::Nothing)
        }
        "delete-vertices" => {
            let make = once(format!("delete_vertices vertices={v}"));
            made("Delete vertices", None, make, After::Nothing)
        }
        "delete" => {
            let make = once(format!("remove_faces faces={f}"));
            made("Delete", None, make, After::Nothing)
        }
        "smooth" => {
            let n: Number = ("Levels", "", 1., (1., 3.), 0.02);
            let make: Make = Rc::new(|x| vec![format!("subdivide levels={}", x.round().max(1.))]);
            made("Smooth", Some(n), make, After::Nothing)
        }
        "mirror-x" | "mirror-y" | "mirror-z" => {
            let axis = match id {
                "mirror-x" => "x",
                "mirror-y" => "z",
                _ => "y",
            };
            let make = once(format!("mirror axis={axis} merge=0.001"));
            made("Mirror", None, make, After::Nothing)
        }
        "union" => made("Union", None, once("union".into()), After::Nothing),
        // G4.24: tools for every point of the choice; ids stay.
        "sphere-points" | "fatten" | "push-pull" | "smooth-points" | "randomize" => {
            let p = listed(&c.points(mesh));
            let small = (length * 0.2).max(1e-3);
            let (label, number, make): (&'static str, Number, Make) = match id {
                "sphere-points" => (
                    "To sphere",
                    part("Strength", 1., 1.),
                    with(format!("sphere_points vertices={p}"), "strength"),
                ),
                "fatten" => (
                    "Shrink / fatten",
                    ("Distance", "m", small, (-1000., 1000.), length * 0.004),
                    with(format!("push_points vertices={p}"), "distance"),
                ),
                "push-pull" => (
                    "Push / pull",
                    ("Distance", "m", small, (-1000., 1000.), length * 0.004),
                    with(format!("pull_points vertices={p}"), "distance"),
                ),
                "smooth-points" => {
                    let line = format!("smooth_points vertices={p} strength=0.5");
                    let make: Make =
                        Rc::new(move |x| vec![format!("{line} repeat={}", x.round().max(1.))]);
                    ("Smooth", ("Repeat", "", 3., (1., 30.), 0.05), make)
                }
                _ => {
                    let line = format!("randomize_points vertices={p} seed=1");
                    let make: Make = Rc::new(move |x| vec![format!("{line} amount={x}")]);
                    ("Randomize", ("Amount", "m", small * 0.1, (0., 1000.), length * 0.001), make)
                }
            };
            made(label, Some(number), make, After::Same)
        }
        // G4.23: edge and vertex tools.
        "subdivide-edges" | "connect-edges" => {
            let n: Number = ("Cuts", "", 1., (1., 10.), 0.02);
            let name = if id == "connect-edges" { "connect_edges" } else { "subdivide_edges" };
            let line = format!("{name} edges={e}");
            let make: Make = Rc::new(move |x| vec![format!("{line} cuts={}", x.round().max(1.))]);
            let label = if id == "connect-edges" { "Connect edges" } else { "Subdivide edges" };
            made(label, Some(n), make, After::Nothing)
        }
        "offset-loop" => {
            let line = format!("offset_edge_loop edges={e}");
            let make: Make = Rc::new(move |x| {
                vec![format!("{line} fraction={}", (x.clamp(0.01, 0.49) * 1e4).round() / 1e4)]
            });
            made("Offset edge loop", Some(part("Amount", 0.25, 0.49)), make, After::Nothing)
        }
        "edge-split" => {
            made("Split along edges", None, once(format!("edge_split edges={e}")), After::Nothing)
        }
        "dissolve-edges" => {
            made("Dissolve edges", None, once(format!("dissolve_edges edges={e}")), After::Nothing)
        }
        "bridge-loops" => {
            next = Mode::Face;
            let n: Number = ("Segments", "", 1., (1., 16.), 0.02);
            let line = format!("bridge_loops edges={e}");
            // Two closed loops can be turned against each other: a twist
            // of 0 to one less than a loop's edges.
            let twist = Rc::new(std::cell::Cell::new(0f32));
            if let Some(n) = closed_loops(mesh, &c.edges) {
                let most = (n / 2).saturating_sub(1) as f32;
                if most >= 1. {
                    second =
                        Some(Second { name: "Twist", value: twist.clone(), range: (0., most) });
                }
            }
            let make: Make = Rc::new(move |x| {
                let t = twist.get().round().max(0.);
                vec![format!("{line} segments={} twist={t}", x.round().max(1.))]
            });
            made("Bridge loops", Some(n), make, After::NewFaces(0))
        }
        "grid-fill" => {
            let first = *c.edges.first().ok_or("Choose an edge on the hole's border")?;
            let edge = EdgeId(first);
            let side = [edge.half(0), edge.half(1)].into_iter().find(|h| mesh.is_border_half(*h));
            let round = side.map_or(0, |h| mesh.loop_from(h).count());
            if round < 4 || round % 2 == 1 {
                return Err("Grid fill needs a hole with an even number of edges");
            }
            let most = (round / 2 - 1) as f32;
            let n: Number =
                ("Span", "", (round as f32 / 4.).floor().clamp(1., most), (1., most), 0.02);
            let make: Make = Rc::new(move |x| {
                vec![format!("grid_fill edge={first} span={}", x.round().clamp(1., most))]
            });
            next = Mode::Face;
            made("Grid fill", Some(n), make, After::NewFaces(0))
        }
        "spin" | "screw" => {
            // Round the model's upright axis, through its middle.
            let mid = modelling([0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.));
            let round = |v: f32| (v * 1e4).round() / 1e4;
            let centre = format!("[{}, {}, 0]", round(mid[0]), round(mid[1]));
            let lines = format!("edges={e} center={centre} axis=[0, 0, 1]");
            next = Mode::Face;
            if id == "spin" {
                let n: Number = ("Angle", "°", 90., (-359., 359.), 0.5);
                let make: Make = Rc::new(move |x| {
                    let x = if x.abs() < 1. { 1. } else { x.round() };
                    let steps = (x.abs() / 360. * 32.).ceil().max(1.);
                    vec![format!("spin {lines} degrees={x} steps={steps}")]
                });
                made("Spin", Some(n), make, After::NewFaces(0))
            } else {
                let n: Number = ("Turns", "", 2., (0.25, 16.), 0.01);
                let height = round(length * 0.5);
                let make: Make = Rc::new(move |x| {
                    let x = (x * 100.).round() / 100.;
                    vec![format!("screw {lines} turns={x} steps=16 height={height}")]
                });
                made("Screw", Some(n), make, After::NewFaces(0))
            }
        }
        "mark-sharp" | "clear-sharp" | "mark-seam" | "clear-seam" => {
            let (name, label) = match id {
                "mark-sharp" => ("mark_sharp", "Mark sharp"),
                "clear-sharp" => ("clear_sharp", "Clear sharp"),
                "mark-seam" => ("mark_seam", "Mark seam"),
                _ => ("clear_seam", "Clear seam"),
            };
            made(label, None, once(format!("{name} edges={e}")), After::Same)
        }
        "crease" => {
            let n: Number = ("Weight", "", 1., (0., 1.), 0.005);
            let line = format!("crease edges={e}");
            let make: Make = Rc::new(move |x| {
                vec![format!("{line} weight={}", (x.clamp(0., 1.) * 1e3).round() / 1e3)]
            });
            made("Crease", Some(n), make, After::Same)
        }
        "rip" => made("Rip", None, once(format!("rip_vertices vertices={v}")), After::Nothing),
        "dissolve-vertices" => {
            let make = once(format!("dissolve_vertices vertices={v}"));
            made("Dissolve vertices", None, make, After::Nothing)
        }
        "unsubdivide" => {
            let n: Number = ("Levels", "", 1., (1., 4.), 0.02);
            let make: Make =
                Rc::new(|x| vec![format!("unsubdivide levels={}", x.round().clamp(1., 4.))]);
            made("Un-subdivide", Some(n), make, After::Nothing)
        }
        // ----- G4.22 cutting tools -----
        "edge-slide" | "edge-slide-even" => {
            let even = u8::from(id == "edge-slide-even");
            let line = format!("edge_slide edges={e}");
            let make: Make = Rc::new(move |x| {
                vec![format!("{line} amount={} even={even}", (x * 1e4).round() / 1e4)]
            });
            let n: Number = ("Amount", "", 0.25, (-1., 1.), 0.004);
            made("Edge slide", Some(n), make, After::Same)
        }
        _ => return Ok(None),
    };
    Ok(Some(Recipe { label, number, make, after, mode: next, second }))
}

/// How many edges are chosen when every chosen edge's ends meet exactly
/// two chosen edges (the edges make closed loops); `None` otherwise.
fn closed_loops(mesh: &Mesh, edges: &std::collections::BTreeSet<u32>) -> Option<usize> {
    let mut ends: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
    for &e in edges {
        let (a, b) = mesh.edge_vertices(EdgeId(e));
        *ends.entry(a.0).or_default() += 1;
        *ends.entry(b.0).or_default() += 1;
    }
    (!edges.is_empty() && ends.values().all(|&n| n == 2)).then_some(edges.len())
}

/// How far apart the two nearest chosen vertices are.
fn nearest(mesh: &Mesh, chosen: &Chosen) -> Option<f32> {
    // Beyond this many a look at each pair takes too long.
    let points: Vec<_> =
        chosen.vertices.iter().take(1500).filter_map(|v| mesh.position(VertexId(*v))).collect();
    let away = |a, b| {
        let d = manip::sub(a, b);
        manip::dot(d, d).sqrt()
    };
    let pairs = (0..points.len()).flat_map(|i| (0..i).map(move |k| (i, k)));
    pairs.map(|(i, k)| away(points[i], points[k])).min_by(f32::total_cmp)
}

/// The edges of chosen parts whose faces meet at a corner.
fn hard_edges(mesh: &Mesh, chosen: &Chosen) -> Ids {
    let normal = |f: FaceId| ops::face_normal(mesh, f);
    let hard = |e: &u32| {
        let e = EdgeId(*e);
        match (mesh.face(e.half(0)), mesh.face(e.half(1))) {
            (Some(a), Some(b)) => {
                let (a, b) = (normal(a), normal(b));
                (0..3).map(|k| a[k] * b[k]).sum::<f64>() < 0.8
            }
            _ => false,
        }
    };
    chosen.to(Kind::Edge, mesh).into_iter().filter(hard).collect()
}

/// Where border edges are pulled to: on from their faces; a flat rim all
/// round goes up from its faces instead. As the lists have it.
fn border_way(mesh: &Mesh, chosen: &Chosen) -> [f32; 3] {
    let at = |v: VertexId| mesh.position(v).unwrap_or_default();
    let (mut on, mut up, mut long) = ([0.; 3], [0.; 3], 0.);
    for h in chosen.edges.iter().flat_map(|e| [0, 1].map(|s| EdgeId(*e).half(s))) {
        let Some(f) = mesh.face(h) else { continue };
        let n = ops::face_normal(mesh, f).map(|c| c as f32);
        let along = manip::sub(at(mesh.to(h)), at(mesh.from(h)));
        on = manip::add(on, manip::cross(along, n));
        up = manip::add(up, n);
        long += manip::dot(along, along).sqrt();
    }
    let clear = manip::dot(on, on).sqrt() > long * 0.2;
    let way = manip::norm(if clear { on } else { up });
    modelling(if way == [0.; 3] { [0., 1., 0.] } else { way })
}

impl StudioView {
    pub(super) fn usable(&self, act: &Act) -> bool {
        let chosen = &self.chosen;
        let Some(model) = &self.model else { return act.need == Need::Nothing };
        let rim = |n: usize| {
            let border = |e: &u32| model.mesh().is_border_edge(EdgeId(*e));
            chosen.edges.len() >= n && chosen.edges.iter().all(border)
        };
        let multi = self.mode == Mode::Multi;
        let in_mode = |mode| self.mode == mode || multi;
        match act.need {
            Need::Nothing | Need::Model => true,
            Need::Some => !chosen.in_mode(self.mode).is_empty(),
            Need::Points(n) => in_mode(Mode::Vertex) && chosen.vertices.len() >= n,
            Need::Edges(n) => in_mode(Mode::Edge) && chosen.edges.len() >= n,
            Need::Rim(n) => in_mode(Mode::Edge) && rim(n),
            Need::Faces(n) => {
                (in_mode(Mode::Face) || self.mode == Mode::Object) && chosen.faces.len() >= n
            }
        }
    }

    /// The tool a key means, by what is being chosen.
    fn by_kind(
        &self,
        object: &'static str,
        edge: &'static str,
        vertex: &'static str,
    ) -> &'static str {
        match self.mode {
            Mode::Edge => edge,
            Mode::Vertex => vertex,
            Mode::Multi if !self.chosen.faces.is_empty() => object,
            Mode::Multi if !self.chosen.edges.is_empty() => edge,
            Mode::Multi => vertex,
            _ => object,
        }
    }

    /// Runs a tool by name. Those that cannot run now say what they need.
    pub(super) fn act(&mut self, id: &str, cx: &mut Context<Self>) {
        // Its turn comes when the last edit is done.
        if self.editing {
            let id = id.to_string();
            self.later(move |this, cx| this.act(&id, cx));
            return;
        }
        let id = match id {
            "key-extrude" => self.by_kind("extrude", "extrude-edges", "").to_string(),
            "key-bevel" => self.by_kind("bevel", "bevel-edges", "chamfer").to_string(),
            "delete" => self.by_kind("delete", "delete-edges", "delete-vertices").to_string(),
            id => id.to_string(),
        };
        let Some(act) = act(&id) else { return self.view_act(&id, cx) };
        if !self.usable(act) {
            self.say(need_text(act.need), cx);
            return;
        }
        if act.need != Need::Nothing || ADD.contains(&act.id) {
            self.menu = None;
        }
        self.mode_before = Some(self.mode);
        self.tell(act.id, cx);
        if !self.editing {
            self.mode_before = None;
        }
    }

    fn tell(&mut self, id: &'static str, cx: &mut Context<Self>) {
        // Those that choose or look are not what G does again.
        let choosing = id.starts_with("mode-")
            || id.starts_with("to-")
            || id.starts_with("in-")
            || ["all", "none", "invert", "grow", "shrink", "through", "frame", "frame-all"]
                .contains(&id)
            || id.starts_with("like-")
            || ["linked-under", "checker", "sharp-edges", "hide", "hide-rest", "reveal"]
                .contains(&id);
        if !choosing {
            self.last = Some(id);
        }
        if let Some(model) = self.model.clone() {
            match recipe(id, &model, &self.chosen, self.mode) {
                Err(why) => return self.say(why, cx),
                Ok(Some(r)) => {
                    if id == "duplicate" && self.manip_tool == Tool::Select {
                        self.manip_tool = Tool::Move;
                    }
                    self.mode = r.mode;
                    return self.tool(r.label, r.number, r.make, r.after, r.second, cx);
                }
                Ok(None) => {}
            }
        }
        if self.start_cut(id, cx) {
            return;
        }
        match id {
            "loop" => {
                self.mode = Mode::Edge;
                self.looping = !self.looping;
                if self.looping && self.chosen.edges.len() == 1 {
                    let edge = *self.chosen.edges.first().expect("one");
                    self.looping = false;
                    self.cut_loop(edge, 0.5, cx);
                }
                self.hot_edge = None;
                self.remark(cx);
            }
            "target-weld" => {
                self.mode = Mode::Vertex;
                self.welding = !self.welding;
                self.looping = false;
                self.say(
                    if self.welding {
                        "Drag a vertex onto the one to weld it to (Esc stops)"
                    } else {
                        "Target weld off"
                    },
                    cx,
                );
                self.remark(cx);
            }
            solid
                if act(solid).is_some_and(|a| a.need == Need::Nothing)
                    && bhippi_game::studio::SOLIDS.contains(&solid) =>
            {
                self.mode = Mode::Object;
                self.add(solid, cx);
            }
            "mode-object" => self.set_kind(Mode::Object, cx),
            "mode-vertex" => self.set_kind(Mode::Vertex, cx),
            "mode-edge" => self.set_kind(Mode::Edge, cx),
            "mode-face" => self.set_kind(Mode::Face, cx),
            "mode-multi" => self.set_kind(Mode::Multi, cx),
            "through" => {
                self.through = !self.through;
                cx.notify();
            }
            "frame" => self.frame(false, false, cx),
            "frame-all" => self.frame(true, false, cx),
            id if self.choose_more(id, cx) => {}
            _ => self.choose(id, cx),
        }
    }

    /// The tools that change what is chosen.
    fn choose(&mut self, id: &'static str, cx: &mut Context<Self>) {
        let Some(model) = self.model.clone() else { return };
        let mesh = model.mesh();
        let now = self.chosen.in_mode(self.mode);
        let mut kind = None;
        let next = match id {
            "none" => Chosen::default(),
            "all" => match self.mode.kind() {
                Some(k) => Chosen::one(k, select::all(k, mesh)),
                None => Chosen::one(Kind::Face, select::all(Kind::Face, mesh)),
            },
            "invert" => {
                let k = self.mode.kind().unwrap_or(Kind::Face);
                let mut all = select::all(k, mesh);
                How::Remove.change(&mut all, now.kind(k).iter().copied());
                Chosen::one(k, all)
            }
            "grow" if self.mode == Mode::Object => return,
            "shrink" if self.mode == Mode::Object => return,
            "grow" => now.grow(mesh),
            "shrink" => now.shrink(mesh),
            "to-part" => {
                let parts = now.parts(mesh);
                let k = self.mode.kind().unwrap_or(Kind::Face);
                Chosen::one(k, Chosen::one(Kind::Face, parts).to(k, mesh))
            }
            _ => {
                let (k, ids) = match id {
                    "to-vertices" => (Kind::Vertex, now.to(Kind::Vertex, mesh)),
                    "to-edges" => (Kind::Edge, now.to(Kind::Edge, mesh)),
                    "to-faces" => (Kind::Face, now.to(Kind::Face, mesh)),
                    "to-loop" => (Kind::Edge, select::edge_loops(mesh, &self.as_edges(&now, mesh))),
                    "to-ring" => (Kind::Edge, select::edge_rings(mesh, &self.as_edges(&now, mesh))),
                    "to-perimeter" => (Kind::Edge, now.perimeter(mesh)),
                    "to-border" => (Kind::Edge, select::borders(mesh, &now)),
                    "in-edges" => (Kind::Edge, now.within(Kind::Edge, mesh)),
                    "in-faces" => (Kind::Face, now.within(Kind::Face, mesh)),
                    _ => return,
                };
                kind = Some(k);
                Chosen::one(k, ids)
            }
        };
        if let Some(k) = kind.filter(|_| self.mode != Mode::Multi) {
            self.mode = match k {
                Kind::Vertex => Mode::Vertex,
                Kind::Edge => Mode::Edge,
                Kind::Face => Mode::Face,
            };
        }
        self.put(next);
        self.remark(cx);
    }

    fn as_edges(&self, now: &Chosen, mesh: &Mesh) -> select::Ids {
        if now.edges.is_empty() { now.within(Kind::Edge, mesh) } else { now.edges.clone() }
    }

    /// Sets what is chosen of the kinds in use; the others keep theirs.
    pub(super) fn put(&mut self, next: Chosen) {
        match self.mode.kind() {
            Some(k) => *self.chosen.kind_mut(k) = next.kind(k).clone(),
            None => self.chosen = next,
        }
    }

    /// The views' own choices: which side to look from and how it is drawn.
    fn view_act(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(side) = Side::ALL.into_iter().find(|s| id == format!("view-{}", s.name())) {
            self.active = Side::ALL.iter().position(|s| *s == side).unwrap_or(1);
            self.quad = false;
            self.redraw_all(cx);
        } else if let Some(s) = SHADINGS.into_iter().find(|s| id == format!("shade-{}", s.3)) {
            self.set_shading(s.0, cx);
        } else {
            match id {
                "wire" => self.toggle_wire(cx),
                "grid" => self.toggle_grid(cx),
                "quad" => self.toggle_quad(cx),
                "type" => self.toggle_typing(cx),
                id => {
                    self.points_act(id, cx);
                }
            }
        }
    }

    // ------------------------------------------------------------- menus

    fn mark(&self, id: &'static str) -> Mark {
        let a = act(id).expect("a listed tool");
        let mark = Mark::new(a.id, a.label, a.icon).enabled(self.usable(a));
        if a.key.is_empty() { mark } else { mark.key(a.key) }
    }

    fn menu_of(
        &self,
        title: &'static str,
        ring: &[(usize, &'static str)],
        rows: &[&'static str],
    ) -> MarkMenu {
        let mut menu = MarkMenu::new(title);
        for (place, id) in ring {
            menu = menu.at(*place, self.mark(id));
        }
        for id in rows {
            menu = if id.is_empty() { menu.line() } else { menu.row(self.mark(id)) };
        }
        menu
    }

    /// A row that opens to a group of tools.
    fn group(&self, label: &'static str, icon: Icon, ids: &[&'static str]) -> MarkRow {
        MarkRow::Sub {
            label: label.into(),
            icon,
            rows: ids.iter().map(|id| self.mark(id)).collect(),
        }
    }

    fn mirrors(&self) -> MarkRow {
        let rows = ["mirror-x", "mirror-y", "mirror-z"].map(|id| self.mark(id)).to_vec();
        MarkRow::Sub { label: "Mirror".into(), icon: Icon::Mirror, rows }
    }

    /// Shift + right button: solids with nothing chosen, else the tools for
    /// what is. Places as in Maya: below extrudes, right bevels, above merges.
    pub(super) fn shift_menu(&self) -> MarkMenu {
        use marking::{E, N, NE, NW, S, SE, SW, W};
        let chosen = self.chosen.in_mode(self.mode);
        if chosen.is_empty() {
            let mut menu = self.menu_of(
                "Create",
                &[
                    (NW, "plane"),
                    (NE, "disc"),
                    (W, "cylinder"),
                    (E, "sphere"),
                    (SW, "cone"),
                    (S, "cube"),
                    (SE, "torus"),
                ],
                &["pyramid", "prism", "pipe", "helix"],
            );
            if self.model.is_some() {
                menu = menu.line().row(self.mark("smooth")).row(self.mirrors());
                menu = menu.row(self.mark("weld")).row(self.mark("loop"));
                menu = menu.row(self.mark("knife")).row(self.mark("multi-cut"));
                menu = menu.row(self.mark("bisect"));
            }
            return menu;
        }
        let kind = self.by_kind("face", "edge", "vertex");
        match (self.mode, kind) {
            (Mode::Object, _) => self
                .menu_of(
                    "Object",
                    &[
                        (NW, "duplicate"),
                        (N, "union"),
                        (NE, "fill-part"),
                        (SW, "loop"),
                        (S, "extrude"),
                        (E, "bevel"),
                        (SE, "reverse"),
                        (W, "smooth"),
                    ],
                    &["divide", "triangulate", "weld", "unsubdivide", "", "knife", "bisect", ""],
                )
                .row(self.mirrors())
                .line()
                .row(self.mark("delete")),
            (_, "vertex") => self.menu_of(
                "Vertices",
                &[
                    (N, "merge"),
                    (NE, "average"),
                    (E, "chamfer"),
                    (SW, "delete-vertices"),
                    (NW, "merge-near"),
                    (W, "connect"),
                    (S, "target-weld"),
                    (SE, "rip"),
                ],
                &[
                    "dissolve-vertices",
                    "vertex-slide",
                    "knife",
                    "",
                    "sphere-points",
                    "fatten",
                    "push-pull",
                    "smooth-points",
                    "randomize",
                ],
            ),
            (_, "edge") => self
                .menu_of(
                    "Edges",
                    &[
                        (N, "collapse"),
                        (E, "bevel-edges"),
                        (S, "extrude-edges"),
                        (SW, "delete-edges"),
                        (W, "loop"),
                        (SE, "bridge"),
                        (NE, "fill"),
                        (NW, "dissolve-edges"),
                    ],
                    &[
                        "knife",
                        "multi-cut",
                        "bisect",
                        "edge-slide",
                        "edge-slide-even",
                        "",
                        "to-loop",
                        "to-ring",
                        "sharp-edges",
                        "",
                    ],
                )
                .row(self.group("Cut and divide", Icon::SubdivideEdge, &EDGE_CUTS))
                .row(self.group("Join and fill", Icon::BridgeLoops, &EDGE_JOINS))
                .row(self.group("Marks", Icon::MarkSharp, &EDGE_MARKS)),
            _ => self
                .menu_of(
                    "Faces",
                    &[
                        (N, "merge-faces"),
                        (NE, "poke"),
                        (E, "bevel"),
                        (S, "extrude"),
                        (SE, "reverse"),
                        (W, "inset"),
                        (SW, "delete"),
                        (NW, "duplicate"),
                    ],
                    &[
                        "extrude-each",
                        "divide",
                        "triangulate",
                        "bridge-faces",
                        "extract",
                        "",
                        "knife",
                        "multi-cut",
                        "bisect",
                        "fatten",
                        "sphere-points",
                        "",
                    ],
                )
                .row(self.mirrors()),
        }
    }

    /// Every solid, as a list.
    pub(super) fn solids_menu(&self) -> MarkMenu {
        self.menu_of("", &[], &bhippi_game::studio::SOLIDS)
    }

    /// The tools for what is chosen that are not at hand.
    pub(super) fn rest_menu(&self) -> MarkMenu {
        let near = at_hand(self.mode);
        let mut menu = MarkMenu::new("");
        let mut gap = false;
        for id in tools_for(self.mode).iter().filter(|id| !near.contains(id)) {
            if id.is_empty() {
                gap = !menu.list.is_empty();
                continue;
            }
            if std::mem::take(&mut gap) {
                menu = menu.line();
            }
            menu = menu.row(self.mark(id));
        }
        let turned = self.mode == Mode::Face || self.mode == Mode::Object;
        if turned { menu.row(self.mark("reverse")).row(self.mirrors()) } else { menu }
    }

    /// What has no button: choosing, framing and the whole model.
    pub(super) fn more_menu(&self) -> MarkMenu {
        let mut menu = self
            .menu_of(
                "",
                &[],
                &[
                    "all",
                    "none",
                    "invert",
                    "grow",
                    "shrink",
                    "",
                    "hide",
                    "hide-rest",
                    "reveal",
                    "",
                    "frame",
                    "frame-all",
                    "",
                    "loop",
                    "knife",
                    "multi-cut",
                    "bisect",
                ],
            )
            .row(self.mark("smooth"))
            .row(self.mirrors())
            .row(self.mark("union"))
            .row(self.mark("weld"))
            .line();
        for row in self.moving_rows() {
            menu = menu.row(row);
        }
        menu.line()
            .row(Mark::new("type", "Type a command", Icon::Terminal).key(":").checked(self.typing))
    }

    /// The right button alone: what a click chooses.
    pub(super) fn mode_menu(&self) -> MarkMenu {
        use marking::{N, NE, S, SE, W};
        let at = |id: &'static str, mode| self.mark(id).checked(self.mode == mode);
        MarkMenu::new(if self.mode == Mode::Object { "Object Mode" } else { "Edit Mode" })
            .at(N, at("mode-edge", Mode::Edge))
            .at(NE, at("mode-object", Mode::Object))
            .at(W, at("mode-vertex", Mode::Vertex))
            .at(S, at("mode-face", Mode::Face))
            .at(SE, at("mode-multi", Mode::Multi))
            .row(self.mark("all"))
            .row(self.mark("none"))
            .row(self.mark("invert"))
            .line()
            .row(self.mark("hide"))
            .row(self.mark("reveal"))
            .line()
            .row(self.mark("through").checked(self.through))
            .row(self.mark("frame"))
    }

    /// Ctrl + right button: the choice as another kind.
    pub(super) fn convert_menu(&self) -> MarkMenu {
        use marking::{N, NE, NW, S, SE, SW, W};
        self.menu_of(
            "Convert",
            &[
                (NW, "shrink"),
                (N, "to-edges"),
                (NE, "grow"),
                (W, "to-vertices"),
                (SW, "to-ring"),
                (S, "to-faces"),
                (SE, "to-loop"),
            ],
            &[
                "to-part",
                "to-perimeter",
                "to-border",
                "",
                "in-edges",
                "in-faces",
                "",
                "linked-under",
                "like-normal",
                "like-area",
                "like-length",
                "checker",
                "sharp-edges",
            ],
        )
    }

    pub(super) fn view_menu(&self) -> MarkMenu {
        use marking::{E, N, NE, NW, S, W};
        let pane = &self.views[self.active];
        let view = |id: &'static str, label: &'static str, icon| {
            let on = !self.quad && id == format!("view-{}", pane.eye.side.name());
            Mark::new(id, label, icon).checked(on)
        };
        let mut menu = MarkMenu::new("")
            .at(N, view("view-persp", "Perspective", Icon::Cube))
            .at(E, view("view-side", "Side", Icon::Square))
            .at(S, view("view-front", "Front", Icon::Square))
            .at(W, view("view-top", "Top", Icon::Square))
            .at(NE, Mark::new("quad", "Four views", Icon::QuadView).key("Space").checked(self.quad))
            .at(NW, self.mark("frame-all"));
        for (shading, glyph, label, key) in SHADINGS {
            menu = menu.row(
                Mark::new(format!("shade-{key}"), label, glyph)
                    .key(key)
                    .checked(pane.shading == shading),
            );
        }
        menu.line()
            .row(Mark::new("wire", "Wireframe on shaded", Icon::WireOnShaded).checked(pane.wire))
            .row(Mark::new("grid", "Grid", Icon::Checker).checked(self.grid))
    }

    /// Opens a menu where the button went down.
    pub(super) fn open_menu(
        &mut self,
        menu: MarkMenu,
        at: Point<Pixels>,
        tapped: bool,
        cx: &mut Context<Self>,
    ) {
        let Some((mut area, _)) = self.area.get() else { return };
        // Above the bottom row of pills (mode, views), so no row of the
        // menu sits under them (found 2026-12-18 at 1500×900).
        area.size.height = (area.size.height - px(super::panels::LOW)).max(px(0.));
        self.menu = None;
        self.marking.update(cx, |m, cx| {
            m.open(menu, at, area, cx);
            if tapped {
                m.let_go();
            }
        });
        cx.notify();
    }
}

/// G4.23's edge tools as grouped in the Edges marking menu.
const EDGE_CUTS: [&str; 4] = ["subdivide-edges", "offset-loop", "connect-edges", "edge-split"];
const EDGE_JOINS: [&str; 4] = ["bridge-loops", "grid-fill", "spin", "screw"];
const EDGE_MARKS: [&str; 5] = ["mark-sharp", "clear-sharp", "mark-seam", "clear-seam", "crease"];

pub(super) const SHADINGS: [(Shading, Icon, &str, &str); 5] = [
    (Shading::Wire, Icon::Wireframe, "Wireframe", "4"),
    (Shading::Solid, Icon::ShadeSolid, "Solid", "5"),
    (Shading::Textured, Icon::ShadeTextured, "Textured", "6"),
    (Shading::Lit, Icon::Sun, "Lit", "7"),
    (Shading::Xray, Icon::XRay, "X-ray", "8"),
];

fn need_text(need: Need) -> &'static str {
    match need {
        Need::Nothing => "",
        Need::Model => "Add a solid first",
        Need::Some => "Choose something first",
        Need::Points(1) => "Choose vertices first (F9)",
        Need::Points(_) => "Choose two or more vertices first (F9)",
        Need::Edges(_) => "Choose edges first (F10)",
        Need::Rim(_) => "Choose edges on the border of a hole first",
        Need::Faces(1) => "Choose faces first (F11)",
        Need::Faces(_) => "Choose two faces first (F11)",
    }
}

pub(super) fn tip(act: &Act, ready: bool) -> String {
    match (ready, act.key) {
        (false, _) => format!("{}: {}", act.label, lower(need_text(act.need))),
        (true, "") => act.label.to_string(),
        (true, key) => format!("{} ({key})", act.label),
    }
}

fn lower(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_lowercase().chain(c).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bhippi_game::studio::{SOLIDS, Studio};

    #[test]
    fn every_listed_tool_exists_once() {
        for (i, a) in ACTS.iter().enumerate() {
            assert!(ACTS[..i].iter().all(|b| b.id != a.id), "{} twice", a.id);
        }
        for mode in [Mode::Object, Mode::Vertex, Mode::Edge, Mode::Face, Mode::Multi] {
            for id in tools_for(mode).iter().filter(|id| !id.is_empty()) {
                assert!(act(id).is_some(), "{id}");
            }
        }
        assert!(ADD.iter().all(|id| SOLIDS.contains(id)));
        assert!(SOLIDS.iter().all(|id| act(id).is_some()));
    }

    #[test]
    fn steps_are_round() {
        for (size, step) in [(1., 0.1), (0.3, 0.05), (2.4, 0.5), (12., 2.)] {
            assert!((handy(size) - step).abs() < step * 1e-3, "{size}: {}", handy(size));
        }
    }

    /// Every tool that is a command runs on what it says it needs.
    #[test]
    fn every_studio_tool_runs() {
        let root = std::env::temp_dir().join(format!("bhippi-studio-acts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let (mut ran, mut twisted) = (0, 0);
        for a in ACTS {
            let s = Studio::open(&root, a.id).unwrap();
            // Two open boxes: their tops are holes.
            s.add("cube").unwrap();
            s.add("cube").unwrap();
            let model = s.model().unwrap().unwrap();
            let (all, mesh) = (select::all(Kind::Face, model.mesh()), model.mesh());
            let up = |f: &u32| ops::face_normal(mesh, FaceId(*f))[1] > 0.9;
            let tops: Ids = all.iter().copied().filter(up).collect();
            assert_eq!(tops.len(), 2);
            let first = |n: usize| Chosen::one(Kind::Face, all.iter().copied().take(n));
            if a.id == "unsubdivide" {
                // Only a subdivided model can be un-subdivided.
                s.run(false, &["subdivide levels=1".to_string()]).unwrap();
            }
            let model = s.model().unwrap().unwrap();
            let mesh = model.mesh();
            let face = |f: u32| -> Vec<u32> {
                mesh.face_halfedges(FaceId(f)).map(|h| h.edge().0).collect()
            };
            let (mode, chosen) = match a.need {
                // Two opposite edges of one face, to connect across it.
                Need::Edges(2) => {
                    let rim = face(all.first().copied().unwrap());
                    (Mode::Edge, Chosen::one(Kind::Edge, [rim[0], rim[2]]))
                }
                // A cut needs a path that closes: the rim of a face.
                Need::Edges(_) if a.id == "edge-split" => {
                    (Mode::Edge, Chosen::one(Kind::Edge, face(all.first().copied().unwrap())))
                }
                Need::Nothing | Need::Some => continue,
                Need::Model => (Mode::Object, first(6)),
                Need::Faces(2) => (Mode::Face, Chosen::one(Kind::Face, tops)),
                Need::Faces(_) if a.id == "fill-part" => {
                    s.run(false, &[format!("remove_faces faces={}", listed(&tops))]).unwrap();
                    let left = s.model().unwrap().unwrap();
                    let ids = select::all(Kind::Face, left.mesh());
                    (Mode::Object, Chosen::one(Kind::Face, ids))
                }
                Need::Faces(_) => (Mode::Face, first(1)),
                Need::Edges(_) => (Mode::Edge, Chosen::one(Kind::Edge, [0])),
                Need::Rim(_) => {
                    s.run(false, &[format!("remove_faces faces={}", listed(&tops))]).unwrap();
                    let left = s.model().unwrap().unwrap();
                    let mesh = left.mesh();
                    let rims = mesh.edges().filter(|e| mesh.is_border_edge(*e)).map(|e| e.0);
                    (Mode::Edge, Chosen::one(Kind::Edge, rims))
                }
                Need::Points(1) => (Mode::Vertex, Chosen::one(Kind::Vertex, [0])),
                Need::Points(_) => {
                    // Across a face, for connecting.
                    let ring: Vec<u32> = mesh
                        .face_vertices(FaceId(all.first().copied().unwrap()))
                        .map(|v| v.0)
                        .collect();
                    let other = if a.id == "connect" { ring[2] } else { ring[1] };
                    (Mode::Vertex, Chosen::one(Kind::Vertex, [ring[0], other]))
                }
            };
            let model = s.model().unwrap().unwrap();
            let Some(r) = recipe(a.id, &model, &chosen, mode).unwrap() else {
                // Tools used with the mouse in the view (G4.22 cuts too).
                let by_hand = [
                    "loop",
                    "all",
                    "invert",
                    "target-weld",
                    "knife",
                    "multi-cut",
                    "bisect",
                    "vertex-slide",
                    // G4.25 choosing tools.
                    "linked-under",
                    "sharp-edges",
                    "reveal",
                ];
                assert!(by_hand.contains(&a.id), "{} does nothing", a.id);
                continue;
            };
            let lines = (r.make)(r.number.map_or(0., |n| n.2));
            let now = s.model_edit(0, &lines, &chosen, r.after);
            let now = now.unwrap_or_else(|e| panic!("{}: {lines:?}: {}", a.id, e.message));
            if r.after != After::Nothing {
                assert!(!now.in_mode(r.mode).is_empty(), "{} leaves nothing chosen", a.id);
            }
            if let Some(number) = &r.number {
                // Its number, changed after it.
                let (low, high) = number.3;
                let other = (r.make)((number.2 * 1.1).clamp(low, high));
                let steps = s.facts().unwrap().model_steps;
                s.model_edit(1, &other, &chosen, r.after).unwrap();
                assert_eq!(s.facts().unwrap().model_steps, steps, "{}", a.id);
            }
            if let Some(second) = &r.second {
                // Its second number (bridge loops' twist), turned all the way.
                second.value.set(second.range.1);
                let lines = (r.make)(r.number.map_or(0., |n| n.2));
                let t = format!("twist={}", second.range.1);
                assert!(lines.iter().any(|l| l.contains(&t)), "{}: {lines:?}", a.id);
                s.model_edit(1, &lines, &chosen, r.after)
                    .unwrap_or_else(|e| panic!("{}: {lines:?}: {}", a.id, e.message));
                twisted += 1;
            }
            ran += 1;
        }
        assert!(ran > 25, "{ran}");
        assert_eq!(twisted, 1, "bridge loops has a twist on two closed loops");
        let _ = std::fs::remove_dir_all(&root);
    }
}
