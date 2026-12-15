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

use crate::mesh::{EdgeId, FaceId, KernelError, Mesh, VertexId};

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
    fn new(code: &'static str, location: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code,
            location: location.into(),
            message: message.into(),
            did_you_mean: Vec::new(),
            fix: String::new(),
        }
    }

    fn fix(mut self, fix: impl Into<String>) -> Self {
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
];

/// The command with this name.
pub fn spec(name: &str) -> Option<&'static Spec> {
    COMMANDS.iter().find(|s| s.name == name)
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
    AddVertex { position: [f32; 3] },
    MoveVertex { vertex: VertexId, position: [f32; 3] },
    RemoveVertex { vertex: VertexId },
    AddFace { vertices: Vec<VertexId> },
    RemoveFace { face: FaceId },
    SplitEdge { edge: EdgeId, position: [f32; 3] },
    SplitFace { face: FaceId, from: VertexId, to: VertexId },
    JoinFaces { edge: EdgeId },
    Flip,
}

/// The arguments of one call, checked against the command's parameters.
struct Args<'a> {
    spec: &'static Spec,
    call: &'a Call,
}

impl Args<'_> {
    fn at(&self, param: &str) -> String {
        format!("{}.{param}", self.spec.name)
    }

    fn value(&self, param: &str) -> &Value {
        // `check` has made sure every parameter is there exactly once.
        &self.call.args.iter().find(|(k, _)| k == param).expect("checked parameter").1
    }

    fn wrong_type(&self, param: &str, kind: Kind, got: &str) -> CommandError {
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

    fn out_of_range(&self, param: &str, got: &str) -> CommandError {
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

    fn point(&self, param: &str) -> Result<[f32; 3], CommandError> {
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

    fn vertices(&self, param: &str) -> Result<Vec<VertexId>, CommandError> {
        match self.value(param) {
            Value::List(items) => {
                items.iter().map(|w| self.id_word(param, Kind::Vertices, w).map(VertexId)).collect()
            }
            Value::Word(w) => Err(self.wrong_type(param, Kind::Vertices, w)),
        }
    }
}

fn write_point(f: &mut fmt::Formatter<'_>, p: &[f32; 3]) -> fmt::Result {
    write!(f, "[{}, {}, {}]", p[0], p[1], p[2])
}

/// The canonical text: reading it back gives the same command, and writing
/// that gives the same bytes.
impl fmt::Display for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())?;
        match self {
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
                f.write_str(" vertices=[")?;
                for (i, v) in vertices.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{v}")?;
                }
                f.write_str("]")
            }
            Command::RemoveFace { face } => write!(f, " face={face}"),
            Command::SplitEdge { edge, position } => {
                write!(f, " edge={edge} position=")?;
                write_point(f, position)
            }
            Command::SplitFace { face, from, to } => write!(f, " face={face} from={from} to={to}"),
            Command::JoinFaces { edge } => write!(f, " edge={edge}"),
            Command::Flip => Ok(()),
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
            .suggest(did_you_mean(&call.name, COMMANDS.iter().map(|s| s.name)))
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

    /// Runs the command. On an error the mesh is unchanged.
    pub fn apply(&self, mesh: &mut Mesh) -> Result<Change, CommandError> {
        let before = (mesh.vertex_count(), mesh.edge_count(), mesh.face_count());
        let slots = (mesh.vertex_slots(), mesh.edge_slots(), mesh.face_slots());
        let mut change = Change::default();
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
            Command::SplitEdge { edge, position } => mesh.split_edge(*edge, *position).map(|_| ()),
            Command::SplitFace { face, from, to } => mesh.split_face(*face, *from, *to).map(|_| ()),
            Command::JoinFaces { edge } => mesh.join_faces(*edge).map(|_| ()),
            Command::Flip => {
                mesh.flip();
                change.flipped = true;
                Ok(())
            }
        };
        done.map_err(|e| self.refused(e))?;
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
        ];
        // One of each: a new command without a test here fails this line.
        assert_eq!(all.len(), COMMANDS.len());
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
        let e = err("bevel edges=[1] width=0.1");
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
