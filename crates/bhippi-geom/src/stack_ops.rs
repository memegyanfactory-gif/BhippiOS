//! The commands that keep a model's modifier stack (G4.26) and the two that
//! bring whole parts in (join and separate): `modifier_<name>` adds a
//! modifier or changes one's values, `modifier_move`, `modifier_switch`,
//! `modifier_remove` and `modifier_apply` arrange it, `add_part` adds
//! points and faces in one line and `set_shape` puts a new shape in place
//! of the old one. They live in the same command list as every other edit,
//! so the stack is saved with the model, undone and replayed like it.

use std::collections::HashMap;
use std::fmt;

use crate::command::{Call, Change, CommandError, Kind, Param, Spec, Value};
use crate::mesh::{FaceId, Mesh, VertexId};
use crate::modifier::{Layer, Modifier};

const fn p(name: &'static str, kind: Kind, about: &'static str) -> Param {
    Param { name, kind, about }
}

const AT: Param = p("at", Kind::Count, "The modifier's place in the stack, from 0 at the top");

/// The stack's commands, in the order the docs list them.
pub const STACK_COMMANDS: &[Spec] = &[
    Spec {
        name: "modifier_mirror",
        about: "Stack: mirrors the model across a plane through the origin; at= the stack's length adds one, a smaller at= changes that one.",
        params: &[
            AT,
            p("axis", Kind::Axis, "The axis the mirror plane faces"),
            p("merge", Kind::Number, "Points closer than this to the plane join"),
        ],
    },
    Spec {
        name: "modifier_array",
        about: "Stack: copies of the model in a row.",
        params: &[
            AT,
            p("count", Kind::Count, "How many, 1 to 10000"),
            p("offset", Kind::Point, "From one copy to the next"),
            p("merge", Kind::Number, "Points of neighbouring copies closer than this join"),
        ],
    },
    Spec {
        name: "modifier_solidify",
        about: "Stack: gives a surface thickness (inwards; below 0 outwards).",
        params: &[AT, p("thickness", Kind::Number, "How thick, not 0")],
    },
    Spec {
        name: "modifier_subdivision",
        about: "Stack: smooths the model (Catmull-Clark).",
        params: &[AT, p("levels", Kind::Count, "How often, 0 to 6")],
    },
    Spec {
        name: "modifier_bevel",
        about: "Stack: bevels every edge.",
        params: &[AT, p("width", Kind::Number, "How wide, above 0")],
    },
    Spec {
        name: "modifier_boolean",
        about: "Stack: union, difference or intersection with another model asset of the project.",
        params: &[
            AT,
            p("op", Kind::Word, "union, difference or intersection"),
            p("object", Kind::Word, "The other model's name, as in assets/models/<name>.model.txt"),
        ],
    },
    Spec {
        name: "modifier_decimate",
        about: "Stack: fewer triangles where the shape needs them least.",
        params: &[AT, p("ratio", Kind::Number, "How much to keep, above 0 and at most 1")],
    },
    Spec {
        name: "modifier_triangulate",
        about: "Stack: every face cut into triangles.",
        params: &[AT],
    },
    Spec {
        name: "modifier_wireframe",
        about: "Stack: every face becomes a frame of bars.",
        params: &[AT, p("thickness", Kind::Number, "How wide and deep the bars are, above 0")],
    },
    Spec {
        name: "modifier_screw",
        about: "Stack: sweeps an open profile round an axis through the origin (a lathe, or a spring with a height).",
        params: &[
            AT,
            p("axis", Kind::Axis, "The axis it turns round"),
            p("degrees", Kind::Number, "How far it turns, up to 3600 either way"),
            p("steps", Kind::Count, "Segments over the whole sweep, 1 to 1024"),
            p("height", Kind::Number, "How far it rises along the axis over the whole sweep"),
        ],
    },
    Spec {
        name: "modifier_displace",
        about: "Stack: moves points along their normals by a smooth noise.",
        params: &[
            AT,
            p("strength", Kind::Number, "How far at most"),
            p("size", Kind::Number, "How wide the bumps are, above 0"),
            p("seed", Kind::Count, "Another seed gives other bumps"),
        ],
    },
    Spec {
        name: "modifier_weld",
        about: "Stack: joins points closer than a distance.",
        params: &[AT, p("distance", Kind::Number, "0 or more")],
    },
    Spec {
        name: "modifier_shrinkwrap",
        about: "Stack: moves every point onto the nearest place of another model asset's surface.",
        params: &[
            AT,
            p("object", Kind::Word, "The other model's name"),
            p("offset", Kind::Number, "How far out from that surface"),
        ],
    },
    Spec {
        name: "modifier_move",
        about: "Stack: moves a modifier to another place; the others close up.",
        params: &[p("from", Kind::Count, "Its place now"), p("to", Kind::Count, "Its new place")],
    },
    Spec {
        name: "modifier_switch",
        about: "Stack: switches a modifier off (on=0) or on (on=1) without losing its values.",
        params: &[AT, p("on", Kind::Count, "1 for on, 0 for off")],
    },
    Spec { name: "modifier_remove", about: "Stack: takes a modifier out.", params: &[AT] },
    Spec {
        name: "modifier_apply",
        about: "Stack: makes one modifier part of the mesh and takes it out of the stack. Boolean and shrinkwrap read another model, so the editor writes their result with set_shape.",
        params: &[AT],
    },
    Spec {
        name: "add_part",
        about: "Adds points and faces in one step (join): sizes gives each face's corner count, corners the point numbers of all faces one after another.",
        params: &[
            p("points", Kind::Points, "The new points"),
            p("sizes", Kind::Counts, "Corners of each face"),
            p("corners", Kind::Counts, "Point numbers (from 0 in points) of every face in turn"),
        ],
    },
    Spec {
        name: "set_shape",
        about: "Puts this shape in place of the whole mesh, keeping the stack: written by the editor when it applies a boolean or shrinkwrap.",
        params: &[
            p("points", Kind::Points, "The points"),
            p("sizes", Kind::Counts, "Corners of each face"),
            p("corners", Kind::Counts, "Point numbers of every face in turn"),
        ],
    },
];

/// Points and faces written out flat, for `add_part` and `set_shape`.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub points: Vec<[f32; 3]>,
    pub sizes: Vec<u32>,
    pub corners: Vec<u32>,
}

impl Part {
    /// The live vertices and faces of a mesh (ids not kept).
    pub fn of(mesh: &Mesh) -> Self {
        let mut number = vec![u32::MAX; mesh.vertex_slots()];
        let mut points = Vec::with_capacity(mesh.vertex_count());
        for v in mesh.vertices() {
            number[v.index()] = points.len() as u32;
            points.push(mesh.position(v).expect("live vertex"));
        }
        let (mut sizes, mut corners) = (Vec::new(), Vec::new());
        for f in mesh.faces() {
            let before = corners.len();
            corners.extend(mesh.face_vertices(f).map(|v| number[v.index()]));
            sizes.push((corners.len() - before) as u32);
        }
        Self { points, sizes, corners }
    }

    /// Only these faces, and the points they use.
    pub fn of_faces(mesh: &Mesh, faces: &[FaceId]) -> Self {
        let mut number = vec![u32::MAX; mesh.vertex_slots()];
        let mut points = Vec::new();
        let (mut sizes, mut corners) = (Vec::new(), Vec::new());
        for &f in faces.iter().filter(|f| mesh.has_face(**f)) {
            let before = corners.len();
            for v in mesh.face_vertices(f) {
                if number[v.index()] == u32::MAX {
                    number[v.index()] = points.len() as u32;
                    points.push(mesh.position(v).expect("live vertex"));
                }
                corners.push(number[v.index()]);
            }
            sizes.push((corners.len() - before) as u32);
        }
        Self { points, sizes, corners }
    }

    fn faces(&self) -> Result<Vec<Vec<u32>>, String> {
        let total: u64 = self.sizes.iter().map(|&s| u64::from(s)).sum();
        if total != self.corners.len() as u64 {
            return Err(format!(
                "the sizes add up to {total} corners but {} are listed",
                self.corners.len()
            ));
        }
        if let Some(c) = self.corners.iter().find(|&&c| c as usize >= self.points.len()) {
            return Err(format!("corner {c} is not one of the {} points", self.points.len()));
        }
        let mut at = 0;
        Ok(self
            .sizes
            .iter()
            .map(|&s| {
                let f = self.corners[at..at + s as usize].to_vec();
                at += s as usize;
                f
            })
            .collect())
    }

    fn write(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let list = |f: &mut fmt::Formatter<'_>, items: &mut dyn Iterator<Item = String>| {
            f.write_str("[")?;
            for (i, v) in items.enumerate() {
                if i > 0 {
                    f.write_str(", ")?;
                }
                f.write_str(&v)?;
            }
            f.write_str("]")
        };
        f.write_str(" points=")?;
        list(f, &mut self.points.iter().flatten().map(|v| v.to_string()))?;
        f.write_str(" sizes=")?;
        list(f, &mut self.sizes.iter().map(u32::to_string))?;
        f.write_str(" corners=")?;
        list(f, &mut self.corners.iter().map(u32::to_string))
    }
}

/// One change of the stack, or a whole part brought in.
#[derive(Debug, Clone, PartialEq)]
pub enum StackOp {
    /// Adds a modifier at the end (`at` is the stack's length) or changes
    /// the one at `at`, keeping whether it is on.
    Set {
        at: u32,
        modifier: Modifier,
    },
    Move {
        from: u32,
        to: u32,
    },
    Switch {
        at: u32,
        on: bool,
    },
    Remove {
        at: u32,
    },
    Apply {
        at: u32,
    },
    AddPart(Part),
    SetShape(Part),
}

/// Whether a command name is one of the stack's.
pub fn owns(name: &str) -> bool {
    STACK_COMMANDS.iter().any(|s| s.name == name)
}

fn wrong(spec: &Spec, param: &str, kind: Kind, got: &str) -> CommandError {
    CommandError::new(
        "wrong_type",
        format!("{}.{param}", spec.name),
        format!("`{param}` must be {}; got `{got}`.", kind.written()),
    )
    .fix(format!("Give {}.", kind.written()))
}

fn shown(v: &Value) -> String {
    match v {
        Value::Word(w) => w.clone(),
        Value::List(l) => format!("[{}]", l.join(", ")),
    }
}

impl StackOp {
    pub fn name(&self) -> &'static str {
        match self {
            StackOp::Set { modifier, .. } => match modifier {
                Modifier::Mirror { .. } => "modifier_mirror",
                Modifier::Array { .. } => "modifier_array",
                Modifier::Solidify { .. } => "modifier_solidify",
                Modifier::Subdivision { .. } => "modifier_subdivision",
                Modifier::Bevel { .. } => "modifier_bevel",
                Modifier::Boolean { .. } => "modifier_boolean",
                Modifier::Decimate { .. } => "modifier_decimate",
                Modifier::Triangulate => "modifier_triangulate",
                Modifier::Wireframe { .. } => "modifier_wireframe",
                Modifier::Screw { .. } => "modifier_screw",
                Modifier::Displace { .. } => "modifier_displace",
                Modifier::Weld { .. } => "modifier_weld",
                Modifier::Shrinkwrap { .. } => "modifier_shrinkwrap",
            },
            StackOp::Move { .. } => "modifier_move",
            StackOp::Switch { .. } => "modifier_switch",
            StackOp::Remove { .. } => "modifier_remove",
            StackOp::Apply { .. } => "modifier_apply",
            StackOp::AddPart(_) => "add_part",
            StackOp::SetShape(_) => "set_shape",
        }
    }

    /// Reads a call whose parameters [`crate::command::Command::from_call`]
    /// has already checked are known, given once and all there.
    pub(crate) fn read(spec: &'static Spec, call: &Call) -> Result<Self, CommandError> {
        let value = |k: &str| &call.args.iter().find(|(n, _)| n == k).expect("checked").1;
        let count = |k: &str| match value(k) {
            Value::Word(w) => w.parse::<u32>().map_err(|_| wrong(spec, k, Kind::Count, w)),
            v => Err(wrong(spec, k, Kind::Count, &shown(v))),
        };
        let numbers = |k: &str, kind: Kind| -> Result<Vec<f32>, CommandError> {
            let Value::List(items) = value(k) else {
                return Err(wrong(spec, k, kind, &shown(value(k))));
            };
            items
                .iter()
                .map(|w| {
                    w.parse::<f32>()
                        .ok()
                        .filter(|v| v.is_finite())
                        .ok_or_else(|| wrong(spec, k, kind, w))
                })
                .collect()
        };
        let counts = |k: &str| -> Result<Vec<u32>, CommandError> {
            let Value::List(items) = value(k) else {
                return Err(wrong(spec, k, Kind::Counts, &shown(value(k))));
            };
            items.iter().map(|w| w.parse().map_err(|_| wrong(spec, k, Kind::Counts, w))).collect()
        };
        let part = || -> Result<Part, CommandError> {
            let flat = numbers("points", Kind::Points)?;
            if !flat.len().is_multiple_of(3) {
                let got = format!("{} numbers", flat.len());
                return Err(wrong(spec, "points", Kind::Points, &got));
            }
            let points = flat.chunks(3).map(|c| [c[0], c[1], c[2]]).collect();
            Ok(Part { points, sizes: counts("sizes")?, corners: counts("corners")? })
        };
        match spec.name {
            "modifier_move" => return Ok(StackOp::Move { from: count("from")?, to: count("to")? }),
            "modifier_switch" => {
                let on = count("on")?;
                if on > 1 {
                    return Err(wrong(spec, "on", Kind::Count, &on.to_string())
                        .fix("Give 1 for on or 0 for off."));
                }
                return Ok(StackOp::Switch { at: count("at")?, on: on == 1 });
            }
            "modifier_remove" => return Ok(StackOp::Remove { at: count("at")? }),
            "modifier_apply" => return Ok(StackOp::Apply { at: count("at")? }),
            "add_part" => return Ok(StackOp::AddPart(part()?)),
            "set_shape" => return Ok(StackOp::SetShape(part()?)),
            _ => {}
        }
        // A modifier: each value's type first, so errors name the
        // parameter; then the modifier's own reading checks the rest.
        let at = count("at")?;
        let mut line = spec.name.trim_start_matches("modifier_").to_string();
        for param in spec.params.iter().filter(|p| p.name != "at") {
            let v = value(param.name);
            match param.kind {
                Kind::Number => {
                    let w = shown(v);
                    if !matches!(v, Value::Word(_))
                        || !w.parse::<f64>().is_ok_and(|n| n.is_finite())
                    {
                        return Err(wrong(spec, param.name, Kind::Number, &w));
                    }
                }
                Kind::Count => {
                    count(param.name)?;
                }
                Kind::Axis => {
                    if !matches!(v, Value::Word(w) if crate::ops::Axis::parse(w).is_some()) {
                        return Err(wrong(spec, param.name, Kind::Axis, &shown(v)));
                    }
                }
                Kind::Point => {
                    if numbers(param.name, Kind::Point)?.len() != 3 {
                        return Err(wrong(spec, param.name, Kind::Point, &shown(v)));
                    }
                }
                _ if param.name == "op" => {
                    let ops = ["union", "difference", "intersection"];
                    if !matches!(v, Value::Word(w) if ops.contains(&w.as_str())) {
                        return Err(wrong(spec, param.name, param.kind, &shown(v))
                            .fix("Give union, difference or intersection."));
                    }
                }
                _ => {
                    if !matches!(v, Value::Word(_)) {
                        return Err(wrong(spec, param.name, param.kind, &shown(v)));
                    }
                }
            }
            line.push_str(&format!(" {}={}", param.name, shown(v)));
        }
        let modifier = Modifier::parse(&line).map_err(|e| {
            CommandError::new(e.code, spec.name, format!("{}.", e.message))
                .fix("Check the value against the docs' list for this modifier.")
        })?;
        modifier.check().map_err(|e| {
            CommandError::new(e.code, spec.name, format!("{}.", e.message))
                .fix("Use a value inside the range the message gives.")
        })?;
        Ok(StackOp::Set { at, modifier })
    }

    /// Writes the parameters after the name.
    pub(crate) fn write_args(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StackOp::Set { at, modifier } => {
                write!(f, " at={at}")?;
                let text = modifier.to_string();
                match text.split_once(' ') {
                    Some((_, rest)) => write!(f, " {rest}"),
                    None => Ok(()),
                }
            }
            StackOp::Move { from, to } => write!(f, " from={from} to={to}"),
            StackOp::Switch { at, on } => write!(f, " at={at} on={}", u8::from(*on)),
            StackOp::Remove { at } | StackOp::Apply { at } => write!(f, " at={at}"),
            StackOp::AddPart(part) | StackOp::SetShape(part) => part.write(f),
        }
    }

    fn missing(&self, at: u32, len: usize, one_past: bool) -> CommandError {
        let last = if one_past { len } else { len.saturating_sub(1) };
        CommandError::new(
            "missing_modifier",
            format!("{}.at", self.name()),
            format!("There is no modifier at {at}; the stack has {len}."),
        )
        .fix(if len == 0 && !one_past {
            "Add a modifier first.".to_string()
        } else {
            format!("Use a place from 0 to {last}.")
        })
    }

    /// Whether it changes the faces, which a rig forbids once bones exist.
    pub(crate) fn changes_geometry(&self) -> bool {
        matches!(self, StackOp::Apply { .. } | StackOp::AddPart(_) | StackOp::SetShape(_))
    }

    /// Runs it. On an error the mesh is unchanged.
    pub(crate) fn apply(&self, mesh: &mut Mesh) -> Result<Change, CommandError> {
        let counts = (mesh.vertex_count(), mesh.edge_count(), mesh.face_count());
        let same = Change {
            vertices: (counts.0, counts.0),
            edges: (counts.1, counts.1),
            faces: (counts.2, counts.2),
            ..Change::default()
        };
        let len = mesh.modifiers.len();
        match self {
            StackOp::Set { at, modifier } => {
                let i = *at as usize;
                match i.cmp(&len) {
                    std::cmp::Ordering::Less => mesh.modifiers[i].modifier = modifier.clone(),
                    std::cmp::Ordering::Equal => {
                        mesh.modifiers.push(Layer { modifier: modifier.clone(), on: true })
                    }
                    std::cmp::Ordering::Greater => return Err(self.missing(*at, len, true)),
                }
                Ok(same)
            }
            StackOp::Move { from, to } => {
                for v in [*from, *to] {
                    if v as usize >= len {
                        return Err(self.missing(v, len, false));
                    }
                }
                let layer = mesh.modifiers.remove(*from as usize);
                mesh.modifiers.insert(*to as usize, layer);
                Ok(same)
            }
            StackOp::Switch { at, on } => {
                let layer =
                    mesh.modifiers.get_mut(*at as usize).ok_or(self.missing(*at, len, false))?;
                layer.on = *on;
                Ok(same)
            }
            StackOp::Remove { at } => {
                if *at as usize >= len {
                    return Err(self.missing(*at, len, false));
                }
                mesh.modifiers.remove(*at as usize);
                Ok(same)
            }
            StackOp::Apply { at } => {
                let layer =
                    mesh.modifiers.get(*at as usize).ok_or(self.missing(*at, len, false))?;
                if let Some(object) = layer.modifier.object() {
                    return Err(CommandError::new(
                        "needs_object",
                        format!("{}.at", self.name()),
                        format!(
                            "`{}` reads the model `{object}`, which a command list cannot open.",
                            layer.modifier.name()
                        ),
                    )
                    .fix("Apply it in the editor (it writes set_shape), or write set_shape with the result."));
                }
                let mut out = layer.modifier.apply(mesh, &HashMap::new()).map_err(|e| {
                    CommandError::new(e.code, self.name(), format!("{}.", e.message))
                        .fix("Change the modifier's values, or switch it off and apply later.")
                })?;
                let mut rest = std::mem::take(&mut mesh.modifiers);
                rest.remove(*at as usize);
                out.modifiers = rest;
                out.rig = std::mem::take(&mut mesh.rig);
                let before = counts;
                *mesh = out;
                Ok(Change {
                    vertices: (before.0, mesh.vertex_count()),
                    edges: (before.1, mesh.edge_count()),
                    faces: (before.2, mesh.face_count()),
                    rebuilt: true,
                    ..Change::default()
                })
            }
            StackOp::AddPart(part) => {
                let faces = part.faces().map_err(|why| self.bad_part(why))?;
                // Checked whole first, so a refused part changes nothing.
                let points: Vec<[f32; 3]> = part.points.clone();
                Mesh::build(&points, &faces).map_err(|e| self.bad_part(e.to_string()))?;
                let slots = (mesh.vertex_slots(), mesh.edge_slots(), mesh.face_slots());
                let ids: Vec<VertexId> = points.iter().map(|q| mesh.add_vertex(*q)).collect();
                for f in &faces {
                    let corners: Vec<VertexId> = f.iter().map(|&i| ids[i as usize]).collect();
                    mesh.add_face(&corners).expect("the part was built on its own");
                }
                let after = (mesh.vertex_count(), mesh.edge_count(), mesh.face_count());
                Ok(Change {
                    vertices: (counts.0, after.0),
                    edges: (counts.1, after.1),
                    faces: (counts.2, after.2),
                    new_vertices: (slots.0..mesh.vertex_slots())
                        .map(|i| VertexId(i as u32))
                        .collect(),
                    new_edges: (slots.1..mesh.edge_slots())
                        .map(|i| crate::mesh::EdgeId(i as u32))
                        .collect(),
                    new_faces: (slots.2..mesh.face_slots()).map(|i| FaceId(i as u32)).collect(),
                    ..Change::default()
                })
            }
            StackOp::SetShape(part) => {
                let faces = part.faces().map_err(|why| self.bad_part(why))?;
                let mut out =
                    Mesh::build(&part.points, &faces).map_err(|e| self.bad_part(e.to_string()))?;
                out.modifiers = std::mem::take(&mut mesh.modifiers);
                out.rig = std::mem::take(&mut mesh.rig);
                *mesh = out;
                Ok(Change {
                    vertices: (counts.0, mesh.vertex_count()),
                    edges: (counts.1, mesh.edge_count()),
                    faces: (counts.2, mesh.face_count()),
                    rebuilt: true,
                    ..Change::default()
                })
            }
        }
    }

    fn bad_part(&self, why: impl Into<String>) -> CommandError {
        CommandError::new("bad_part", self.name(), format!("The part is not sound: {}.", why.into()))
            .fix("List each face's corners counter-clockwise seen from outside, with sizes adding up to the corners.")
    }
}

/// A written example of each stack command, for the docs and the tests.
pub fn sample(name: &str) -> String {
    let rest = match name {
        "modifier_mirror" => "at=0 axis=x merge=0.001",
        "modifier_array" => "at=0 count=3 offset=[1.5, 0, 0] merge=0",
        "modifier_solidify" => "at=0 thickness=0.05",
        "modifier_subdivision" => "at=0 levels=2",
        "modifier_bevel" => "at=0 width=0.02",
        "modifier_boolean" => "at=0 op=difference object=hole",
        "modifier_decimate" => "at=0 ratio=0.5",
        "modifier_triangulate" => "at=0",
        "modifier_wireframe" => "at=0 thickness=0.02",
        "modifier_screw" => "at=0 axis=z degrees=360 steps=32 height=0",
        "modifier_displace" => "at=0 strength=0.05 size=0.3 seed=7",
        "modifier_weld" => "at=0 distance=0.0001",
        "modifier_shrinkwrap" => "at=0 object=rock offset=0.01",
        "modifier_move" => "from=1 to=0",
        "modifier_switch" => "at=0 on=0",
        "modifier_remove" => "at=0",
        "modifier_apply" => "at=0",
        "add_part" | "set_shape" => {
            "points=[0, 0, 0, 1, 0, 0, 1, 1, 0, 0, 1, 0] sizes=[4] corners=[0, 1, 2, 3]"
        }
        _ => "",
    };
    format!("{name} {rest}")
}
