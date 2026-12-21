//! Commands (engine plan §10.1, task G3.2): every edit of a mesh is a
//! [`Command`] with typed parameters. Tools, shortcuts and agents all go
//! through the same commands, so one list of them, saved as text, is the
//! whole story of a model (see [`crate::history`]).
//!
//! A command can be tried first ([`Command::dry_run`] says what would change
//! and changes nothing), and a refused command leaves the mesh untouched and
//! says why in the engine's error shape (plan §6.2): a stable code, where,
//! a message, close names when a name was misspelled, and the fix.
//!
//! Text form, one command per line: `split_edge edge=3 position=[0.5, 0, 0]`.

use std::fmt;

use crate::cut::{self, Keep, Stop};
use crate::edit;
use crate::mesh::{EdgeId, FaceId, KernelError, Mesh, VertexId};
use crate::ops::{self, Axis, OpError};
use crate::polys::Polys;
use crate::primitive::Primitive;
use crate::soft;

/// Why a command was refused (the shape of plan §6.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandError {
    /// A stable machine name, such as `unknown_parameter`.
    pub code: &'static str,
    /// Where: the step, the command and the parameter, as far as known.
    pub location: String,
    pub message: String,
    /// Close names the caller may have meant (empty when none is close).
    pub did_you_mean: Vec<String>,
    /// One sentence saying how to fix it.
    pub fix: String,
}

impl CommandError {
    pub(crate) fn new(
        code: &'static str,
        location: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code,
            location: location.into(),
            message: message.into(),
            did_you_mean: Vec::new(),
            fix: String::new(),
        }
    }

    pub(crate) fn fix(mut self, fix: impl Into<String>) -> Self {
        self.fix = fix.into();
        self
    }

    fn suggest(mut self, names: Vec<String>) -> Self {
        self.did_you_mean = names;
        self
    }

    /// The same error, placed at a step of a command list (counted from 1).
    pub fn at_step(mut self, step: usize) -> Self {
        self.location = format!("step {step}: {}", self.location);
        self
    }
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.location, self.message)?;
        if !self.did_you_mean.is_empty() {
            write!(f, " Did you mean {}?", self.did_you_mean.join(", "))?;
        }
        if !self.fix.is_empty() {
            write!(f, " {}", self.fix)?;
        }
        Ok(())
    }
}

impl std::error::Error for CommandError {}

/// Known names close to a misspelled one, closest first.
pub fn did_you_mean<'a>(name: &str, known: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    fn distance(a: &str, b: &str) -> usize {
        let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
        let mut row: Vec<usize> = (0..=b.len()).collect();
        for (i, ca) in a.iter().enumerate() {
            let mut last = row[0];
            row[0] = i + 1;
            for (j, cb) in b.iter().enumerate() {
                let cost = last + usize::from(ca != cb);
                last = row[j + 1];
                row[j + 1] = cost.min(last + 1).min(row[j] + 1);
            }
        }
        row[b.len()]
    }
    let name = name.to_ascii_lowercase();
    let limit = (name.chars().count() / 4).max(2);
    let mut close: Vec<(usize, &str)> =
        known.into_iter().map(|k| (distance(&name, k), k)).filter(|(d, _)| *d <= limit).collect();
    close.sort();
    close.into_iter().take(3).map(|(_, k)| k.to_string()).collect()
}

// ----- what commands exist -----

/// The type of a parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A vertex id.
    Vertex,
    /// An edge id.
    Edge,
    /// A face id.
    Face,
    /// A position: `[x, y, z]`.
    Point,
    /// Vertex ids in order: `[0, 1, 2]`.
    Vertices,
    /// A number: `0.25`.
    Number,
    /// A whole number: `16`.
    Count,
    /// Face ids: `[0, 4]`.
    Faces,
    /// Edge ids: `[3, 7]`.
    Edges,
    /// An axis: `x`, `y` or `z`.
    Axis,
    /// Positions one after another: `[x, y, z, x, y, z]`.
    Points,
    /// Pairs one after another: `[a, b, a, b]`.
    Label,
    Pairs,
    /// One word, such as a name: `garden-chair`.
    Word,
    /// Whole numbers: `[4, 4, 3]`.
    Counts,
    /// How a soft edit fades: `smooth`, `sphere`, `linear`, `sharp` or `constant`.
    Falloff,
    /// A mirror plane for live symmetry: `none`, `x`, `y` or `z`.
    Symmetry,
}

impl Kind {
    /// How the type is written, for messages and docs.
    pub fn written(self) -> &'static str {
        match self {
            Kind::Vertex => "a vertex id (whole number)",
            Kind::Edge => "an edge id (whole number)",
            Kind::Face => "a face id (whole number)",
            Kind::Point => "a position [x, y, z]",
            Kind::Vertices => "a list of vertex ids [a, b, c, …]",
            Kind::Number => "a number",
            Kind::Count => "a whole number",
            Kind::Faces => "a list of face ids [a, b, …]",
            Kind::Edges => "a list of edge ids [a, b, …]",
            Kind::Axis => "an axis: x, y or z",
            Kind::Points => "positions in one flat list [x, y, z, x, y, z, …]",
            Kind::Label => "a bone name using letters, numbers, dash, dot or underscore",
            Kind::Pairs => "pairs in one flat list [a, b, a, b, …]",
            Kind::Word => "one word",
            Kind::Counts => "a list of whole numbers [a, b, …]",
            Kind::Falloff => "a falloff: smooth, sphere, linear, sharp or constant",
            Kind::Symmetry => "a mirror plane: none, x, y or z",
        }
    }
}

/// One parameter of a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Param {
    pub name: &'static str,
    pub kind: Kind,
    pub about: &'static str,
}

/// One command: its name, what it does and what it takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spec {
    pub name: &'static str,
    pub about: &'static str,
    pub params: &'static [Param],
}

const fn p(name: &'static str, kind: Kind, about: &'static str) -> Param {
    Param { name, kind, about }
}

/// Rig operations use the same parser and history as geometry, but require
/// a finished mesh and, for paint operations, an existing binding.
pub const RIG_COMMANDS: &[Spec] = &[
    Spec {
        name: "bone",
        about: "Set or append a bone by zero-based index. Parent is one-based, zero for root. Finish geometry first.",
        params: &[
            p("index", Kind::Count, "index"),
            p("label", Kind::Label, "label"),
            p("parent", Kind::Count, "parent"),
            p("head", Kind::Point, "head"),
            p("tail", Kind::Point, "tail"),
        ],
    },
    Spec {
        name: "mirror_bone",
        about: "Append a bone reflected across X. Parent is one-based, zero for root.",
        params: &[
            p("index", Kind::Count, "index"),
            p("label", Kind::Label, "label"),
            p("parent", Kind::Count, "parent"),
        ],
    },
    Spec {
        name: "bind_weights",
        about: "Compute heat weights for all vertices. Replaces painted weights.",
        params: &[],
    },
    Spec {
        name: "paint_weight",
        about: "Add a signed influence from -1 to 1 and normalize.",
        params: &[
            p("vertex", Kind::Count, "vertex"),
            p("index", Kind::Count, "index"),
            p("delta", Kind::Number, "delta"),
        ],
    },
    Spec {
        name: "smooth_weights",
        about: "Average influences of adjacent vertices.",
        params: &[p("vertex", Kind::Count, "vertex")],
    },
    Spec {
        name: "mirror_weights",
        about: "Copy influences to the opposite X vertex.",
        params: &[p("vertex", Kind::Count, "vertex")],
    },
    Spec {
        name: "weight_paint",
        about: "Apply one signed weight stroke to a selection.",
        params: &[
            p("vertices", Kind::Vertices, "Selected vertices"),
            p("index", Kind::Count, "Bone index"),
            p("delta", Kind::Number, "Signed influence"),
        ],
    },
    Spec {
        name: "weight_smooth",
        about: "Average neighbouring weights from before the stroke.",
        params: &[p("vertices", Kind::Vertices, "Selected vertices")],
    },
    Spec {
        name: "weight_mirror",
        about: "Reflect selected influences across X in one stroke.",
        params: &[p("vertices", Kind::Vertices, "Source vertices")],
    },
];

pub fn all_commands() -> impl Iterator<Item = &'static Spec> {
    COMMANDS
        .iter()
        .chain(RIG_COMMANDS)
        .chain(EDGE_COMMANDS)
        .chain(crate::stack_ops::STACK_COMMANDS)
        .chain(crate::rig_ops::POSE_COMMANDS)
}

/// Every command, in the order the docs list them.
pub const COMMANDS: &[Spec] = &[
    Spec {
        name: "add_vertex",
        about: "Adds a vertex with no edges.",
        params: &[p("position", Kind::Point, "Where it is")],
    },
    Spec {
        name: "move_vertex",
        about: "Moves a vertex.",
        params: &[
            p("vertex", Kind::Vertex, "The vertex to move"),
            p("position", Kind::Point, "Its new position"),
        ],
    },
    Spec {
        name: "remove_vertex",
        about: "Removes a vertex that has no edges.",
        params: &[p("vertex", Kind::Vertex, "The vertex to remove")],
    },
    Spec {
        name: "add_face",
        about: "Adds a face over existing vertices, counter-clockwise seen from outside.",
        params: &[p("vertices", Kind::Vertices, "Its corners in order, at least 3")],
    },
    Spec {
        name: "remove_face",
        about: "Removes a face; edges and vertices left with nothing go with it.",
        params: &[p("face", Kind::Face, "The face to remove")],
    },
    Spec {
        name: "remove_faces",
        about: "Removes several faces in one step.",
        params: &[p("faces", Kind::Faces, "The faces to remove")],
    },
    Spec {
        name: "split_edge",
        about: "Puts a new vertex on an edge; the faces on both sides gain a corner.",
        params: &[
            p("edge", Kind::Edge, "The edge to split"),
            p("position", Kind::Point, "Where the new vertex is"),
        ],
    },
    Spec {
        name: "split_face",
        about: "Cuts a face in two with a new edge between two of its corners.",
        params: &[
            p("face", Kind::Face, "The face to cut"),
            p("from", Kind::Vertex, "One corner of the face"),
            p("to", Kind::Vertex, "Another corner, not next to the first"),
        ],
    },
    Spec {
        name: "join_faces",
        about: "Removes an edge between two faces, making them one.",
        params: &[p("edge", Kind::Edge, "The edge between the two faces")],
    },
    Spec { name: "flip", about: "Turns every face inside out.", params: &[] },
    // Primitives (G3.3): added as a new part; existing ids stay.
    Spec {
        name: "plane",
        about: "Adds a square of one face, facing up.",
        params: &[
            p("position", Kind::Point, "Where its centre is"),
            p("size", Kind::Number, "Length of a side"),
        ],
    },
    Spec {
        name: "grid",
        about: "Adds a square cut into columns and rows, facing up.",
        params: &[
            p("position", Kind::Point, "Where its centre is"),
            p("size", Kind::Number, "Length of a side"),
            p("columns", Kind::Count, "Faces along x"),
            p("rows", Kind::Count, "Faces along y"),
        ],
    },
    Spec {
        name: "cube",
        about: "Adds a cube.",
        params: &[
            p("position", Kind::Point, "Where its centre is"),
            p("size", Kind::Number, "Length of a side"),
        ],
    },
    Spec {
        name: "sphere",
        about: "Adds a ball of rings, with triangles at the poles.",
        params: &[
            p("position", Kind::Point, "Where its centre is"),
            p("radius", Kind::Number, "Its radius"),
            p("segments", Kind::Count, "Faces round it, at least 3"),
            p("rings", Kind::Count, "Faces from pole to pole, at least 2"),
        ],
    },
    Spec {
        name: "cylinder",
        about: "Adds a standing cylinder with closed ends.",
        params: &[
            p("position", Kind::Point, "Where its centre is"),
            p("radius", Kind::Number, "Its radius"),
            p("depth", Kind::Number, "Its height"),
            p("segments", Kind::Count, "Faces round it, at least 3"),
        ],
    },
    Spec {
        name: "cone",
        about: "Adds a standing cone with a closed base.",
        params: &[
            p("position", Kind::Point, "Where its centre is"),
            p("radius", Kind::Number, "Radius of the base"),
            p("depth", Kind::Number, "Its height"),
            p("segments", Kind::Count, "Faces round it, at least 3"),
        ],
    },
    Spec {
        name: "torus",
        about: "Adds a ring lying flat.",
        params: &[
            p("position", Kind::Point, "Where its centre is"),
            p("radius", Kind::Number, "From the centre to the middle of the tube"),
            p("tube", Kind::Number, "Radius of the tube"),
            p("segments", Kind::Count, "Faces round the ring, at least 3"),
            p("tube_segments", Kind::Count, "Faces round the tube, at least 3"),
        ],
    },
    // Modelling (G3.3). These rebuild the mesh: ids are numbered afresh.
    Spec {
        name: "extrude",
        about: "Extrudes faces as one region along their normals, with walls.",
        params: &[
            p("faces", Kind::Faces, "The faces to extrude"),
            p("distance", Kind::Number, "How far"),
        ],
    },
    Spec {
        name: "inset",
        about: "Insets each face: a smaller copy joined by a ring of quads.",
        params: &[
            p("faces", Kind::Faces, "The faces to inset"),
            p("fraction", Kind::Number, "How far towards the centre, 0 to 1"),
        ],
    },
    Spec {
        name: "bevel",
        about: "Bevels edges with one segment.",
        params: &[
            p("edges", Kind::Edges, "The edges to bevel"),
            p("width", Kind::Number, "How far the new corners slide"),
        ],
    },
    Spec {
        name: "loop_cut",
        about: "Cuts the ring of quads across an edge in two.",
        params: &[
            p("edge", Kind::Edge, "An edge the ring crosses"),
            p("fraction", Kind::Number, "Where along the ring's edges, 0 to 1"),
        ],
    },
    Spec {
        name: "knife",
        about: "Cuts every face a plane crosses.",
        params: &[
            p("point", Kind::Point, "A point on the plane"),
            p("normal", Kind::Point, "The plane's normal"),
        ],
    },
    Spec {
        name: "fill",
        about: "Closes the hole whose border runs through an edge with one face.",
        params: &[p("edge", Kind::Edge, "An edge of the hole's border")],
    },
    Spec {
        name: "bridge",
        about: "Joins two holes with the same number of edges by a band of faces.",
        params: &[
            p("from", Kind::Edge, "An edge of the first hole's border"),
            p("to", Kind::Edge, "An edge of the second hole's border"),
        ],
    },
    Spec {
        name: "merge",
        about: "Merges vertices into one at their centre.",
        params: &[p("vertices", Kind::Vertices, "The vertices to merge")],
    },
    Spec {
        name: "merge_by_distance",
        about: "Merges all vertices closer together than a distance.",
        params: &[p("distance", Kind::Number, "How close, 0 or more")],
    },
    Spec {
        name: "dissolve_edges",
        about: "Removes edges, joining the faces on each side.",
        params: &[p("edges", Kind::Edges, "The edges to remove")],
    },
    Spec {
        name: "dissolve_vertices",
        about: "Removes vertices, making the faces round each one face.",
        params: &[p("vertices", Kind::Vertices, "The vertices to remove")],
    },
    Spec {
        name: "mirror",
        about: "Adds the mirror image across the plane square to an axis, joined where they meet.",
        params: &[
            p("axis", Kind::Axis, "The axis square to the mirror plane"),
            p("merge", Kind::Number, "Points this close to the plane are joined"),
        ],
    },
    // Whole props (G3.14): what an agent blocks a prop out with.
    Spec {
        name: "box",
        about: "Adds a box with its own length along each axis.",
        params: &[
            p("position", Kind::Point, "Where its centre is"),
            p("size", Kind::Point, "Its lengths along x, y and z"),
        ],
    },
    Spec {
        name: "pipe",
        about: "Adds a round bar along a path, with closed ends.",
        params: &[
            p("path", Kind::Points, "The middle of the bar, at least two positions"),
            p("radius", Kind::Number, "Its radius"),
            p("segments", Kind::Count, "Faces round it, at least 3"),
        ],
    },
    Spec {
        name: "lathe",
        about: "Adds an outline turned round the z axis (vases, bowls, knobs). Start and end it at radius 0 to close it.",
        params: &[
            p("position", Kind::Point, "Where the outline's 0, 0 is"),
            p("outline", Kind::Pairs, "Radius and height of each point"),
            p("segments", Kind::Count, "Faces round it, at least 3"),
        ],
    },
    Spec {
        name: "move_faces",
        about: "Moves faces and what is joined to them. Ids stay.",
        params: &[
            p("faces", Kind::Faces, "The faces to move"),
            p("by", Kind::Point, "How far along x, y and z"),
        ],
    },
    Spec {
        name: "turn_faces",
        about: "Turns faces round their middle. Ids stay.",
        params: &[
            p("faces", Kind::Faces, "The faces to turn"),
            p("axis", Kind::Axis, "The axis to turn round"),
            p("degrees", Kind::Number, "How far, counter-clockwise seen from the axis' tip"),
        ],
    },
    Spec {
        name: "scale_faces",
        about: "Scales faces from their middle. Ids stay.",
        params: &[
            p("faces", Kind::Faces, "The faces to scale"),
            p("factor", Kind::Point, "Times this along x, y and z"),
        ],
    },
    // Many vertices, edges or faces at once: what the Model editor writes.
    Spec {
        name: "move_points",
        about: "Moves vertices together. Ids stay.",
        params: &[
            p("vertices", Kind::Vertices, "The vertices to move"),
            p("by", Kind::Point, "How far along x, y and z"),
        ],
    },
    Spec {
        name: "turn_points",
        about: "Turns vertices round a line. Ids stay.",
        params: &[
            p("vertices", Kind::Vertices, "The vertices to turn"),
            p("center", Kind::Point, "A point on the line"),
            p("axis", Kind::Point, "The way the line runs"),
            p("degrees", Kind::Number, "How far, counter-clockwise seen from the axis' tip"),
        ],
    },
    Spec {
        name: "scale_points",
        about: "Scales vertices from a point. Ids stay.",
        params: &[
            p("vertices", Kind::Vertices, "The vertices to scale"),
            p("center", Kind::Point, "The point that stays"),
            p("factor", Kind::Point, "Times this along x, y and z"),
        ],
    },
    Spec {
        name: "average_points",
        about: "Evens vertices out: each moves towards the middle of its neighbours. Ids stay.",
        params: &[
            p("vertices", Kind::Vertices, "The vertices to even out"),
            p("strength", Kind::Number, "How far, above 0 to 1"),
        ],
    },
    // ----- G4.24: moving many points well (soft selection, symmetry, point tools) -----
    Spec {
        name: "soft_move_points",
        about: "Moves vertices; points within the radius follow, fading by the falloff; with symmetry the mirror side moves mirrored. Ids stay.",
        params: &[
            p("vertices", Kind::Vertices, "The vertices to move"),
            p("by", Kind::Point, "How far along x, y and z"),
            p("radius", Kind::Number, "How far the move reaches past them, 0 for none"),
            p("falloff", Kind::Falloff, "How it fades"),
            p("symmetry", Kind::Symmetry, "The mirror plane, or none"),
        ],
    },
    Spec {
        name: "soft_turn_points",
        about: "Turns vertices round a line, with soft selection and symmetry. Ids stay.",
        params: &[
            p("vertices", Kind::Vertices, "The vertices to turn"),
            p("center", Kind::Point, "A point on the line"),
            p("axis", Kind::Point, "The way the line runs"),
            p("degrees", Kind::Number, "How far, counter-clockwise seen from the axis' tip"),
            p("radius", Kind::Number, "How far the turn reaches past them, 0 for none"),
            p("falloff", Kind::Falloff, "How it fades"),
            p("symmetry", Kind::Symmetry, "The mirror plane, or none"),
        ],
    },
    Spec {
        name: "soft_scale_points",
        about: "Scales vertices from a point, with soft selection and symmetry. Ids stay.",
        params: &[
            p("vertices", Kind::Vertices, "The vertices to scale"),
            p("center", Kind::Point, "The point that stays"),
            p("factor", Kind::Point, "Times this along x, y and z"),
            p("radius", Kind::Number, "How far the scale reaches past them, 0 for none"),
            p("falloff", Kind::Falloff, "How it fades"),
            p("symmetry", Kind::Symmetry, "The mirror plane, or none"),
        ],
    },
    Spec {
        name: "sphere_points",
        about: "Rounds vertices onto a ball round their middle (To Sphere). Ids stay.",
        params: &[
            p("vertices", Kind::Vertices, "The vertices to round"),
            p("strength", Kind::Number, "How far, 0 to 1"),
        ],
    },
    Spec {
        name: "push_points",
        about: "Moves each vertex along its own normal: out (fatten) or in (shrink). Ids stay.",
        params: &[
            p("vertices", Kind::Vertices, "The vertices to push"),
            p("distance", Kind::Number, "How far; negative shrinks"),
        ],
    },
    Spec {
        name: "pull_points",
        about: "Moves each vertex straight away from the choice's middle, or towards it (push/pull). Ids stay.",
        params: &[
            p("vertices", Kind::Vertices, "The vertices to move"),
            p("distance", Kind::Number, "How far; negative pulls in"),
        ],
    },
    Spec {
        name: "smooth_points",
        about: "Evens vertices out several times over. Ids stay.",
        params: &[
            p("vertices", Kind::Vertices, "The vertices to smooth"),
            p("strength", Kind::Number, "How far each time, 0 to 1"),
            p("repeat", Kind::Count, "How often, 1 to 100"),
        ],
    },
    Spec {
        name: "randomize_points",
        about: "Shakes vertices by up to an amount along each axis; the same seed shakes the same way. Ids stay.",
        params: &[
            p("vertices", Kind::Vertices, "The vertices to shake"),
            p("amount", Kind::Number, "At most this far, 0 or more"),
            p("seed", Kind::Count, "Any whole number"),
        ],
    },
    // ----- end G4.24 -----
    Spec {
        name: "merge_near",
        about: "Merges those of the vertices that are close together.",
        params: &[
            p("vertices", Kind::Vertices, "The vertices to merge"),
            p("distance", Kind::Number, "How close, 0 or more"),
        ],
    },
    Spec {
        name: "collapse_edges",
        about: "Shrinks edges to points; edges that touch become one point.",
        params: &[p("edges", Kind::Edges, "The edges to shrink")],
    },
    Spec {
        name: "delete_vertices",
        about: "Removes vertices and closes the surface over them.",
        params: &[p("vertices", Kind::Vertices, "The vertices to remove")],
    },
    Spec {
        name: "delete_edges",
        about: "Removes edges, joining the faces beside them, and vertices left in the middle of a line.",
        params: &[p("edges", Kind::Edges, "The edges to remove")],
    },
    Spec {
        name: "detach_faces",
        about: "Loosens faces from the faces round them.",
        params: &[p("faces", Kind::Faces, "The faces to loosen")],
    },
    Spec {
        name: "duplicate_faces",
        about: "Adds a copy of faces.",
        params: &[
            p("faces", Kind::Faces, "The faces to copy"),
            p("by", Kind::Point, "Where the copy is, from the original"),
        ],
    },
    Spec {
        name: "flip_faces",
        about: "Turns whole parts inside out.",
        params: &[p("faces", Kind::Faces, "Every face of the parts")],
    },
    Spec {
        name: "extrude_each",
        about: "Extrudes each face on its own along its normal.",
        params: &[
            p("faces", Kind::Faces, "The faces to extrude"),
            p("distance", Kind::Number, "How far"),
        ],
    },
    Spec {
        name: "poke_faces",
        about: "Gives each face a middle point joined to its corners.",
        params: &[p("faces", Kind::Faces, "The faces to poke")],
    },
    Spec {
        name: "triangulate_faces",
        about: "Cuts faces into triangles.",
        params: &[p("faces", Kind::Faces, "The faces to cut")],
    },
    Spec {
        name: "divide_faces",
        about: "Cuts each face into four-sided faces; nothing moves.",
        params: &[
            p("faces", Kind::Faces, "The faces to divide"),
            p("levels", Kind::Count, "How often, 1 to 4"),
        ],
    },
    Spec {
        name: "connect",
        about: "Cuts faces between chosen corners.",
        params: &[p(
            "vertices",
            Kind::Vertices,
            "Corners that share faces, not next to each other",
        )],
    },
    Spec {
        name: "chamfer_vertices",
        about: "Cuts vertices off, leaving a face.",
        params: &[
            p("vertices", Kind::Vertices, "The vertices to cut off"),
            p("fraction", Kind::Number, "How far along their edges, 0 to 0.5"),
        ],
    },
    Spec {
        name: "extrude_edges",
        about: "Pulls new faces out of border edges.",
        params: &[
            p("edges", Kind::Edges, "The border edges"),
            p("by", Kind::Point, "How far along x, y and z"),
        ],
    },
    Spec {
        name: "fill_holes",
        about: "Closes every hole the edges are on.",
        params: &[p("edges", Kind::Edges, "Edges on the borders of the holes")],
    },
    Spec {
        name: "bridge_edges",
        about: "Joins two rows of border edges with a band of faces.",
        params: &[p("edges", Kind::Edges, "The edges of both rows, as many in each")],
    },
    Spec {
        name: "relief",
        about: "Sample a 3D ridged stone map radially and directional waves along Z. Use on dense geometry.",
        params: &[
            p("stone", Kind::Number, "Radial relief"),
            p("wave", Kind::Number, "Wave height"),
        ],
    },
    Spec {
        name: "subdivide",
        about: "Smooths the whole mesh: every face becomes quads, corners round off.",
        params: &[p("levels", Kind::Count, "How often, 1 to 4; each is four times the faces")],
    },
    Spec {
        name: "union",
        about: "Makes closed parts that poke into each other one solid.",
        params: &[],
    },
    Spec {
        name: "cut_box",
        about: "Cuts a box-shaped hole or notch out of a closed mesh.",
        params: &[
            p("position", Kind::Point, "Where the box's centre is"),
            p("size", Kind::Point, "Its lengths along x, y and z"),
        ],
    },
    Spec {
        name: "cut_cylinder",
        about: "Cuts a round hole out of a closed mesh.",
        params: &[
            p("position", Kind::Point, "Where the hole's centre is"),
            p("axis", Kind::Axis, "The way it goes"),
            p("radius", Kind::Number, "Its radius"),
            p("depth", Kind::Number, "Its length"),
            p("segments", Kind::Count, "Faces round it, at least 3"),
        ],
    },
    // ----- G4.22 cutting tools -----
    Spec {
        name: "loop_cuts",
        about: "Cuts evenly spaced loops across the ring of quads through an edge, slid together.",
        params: &[
            p("edge", Kind::Edge, "An edge the ring crosses"),
            p("count", Kind::Count, "How many loops, 1 to 64"),
            p("slide", Kind::Number, "Moves them all towards one side, above -1 and below 1"),
        ],
    },
    Spec {
        name: "multi_cut",
        about: "Cuts a path from place to place; each next place shares a face with the one before.",
        params: &[p(
            "stops",
            Kind::Pairs,
            "Each place as an edge id and how far along it, 0 to 1 (0 and 1 are its vertices)",
        )],
    },
    Spec {
        name: "knife_path",
        about: "Knife: cuts along lines between points on the model, seen along a view direction.",
        params: &[
            p("points", Kind::Points, "Two or more points on the model, in order"),
            p("view", Kind::Point, "The direction the view looks along"),
            p("through", Kind::Count, "1 cuts through the whole model, 0 only the surface seen"),
        ],
    },
    Spec {
        name: "bisect",
        about: "Cuts the model along a plane, keeps both sides or one, and can fill the cut.",
        params: &[
            p("point", Kind::Point, "A point on the plane"),
            p("normal", Kind::Point, "The plane's normal"),
            p("keep", Kind::Count, "0 both sides, 1 the side the normal points to, 2 the other"),
            p("fill", Kind::Count, "1 closes the cut of the side kept, 0 leaves it open"),
        ],
    },
    Spec {
        name: "edge_slide",
        about: "Slides edges across their faces along the edges beside them. Ids stay.",
        params: &[
            p("edges", Kind::Edges, "The edges to slide"),
            p("amount", Kind::Number, "-1 to 1: how far towards one side or the other"),
            p("even", Kind::Count, "1 moves every point the same distance, 0 the same share"),
        ],
    },
    Spec {
        name: "vertex_slide",
        about: "Slides a vertex along one of its edges. Ids stay.",
        params: &[
            p("vertex", Kind::Vertex, "The vertex to slide"),
            p("toward", Kind::Vertex, "The neighbour it slides towards"),
            p("amount", Kind::Number, "How far along the edge, 0 to 1"),
        ],
    },
];

/// The command with this name.
pub fn spec(name: &str) -> Option<&'static Spec> {
    all_commands().find(|s| s.name == name)
}

// ----- text -----

/// A value as written: one word (a number) or a list in square brackets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Word(String),
    List(Vec<String>),
}

/// A command as written, before its parameters are checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub name: String,
    pub args: Vec<(String, Value)>,
}

impl Call {
    /// Reads one line: `name key=value key=[a, b, c]`.
    pub fn parse(line: &str) -> Result<Self, CommandError> {
        let bad = |why: &str| {
            CommandError::new("bad_command_text", format!("`{}`", line.trim()), why)
                .fix("Write a command as `name key=value key=[a, b, c]`.")
        };
        let mut rest = line.trim();
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let name = &rest[..end];
        if name.is_empty() || name.contains(['=', '[', ']']) {
            return Err(bad("A command starts with its name."));
        }
        rest = rest[end..].trim_start();
        let mut args = Vec::new();
        while !rest.is_empty() {
            let Some(eq) = rest.find('=') else {
                return Err(bad("Every parameter is written `key=value`."));
            };
            let key = rest[..eq].trim();
            if key.is_empty() || key.contains(|c: char| c.is_whitespace() || c == '[' || c == ']') {
                return Err(bad("Every parameter is written `key=value`."));
            }
            rest = rest[eq + 1..].trim_start();
            let value = if let Some(inner) = rest.strip_prefix('[') {
                let Some(close) = inner.find(']') else {
                    return Err(bad("A list is closed with `]`."));
                };
                let items = &inner[..close];
                if items.contains('[') {
                    return Err(bad("Lists do not nest."));
                }
                rest = inner[close + 1..].trim_start();
                Value::List(
                    items
                        .split(|c: char| c == ',' || c.is_whitespace())
                        .filter(|w| !w.is_empty())
                        .map(str::to_string)
                        .collect(),
                )
            } else {
                let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                let word = &rest[..end];
                if word.is_empty() || word.contains([']', '=']) {
                    return Err(bad("A parameter needs a value."));
                }
                rest = rest[end..].trim_start();
                Value::Word(word.to_string())
            };
            args.push((key.to_string(), value));
        }
        Ok(Self { name: name.to_string(), args })
    }
}

// ----- typed commands -----

/// One edit of a mesh.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    AddVertex {
        position: [f32; 3],
    },
    MoveVertex {
        vertex: VertexId,
        position: [f32; 3],
    },
    RemoveVertex {
        vertex: VertexId,
    },
    AddFace {
        vertices: Vec<VertexId>,
    },
    RemoveFace {
        face: FaceId,
    },
    SplitEdge {
        edge: EdgeId,
        position: [f32; 3],
    },
    SplitFace {
        face: FaceId,
        from: VertexId,
        to: VertexId,
    },
    JoinFaces {
        edge: EdgeId,
    },
    Flip,
    Plane {
        position: [f32; 3],
        size: f32,
    },
    Grid {
        position: [f32; 3],
        size: f32,
        columns: u32,
        rows: u32,
    },
    Cube {
        position: [f32; 3],
        size: f32,
    },
    Sphere {
        position: [f32; 3],
        radius: f32,
        segments: u32,
        rings: u32,
    },
    Cylinder {
        position: [f32; 3],
        radius: f32,
        depth: f32,
        segments: u32,
    },
    Cone {
        position: [f32; 3],
        radius: f32,
        depth: f32,
        segments: u32,
    },
    Torus {
        position: [f32; 3],
        radius: f32,
        tube: f32,
        segments: u32,
        tube_segments: u32,
    },
    Extrude {
        faces: Vec<FaceId>,
        distance: f32,
    },
    Inset {
        faces: Vec<FaceId>,
        fraction: f32,
    },
    Bevel {
        edges: Vec<EdgeId>,
        width: f32,
    },
    LoopCut {
        edge: EdgeId,
        fraction: f32,
    },
    Knife {
        point: [f32; 3],
        normal: [f32; 3],
    },
    Fill {
        edge: EdgeId,
    },
    Bridge {
        from: EdgeId,
        to: EdgeId,
    },
    Merge {
        vertices: Vec<VertexId>,
    },
    MergeByDistance {
        distance: f32,
    },
    DissolveEdges {
        edges: Vec<EdgeId>,
    },
    DissolveVertices {
        vertices: Vec<VertexId>,
    },
    Mirror {
        axis: Axis,
        merge: f32,
    },
    Box {
        position: [f32; 3],
        size: [f32; 3],
    },
    Pipe {
        path: Vec<[f32; 3]>,
        radius: f32,
        segments: u32,
    },
    Lathe {
        position: [f32; 3],
        outline: Vec<[f32; 2]>,
        segments: u32,
    },
    RemoveFaces {
        faces: Vec<FaceId>,
    },
    MoveFaces {
        faces: Vec<FaceId>,
        by: [f32; 3],
    },
    TurnFaces {
        faces: Vec<FaceId>,
        axis: Axis,
        degrees: f32,
    },
    ScaleFaces {
        faces: Vec<FaceId>,
        factor: [f32; 3],
    },
    Bone {
        index: u32,
        label: String,
        parent: u32,
        head: [f32; 3],
        tail: [f32; 3],
    },
    MirrorBone {
        index: u32,
        label: String,
        parent: u32,
    },
    BindWeights {},
    PaintWeight {
        vertex: u32,
        index: u32,
        delta: f32,
    },
    SmoothWeights {
        vertex: u32,
    },
    MirrorWeights {
        vertex: u32,
    },
    WeightPaint {
        vertices: Vec<VertexId>,
        index: u32,
        delta: f32,
    },
    WeightSmooth {
        vertices: Vec<VertexId>,
    },
    WeightMirror {
        vertices: Vec<VertexId>,
    },
    Relief {
        stone: f32,
        wave: f32,
    },
    MovePoints {
        vertices: Vec<VertexId>,
        by: [f32; 3],
    },
    TurnPoints {
        vertices: Vec<VertexId>,
        center: [f32; 3],
        axis: [f32; 3],
        degrees: f32,
    },
    ScalePoints {
        vertices: Vec<VertexId>,
        center: [f32; 3],
        factor: [f32; 3],
    },
    AveragePoints {
        vertices: Vec<VertexId>,
        strength: f32,
    },
    // G4.24
    SoftMovePoints {
        vertices: Vec<VertexId>,
        by: [f32; 3],
        soft: SoftArgs,
    },
    SoftTurnPoints {
        vertices: Vec<VertexId>,
        center: [f32; 3],
        axis: [f32; 3],
        degrees: f32,
        soft: SoftArgs,
    },
    SoftScalePoints {
        vertices: Vec<VertexId>,
        center: [f32; 3],
        factor: [f32; 3],
        soft: SoftArgs,
    },
    SpherePoints {
        vertices: Vec<VertexId>,
        strength: f32,
    },
    PushPoints {
        vertices: Vec<VertexId>,
        distance: f32,
    },
    PullPoints {
        vertices: Vec<VertexId>,
        distance: f32,
    },
    SmoothPoints {
        vertices: Vec<VertexId>,
        strength: f32,
        repeat: u32,
    },
    RandomizePoints {
        vertices: Vec<VertexId>,
        amount: f32,
        seed: u32,
    },
    MergeNear {
        vertices: Vec<VertexId>,
        distance: f32,
    },
    CollapseEdges {
        edges: Vec<EdgeId>,
    },
    DeleteVertices {
        vertices: Vec<VertexId>,
    },
    DeleteEdges {
        edges: Vec<EdgeId>,
    },
    DetachFaces {
        faces: Vec<FaceId>,
    },
    DuplicateFaces {
        faces: Vec<FaceId>,
        by: [f32; 3],
    },
    FlipFaces {
        faces: Vec<FaceId>,
    },
    ExtrudeEach {
        faces: Vec<FaceId>,
        distance: f32,
    },
    PokeFaces {
        faces: Vec<FaceId>,
    },
    TriangulateFaces {
        faces: Vec<FaceId>,
    },
    DivideFaces {
        faces: Vec<FaceId>,
        levels: u32,
    },
    Connect {
        vertices: Vec<VertexId>,
    },
    ChamferVertices {
        vertices: Vec<VertexId>,
        fraction: f32,
    },
    ExtrudeEdges {
        edges: Vec<EdgeId>,
        by: [f32; 3],
    },
    FillHoles {
        edges: Vec<EdgeId>,
    },
    BridgeEdges {
        edges: Vec<EdgeId>,
    },
    Subdivide {
        levels: u32,
    },
    Union,
    CutBox {
        position: [f32; 3],
        size: [f32; 3],
    },
    CutCylinder {
        position: [f32; 3],
        axis: Axis,
        radius: f32,
        depth: f32,
        segments: u32,
    },
    /// The modifier stack and whole parts (G4.26): `crate::stack_ops`.
    Stack(crate::stack_ops::StackOp),
    /// Pose, IK, constraints, shape keys and the humanoid rig (G5.2): `crate::rig_ops`.
    Rig(crate::rig_ops::RigOp),
    /// The edge and vertex tools of G4.23 (see [`EDGE_COMMANDS`]).
    Edge(EdgeTool),
    // ----- G4.22 cutting tools -----
    LoopCuts {
        edge: EdgeId,
        count: u32,
        slide: f32,
    },
    MultiCut {
        stops: Vec<[f32; 2]>,
    },
    KnifePath {
        points: Vec<[f32; 3]>,
        view: [f32; 3],
        through: u32,
    },
    Bisect {
        point: [f32; 3],
        normal: [f32; 3],
        keep: u32,
        fill: u32,
    },
    EdgeSlide {
        edges: Vec<EdgeId>,
        amount: f32,
        even: u32,
    },
    VertexSlide {
        vertex: VertexId,
        toward: VertexId,
        amount: f32,
    },
}

/// The soft part of a soft point command (G4.24): radius, falloff and
/// mirror plane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SoftArgs {
    pub radius: f32,
    pub falloff: soft::Falloff,
    pub symmetry: Option<Axis>,
}

impl SoftArgs {
    pub fn soft(&self) -> soft::Soft {
        soft::Soft { radius: f64::from(self.radius), falloff: self.falloff, mirror: self.symmetry }
    }
}

impl fmt::Display for SoftArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            " radius={} falloff={} symmetry={}",
            self.radius,
            self.falloff.name(),
            soft::symmetry_name(self.symmetry)
        )
    }
}

/// The arguments of one call, checked against the command's parameters.
pub(crate) struct Args<'a> {
    pub(crate) spec: &'static Spec,
    pub(crate) call: &'a Call,
}

impl Args<'_> {
    fn at(&self, param: &str) -> String {
        format!("{}.{param}", self.spec.name)
    }

    fn value(&self, param: &str) -> &Value {
        // `check` has made sure every parameter is there exactly once.
        &self.call.args.iter().find(|(k, _)| k == param).expect("checked parameter").1
    }

    pub(crate) fn wrong_type(&self, param: &str, kind: Kind, got: &str) -> CommandError {
        CommandError::new(
            "wrong_type",
            self.at(param),
            format!("`{param}` must be {}; got `{got}`.", kind.written()),
        )
        .fix(format!("Give {}.", kind.written()))
    }

    fn id_word(&self, param: &str, kind: Kind, word: &str) -> Result<u32, CommandError> {
        if let Ok(id) = word.parse::<u32>() {
            if id == u32::MAX {
                return Err(self.out_of_range(param, word));
            }
            return Ok(id);
        }
        match word.parse::<f64>() {
            Ok(n) if n.is_finite() && n >= 0.0 && n.fract() == 0.0 => {
                Err(self.out_of_range(param, word))
            }
            _ => Err(self.wrong_type(param, kind, word)),
        }
    }

    pub(crate) fn out_of_range(&self, param: &str, got: &str) -> CommandError {
        CommandError::new(
            "out_of_range",
            self.at(param),
            format!("`{param}` is out of range: `{got}`."),
        )
        .fix("Use an id the mesh has, or a finite number.")
    }

    fn id(&self, param: &str, kind: Kind) -> Result<u32, CommandError> {
        match self.value(param) {
            Value::Word(w) => self.id_word(param, kind, w),
            Value::List(items) => {
                Err(self.wrong_type(param, kind, &format!("[{}]", items.join(", "))))
            }
        }
    }

    pub(crate) fn point(&self, param: &str) -> Result<[f32; 3], CommandError> {
        let items = match self.value(param) {
            Value::List(items) if items.len() == 3 => items,
            Value::List(items) => {
                return Err(self.wrong_type(
                    param,
                    Kind::Point,
                    &format!("[{}]", items.join(", ")),
                ));
            }
            Value::Word(w) => return Err(self.wrong_type(param, Kind::Point, w)),
        };
        let mut out = [0f32; 3];
        for (o, w) in out.iter_mut().zip(items) {
            // Parsed as f32 directly, so text and value round-trip exactly.
            *o = w.parse::<f32>().map_err(|_| self.wrong_type(param, Kind::Point, w))?;
            if !o.is_finite() {
                return Err(self.out_of_range(param, w));
            }
        }
        Ok(out)
    }

    /// A flat list of numbers in groups of `N`.
    pub(crate) fn groups<const N: usize>(
        &self,
        param: &str,
        kind: Kind,
    ) -> Result<Vec<[f32; N]>, CommandError> {
        let items = match self.value(param) {
            Value::List(items) if items.len().is_multiple_of(N) => items,
            Value::List(items) => {
                return Err(self.wrong_type(param, kind, &format!("{} numbers", items.len())));
            }
            Value::Word(w) => return Err(self.wrong_type(param, kind, w)),
        };
        let mut out = Vec::with_capacity(items.len() / N);
        for group in items.as_chunks::<N>().0 {
            let mut q = [0f32; N];
            for (o, w) in q.iter_mut().zip(group) {
                *o = w.parse::<f32>().map_err(|_| self.wrong_type(param, kind, w))?;
                if !o.is_finite() {
                    return Err(self.out_of_range(param, w));
                }
            }
            out.push(q);
        }
        Ok(out)
    }

    pub(crate) fn number(&self, param: &str) -> Result<f32, CommandError> {
        match self.value(param) {
            Value::Word(w) => {
                let n = w.parse::<f32>().map_err(|_| self.wrong_type(param, Kind::Number, w))?;
                if n.is_finite() { Ok(n) } else { Err(self.out_of_range(param, w)) }
            }
            Value::List(items) => {
                Err(self.wrong_type(param, Kind::Number, &format!("[{}]", items.join(", "))))
            }
        }
    }

    pub(crate) fn count(&self, param: &str) -> Result<u32, CommandError> {
        self.id(param, Kind::Count)
    }

    fn ids(&self, param: &str, kind: Kind) -> Result<Vec<u32>, CommandError> {
        match self.value(param) {
            Value::List(items) => items.iter().map(|w| self.id_word(param, kind, w)).collect(),
            Value::Word(w) => Err(self.wrong_type(param, kind, w)),
        }
    }

    pub(crate) fn label(&self) -> Result<String, CommandError> {
        match self.value("label") {
            Value::Word(s)
                if !s.is_empty()
                    && s.len() <= 128
                    && s.chars().all(|c| c.is_alphanumeric() || "._-".contains(c)) =>
            {
                Ok(s.clone())
            }
            _ => Err(self.wrong_type("label", Kind::Label, "invalid name")),
        }
    }
    fn axis(&self, param: &str) -> Result<Axis, CommandError> {
        match self.value(param) {
            Value::Word(w) => Axis::parse(w).ok_or_else(|| self.wrong_type(param, Kind::Axis, w)),
            Value::List(items) => {
                Err(self.wrong_type(param, Kind::Axis, &format!("[{}]", items.join(", "))))
            }
        }
    }

    pub(crate) fn word(&self, param: &str, kind: Kind) -> Result<&str, CommandError> {
        match self.value(param) {
            Value::Word(w) => Ok(w),
            Value::List(items) => {
                Err(self.wrong_type(param, kind, &format!("[{}]", items.join(", "))))
            }
        }
    }

    fn soft(&self) -> Result<SoftArgs, CommandError> {
        let radius = self.number("radius")?;
        if radius < 0.0 {
            return Err(self.out_of_range("radius", &radius.to_string()));
        }
        let w = self.word("falloff", Kind::Falloff)?;
        let falloff =
            soft::Falloff::parse(w).ok_or_else(|| self.wrong_type("falloff", Kind::Falloff, w))?;
        let w = self.word("symmetry", Kind::Symmetry)?;
        let symmetry = soft::parse_symmetry(w)
            .ok_or_else(|| self.wrong_type("symmetry", Kind::Symmetry, w))?;
        Ok(SoftArgs { radius, falloff, symmetry })
    }

    pub(crate) fn vertices(&self, param: &str) -> Result<Vec<VertexId>, CommandError> {
        match self.value(param) {
            Value::List(items) => {
                items.iter().map(|w| self.id_word(param, Kind::Vertices, w).map(VertexId)).collect()
            }
            Value::Word(w) => Err(self.wrong_type(param, Kind::Vertices, w)),
        }
    }
}

pub(crate) fn write_point(f: &mut fmt::Formatter<'_>, p: &[f32; 3]) -> fmt::Result {
    write!(f, "[{}, {}, {}]", p[0], p[1], p[2])
}

pub(crate) fn write_groups<const N: usize>(
    f: &mut fmt::Formatter<'_>,
    list: &[[f32; N]],
) -> fmt::Result {
    write_ids(f, list.as_flattened())
}

pub(crate) fn write_ids<T: fmt::Display>(f: &mut fmt::Formatter<'_>, ids: &[T]) -> fmt::Result {
    f.write_str("[")?;
    for (i, v) in ids.iter().enumerate() {
        if i > 0 {
            f.write_str(", ")?;
        }
        write!(f, "{v}")?;
    }
    f.write_str("]")
}

// ----- G4.22 cutting tools: helpers -----

/// A switch given as a whole number: 0 or 1.
fn flag(name: &str, n: u32) -> Result<bool, OpError> {
    match n {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(OpError::new("bad_value", format!("{name} is 0 or 1"))),
    }
}

/// `multi_cut`'s places: an edge id and how far along it.
fn multi_stops(mesh: &Mesh, stops: &[[f32; 2]]) -> Result<Vec<Stop>, OpError> {
    stops
        .iter()
        .map(|[e, t]| {
            if e.fract() != 0.0 || *e < 0.0 || *e > u32::MAX as f32 {
                return Err(OpError::new("bad_value", format!("`{e}` is not an edge id")));
            }
            let e = EdgeId(*e as u32);
            if !mesh.has_edge(e) {
                return Err(OpError::new("missing_edge", format!("there is no edge {e}")));
            }
            if !(0.0..=1.0).contains(t) {
                return Err(OpError::new("bad_value", "a place on an edge is 0 to 1 along it"));
            }
            Ok(Stop::on_edge(mesh, e, f64::from(*t)))
        })
        .collect()
}

/// The canonical text: reading it back gives the same command, and writing
/// that gives the same bytes.
impl fmt::Display for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())?;
        match self {
            Command::Stack(op) => op.write_args(f),
            Command::Rig(op) => op.write_args(f),
            Command::AddVertex { position } => {
                f.write_str(" position=")?;
                write_point(f, position)
            }
            Command::MoveVertex { vertex, position } => {
                write!(f, " vertex={vertex} position=")?;
                write_point(f, position)
            }
            Command::RemoveVertex { vertex } => write!(f, " vertex={vertex}"),
            Command::AddFace { vertices } => {
                f.write_str(" vertices=")?;
                write_ids(f, vertices)
            }
            Command::RemoveFace { face } => write!(f, " face={face}"),
            Command::SplitEdge { edge, position } => {
                write!(f, " edge={edge} position=")?;
                write_point(f, position)
            }
            Command::SplitFace { face, from, to } => write!(f, " face={face} from={from} to={to}"),
            Command::JoinFaces { edge } => write!(f, " edge={edge}"),
            Command::Flip => Ok(()),
            Command::Plane { position, size } => {
                f.write_str(" position=")?;
                write_point(f, position)?;
                write!(f, " size={size}")
            }
            Command::Grid { position, size, columns, rows } => {
                f.write_str(" position=")?;
                write_point(f, position)?;
                write!(f, " size={size} columns={columns} rows={rows}")
            }
            Command::Cube { position, size } => {
                f.write_str(" position=")?;
                write_point(f, position)?;
                write!(f, " size={size}")
            }
            Command::Sphere { position, radius, segments, rings } => {
                f.write_str(" position=")?;
                write_point(f, position)?;
                write!(f, " radius={radius} segments={segments} rings={rings}")
            }
            Command::Cylinder { position, radius, depth, segments } => {
                f.write_str(" position=")?;
                write_point(f, position)?;
                write!(f, " radius={radius} depth={depth} segments={segments}")
            }
            Command::Cone { position, radius, depth, segments } => {
                f.write_str(" position=")?;
                write_point(f, position)?;
                write!(f, " radius={radius} depth={depth} segments={segments}")
            }
            Command::Torus { position, radius, tube, segments, tube_segments } => {
                f.write_str(" position=")?;
                write_point(f, position)?;
                write!(
                    f,
                    " radius={radius} tube={tube} segments={segments} tube_segments={tube_segments}"
                )
            }
            Command::Extrude { faces, distance } => {
                f.write_str(" faces=")?;
                write_ids(f, faces)?;
                write!(f, " distance={distance}")
            }
            Command::Inset { faces, fraction } => {
                f.write_str(" faces=")?;
                write_ids(f, faces)?;
                write!(f, " fraction={fraction}")
            }
            Command::Bevel { edges, width } => {
                f.write_str(" edges=")?;
                write_ids(f, edges)?;
                write!(f, " width={width}")
            }
            Command::LoopCut { edge, fraction } => write!(f, " edge={edge} fraction={fraction}"),
            Command::Knife { point, normal } => {
                f.write_str(" point=")?;
                write_point(f, point)?;
                f.write_str(" normal=")?;
                write_point(f, normal)
            }
            Command::Fill { edge } => write!(f, " edge={edge}"),
            Command::Bridge { from, to } => write!(f, " from={from} to={to}"),
            Command::MergeByDistance { distance } => write!(f, " distance={distance}"),
            Command::Merge { vertices } | Command::DissolveVertices { vertices } => {
                f.write_str(" vertices=")?;
                write_ids(f, vertices)
            }
            Command::DissolveEdges { edges } => {
                f.write_str(" edges=")?;
                write_ids(f, edges)
            }
            Command::Mirror { axis, merge } => write!(f, " axis={} merge={merge}", axis.name()),
            Command::Box { position, size } | Command::CutBox { position, size } => {
                f.write_str(" position=")?;
                write_point(f, position)?;
                f.write_str(" size=")?;
                write_point(f, size)
            }
            Command::Pipe { path, radius, segments } => {
                f.write_str(" path=")?;
                write_groups(f, path)?;
                write!(f, " radius={radius} segments={segments}")
            }
            Command::Lathe { position, outline, segments } => {
                f.write_str(" position=")?;
                write_point(f, position)?;
                f.write_str(" outline=")?;
                write_groups(f, outline)?;
                write!(f, " segments={segments}")
            }
            Command::RemoveFaces { faces } => {
                f.write_str(" faces=")?;
                write_ids(f, faces)
            }
            Command::MoveFaces { faces, by } => {
                f.write_str(" faces=")?;
                write_ids(f, faces)?;
                f.write_str(" by=")?;
                write_point(f, by)
            }
            Command::TurnFaces { faces, axis, degrees } => {
                f.write_str(" faces=")?;
                write_ids(f, faces)?;
                write!(f, " axis={} degrees={degrees}", axis.name())
            }
            Command::ScaleFaces { faces, factor } => {
                f.write_str(" faces=")?;
                write_ids(f, faces)?;
                f.write_str(" factor=")?;
                write_point(f, factor)
            }
            Command::Bone { index, label, parent, head, tail } => {
                write!(f, " index={index} label={label} parent={parent}")?;
                write!(f, " head=")?;
                write_point(f, head)?;
                write!(f, " tail=")?;
                write_point(f, tail)?;
                Ok(())
            }
            Command::MirrorBone { index, label, parent } => {
                write!(f, " index={index} label={label} parent={parent}")?;
                Ok(())
            }
            Command::BindWeights {} => Ok(()),
            Command::PaintWeight { vertex, index, delta } => {
                write!(f, " vertex={vertex} index={index} delta={delta}")?;
                Ok(())
            }
            Command::SmoothWeights { vertex } => {
                write!(f, " vertex={vertex}")?;
                Ok(())
            }
            Command::MirrorWeights { vertex } => {
                write!(f, " vertex={vertex}")?;
                Ok(())
            }
            Command::WeightPaint { vertices, index, delta } => {
                f.write_str(" vertices=")?;
                write_ids(f, vertices)?;
                write!(f, " index={index} delta={delta}")
            }
            Command::WeightSmooth { vertices } | Command::WeightMirror { vertices } => {
                f.write_str(" vertices=")?;
                write_ids(f, vertices)
            }
            Command::MovePoints { vertices, by } => {
                f.write_str(" vertices=")?;
                write_ids(f, vertices)?;
                f.write_str(" by=")?;
                write_point(f, by)
            }
            Command::TurnPoints { vertices, center, axis, degrees } => {
                f.write_str(" vertices=")?;
                write_ids(f, vertices)?;
                f.write_str(" center=")?;
                write_point(f, center)?;
                f.write_str(" axis=")?;
                write_point(f, axis)?;
                write!(f, " degrees={degrees}")
            }
            Command::ScalePoints { vertices, center, factor } => {
                f.write_str(" vertices=")?;
                write_ids(f, vertices)?;
                f.write_str(" center=")?;
                write_point(f, center)?;
                f.write_str(" factor=")?;
                write_point(f, factor)
            }
            Command::AveragePoints { vertices, strength } => {
                f.write_str(" vertices=")?;
                write_ids(f, vertices)?;
                write!(f, " strength={strength}")
            }
            // G4.24
            Command::SoftMovePoints { vertices, by, soft } => {
                f.write_str(" vertices=")?;
                write_ids(f, vertices)?;
                f.write_str(" by=")?;
                write_point(f, by)?;
                write!(f, "{soft}")
            }
            Command::SoftTurnPoints { vertices, center, axis, degrees, soft } => {
                f.write_str(" vertices=")?;
                write_ids(f, vertices)?;
                f.write_str(" center=")?;
                write_point(f, center)?;
                f.write_str(" axis=")?;
                write_point(f, axis)?;
                write!(f, " degrees={degrees}{soft}")
            }
            Command::SoftScalePoints { vertices, center, factor, soft } => {
                f.write_str(" vertices=")?;
                write_ids(f, vertices)?;
                f.write_str(" center=")?;
                write_point(f, center)?;
                f.write_str(" factor=")?;
                write_point(f, factor)?;
                write!(f, "{soft}")
            }
            Command::SpherePoints { vertices, strength } => {
                f.write_str(" vertices=")?;
                write_ids(f, vertices)?;
                write!(f, " strength={strength}")
            }
            Command::PushPoints { vertices, distance }
            | Command::PullPoints { vertices, distance } => {
                f.write_str(" vertices=")?;
                write_ids(f, vertices)?;
                write!(f, " distance={distance}")
            }
            Command::SmoothPoints { vertices, strength, repeat } => {
                f.write_str(" vertices=")?;
                write_ids(f, vertices)?;
                write!(f, " strength={strength} repeat={repeat}")
            }
            Command::RandomizePoints { vertices, amount, seed } => {
                f.write_str(" vertices=")?;
                write_ids(f, vertices)?;
                write!(f, " amount={amount} seed={seed}")
            }
            Command::MergeNear { vertices, distance } => {
                f.write_str(" vertices=")?;
                write_ids(f, vertices)?;
                write!(f, " distance={distance}")
            }
            Command::CollapseEdges { edges } => {
                f.write_str(" edges=")?;
                write_ids(f, edges)
            }
            Command::DeleteVertices { vertices } => {
                f.write_str(" vertices=")?;
                write_ids(f, vertices)
            }
            Command::DeleteEdges { edges } => {
                f.write_str(" edges=")?;
                write_ids(f, edges)
            }
            Command::DetachFaces { faces } => {
                f.write_str(" faces=")?;
                write_ids(f, faces)
            }
            Command::DuplicateFaces { faces, by } => {
                f.write_str(" faces=")?;
                write_ids(f, faces)?;
                f.write_str(" by=")?;
                write_point(f, by)
            }
            Command::FlipFaces { faces } => {
                f.write_str(" faces=")?;
                write_ids(f, faces)
            }
            Command::ExtrudeEach { faces, distance } => {
                f.write_str(" faces=")?;
                write_ids(f, faces)?;
                write!(f, " distance={distance}")
            }
            Command::PokeFaces { faces } => {
                f.write_str(" faces=")?;
                write_ids(f, faces)
            }
            Command::TriangulateFaces { faces } => {
                f.write_str(" faces=")?;
                write_ids(f, faces)
            }
            Command::DivideFaces { faces, levels } => {
                f.write_str(" faces=")?;
                write_ids(f, faces)?;
                write!(f, " levels={levels}")
            }
            Command::Connect { vertices } => {
                f.write_str(" vertices=")?;
                write_ids(f, vertices)
            }
            Command::ChamferVertices { vertices, fraction } => {
                f.write_str(" vertices=")?;
                write_ids(f, vertices)?;
                write!(f, " fraction={fraction}")
            }
            Command::ExtrudeEdges { edges, by } => {
                f.write_str(" edges=")?;
                write_ids(f, edges)?;
                f.write_str(" by=")?;
                write_point(f, by)
            }
            Command::FillHoles { edges } => {
                f.write_str(" edges=")?;
                write_ids(f, edges)
            }
            Command::BridgeEdges { edges } => {
                f.write_str(" edges=")?;
                write_ids(f, edges)
            }
            Command::Relief { stone, wave } => write!(f, " stone={stone} wave={wave}"),
            Command::Subdivide { levels } => write!(f, " levels={levels}"),
            Command::Union => Ok(()),
            Command::CutCylinder { position, axis, radius, depth, segments } => {
                f.write_str(" position=")?;
                write_point(f, position)?;
                let axis = axis.name();
                write!(f, " axis={axis} radius={radius} depth={depth} segments={segments}")
            }
            Command::Edge(tool) => tool.write_params(f),
            // ----- G4.22 cutting tools -----
            Command::LoopCuts { edge, count, slide } => {
                write!(f, " edge={edge} count={count} slide={slide}")
            }
            Command::MultiCut { stops } => {
                f.write_str(" stops=")?;
                write_groups(f, stops)
            }
            Command::KnifePath { points, view, through } => {
                f.write_str(" points=")?;
                write_groups(f, points)?;
                f.write_str(" view=")?;
                write_point(f, view)?;
                write!(f, " through={through}")
            }
            Command::Bisect { point, normal, keep, fill } => {
                f.write_str(" point=")?;
                write_point(f, point)?;
                f.write_str(" normal=")?;
                write_point(f, normal)?;
                write!(f, " keep={keep} fill={fill}")
            }
            Command::EdgeSlide { edges, amount, even } => {
                f.write_str(" edges=")?;
                write_ids(f, edges)?;
                write!(f, " amount={amount} even={even}")
            }
            Command::VertexSlide { vertex, toward, amount } => {
                write!(f, " vertex={vertex} toward={toward} amount={amount}")
            }
        }
    }
}

/// What a command changed (or, from a dry run, would change).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Change {
    /// Live counts before and after.
    pub vertices: (usize, usize),
    pub edges: (usize, usize),
    pub faces: (usize, usize),
    /// Elements the command made, by id.
    pub new_vertices: Vec<VertexId>,
    pub new_edges: Vec<EdgeId>,
    pub new_faces: Vec<FaceId>,
    /// How many it removed.
    pub removed_vertices: usize,
    pub removed_edges: usize,
    pub removed_faces: usize,
    /// Vertices whose position changed.
    pub moved_vertices: Vec<VertexId>,
    /// Whether every face was turned inside out.
    pub flipped: bool,
    /// Whether the mesh was built afresh (a modelling command): every id
    /// is new, so the lists above stay empty and only the counts tell.
    pub rebuilt: bool,
}

impl fmt::Display for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let part = |f: &mut fmt::Formatter<'_>, what: &str, c: (usize, usize)| {
            if c.0 == c.1 {
                write!(f, "{what} {}", c.0)
            } else {
                write!(f, "{what} {} → {}", c.0, c.1)
            }
        };
        part(f, "vertices", self.vertices)?;
        f.write_str(", ")?;
        part(f, "edges", self.edges)?;
        f.write_str(", ")?;
        part(f, "faces", self.faces)?;
        if !self.moved_vertices.is_empty() {
            write!(f, ", {} moved", self.moved_vertices.len())?;
        }
        if self.flipped {
            f.write_str(", faces flipped")?;
        }
        if self.rebuilt {
            f.write_str(", ids renumbered")?;
        }
        Ok(())
    }
}

impl Command {
    /// The command's name, as in [`COMMANDS`].
    pub fn name(&self) -> &'static str {
        match self {
            Command::AddVertex { .. } => "add_vertex",
            Command::MoveVertex { .. } => "move_vertex",
            Command::RemoveVertex { .. } => "remove_vertex",
            Command::AddFace { .. } => "add_face",
            Command::RemoveFace { .. } => "remove_face",
            Command::SplitEdge { .. } => "split_edge",
            Command::SplitFace { .. } => "split_face",
            Command::JoinFaces { .. } => "join_faces",
            Command::Flip => "flip",
            Command::Plane { .. } => "plane",
            Command::Grid { .. } => "grid",
            Command::Cube { .. } => "cube",
            Command::Sphere { .. } => "sphere",
            Command::Cylinder { .. } => "cylinder",
            Command::Cone { .. } => "cone",
            Command::Torus { .. } => "torus",
            Command::Extrude { .. } => "extrude",
            Command::Inset { .. } => "inset",
            Command::Bevel { .. } => "bevel",
            Command::LoopCut { .. } => "loop_cut",
            Command::Knife { .. } => "knife",
            Command::Fill { .. } => "fill",
            Command::Bridge { .. } => "bridge",
            Command::Merge { .. } => "merge",
            Command::MergeByDistance { .. } => "merge_by_distance",
            Command::DissolveEdges { .. } => "dissolve_edges",
            Command::DissolveVertices { .. } => "dissolve_vertices",
            Command::Mirror { .. } => "mirror",
            Command::Box { .. } => "box",
            Command::Pipe { .. } => "pipe",
            Command::Lathe { .. } => "lathe",
            Command::RemoveFaces { .. } => "remove_faces",
            Command::MoveFaces { .. } => "move_faces",
            Command::TurnFaces { .. } => "turn_faces",
            Command::ScaleFaces { .. } => "scale_faces",
            Command::Bone { .. } => "bone",
            Command::MirrorBone { .. } => "mirror_bone",
            Command::BindWeights { .. } => "bind_weights",
            Command::PaintWeight { .. } => "paint_weight",
            Command::SmoothWeights { .. } => "smooth_weights",
            Command::MirrorWeights { .. } => "mirror_weights",
            Command::WeightPaint { .. } => "weight_paint",
            Command::WeightSmooth { .. } => "weight_smooth",
            Command::WeightMirror { .. } => "weight_mirror",
            Command::MovePoints { .. } => "move_points",
            Command::TurnPoints { .. } => "turn_points",
            Command::ScalePoints { .. } => "scale_points",
            Command::AveragePoints { .. } => "average_points",
            Command::SoftMovePoints { .. } => "soft_move_points",
            Command::SoftTurnPoints { .. } => "soft_turn_points",
            Command::SoftScalePoints { .. } => "soft_scale_points",
            Command::SpherePoints { .. } => "sphere_points",
            Command::PushPoints { .. } => "push_points",
            Command::PullPoints { .. } => "pull_points",
            Command::SmoothPoints { .. } => "smooth_points",
            Command::RandomizePoints { .. } => "randomize_points",
            Command::MergeNear { .. } => "merge_near",
            Command::CollapseEdges { .. } => "collapse_edges",
            Command::DeleteVertices { .. } => "delete_vertices",
            Command::DeleteEdges { .. } => "delete_edges",
            Command::DetachFaces { .. } => "detach_faces",
            Command::DuplicateFaces { .. } => "duplicate_faces",
            Command::FlipFaces { .. } => "flip_faces",
            Command::ExtrudeEach { .. } => "extrude_each",
            Command::PokeFaces { .. } => "poke_faces",
            Command::TriangulateFaces { .. } => "triangulate_faces",
            Command::DivideFaces { .. } => "divide_faces",
            Command::Connect { .. } => "connect",
            Command::ChamferVertices { .. } => "chamfer_vertices",
            Command::ExtrudeEdges { .. } => "extrude_edges",
            Command::FillHoles { .. } => "fill_holes",
            Command::BridgeEdges { .. } => "bridge_edges",
            Command::Relief { .. } => "relief",
            Command::Subdivide { .. } => "subdivide",
            Command::Union => "union",
            Command::CutBox { .. } => "cut_box",
            Command::CutCylinder { .. } => "cut_cylinder",
            Command::Stack(op) => op.name(),
            Command::Rig(op) => op.name(),
            Command::Edge(tool) => tool.name(),
            // ----- G4.22 cutting tools -----
            Command::LoopCuts { .. } => "loop_cuts",
            Command::MultiCut { .. } => "multi_cut",
            Command::KnifePath { .. } => "knife_path",
            Command::Bisect { .. } => "bisect",
            Command::EdgeSlide { .. } => "edge_slide",
            Command::VertexSlide { .. } => "vertex_slide",
        }
    }

    /// Reads one line of text into a checked command.
    pub fn parse(line: &str) -> Result<Self, CommandError> {
        Self::from_call(&Call::parse(line)?)
    }

    /// Checks a written command: its name, that every parameter is known,
    /// given once and of the right type.
    pub fn from_call(call: &Call) -> Result<Self, CommandError> {
        let Some(spec) = spec(&call.name) else {
            return Err(CommandError::new(
                "unknown_command",
                format!("`{}`", call.name),
                format!("There is no command `{}`.", call.name),
            )
            .suggest(did_you_mean(&call.name, all_commands().map(|s| s.name)))
            .fix("Use one of the commands the docs list."));
        };
        for (i, (key, _)) in call.args.iter().enumerate() {
            if !spec.params.iter().any(|p| p.name == key) {
                let known: Vec<&str> = spec.params.iter().map(|p| p.name).collect();
                return Err(CommandError::new(
                    "unknown_parameter",
                    format!("{}.{key}", spec.name),
                    format!("`{}` has no parameter `{key}`.", spec.name),
                )
                .suggest(did_you_mean(key, known.iter().copied()))
                .fix(if known.is_empty() {
                    format!("`{}` takes no parameters.", spec.name)
                } else {
                    format!("Its parameters are: {}.", known.join(", "))
                }));
            }
            if call.args[..i].iter().any(|(k, _)| k == key) {
                return Err(CommandError::new(
                    "repeated_parameter",
                    format!("{}.{key}", spec.name),
                    format!("`{key}` is given twice."),
                )
                .fix("Give each parameter once."));
            }
        }
        for param in spec.params {
            if !call.args.iter().any(|(k, _)| k == param.name) {
                return Err(CommandError::new(
                    "missing_parameter",
                    format!("{}.{}", spec.name, param.name),
                    format!("`{}` needs `{}`: {}.", spec.name, param.name, param.kind.written()),
                )
                .fix(format!("Add `{}=…`.", param.name)));
            }
        }
        if crate::stack_ops::owns(spec.name) {
            return crate::stack_ops::StackOp::read(spec, call).map(Command::Stack);
        }
        if crate::rig_ops::owns(spec.name) {
            return crate::rig_ops::RigOp::read(spec, call).map(Command::Rig);
        }
        let a = Args { spec, call };
        Ok(match spec.name {
            "add_vertex" => Command::AddVertex { position: a.point("position")? },
            "move_vertex" => Command::MoveVertex {
                vertex: VertexId(a.id("vertex", Kind::Vertex)?),
                position: a.point("position")?,
            },
            "remove_vertex" => {
                Command::RemoveVertex { vertex: VertexId(a.id("vertex", Kind::Vertex)?) }
            }
            "add_face" => Command::AddFace { vertices: a.vertices("vertices")? },
            "remove_face" => Command::RemoveFace { face: FaceId(a.id("face", Kind::Face)?) },
            "split_edge" => Command::SplitEdge {
                edge: EdgeId(a.id("edge", Kind::Edge)?),
                position: a.point("position")?,
            },
            "split_face" => Command::SplitFace {
                face: FaceId(a.id("face", Kind::Face)?),
                from: VertexId(a.id("from", Kind::Vertex)?),
                to: VertexId(a.id("to", Kind::Vertex)?),
            },
            "join_faces" => Command::JoinFaces { edge: EdgeId(a.id("edge", Kind::Edge)?) },
            "flip" => Command::Flip,
            "plane" => Command::Plane { position: a.point("position")?, size: a.number("size")? },
            "grid" => Command::Grid {
                position: a.point("position")?,
                size: a.number("size")?,
                columns: a.count("columns")?,
                rows: a.count("rows")?,
            },
            "cube" => Command::Cube { position: a.point("position")?, size: a.number("size")? },
            "sphere" => Command::Sphere {
                position: a.point("position")?,
                radius: a.number("radius")?,
                segments: a.count("segments")?,
                rings: a.count("rings")?,
            },
            "cylinder" => Command::Cylinder {
                position: a.point("position")?,
                radius: a.number("radius")?,
                depth: a.number("depth")?,
                segments: a.count("segments")?,
            },
            "cone" => Command::Cone {
                position: a.point("position")?,
                radius: a.number("radius")?,
                depth: a.number("depth")?,
                segments: a.count("segments")?,
            },
            "torus" => Command::Torus {
                position: a.point("position")?,
                radius: a.number("radius")?,
                tube: a.number("tube")?,
                segments: a.count("segments")?,
                tube_segments: a.count("tube_segments")?,
            },
            "extrude" => Command::Extrude {
                faces: a.ids("faces", Kind::Faces)?.into_iter().map(FaceId).collect(),
                distance: a.number("distance")?,
            },
            "inset" => Command::Inset {
                faces: a.ids("faces", Kind::Faces)?.into_iter().map(FaceId).collect(),
                fraction: a.number("fraction")?,
            },
            "bevel" => Command::Bevel {
                edges: a.ids("edges", Kind::Edges)?.into_iter().map(EdgeId).collect(),
                width: a.number("width")?,
            },
            "loop_cut" => Command::LoopCut {
                edge: EdgeId(a.id("edge", Kind::Edge)?),
                fraction: a.number("fraction")?,
            },
            "knife" => Command::Knife { point: a.point("point")?, normal: a.point("normal")? },
            "fill" => Command::Fill { edge: EdgeId(a.id("edge", Kind::Edge)?) },
            "bridge" => Command::Bridge {
                from: EdgeId(a.id("from", Kind::Edge)?),
                to: EdgeId(a.id("to", Kind::Edge)?),
            },
            "merge" => Command::Merge { vertices: a.vertices("vertices")? },
            "merge_by_distance" => Command::MergeByDistance { distance: a.number("distance")? },
            "dissolve_edges" => Command::DissolveEdges {
                edges: a.ids("edges", Kind::Edges)?.into_iter().map(EdgeId).collect(),
            },
            "dissolve_vertices" => Command::DissolveVertices { vertices: a.vertices("vertices")? },
            "mirror" => Command::Mirror { axis: a.axis("axis")?, merge: a.number("merge")? },
            "box" => Command::Box { position: a.point("position")?, size: a.point("size")? },
            "pipe" => Command::Pipe {
                path: a.groups("path", Kind::Points)?,
                radius: a.number("radius")?,
                segments: a.count("segments")?,
            },
            "lathe" => Command::Lathe {
                position: a.point("position")?,
                outline: a.groups("outline", Kind::Pairs)?,
                segments: a.count("segments")?,
            },
            "remove_faces" => Command::RemoveFaces {
                faces: a.ids("faces", Kind::Faces)?.into_iter().map(FaceId).collect(),
            },
            "move_faces" => Command::MoveFaces {
                faces: a.ids("faces", Kind::Faces)?.into_iter().map(FaceId).collect(),
                by: a.point("by")?,
            },
            "turn_faces" => Command::TurnFaces {
                faces: a.ids("faces", Kind::Faces)?.into_iter().map(FaceId).collect(),
                axis: a.axis("axis")?,
                degrees: a.number("degrees")?,
            },
            "scale_faces" => Command::ScaleFaces {
                faces: a.ids("faces", Kind::Faces)?.into_iter().map(FaceId).collect(),
                factor: a.point("factor")?,
            },
            "bone" => Command::Bone {
                index: a.count("index")?,
                label: a.label()?,
                parent: a.count("parent")?,
                head: a.point("head")?,
                tail: a.point("tail")?,
            },
            "mirror_bone" => Command::MirrorBone {
                index: a.count("index")?,
                label: a.label()?,
                parent: a.count("parent")?,
            },
            "bind_weights" => Command::BindWeights {},
            "paint_weight" => Command::PaintWeight {
                vertex: a.count("vertex")?,
                index: a.count("index")?,
                delta: a.number("delta")?,
            },
            "smooth_weights" => Command::SmoothWeights { vertex: a.count("vertex")? },
            "mirror_weights" => Command::MirrorWeights { vertex: a.count("vertex")? },
            "weight_paint" => Command::WeightPaint {
                vertices: a.vertices("vertices")?,
                index: a.count("index")?,
                delta: a.number("delta")?,
            },
            "weight_smooth" => Command::WeightSmooth { vertices: a.vertices("vertices")? },
            "weight_mirror" => Command::WeightMirror { vertices: a.vertices("vertices")? },
            "move_points" => {
                Command::MovePoints { vertices: a.vertices("vertices")?, by: a.point("by")? }
            }
            "turn_points" => Command::TurnPoints {
                vertices: a.vertices("vertices")?,
                center: a.point("center")?,
                axis: a.point("axis")?,
                degrees: a.number("degrees")?,
            },
            "scale_points" => Command::ScalePoints {
                vertices: a.vertices("vertices")?,
                center: a.point("center")?,
                factor: a.point("factor")?,
            },
            "average_points" => Command::AveragePoints {
                vertices: a.vertices("vertices")?,
                strength: a.number("strength")?,
            },
            // G4.24
            "soft_move_points" => Command::SoftMovePoints {
                vertices: a.vertices("vertices")?,
                by: a.point("by")?,
                soft: a.soft()?,
            },
            "soft_turn_points" => Command::SoftTurnPoints {
                vertices: a.vertices("vertices")?,
                center: a.point("center")?,
                axis: a.point("axis")?,
                degrees: a.number("degrees")?,
                soft: a.soft()?,
            },
            "soft_scale_points" => Command::SoftScalePoints {
                vertices: a.vertices("vertices")?,
                center: a.point("center")?,
                factor: a.point("factor")?,
                soft: a.soft()?,
            },
            "sphere_points" => Command::SpherePoints {
                vertices: a.vertices("vertices")?,
                strength: a.number("strength")?,
            },
            "push_points" => Command::PushPoints {
                vertices: a.vertices("vertices")?,
                distance: a.number("distance")?,
            },
            "pull_points" => Command::PullPoints {
                vertices: a.vertices("vertices")?,
                distance: a.number("distance")?,
            },
            "smooth_points" => Command::SmoothPoints {
                vertices: a.vertices("vertices")?,
                strength: a.number("strength")?,
                repeat: a.count("repeat")?,
            },
            "randomize_points" => Command::RandomizePoints {
                vertices: a.vertices("vertices")?,
                amount: a.number("amount")?,
                seed: a.count("seed")?,
            },
            "merge_near" => Command::MergeNear {
                vertices: a.vertices("vertices")?,
                distance: a.number("distance")?,
            },
            "collapse_edges" => Command::CollapseEdges {
                edges: a.ids("edges", Kind::Edges)?.into_iter().map(EdgeId).collect(),
            },
            "delete_vertices" => Command::DeleteVertices { vertices: a.vertices("vertices")? },
            "delete_edges" => Command::DeleteEdges {
                edges: a.ids("edges", Kind::Edges)?.into_iter().map(EdgeId).collect(),
            },
            "detach_faces" => Command::DetachFaces {
                faces: a.ids("faces", Kind::Faces)?.into_iter().map(FaceId).collect(),
            },
            "duplicate_faces" => Command::DuplicateFaces {
                faces: a.ids("faces", Kind::Faces)?.into_iter().map(FaceId).collect(),
                by: a.point("by")?,
            },
            "flip_faces" => Command::FlipFaces {
                faces: a.ids("faces", Kind::Faces)?.into_iter().map(FaceId).collect(),
            },
            "extrude_each" => Command::ExtrudeEach {
                faces: a.ids("faces", Kind::Faces)?.into_iter().map(FaceId).collect(),
                distance: a.number("distance")?,
            },
            "poke_faces" => Command::PokeFaces {
                faces: a.ids("faces", Kind::Faces)?.into_iter().map(FaceId).collect(),
            },
            "triangulate_faces" => Command::TriangulateFaces {
                faces: a.ids("faces", Kind::Faces)?.into_iter().map(FaceId).collect(),
            },
            "divide_faces" => Command::DivideFaces {
                faces: a.ids("faces", Kind::Faces)?.into_iter().map(FaceId).collect(),
                levels: a.count("levels")?,
            },
            "connect" => Command::Connect { vertices: a.vertices("vertices")? },
            "chamfer_vertices" => Command::ChamferVertices {
                vertices: a.vertices("vertices")?,
                fraction: a.number("fraction")?,
            },
            "extrude_edges" => Command::ExtrudeEdges {
                edges: a.ids("edges", Kind::Edges)?.into_iter().map(EdgeId).collect(),
                by: a.point("by")?,
            },
            "fill_holes" => Command::FillHoles {
                edges: a.ids("edges", Kind::Edges)?.into_iter().map(EdgeId).collect(),
            },
            "bridge_edges" => Command::BridgeEdges {
                edges: a.ids("edges", Kind::Edges)?.into_iter().map(EdgeId).collect(),
            },
            "relief" => Command::Relief { stone: a.number("stone")?, wave: a.number("wave")? },
            "subdivide" => Command::Subdivide { levels: a.count("levels")? },
            "union" => Command::Union,
            "cut_box" => Command::CutBox { position: a.point("position")?, size: a.point("size")? },
            "cut_cylinder" => Command::CutCylinder {
                position: a.point("position")?,
                axis: a.axis("axis")?,
                radius: a.number("radius")?,
                depth: a.number("depth")?,
                segments: a.count("segments")?,
            },
            name if EDGE_COMMANDS.iter().any(|s| s.name == name) => {
                Command::Edge(EdgeTool::read(&a)?)
            }
            // ----- G4.22 cutting tools -----
            "loop_cuts" => Command::LoopCuts {
                edge: EdgeId(a.id("edge", Kind::Edge)?),
                count: a.count("count")?,
                slide: a.number("slide")?,
            },
            "multi_cut" => Command::MultiCut { stops: a.groups("stops", Kind::Pairs)? },
            "knife_path" => Command::KnifePath {
                points: a.groups("points", Kind::Points)?,
                view: a.point("view")?,
                through: a.count("through")?,
            },
            "bisect" => Command::Bisect {
                point: a.point("point")?,
                normal: a.point("normal")?,
                keep: a.count("keep")?,
                fill: a.count("fill")?,
            },
            "edge_slide" => Command::EdgeSlide {
                edges: a.ids("edges", Kind::Edges)?.into_iter().map(EdgeId).collect(),
                amount: a.number("amount")?,
                even: a.count("even")?,
            },
            "vertex_slide" => Command::VertexSlide {
                vertex: VertexId(a.id("vertex", Kind::Vertex)?),
                toward: VertexId(a.id("toward", Kind::Vertex)?),
                amount: a.number("amount")?,
            },
            other => unreachable!("command `{other}` is listed but not built"),
        })
    }

    /// A kernel refusal in the command's words.
    fn refused(&self, e: KernelError) -> CommandError {
        let name = self.name();
        let fix = match &e {
            KernelError::Missing { what, .. } => {
                format!("Use a {what} the mesh has; ids of removed elements are not reused.")
            }
            KernelError::TooFewCorners { .. } => "List at least three vertices.".into(),
            KernelError::RepeatedVertex { .. } => "List each vertex once.".into(),
            KernelError::VertexFull { .. } | KernelError::EdgeFull { .. } => {
                "Remove a face there first, or use new vertices for this face; check the corner order is counter-clockwise from outside.".into()
            }
            KernelError::CannotLink { .. } | KernelError::Pinched { .. } => {
                "Give each group of faces its own vertex.".into()
            }
            KernelError::NotInFace { .. } => "Use two corners of that face.".into(),
            KernelError::AlreadyJoined { .. } => {
                "Pick two corners of the face that are not next to each other.".into()
            }
            KernelError::BorderEdge { .. } => "Pick an edge with a face on both sides.".into(),
            KernelError::WouldBreakFace { .. } => {
                "Join faces that share only this edge, and whose ends keep two other edges.".into()
            }
            KernelError::VertexInUse { .. } => "Remove the faces around the vertex first.".into(),
            KernelError::BadText { .. } => String::new(),
        };
        let location = match (&e, self) {
            (KernelError::Missing { what, .. }, Command::AddFace { .. }) if *what == "vertex" => {
                format!("{name}.vertices")
            }
            (KernelError::Missing { what, .. }, Command::SplitFace { .. }) if *what == "vertex" => {
                format!("{name}.from/to")
            }
            (KernelError::Missing { what, .. }, _) => format!("{name}.{what}"),
            _ => name.to_string(),
        };
        CommandError::new(e.code(), location, e.to_string()).fix(fix)
    }

    /// The primitive a command adds and where, for the commands that do.
    fn primitive(&self) -> Option<(Primitive, [f32; 3])> {
        let f = |v: f32| f64::from(v);
        Some(match *self {
            Command::Plane { position, size } => (Primitive::Plane { size: f(size) }, position),
            Command::Grid { position, size, columns, rows } => {
                (Primitive::Grid { size: f(size), x: columns, y: rows }, position)
            }
            Command::Cube { position, size } => (Primitive::Cube { size: f(size) }, position),
            Command::Sphere { position, radius, segments, rings } => {
                (Primitive::Sphere { radius: f(radius), segments, rings }, position)
            }
            Command::Cylinder { position, radius, depth, segments } => {
                (Primitive::Cylinder { radius: f(radius), depth: f(depth), segments }, position)
            }
            Command::Cone { position, radius, depth, segments } => {
                (Primitive::Cone { radius: f(radius), depth: f(depth), segments }, position)
            }
            Command::Torus { position, radius, tube, segments, tube_segments } => (
                Primitive::Torus {
                    major_radius: f(radius),
                    minor_radius: f(tube),
                    major: segments,
                    minor: tube_segments,
                },
                position,
            ),
            _ => return None,
        })
    }

    /// The new part a command adds, if it adds one.
    fn part(&self) -> Option<Result<Polys, OpError>> {
        if let Some((primitive, at)) = self.primitive() {
            let placed = primitive.polys().map(|mut part| {
                part.map_points(|q| [0, 1, 2].map(|i| q[i] + f64::from(at[i])));
                part
            });
            return Some(placed.map_err(|e| OpError::new(e.code, e.message)));
        }
        match self {
            Command::Box { position, size } => Some(ops::box_part(*position, *size)),
            Command::Pipe { path, radius, segments } => {
                Some(ops::pipe_part(path, *radius, *segments))
            }
            Command::Lathe { position, outline, segments } => {
                Some(ops::lathe_part(*position, outline, *segments))
            }
            _ => None,
        }
    }

    /// The modelling operation's result, for the commands that rebuild
    /// the mesh (`None` for kernel edits).
    fn model(&self, mesh: &Mesh) -> Option<Result<Mesh, OpError>> {
        let f = |v: f32| f64::from(v);
        Some(match self {
            Command::Extrude { faces, distance } => ops::extrude_faces(mesh, faces, f(*distance)),
            Command::Inset { faces, fraction } => ops::inset_faces(mesh, faces, f(*fraction)),
            Command::Bevel { edges, width } => ops::bevel_edges(mesh, edges, f(*width)),
            Command::LoopCut { edge, fraction } => ops::loop_cut(mesh, *edge, f(*fraction)),
            Command::Knife { point, normal } => {
                ops::knife_plane(mesh, point.map(f64::from), normal.map(f64::from))
            }
            Command::Fill { edge } => ops::fill(mesh, *edge),
            Command::Bridge { from, to } => ops::bridge(mesh, *from, *to),
            Command::Merge { vertices } => ops::merge_vertices(mesh, vertices),
            Command::MergeByDistance { distance } => ops::merge_by_distance(mesh, f(*distance)),
            Command::DissolveEdges { edges } => ops::dissolve_edges(mesh, edges),
            Command::DissolveVertices { vertices } => ops::dissolve_vertices(mesh, vertices),
            Command::Mirror { axis, merge } => ops::mirror(mesh, *axis, f(*merge)),
            Command::MergeNear { vertices, distance } => {
                edit::merge_near(mesh, vertices, f(*distance))
            }
            Command::CollapseEdges { edges } => edit::collapse_edges(mesh, edges),
            Command::DeleteVertices { vertices } => edit::delete_vertices(mesh, vertices),
            Command::DeleteEdges { edges } => edit::delete_edges(mesh, edges),
            Command::DetachFaces { faces } => edit::detach_faces(mesh, faces),
            Command::DuplicateFaces { faces, by } => {
                edit::duplicate_faces(mesh, faces, by.map(f64::from))
            }
            Command::FlipFaces { faces } => edit::flip_faces(mesh, faces),
            Command::ExtrudeEach { faces, distance } => {
                edit::extrude_each(mesh, faces, f(*distance))
            }
            Command::PokeFaces { faces } => edit::poke_faces(mesh, faces),
            Command::TriangulateFaces { faces } => edit::triangulate_faces(mesh, faces),
            Command::DivideFaces { faces, levels } => edit::divide_faces(mesh, faces, *levels),
            Command::Connect { vertices } => edit::connect(mesh, vertices),
            Command::ChamferVertices { vertices, fraction } => {
                edit::chamfer_vertices(mesh, vertices, f(*fraction))
            }
            Command::ExtrudeEdges { edges, by } => {
                edit::extrude_edges(mesh, edges, by.map(f64::from))
            }
            Command::FillHoles { edges } => edit::fill_holes(mesh, edges),
            Command::BridgeEdges { edges } => edit::bridge_edges(mesh, edges),
            Command::Relief { stone, wave } => ops::relief(mesh, f(*stone), f(*wave)),
            Command::Subdivide { levels } => ops::subdivide(mesh, *levels),
            Command::Union => ops::union_parts(mesh),
            Command::CutBox { position, size } => {
                ops::box_part(*position, *size).and_then(|tool| ops::cut(mesh, &tool))
            }
            Command::CutCylinder { position, axis, radius, depth, segments } => {
                ops::cylinder_part(*position, *axis, *radius, *depth, *segments)
                    .and_then(|tool| ops::cut(mesh, &tool))
            }
            Command::Edge(tool) => return tool.model(mesh),
            // ----- G4.22 cutting tools -----
            Command::LoopCuts { edge, count, slide } => {
                cut::loop_cuts(mesh, *edge, *count, f(*slide))
            }
            Command::MultiCut { stops } => {
                multi_stops(mesh, stops).and_then(|stops| cut::cut_path(mesh, &stops))
            }
            Command::KnifePath { points, view, through } => {
                flag("through", *through).and_then(|through| {
                    let points: Vec<_> = points.iter().map(|p| p.map(f64::from)).collect();
                    cut::knife_path(mesh, &points, view.map(f64::from), through)
                })
            }
            Command::Bisect { point, normal, keep, fill } => {
                let keep = Keep::from_number(*keep)
                    .ok_or_else(|| OpError::new("bad_value", "keep is 0, 1 or 2"));
                keep.and_then(|keep| Ok((keep, flag("fill", *fill)?))).and_then(|(keep, fill)| {
                    cut::bisect(mesh, point.map(f64::from), normal.map(f64::from), keep, fill)
                })
            }
            _ => return None,
        })
    }

    /// Runs the command. On an error the mesh is unchanged. The modifier
    /// stack stays with the mesh through every edit of its shape.
    pub fn apply(&self, mesh: &mut Mesh) -> Result<Change, CommandError> {
        if let Command::Rig(op) = self {
            return op.apply(mesh);
        }
        if let Command::Stack(op) = self {
            if op.changes_geometry() && mesh.rig.locks_geometry() {
                return Err(CommandError::new(
                    "rig",
                    self.name(),
                    "Edit geometry before the first bone in history.",
                ));
            }
            return op.apply(mesh);
        }
        let layers = std::mem::take(&mut mesh.modifiers);
        let done = self.apply_shape(mesh);
        mesh.modifiers = layers;
        done
    }

    fn apply_shape(&self, mesh: &mut Mesh) -> Result<Change, CommandError> {
        let mut rig = std::mem::take(&mut mesh.rig);
        let result = match self {
            Command::Bone { index, label, parent, head, tail } => Some(rig.set(
                *index as usize,
                crate::rig::Bone {
                    name: label.clone(),
                    parent: parent.checked_sub(1).map(|p| p as usize),
                    head: *head,
                    tail: *tail,
                },
            )),
            Command::MirrorBone { index, label, parent } => Some(rig.mirror_bone(
                *index as usize,
                label.clone(),
                parent.checked_sub(1).map(|p| p as usize),
            )),
            Command::BindWeights {} => Some(rig.bind(mesh)),
            Command::PaintWeight { vertex, index, delta } => {
                Some(rig.paint(VertexId(*vertex), *index as usize, *delta))
            }
            Command::SmoothWeights { vertex } => Some(rig.smooth(mesh, VertexId(*vertex))),
            Command::MirrorWeights { vertex } => Some(rig.mirror_weights(mesh, VertexId(*vertex))),
            Command::WeightPaint { vertices, index, delta } => {
                Some(rig.stroke(mesh, vertices, crate::rig::Stroke::Paint(*index as usize, *delta)))
            }
            Command::WeightSmooth { vertices } => {
                Some(rig.stroke(mesh, vertices, crate::rig::Stroke::Smooth))
            }
            Command::WeightMirror { vertices } => {
                Some(rig.stroke(mesh, vertices, crate::rig::Stroke::Mirror))
            }
            _ => None,
        };
        mesh.rig = rig;
        if let Some(r) = result {
            r.map_err(|e| CommandError::new("rig", self.name(), e))?;
            let counts = (mesh.vertex_count(), mesh.edge_count(), mesh.face_count());
            return Ok(Change {
                vertices: (counts.0, counts.0),
                edges: (counts.1, counts.1),
                faces: (counts.2, counts.2),
                ..Change::default()
            });
        }
        if mesh.rig.locks_geometry() {
            return Err(CommandError::new(
                "rig",
                self.name(),
                "Edit geometry before the first bone or shape key in history.",
            ));
        }
        if let Command::Edge(tool) = self
            && let Some(marked) = tool.mark(mesh)
        {
            marked.map_err(|e| {
                CommandError::new(e.code, self.name(), e.message)
                    .fix("List edges the mesh has; a crease weight is 0 to 1.")
            })?;
            let n = (mesh.vertex_count(), mesh.edge_count(), mesh.face_count());
            return Ok(Change {
                vertices: (n.0, n.0),
                edges: (n.1, n.1),
                faces: (n.2, n.2),
                ..Change::default()
            });
        }
        if let Some(result) = self.model(mesh) {
            let before = (mesh.vertex_count(), mesh.edge_count(), mesh.face_count());
            let mut out = result.map_err(|e| {
                CommandError::new(e.code, self.name(), e.message)
                    .fix("Check the selection and values; the docs list what each operation needs.")
            })?;
            // Marks go along to the rebuilt mesh (G4.23).
            crate::edges::carry_marks(mesh, &mut out);
            *mesh = out;
            return Ok(Change {
                vertices: (before.0, mesh.vertex_count()),
                edges: (before.1, mesh.edge_count()),
                faces: (before.2, mesh.face_count()),
                rebuilt: true,
                ..Change::default()
            });
        }
        if let Command::RemoveFaces { faces }
        | Command::MoveFaces { faces, .. }
        | Command::TurnFaces { faces, .. }
        | Command::ScaleFaces { faces, .. } = self
            && faces.is_empty()
        {
            return Err(CommandError::new(
                "nothing_selected",
                format!("{}.faces", self.name()),
                "No face is selected.",
            )
            .fix("List at least one face id."));
        }
        let moved = match self {
            Command::MovePoints { vertices, by } => {
                Some(edit::move_points(mesh, vertices, by.map(f64::from)))
            }
            Command::TurnPoints { vertices, center, axis, degrees } => Some(edit::turn_points(
                mesh,
                vertices,
                center.map(f64::from),
                axis.map(f64::from),
                f64::from(*degrees),
            )),
            Command::ScalePoints { vertices, center, factor } => Some(edit::scale_points(
                mesh,
                vertices,
                center.map(f64::from),
                factor.map(f64::from),
            )),
            Command::AveragePoints { vertices, strength } => {
                Some(edit::average_points(mesh, vertices, f64::from(*strength)))
            }
            // G4.24
            Command::SoftMovePoints { vertices, by, soft: s } => {
                let by = by.map(f64::from);
                Some(soft::soft_place(mesh, vertices, &s.soft(), |q| crate::polys::add(q, by)))
            }
            Command::SoftTurnPoints { vertices, center, axis, degrees, soft: s } => {
                let (c, k, d) = (center.map(f64::from), axis.map(f64::from), f64::from(*degrees));
                if crate::polys::length(k) < 1e-9 {
                    Some(Err(OpError::new("bad_value", "the axis must not be zero")))
                } else {
                    Some(soft::soft_place(mesh, vertices, &s.soft(), |q| edit::turned(q, c, k, d)))
                }
            }
            Command::SoftScalePoints { vertices, center, factor, soft: s } => {
                let (c, f) = (center.map(f64::from), factor.map(f64::from));
                Some(soft::soft_place(mesh, vertices, &s.soft(), |q| {
                    [0, 1, 2].map(|k| c[k] + (q[k] - c[k]) * f[k])
                }))
            }
            Command::SpherePoints { vertices, strength } => {
                Some(soft::to_sphere(mesh, vertices, f64::from(*strength)))
            }
            Command::PushPoints { vertices, distance } => {
                Some(soft::push_points(mesh, vertices, f64::from(*distance)))
            }
            Command::PullPoints { vertices, distance } => {
                Some(soft::pull_points(mesh, vertices, f64::from(*distance)))
            }
            Command::SmoothPoints { vertices, strength, repeat } => {
                Some(soft::smooth_points(mesh, vertices, f64::from(*strength), *repeat))
            }
            Command::RandomizePoints { vertices, amount, seed } => {
                Some(soft::randomize_points(mesh, vertices, f64::from(*amount), *seed))
            }
            // ----- G4.22 cutting tools -----
            Command::EdgeSlide { edges, amount, even } => Some(
                flag("even", *even)
                    .and_then(|even| cut::edge_slide(mesh, edges, f64::from(*amount), even)),
            ),
            Command::VertexSlide { vertex, toward, amount } => {
                Some(cut::vertex_slide(mesh, *vertex, *toward, f64::from(*amount)))
            }
            _ => None,
        };
        if let Some(moved) = moved {
            let moved_vertices = moved.map_err(|e| {
                CommandError::new(e.code, self.name(), e.message)
                    .fix("List vertices the mesh has, and finite numbers.")
            })?;
            let n = (mesh.vertex_count(), mesh.edge_count(), mesh.face_count());
            return Ok(Change {
                vertices: (n.0, n.0),
                edges: (n.1, n.1),
                faces: (n.2, n.2),
                moved_vertices,
                ..Change::default()
            });
        }
        let before = (mesh.vertex_count(), mesh.edge_count(), mesh.face_count());
        let slots = (mesh.vertex_slots(), mesh.edge_slots(), mesh.face_slots());
        let mut change = Change::default();
        if let Some(part) = self.part() {
            let part = part.map_err(|e| {
                CommandError::new(e.code, self.name(), e.message)
                    .fix("Change the sizes or counts named in the message.")
            })?;
            let ids: Vec<VertexId> =
                part.points.iter().map(|q| mesh.add_vertex(q.map(|c| c as f32))).collect();
            for f in &part.faces {
                let corners: Vec<VertexId> = f.iter().map(|i| ids[*i as usize]).collect();
                mesh.add_face(&corners).expect("a new part is sound on its own");
            }
        }
        let done: Result<(), KernelError> = match self {
            Command::AddVertex { position } => {
                mesh.add_vertex(*position);
                Ok(())
            }
            Command::MoveVertex { vertex, position } => {
                mesh.set_position(*vertex, *position).map(|()| change.moved_vertices.push(*vertex))
            }
            Command::RemoveVertex { vertex } => mesh.remove_isolated_vertex(*vertex),
            Command::AddFace { vertices } => mesh.add_face(vertices).map(|_| ()),
            Command::RemoveFace { face } => mesh.remove_face(*face),
            Command::RemoveFaces { faces } => {
                // All are looked up first, so a wrong one changes nothing.
                let mut faces = faces.clone();
                faces.sort_unstable();
                faces.dedup();
                match faces.iter().find(|f| !mesh.has_face(**f)) {
                    Some(missing) => mesh.remove_face(*missing),
                    None => faces.iter().try_for_each(|f| mesh.remove_face(*f)),
                }
            }
            Command::SplitEdge { edge, position } => {
                let mark = mesh.marks.get(*edge);
                mesh.split_edge(*edge, *position).map(|_| {
                    // Both halves of a marked edge stay marked.
                    let piece = EdgeId(mesh.edge_slots() as u32 - 1);
                    mesh.marks.set(piece, mark);
                })
            }
            Command::SplitFace { face, from, to } => mesh.split_face(*face, *from, *to).map(|_| ()),
            Command::JoinFaces { edge } => mesh.join_faces(*edge).map(|_| ()),
            Command::Flip => {
                mesh.flip();
                change.flipped = true;
                Ok(())
            }
            Command::MoveFaces { faces, by } => {
                ops::place_faces(mesh, faces, |q, _| [0, 1, 2].map(|k| q[k] + f64::from(by[k])))
                    .map(|moved| change.moved_vertices = moved)
            }
            Command::TurnFaces { faces, axis, degrees } => {
                let (sin, cos) = f64::from(*degrees).to_radians().sin_cos();
                let (u, v) = ((axis.index() + 1) % 3, (axis.index() + 2) % 3);
                ops::place_faces(mesh, faces, |mut q, c| {
                    let (a, b) = (q[u] - c[u], q[v] - c[v]);
                    (q[u], q[v]) = (c[u] + a * cos - b * sin, c[v] + a * sin + b * cos);
                    q
                })
                .map(|moved| change.moved_vertices = moved)
            }
            Command::ScaleFaces { faces, factor } => ops::place_faces(mesh, faces, |q, c| {
                [0, 1, 2].map(|k| c[k] + (q[k] - c[k]) * f64::from(factor[k]))
            })
            .map(|moved| change.moved_vertices = moved),
            // Primitives are in already; modelling commands returned above.
            _ => Ok(()),
        };
        done.map_err(|e| self.refused(e))?;
        crate::edges::prune_marks(mesh);
        let after = (mesh.vertex_count(), mesh.edge_count(), mesh.face_count());
        // Ids are never reused, so what is new sits past the old slots.
        change.new_vertices = (slots.0..mesh.vertex_slots()).map(|i| VertexId(i as u32)).collect();
        change.new_edges = (slots.1..mesh.edge_slots()).map(|i| EdgeId(i as u32)).collect();
        change.new_faces = (slots.2..mesh.face_slots()).map(|i| FaceId(i as u32)).collect();
        change.removed_vertices = before.0 + change.new_vertices.len() - after.0;
        change.removed_edges = before.1 + change.new_edges.len() - after.1;
        change.removed_faces = before.2 + change.new_faces.len() - after.2;
        change.vertices = (before.0, after.0);
        change.edges = (before.1, after.1);
        change.faces = (before.2, after.2);
        Ok(change)
    }

    /// What the command would change, or why it would be refused, without
    /// changing the mesh. (Runs on a copy: the cost of copying the mesh.)
    pub fn dry_run(&self, mesh: &Mesh) -> Result<Change, CommandError> {
        self.apply(&mut mesh.clone())
    }
}

// ----- G4.23: edge and vertex tools -----
//
// Kept in one block (and one [`Command::Edge`] variant) so other tool sets
// can be added beside it without touching these lines. The operations are
// in [`crate::edges`].

/// The edge and vertex tools: subdivide, connect, offset, split, rip,
/// un-subdivide, target weld, spin, screw, grid fill, bridge loops, and the
/// sharp, seam and crease marks.
pub const EDGE_COMMANDS: &[Spec] = &[
    Spec {
        name: "subdivide_edges",
        about: "Cuts each edge into even pieces; four-sided faces with two opposite edges cut are cut across.",
        params: &[
            p("edges", Kind::Edges, "The edges to cut"),
            p("cuts", Kind::Count, "New points on each edge, 1 to 100"),
        ],
    },
    Spec {
        name: "offset_edge_loop",
        about: "Adds a loop on each side of the chosen edges, part of the way along the edges across them.",
        params: &[
            p("edges", Kind::Edges, "The loop's edges"),
            p("fraction", Kind::Number, "How far along the crossing edges, above 0 and below 0.5"),
        ],
    },
    Spec {
        name: "connect_edges",
        about: "Puts points on the edges and joins them across each face that has two of them.",
        params: &[
            p("edges", Kind::Edges, "Two or more edges of the same faces"),
            p("cuts", Kind::Count, "New lines across each face, 1 to 100"),
        ],
    },
    Spec {
        name: "edge_split",
        about: "Cuts the surface open along the edges, where their ends meet a border or each other.",
        params: &[p("edges", Kind::Edges, "A path of edges to cut along")],
    },
    Spec {
        name: "rip_vertices",
        about: "Tears the faces apart at each vertex: every face round it gets its own copy.",
        params: &[p("vertices", Kind::Vertices, "The vertices to tear")],
    },
    Spec {
        name: "unsubdivide",
        about: "Undoes subdivision of four-sided faces; the original corners keep their places.",
        params: &[p("levels", Kind::Count, "How often, 1 to 4")],
    },
    Spec {
        name: "target_weld",
        about: "Moves one vertex onto another and makes them one; the target keeps its place.",
        params: &[
            p("from", Kind::Vertex, "The vertex that moves"),
            p("to", Kind::Vertex, "The vertex it is welded to"),
        ],
    },
    Spec {
        name: "spin",
        about: "Sweeps border edges round an axis, leaving a band of faces; less than a full turn.",
        params: &[
            p("edges", Kind::Edges, "Border edges to sweep"),
            p("center", Kind::Point, "A point on the axis"),
            p("axis", Kind::Point, "The axis's direction"),
            p("degrees", Kind::Number, "How far round, above -360 and below 360, not 0"),
            p("steps", Kind::Count, "Bands of faces, 1 to 4096"),
        ],
    },
    Spec {
        name: "screw",
        about: "Sweeps border edges round an axis while rising along it, like a thread.",
        params: &[
            p("edges", Kind::Edges, "Border edges to sweep"),
            p("center", Kind::Point, "A point on the axis"),
            p("axis", Kind::Point, "The axis's direction"),
            p("turns", Kind::Number, "How many turns, above 0 and at most 64"),
            p("steps", Kind::Count, "Steps a turn, 3 to 256"),
            p("height", Kind::Number, "How far it rises each turn"),
        ],
    },
    Spec {
        name: "grid_fill",
        about: "Fills a hole with a grid of four-sided faces; the border needs an even number of edges.",
        params: &[
            p("edge", Kind::Edge, "An edge on the hole's border, where the first side starts"),
            p("span", Kind::Count, "Edges along the first side, 1 to half the border less 1"),
        ],
    },
    Spec {
        name: "bridge_loops",
        about: "Joins two rows or loops of border edges with a band, several faces long, optionally twisted.",
        params: &[
            p("edges", Kind::Edges, "The edges of both rows, as many in each"),
            p("segments", Kind::Count, "Faces across the band, 1 to 64"),
            p("twist", Kind::Count, "Steps to turn a closed loop's pairing by; 0 for rows"),
        ],
    },
    Spec {
        name: "mark_sharp",
        about: "Marks edges sharp (a hard edge for shading).",
        params: &[p("edges", Kind::Edges, "The edges to mark")],
    },
    Spec {
        name: "clear_sharp",
        about: "Takes the sharp mark off edges.",
        params: &[p("edges", Kind::Edges, "The edges to clear")],
    },
    Spec {
        name: "mark_seam",
        about: "Marks edges as UV seams: unwrapping cuts the charts there.",
        params: &[p("edges", Kind::Edges, "The edges to mark")],
    },
    Spec {
        name: "clear_seam",
        about: "Takes the seam mark off edges.",
        params: &[p("edges", Kind::Edges, "The edges to clear")],
    },
    Spec {
        name: "crease",
        about: "Sets how sharp subdivision keeps edges: 0 smooth, 1 fully sharp.",
        params: &[
            p("edges", Kind::Edges, "The edges to crease"),
            p("weight", Kind::Number, "0 to 1"),
        ],
    },
];

/// One of the [`EDGE_COMMANDS`].
#[derive(Debug, Clone, PartialEq)]
pub enum EdgeTool {
    SubdivideEdges {
        edges: Vec<EdgeId>,
        cuts: u32,
    },
    OffsetEdgeLoop {
        edges: Vec<EdgeId>,
        fraction: f32,
    },
    ConnectEdges {
        edges: Vec<EdgeId>,
        cuts: u32,
    },
    EdgeSplit {
        edges: Vec<EdgeId>,
    },
    RipVertices {
        vertices: Vec<VertexId>,
    },
    Unsubdivide {
        levels: u32,
    },
    TargetWeld {
        from: VertexId,
        to: VertexId,
    },
    Spin {
        edges: Vec<EdgeId>,
        center: [f32; 3],
        axis: [f32; 3],
        degrees: f32,
        steps: u32,
    },
    Screw {
        edges: Vec<EdgeId>,
        center: [f32; 3],
        axis: [f32; 3],
        turns: f32,
        steps: u32,
        height: f32,
    },
    GridFill {
        edge: EdgeId,
        span: u32,
    },
    BridgeLoops {
        edges: Vec<EdgeId>,
        segments: u32,
        twist: u32,
    },
    MarkSharp {
        edges: Vec<EdgeId>,
    },
    ClearSharp {
        edges: Vec<EdgeId>,
    },
    MarkSeam {
        edges: Vec<EdgeId>,
    },
    ClearSeam {
        edges: Vec<EdgeId>,
    },
    Crease {
        edges: Vec<EdgeId>,
        weight: f32,
    },
}

impl EdgeTool {
    pub fn name(&self) -> &'static str {
        match self {
            EdgeTool::SubdivideEdges { .. } => "subdivide_edges",
            EdgeTool::OffsetEdgeLoop { .. } => "offset_edge_loop",
            EdgeTool::ConnectEdges { .. } => "connect_edges",
            EdgeTool::EdgeSplit { .. } => "edge_split",
            EdgeTool::RipVertices { .. } => "rip_vertices",
            EdgeTool::Unsubdivide { .. } => "unsubdivide",
            EdgeTool::TargetWeld { .. } => "target_weld",
            EdgeTool::Spin { .. } => "spin",
            EdgeTool::Screw { .. } => "screw",
            EdgeTool::GridFill { .. } => "grid_fill",
            EdgeTool::BridgeLoops { .. } => "bridge_loops",
            EdgeTool::MarkSharp { .. } => "mark_sharp",
            EdgeTool::ClearSharp { .. } => "clear_sharp",
            EdgeTool::MarkSeam { .. } => "mark_seam",
            EdgeTool::ClearSeam { .. } => "clear_seam",
            EdgeTool::Crease { .. } => "crease",
        }
    }

    fn read(a: &Args<'_>) -> Result<Self, CommandError> {
        let edges = || -> Result<Vec<EdgeId>, CommandError> {
            Ok(a.ids("edges", Kind::Edges)?.into_iter().map(EdgeId).collect())
        };
        Ok(match a.spec.name {
            "subdivide_edges" => {
                EdgeTool::SubdivideEdges { edges: edges()?, cuts: a.count("cuts")? }
            }
            "offset_edge_loop" => {
                EdgeTool::OffsetEdgeLoop { edges: edges()?, fraction: a.number("fraction")? }
            }
            "connect_edges" => EdgeTool::ConnectEdges { edges: edges()?, cuts: a.count("cuts")? },
            "edge_split" => EdgeTool::EdgeSplit { edges: edges()? },
            "rip_vertices" => EdgeTool::RipVertices { vertices: a.vertices("vertices")? },
            "unsubdivide" => EdgeTool::Unsubdivide { levels: a.count("levels")? },
            "target_weld" => EdgeTool::TargetWeld {
                from: VertexId(a.id("from", Kind::Vertex)?),
                to: VertexId(a.id("to", Kind::Vertex)?),
            },
            "spin" => EdgeTool::Spin {
                edges: edges()?,
                center: a.point("center")?,
                axis: a.point("axis")?,
                degrees: a.number("degrees")?,
                steps: a.count("steps")?,
            },
            "screw" => EdgeTool::Screw {
                edges: edges()?,
                center: a.point("center")?,
                axis: a.point("axis")?,
                turns: a.number("turns")?,
                steps: a.count("steps")?,
                height: a.number("height")?,
            },
            "grid_fill" => EdgeTool::GridFill {
                edge: EdgeId(a.id("edge", Kind::Edge)?),
                span: a.count("span")?,
            },
            "bridge_loops" => EdgeTool::BridgeLoops {
                edges: edges()?,
                segments: a.count("segments")?,
                twist: a.count("twist")?,
            },
            "mark_sharp" => EdgeTool::MarkSharp { edges: edges()? },
            "clear_sharp" => EdgeTool::ClearSharp { edges: edges()? },
            "mark_seam" => EdgeTool::MarkSeam { edges: edges()? },
            "clear_seam" => EdgeTool::ClearSeam { edges: edges()? },
            "crease" => EdgeTool::Crease { edges: edges()?, weight: a.number("weight")? },
            other => unreachable!("edge command `{other}` is listed but not built"),
        })
    }

    fn write_params(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let edges = |f: &mut fmt::Formatter<'_>, edges: &[EdgeId]| {
            f.write_str(" edges=")?;
            write_ids(f, edges)
        };
        match self {
            EdgeTool::SubdivideEdges { edges: e, cuts }
            | EdgeTool::ConnectEdges { edges: e, cuts } => {
                edges(f, e)?;
                write!(f, " cuts={cuts}")
            }
            EdgeTool::OffsetEdgeLoop { edges: e, fraction } => {
                edges(f, e)?;
                write!(f, " fraction={fraction}")
            }
            EdgeTool::EdgeSplit { edges: e }
            | EdgeTool::MarkSharp { edges: e }
            | EdgeTool::ClearSharp { edges: e }
            | EdgeTool::MarkSeam { edges: e }
            | EdgeTool::ClearSeam { edges: e } => edges(f, e),
            EdgeTool::RipVertices { vertices } => {
                f.write_str(" vertices=")?;
                write_ids(f, vertices)
            }
            EdgeTool::Unsubdivide { levels } => write!(f, " levels={levels}"),
            EdgeTool::TargetWeld { from, to } => write!(f, " from={from} to={to}"),
            EdgeTool::Spin { edges: e, center, axis, degrees, steps } => {
                edges(f, e)?;
                f.write_str(" center=")?;
                write_point(f, center)?;
                f.write_str(" axis=")?;
                write_point(f, axis)?;
                write!(f, " degrees={degrees} steps={steps}")
            }
            EdgeTool::Screw { edges: e, center, axis, turns, steps, height } => {
                edges(f, e)?;
                f.write_str(" center=")?;
                write_point(f, center)?;
                f.write_str(" axis=")?;
                write_point(f, axis)?;
                write!(f, " turns={turns} steps={steps} height={height}")
            }
            EdgeTool::GridFill { edge, span } => write!(f, " edge={edge} span={span}"),
            EdgeTool::BridgeLoops { edges: e, segments, twist } => {
                edges(f, e)?;
                write!(f, " segments={segments} twist={twist}")
            }
            EdgeTool::Crease { edges: e, weight } => {
                edges(f, e)?;
                write!(f, " weight={weight}")
            }
        }
    }

    /// The marking tools change marks only: ids stay. `None` for the others.
    fn mark(&self, mesh: &mut Mesh) -> Option<Result<(), OpError>> {
        use crate::edges::set_marks;
        Some(match self {
            EdgeTool::MarkSharp { edges } => set_marks(mesh, edges, |m| m.sharp = true),
            EdgeTool::ClearSharp { edges } => set_marks(mesh, edges, |m| m.sharp = false),
            EdgeTool::MarkSeam { edges } => set_marks(mesh, edges, |m| m.seam = true),
            EdgeTool::ClearSeam { edges } => set_marks(mesh, edges, |m| m.seam = false),
            EdgeTool::Crease { edges, weight } => {
                if !(0.0..=1.0).contains(weight) {
                    return Some(Err(OpError::new("bad_value", "weight must be 0 to 1")));
                }
                let w = *weight;
                set_marks(mesh, edges, |m| m.crease = w)
            }
            _ => return None,
        })
    }

    /// The tools that rebuild the mesh. `None` for the marking tools.
    fn model(&self, mesh: &Mesh) -> Option<Result<Mesh, OpError>> {
        use crate::edges;
        let f = |v: f32| f64::from(v);
        let p = |v: &[f32; 3]| v.map(f64::from);
        Some(match self {
            EdgeTool::SubdivideEdges { edges: e, cuts } => edges::subdivide_edges(mesh, e, *cuts),
            EdgeTool::OffsetEdgeLoop { edges: e, fraction } => {
                edges::offset_edge_loop(mesh, e, f(*fraction))
            }
            EdgeTool::ConnectEdges { edges: e, cuts } => edges::connect_edges(mesh, e, *cuts),
            EdgeTool::EdgeSplit { edges: e } => edges::edge_split(mesh, e),
            EdgeTool::RipVertices { vertices } => edges::rip_vertices(mesh, vertices),
            EdgeTool::Unsubdivide { levels } => edges::unsubdivide(mesh, *levels),
            EdgeTool::TargetWeld { from, to } => edges::target_weld(mesh, *from, *to),
            EdgeTool::Spin { edges: e, center, axis, degrees, steps } => {
                edges::spin(mesh, e, p(center), p(axis), f(*degrees), *steps)
            }
            EdgeTool::Screw { edges: e, center, axis, turns, steps, height } => {
                edges::screw(mesh, e, p(center), p(axis), f(*turns), *steps, f(*height))
            }
            EdgeTool::GridFill { edge, span } => edges::grid_fill(mesh, *edge, *span),
            EdgeTool::BridgeLoops { edges: e, segments, twist } => {
                edges::bridge_loops(mesh, e, *segments, *twist)
            }
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube() -> Mesh {
        Mesh::from_text(
            "bhippi-mesh 1\nv 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 0 0 1\nv 1 0 1\nv 1 1 1\nv 0 1 1\n\
             f 0 3 2 1\nf 4 5 6 7\nf 0 1 5 4\nf 1 2 6 5\nf 2 3 7 6\nf 3 0 4 7\n",
        )
        .unwrap()
    }

    fn err(line: &str) -> CommandError {
        Command::parse(line).unwrap_err()
    }

    #[test]
    fn every_command_reads_back_from_its_own_text() {
        let all = [
            Command::AddVertex { position: [0.1, -2.5e-7, 3.0] },
            Command::MoveVertex { vertex: VertexId(4), position: [1.0, 2.0, 3.0] },
            Command::RemoveVertex { vertex: VertexId(9) },
            Command::AddFace { vertices: vec![VertexId(0), VertexId(1), VertexId(2)] },
            Command::RemoveFace { face: FaceId(2) },
            Command::SplitEdge { edge: EdgeId(3), position: [0.5, 0.0, 0.0] },
            Command::SplitFace { face: FaceId(1), from: VertexId(4), to: VertexId(6) },
            Command::JoinFaces { edge: EdgeId(12) },
            Command::Flip,
            Command::Plane { position: [0.0; 3], size: 2.5 },
            Command::Grid { position: [1.0, 0.0, 0.0], size: 2.0, columns: 3, rows: 4 },
            Command::Cube { position: [0.0, -1.0, 0.0], size: 0.1 },
            Command::Sphere { position: [0.0; 3], radius: 1.0, segments: 16, rings: 8 },
            Command::Cylinder { position: [0.0; 3], radius: 1.0, depth: 2.0, segments: 12 },
            Command::Cone { position: [0.0; 3], radius: 1.0, depth: 2.0, segments: 12 },
            Command::Torus {
                position: [0.0; 3],
                radius: 2.0,
                tube: 0.5,
                segments: 24,
                tube_segments: 12,
            },
            Command::Extrude { faces: vec![FaceId(1), FaceId(5)], distance: -0.25 },
            Command::Inset { faces: vec![FaceId(1)], fraction: 0.3 },
            Command::Bevel { edges: vec![EdgeId(0), EdgeId(7)], width: 1e-3 },
            Command::LoopCut { edge: EdgeId(6), fraction: 0.5 },
            Command::Knife { point: [0.0, 0.1, 0.0], normal: [1.0, 0.0, -1.0] },
            Command::Fill { edge: EdgeId(5) },
            Command::Bridge { from: EdgeId(5), to: EdgeId(9) },
            Command::Merge { vertices: vec![VertexId(4), VertexId(5)] },
            Command::MergeByDistance { distance: 1e-4 },
            Command::DissolveEdges { edges: vec![EdgeId(3)] },
            Command::DissolveVertices { vertices: vec![VertexId(0)] },
            Command::Mirror { axis: Axis::Y, merge: 0.001 },
            Command::Box { position: [0.0, 0.0, 0.45], size: [0.5, 0.4, 0.05] },
            Command::Pipe {
                path: vec![[0.0; 3], [0.0, 0.0, 1.0], [0.5, 0.0, 1.5]],
                radius: 0.05,
                segments: 8,
            },
            Command::Lathe {
                position: [0.0; 3],
                outline: vec![[0.0, 0.0], [0.3, 0.1], [0.0, 1.0]],
                segments: 16,
            },
            Command::RemoveFaces { faces: vec![FaceId(1), FaceId(2)] },
            Command::MoveFaces { faces: vec![FaceId(1), FaceId(2)], by: [0.1, 0.0, -1.5] },
            Command::TurnFaces { faces: vec![FaceId(1)], axis: Axis::X, degrees: 90.0 },
            Command::ScaleFaces { faces: vec![FaceId(1)], factor: [0.5, 0.5, 1.0] },
            Command::Bone {
                index: 0,
                label: "arm".into(),
                parent: 0,
                head: [0.; 3],
                tail: [1.; 3],
            },
            Command::MirrorBone { index: 0, label: "arm".into(), parent: 0 },
            Command::BindWeights {},
            Command::PaintWeight { vertex: 0, index: 0, delta: 0.5 },
            Command::SmoothWeights { vertex: 0 },
            Command::MirrorWeights { vertex: 0 },
            Command::WeightPaint {
                vertices: vec![VertexId(0), VertexId(1)],
                index: 1,
                delta: 0.25,
            },
            Command::WeightSmooth { vertices: vec![VertexId(0), VertexId(1)] },
            Command::WeightMirror { vertices: vec![VertexId(0), VertexId(1)] },
            Command::Relief { stone: 0.1, wave: 0.0 },
            Command::MovePoints { vertices: vec![VertexId(1), VertexId(4)], by: [0.5, -1.0, 0.25] },
            Command::TurnPoints {
                vertices: vec![VertexId(1), VertexId(4)],
                center: [0.5, -1.0, 0.25],
                axis: [0.5, -1.0, 0.25],
                degrees: 0.2,
            },
            Command::ScalePoints {
                vertices: vec![VertexId(1), VertexId(4)],
                center: [0.5, -1.0, 0.25],
                factor: [0.5, -1.0, 0.25],
            },
            Command::AveragePoints { vertices: vec![VertexId(1), VertexId(4)], strength: 0.2 },
            Command::SoftMovePoints {
                vertices: vec![VertexId(1)],
                by: [0.0, 0.5, -1.0],
                soft: SoftArgs {
                    radius: 0.75,
                    falloff: soft::Falloff::Sharp,
                    symmetry: Some(Axis::X),
                },
            },
            Command::SoftTurnPoints {
                vertices: vec![VertexId(2)],
                center: [0.0; 3],
                axis: [0.0, 0.0, 1.0],
                degrees: 30.0,
                soft: SoftArgs { radius: 0.0, falloff: soft::Falloff::Smooth, symmetry: None },
            },
            Command::SoftScalePoints {
                vertices: vec![VertexId(3)],
                center: [0.0; 3],
                factor: [2.0, 1.0, 1.0],
                soft: SoftArgs {
                    radius: 1.5,
                    falloff: soft::Falloff::Constant,
                    symmetry: Some(Axis::Z),
                },
            },
            Command::SpherePoints { vertices: vec![VertexId(1), VertexId(4)], strength: 0.5 },
            Command::PushPoints { vertices: vec![VertexId(1)], distance: -0.1 },
            Command::PullPoints { vertices: vec![VertexId(1), VertexId(2)], distance: 0.3 },
            Command::SmoothPoints { vertices: vec![VertexId(1)], strength: 0.5, repeat: 3 },
            Command::RandomizePoints { vertices: vec![VertexId(1)], amount: 0.05, seed: 9 },
            Command::MergeNear { vertices: vec![VertexId(1), VertexId(4)], distance: 0.2 },
            Command::CollapseEdges { edges: vec![EdgeId(1), EdgeId(5)] },
            Command::DeleteVertices { vertices: vec![VertexId(1), VertexId(4)] },
            Command::DeleteEdges { edges: vec![EdgeId(1), EdgeId(5)] },
            Command::DetachFaces { faces: vec![FaceId(0), FaceId(2)] },
            Command::DuplicateFaces { faces: vec![FaceId(0), FaceId(2)], by: [0.5, -1.0, 0.25] },
            Command::FlipFaces { faces: vec![FaceId(0), FaceId(2)] },
            Command::ExtrudeEach { faces: vec![FaceId(0), FaceId(2)], distance: 0.2 },
            Command::PokeFaces { faces: vec![FaceId(0), FaceId(2)] },
            Command::TriangulateFaces { faces: vec![FaceId(0), FaceId(2)] },
            Command::DivideFaces { faces: vec![FaceId(0), FaceId(2)], levels: 2 },
            Command::Connect { vertices: vec![VertexId(1), VertexId(4)] },
            Command::ChamferVertices { vertices: vec![VertexId(1), VertexId(4)], fraction: 0.2 },
            Command::ExtrudeEdges { edges: vec![EdgeId(1), EdgeId(5)], by: [0.5, -1.0, 0.25] },
            Command::FillHoles { edges: vec![EdgeId(1), EdgeId(5)] },
            Command::BridgeEdges { edges: vec![EdgeId(1), EdgeId(5)] },
            Command::Subdivide { levels: 2 },
            Command::Union,
            Command::CutBox { position: [0.0; 3], size: [0.1, 0.2, 0.3] },
            Command::CutCylinder {
                position: [0.0; 3],
                axis: Axis::Z,
                radius: 0.1,
                depth: 2.0,
                segments: 24,
            },
            // G4.23.
            Command::Edge(EdgeTool::SubdivideEdges { edges: vec![EdgeId(1)], cuts: 3 }),
            Command::Edge(EdgeTool::OffsetEdgeLoop { edges: vec![EdgeId(1)], fraction: 0.25 }),
            Command::Edge(EdgeTool::ConnectEdges { edges: vec![EdgeId(1), EdgeId(5)], cuts: 2 }),
            Command::Edge(EdgeTool::EdgeSplit { edges: vec![EdgeId(1), EdgeId(5)] }),
            Command::Edge(EdgeTool::RipVertices { vertices: vec![VertexId(3)] }),
            Command::Edge(EdgeTool::Unsubdivide { levels: 1 }),
            Command::Edge(EdgeTool::TargetWeld { from: VertexId(1), to: VertexId(2) }),
            Command::Edge(EdgeTool::Spin {
                edges: vec![EdgeId(1)],
                center: [0.0, 0.5, 0.0],
                axis: [0.0, 0.0, 1.0],
                degrees: -90.0,
                steps: 8,
            }),
            Command::Edge(EdgeTool::Screw {
                edges: vec![EdgeId(1)],
                center: [0.0; 3],
                axis: [0.0, 0.0, 1.0],
                turns: 1.5,
                steps: 12,
                height: 0.25,
            }),
            Command::Edge(EdgeTool::GridFill { edge: EdgeId(4), span: 2 }),
            Command::Edge(EdgeTool::BridgeLoops {
                edges: vec![EdgeId(1), EdgeId(5)],
                segments: 3,
                twist: 1,
            }),
            Command::Edge(EdgeTool::MarkSharp { edges: vec![EdgeId(1)] }),
            Command::Edge(EdgeTool::ClearSharp { edges: vec![EdgeId(1)] }),
            Command::Edge(EdgeTool::MarkSeam { edges: vec![EdgeId(1)] }),
            Command::Edge(EdgeTool::ClearSeam { edges: vec![EdgeId(1)] }),
            Command::Edge(EdgeTool::Crease { edges: vec![EdgeId(1)], weight: 0.5 }),
            // ----- G4.22 cutting tools -----
            Command::LoopCuts { edge: EdgeId(6), count: 3, slide: -0.25 },
            Command::MultiCut { stops: vec![[3.0, 0.5], [7.0, 0.0]] },
            Command::KnifePath {
                points: vec![[0.0, 0.5, 0.0], [1.0, 0.5, 0.0]],
                view: [0.0, 0.0, 1.0],
                through: 1,
            },
            Command::Bisect { point: [0.0; 3], normal: [0.0, 0.0, 1.0], keep: 2, fill: 1 },
            Command::EdgeSlide { edges: vec![EdgeId(1), EdgeId(5)], amount: -0.5, even: 1 },
            Command::VertexSlide { vertex: VertexId(1), toward: VertexId(2), amount: 0.25 },
        ];
        // The stack's commands (G4.26), one of each.
        let all: Vec<Command> = all
            .into_iter()
            .chain(crate::stack_ops::STACK_COMMANDS.iter().map(|spec| {
                let line = crate::stack_ops::sample(spec.name);
                Command::parse(&line).unwrap_or_else(|e| panic!("{line}: {e}"))
            }))
            .chain(crate::rig_ops::POSE_COMMANDS.iter().map(|spec| {
                let line = crate::rig_ops::sample(spec.name);
                Command::parse(&line).unwrap_or_else(|e| panic!("{line}: {e}"))
            }))
            .collect();
        // One of each: a new command without a test here fails this line.
        assert_eq!(all.len(), all_commands().count());
        for c in all {
            let text = c.to_string();
            let back = Command::parse(&text).unwrap_or_else(|e| panic!("{text}: {e}"));
            assert_eq!(back, c, "{text}");
            assert_eq!(back.to_string(), text);
            assert!(spec(c.name()).is_some());
        }
    }

    #[test]
    fn text_may_be_spaced_freely() {
        let c = Command::parse("  split_edge   position=[ 0.5 ,0,  0 ]  edge=3 ").unwrap();
        assert_eq!(c, Command::SplitEdge { edge: EdgeId(3), position: [0.5, 0.0, 0.0] });
        assert_eq!(
            Command::parse("add_face vertices=[0 1 2]").unwrap().to_string(),
            "add_face vertices=[0, 1, 2]"
        );
    }

    #[test]
    fn a_misspelled_command_or_parameter_gets_did_you_mean() {
        let e = err("split_egde edge=3 position=[0,0,0]");
        assert_eq!(e.code, "unknown_command");
        assert_eq!(e.did_you_mean, ["split_edge"]);
        let e = err("split_edge egde=3 position=[0,0,0]");
        assert_eq!((e.code, e.location.as_str()), ("unknown_parameter", "split_edge.egde"));
        assert_eq!(e.did_you_mean, ["edge"]);
        assert!(e.fix.contains("edge, position"), "{}", e.fix);
        let e = err("lattice edges=[1] width=0.1");
        assert_eq!(e.code, "unknown_command");
        assert!(e.did_you_mean.is_empty());
        assert_eq!(err("flip all=1").code, "unknown_parameter");
    }

    #[test]
    fn wrong_types_and_ranges_are_named_with_the_parameter() {
        let e = err("split_edge edge=three position=[0,0,0]");
        assert_eq!((e.code, e.location.as_str()), ("wrong_type", "split_edge.edge"));
        assert!(e.message.contains("three") && e.message.contains("edge id"), "{}", e.message);
        assert_eq!(err("split_edge edge=1.5 position=[0,0,0]").code, "wrong_type");
        assert_eq!(err("split_edge edge=-1 position=[0,0,0]").code, "wrong_type");
        assert_eq!(err("split_edge edge=[1] position=[0,0,0]").code, "wrong_type");
        assert_eq!(err("split_edge edge=99999999999 position=[0,0,0]").code, "out_of_range");
        assert_eq!(err("split_edge edge=1 position=[0,0]").code, "wrong_type");
        assert_eq!(err("split_edge edge=1 position=4").code, "wrong_type");
        assert_eq!(err("split_edge edge=1 position=[0,x,0]").code, "wrong_type");
        let e = err("add_vertex position=[0, inf, 0]");
        assert_eq!((e.code, e.location.as_str()), ("out_of_range", "add_vertex.position"));
        assert_eq!(err("add_vertex position=[0, 1e60, 0]").code, "out_of_range");
        assert_eq!(err("add_vertex position=[0, nan, 0]").code, "out_of_range");
        assert_eq!(err("add_face vertices=[0, 1, b]").code, "wrong_type");
        assert_eq!(err("add_face vertices=3").code, "wrong_type");
        let e = err("split_edge edge=1");
        assert_eq!((e.code, e.location.as_str()), ("missing_parameter", "split_edge.position"));
        assert_eq!(err("remove_face face=1 face=2").code, "repeated_parameter");
    }

    #[test]
    fn text_that_is_not_a_command_is_refused() {
        for line in [
            "",
            "=3",
            "split_edge edge",
            "split_edge edge=",
            "add_face vertices=[0, 1",
            "add_face vertices=[[0]]",
            "flip ]=3",
        ] {
            assert_eq!(err(line).code, "bad_command_text", "{line:?}");
        }
    }

    #[test]
    fn an_unknown_element_is_refused_and_the_mesh_is_unchanged() {
        let mut m = cube();
        let before = m.clone();
        let e = Command::parse("split_edge edge=40 position=[0,0,0]")
            .unwrap()
            .apply(&mut m)
            .unwrap_err();
        assert_eq!((e.code, e.location.as_str()), ("missing_element", "split_edge.edge"));
        assert!(e.message.contains("40") && !e.fix.is_empty());
        let e = Command::parse("add_face vertices=[0, 1, 77]").unwrap().apply(&mut m).unwrap_err();
        assert_eq!((e.code, e.location.as_str()), ("missing_element", "add_face.vertices"));
        let e = Command::parse("add_face vertices=[0, 2, 5]").unwrap().apply(&mut m).unwrap_err();
        assert_eq!(e.code, "non_manifold_vertex");
        let e = Command::parse("remove_vertex vertex=0").unwrap().apply(&mut m).unwrap_err();
        assert_eq!(e.code, "vertex_in_use");
        assert_eq!(m, before);
        assert_eq!(e.clone().at_step(3).location, "step 3: remove_vertex");
    }

    #[test]
    fn a_dry_run_reports_the_change_and_changes_nothing() {
        let m = cube();
        let before = m.clone();
        let cut = Command::parse("split_face face=1 from=4 to=6").unwrap();
        let would = cut.dry_run(&m).unwrap();
        assert_eq!(m, before);
        assert_eq!((would.vertices, would.edges, would.faces), ((8, 8), (12, 13), (6, 7)));
        assert_eq!(
            (would.new_edges.as_slice(), would.new_faces.as_slice()),
            (&[EdgeId(12)][..], &[FaceId(6)][..])
        );
        assert_eq!(would.to_string(), "vertices 8, edges 12 → 13, faces 6 → 7");
        // The real run reports the same.
        let mut real = m.clone();
        assert_eq!(cut.apply(&mut real).unwrap(), would);
        assert!(real.validate().is_empty());
        // A dry run of a bad command gives the same error as running it.
        let bad = Command::parse("join_faces edge=99").unwrap();
        assert_eq!(bad.dry_run(&m).unwrap_err(), bad.apply(&mut real.clone()).unwrap_err());
    }

    #[test]
    fn changes_count_what_was_made_removed_and_moved() {
        let mut m = cube();
        let c = Command::parse("remove_face face=1").unwrap().apply(&mut m).unwrap();
        assert_eq!((c.removed_faces, c.removed_edges, c.removed_vertices), (1, 0, 0));
        let c = Command::parse("split_edge edge=0 position=[0, 0.5, 0]")
            .unwrap()
            .apply(&mut m)
            .unwrap();
        assert_eq!((c.new_vertices.as_slice(), c.new_edges.len()), (&[VertexId(8)][..], 1));
        let c = Command::parse("move_vertex vertex=8 position=[0, 0.5, -1]")
            .unwrap()
            .apply(&mut m)
            .unwrap();
        assert_eq!(c.moved_vertices, [VertexId(8)]);
        assert_eq!(m.position(VertexId(8)), Some([0.0, 0.5, -1.0]));
        let c = Command::Flip.apply(&mut m).unwrap();
        assert!(c.flipped);
        let c = Command::parse("add_vertex position=[9, 9, 9]").unwrap().apply(&mut m).unwrap();
        let lone = c.new_vertices[0];
        let c = Command::RemoveVertex { vertex: lone }.apply(&mut m).unwrap();
        assert_eq!(c.removed_vertices, 1);
        assert!(m.validate().is_empty());
    }
}
