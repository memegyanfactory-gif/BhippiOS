//! The mesh kernel (engine plan G3.1): a half-edge mesh of n-gons with open
//! borders and any number of separate shells. Every edit either succeeds and
//! leaves a mesh that passes [`Mesh::validate`], or fails with a
//! [`KernelError`] naming the element and leaves the mesh untouched.
//!
//! Layout, after the OpenMesh / pmp design (ideas, not code): flat arrays
//! indexed by id. An edge is two half-edges stored together, so the twin of
//! half-edge `h` is `h ^ 1` and its edge is `h / 2`. Removed elements leave
//! a tombstone, so ids stay stable while a command list runs.
//!
//! What it does not hold: an edge with three or more faces. A vertex where
//! two fans of faces meet only at that point (a bow-tie) can exist while a
//! mesh is being built and is reported by [`Mesh::pinched_vertices`].

use std::fmt;

const NONE: u32 = u32::MAX;

macro_rules! id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(pub u32);
        impl $name {
            pub fn index(self) -> usize {
                self.0 as usize
            }
        }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0)
            }
        }
    };
}

id!(
    /// A vertex.
    VertexId
);
id!(
    /// One side of an edge, pointing at a vertex.
    HalfEdgeId
);
id!(
    /// An edge (two half-edges).
    EdgeId
);
id!(
    /// A face: a loop of three or more half-edges.
    FaceId
);

impl HalfEdgeId {
    /// The other side of the same edge.
    pub fn twin(self) -> Self {
        Self(self.0 ^ 1)
    }
    pub fn edge(self) -> EdgeId {
        EdgeId(self.0 / 2)
    }
}

impl EdgeId {
    /// One of its two half-edges (`side` 0 or 1).
    pub fn half(self, side: u32) -> HalfEdgeId {
        HalfEdgeId(self.0 * 2 + (side & 1))
    }
}

/// Why an edit was refused. The mesh is unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KernelError {
    /// The element does not exist (never made, or removed).
    Missing { what: &'static str, id: u32 },
    /// A face needs at least three corners.
    TooFewCorners { given: usize },
    /// The same vertex twice in one face.
    RepeatedVertex { vertex: VertexId },
    /// The vertex is already surrounded by faces: one more would make it
    /// non-manifold.
    VertexFull { vertex: VertexId },
    /// The edge from `from` to `to` already has a face on this side: a third
    /// face on one edge, or two faces wound in opposite directions.
    EdgeFull { from: VertexId, to: VertexId },
    /// The faces around a shared vertex cannot be ordered to fit this face:
    /// it would close one fan of faces into a full ring while other fans
    /// still meet at the vertex.
    CannotLink { vertex: VertexId },
    /// The vertex is not a corner of the face.
    NotInFace { vertex: VertexId, face: FaceId },
    /// The two vertices are the same or already joined by an edge of the face.
    AlreadyJoined { a: VertexId, b: VertexId },
    /// The edge has no face on one side, so there is nothing to join.
    BorderEdge { edge: EdgeId },
    /// Removing the edge would leave a broken face (the two faces touch
    /// elsewhere too, or an end of the edge would be left dangling).
    WouldBreakFace { edge: EdgeId },
    /// The vertex still has edges.
    VertexInUse { vertex: VertexId },
    /// Faces meet at this vertex only at a point (a bow-tie).
    Pinched { vertex: VertexId },
    /// The text is not a mesh file.
    BadText { line: usize, why: String },
}

impl KernelError {
    /// A stable code for tools (§6.2 error format).
    pub fn code(&self) -> &'static str {
        match self {
            Self::Missing { .. } => "missing_element",
            Self::TooFewCorners { .. } => "too_few_corners",
            Self::RepeatedVertex { .. } => "repeated_vertex",
            Self::VertexFull { .. } => "non_manifold_vertex",
            Self::EdgeFull { .. } => "non_manifold_edge",
            Self::CannotLink { .. } => "cannot_link_faces",
            Self::NotInFace { .. } => "vertex_not_in_face",
            Self::AlreadyJoined { .. } => "already_joined",
            Self::BorderEdge { .. } => "border_edge",
            Self::WouldBreakFace { .. } => "would_break_face",
            Self::VertexInUse { .. } => "vertex_in_use",
            Self::Pinched { .. } => "pinched_vertex",
            Self::BadText { .. } => "bad_mesh_text",
        }
    }
}

impl fmt::Display for KernelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing { what, id } => write!(f, "There is no {what} {id}."),
            Self::TooFewCorners { given } => {
                write!(f, "A face needs at least 3 corners; {given} given.")
            }
            Self::RepeatedVertex { vertex } => {
                write!(f, "Vertex {vertex} is used twice in one face.")
            }
            Self::VertexFull { vertex } => write!(
                f,
                "Vertex {vertex} is already surrounded by faces; another face there would make it non-manifold."
            ),
            Self::EdgeFull { from, to } => write!(
                f,
                "The edge from vertex {from} to vertex {to} already has a face on this side (a third face on one edge, or a face wound the other way round)."
            ),
            Self::CannotLink { vertex } => {
                write!(f, "The faces around vertex {vertex} cannot be ordered to fit this face.")
            }
            Self::NotInFace { vertex, face } => {
                write!(f, "Vertex {vertex} is not a corner of face {face}.")
            }
            Self::AlreadyJoined { a, b } => {
                write!(f, "Vertices {a} and {b} are the same or already joined by an edge.")
            }
            Self::BorderEdge { edge } => {
                write!(f, "Edge {edge} has a face on one side only.")
            }
            Self::WouldBreakFace { edge } => {
                write!(f, "Removing edge {edge} would leave a broken face.")
            }
            Self::VertexInUse { vertex } => write!(f, "Vertex {vertex} still has edges."),
            Self::Pinched { vertex } => write!(
                f,
                "Faces meet at vertex {vertex} only at that point (a bow-tie); give each group of faces its own vertex."
            ),
            Self::BadText { line, why } => write!(f, "Line {line}: {why}"),
        }
    }
}

impl std::error::Error for KernelError {}

#[derive(Debug, Clone, PartialEq)]
struct Vert {
    pos: [f32; 3],
    /// An outgoing half-edge; a border one when the vertex is on a border.
    out: u32,
    alive: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct Half {
    to: u32,
    face: u32,
    next: u32,
    prev: u32,
}

#[derive(Debug, Clone, PartialEq)]
struct Face {
    half: u32,
    alive: bool,
}

/// A polygon mesh.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Mesh {
    pub rig: crate::rig::Rig,
    /// The modifier stack (G4.26): not geometry, so not in the text form;
    /// the `modifier_*` commands set it and the history replays them.
    pub modifiers: Vec<crate::modifier::Layer>,
    /// Sharp, seam and crease marks on edges (G4.23). Kept by the edits
    /// here that keep ids; [`crate::edges::carry_marks`] moves them onto a
    /// rebuilt mesh.
    pub marks: crate::edges::Marks,
    verts: Vec<Vert>,
    halfs: Vec<Half>,
    edge_alive: Vec<bool>,
    faces: Vec<Face>,
    live_verts: usize,
    live_edges: usize,
    live_faces: usize,
}

/// The half-edges of one loop (a face, or a border), in order.
pub struct Loop<'a> {
    mesh: &'a Mesh,
    start: u32,
    at: u32,
    left: usize,
}

impl Iterator for Loop<'_> {
    type Item = HalfEdgeId;
    fn next(&mut self) -> Option<HalfEdgeId> {
        if self.at == NONE || self.left == 0 {
            return None;
        }
        let h = self.at;
        self.left -= 1;
        let n = self.mesh.halfs[h as usize].next;
        self.at = if n == self.start { NONE } else { n };
        Some(HalfEdgeId(h))
    }
}

/// The half-edges leaving one vertex.
pub struct Outgoing<'a> {
    mesh: &'a Mesh,
    start: u32,
    at: u32,
    left: usize,
}

impl Iterator for Outgoing<'_> {
    type Item = HalfEdgeId;
    fn next(&mut self) -> Option<HalfEdgeId> {
        if self.at == NONE || self.left == 0 {
            return None;
        }
        let h = self.at;
        self.left -= 1;
        let n = self.mesh.halfs[h as usize].prev ^ 1;
        self.at = if n == self.start { NONE } else { n };
        Some(HalfEdgeId(h))
    }
}

/// Faces with up to this many corners are added without allocating.
const SMALL: usize = 8;

/// Half-edges to link, in order; the first ones on the stack.
struct Links {
    small: [(u32, u32); SMALL * 3],
    count: usize,
    more: Vec<(u32, u32)>,
}

impl Links {
    fn push(&mut self, link: (u32, u32)) {
        match self.small.get_mut(self.count) {
            Some(slot) => *slot = link,
            None => self.more.push(link),
        }
        self.count += 1;
    }
    fn all(self) -> impl Iterator<Item = (u32, u32)> {
        self.small.into_iter().take(self.count).chain(self.more)
    }
}

impl Mesh {
    pub fn new() -> Self {
        Self::default()
    }

    /// A mesh from points and faces (each a list of point indices, counter-
    /// clockwise seen from outside). Refuses input a manifold mesh cannot
    /// hold, naming the element: a third face on an edge, faces wound in
    /// opposite directions, or a vertex where faces meet only at a point.
    pub fn build(points: &[[f32; 3]], faces: &[Vec<u32>]) -> Result<Self, KernelError> {
        let mut m = Self::new();
        for p in points {
            m.add_vertex(*p);
        }
        for f in faces {
            let corners: Vec<VertexId> = f.iter().map(|&i| VertexId(i)).collect();
            m.add_face(&corners)?;
        }
        if let Some(&vertex) = m.pinched_vertices().first() {
            return Err(KernelError::Pinched { vertex });
        }
        Ok(m)
    }

    // ----- counts and lookups -----

    pub fn vertex_count(&self) -> usize {
        self.live_verts
    }
    pub fn edge_count(&self) -> usize {
        self.live_edges
    }
    pub fn face_count(&self) -> usize {
        self.live_faces
    }

    /// How many vertex ids were ever given out (live or removed): the next
    /// new vertex gets this id.
    pub fn vertex_slots(&self) -> usize {
        self.verts.len()
    }
    /// As [`Mesh::vertex_slots`], for edges.
    pub fn edge_slots(&self) -> usize {
        self.edge_alive.len()
    }
    /// As [`Mesh::vertex_slots`], for faces.
    pub fn face_slots(&self) -> usize {
        self.faces.len()
    }

    pub fn has_vertex(&self, v: VertexId) -> bool {
        self.verts.get(v.index()).is_some_and(|x| x.alive)
    }
    pub fn has_edge(&self, e: EdgeId) -> bool {
        self.edge_alive.get(e.index()).copied().unwrap_or(false)
    }
    pub fn has_face(&self, f: FaceId) -> bool {
        self.faces.get(f.index()).is_some_and(|x| x.alive)
    }

    pub fn vertices(&self) -> impl Iterator<Item = VertexId> + '_ {
        self.verts.iter().enumerate().filter(|(_, v)| v.alive).map(|(i, _)| VertexId(i as u32))
    }
    pub fn edges(&self) -> impl Iterator<Item = EdgeId> + '_ {
        self.edge_alive.iter().enumerate().filter(|(_, a)| **a).map(|(i, _)| EdgeId(i as u32))
    }
    pub fn faces(&self) -> impl Iterator<Item = FaceId> + '_ {
        self.faces.iter().enumerate().filter(|(_, f)| f.alive).map(|(i, _)| FaceId(i as u32))
    }

    fn need_vertex(&self, v: VertexId) -> Result<(), KernelError> {
        if self.has_vertex(v) {
            Ok(())
        } else {
            Err(KernelError::Missing { what: "vertex", id: v.0 })
        }
    }
    fn need_edge(&self, e: EdgeId) -> Result<(), KernelError> {
        if self.has_edge(e) { Ok(()) } else { Err(KernelError::Missing { what: "edge", id: e.0 }) }
    }
    fn need_face(&self, f: FaceId) -> Result<(), KernelError> {
        if self.has_face(f) { Ok(()) } else { Err(KernelError::Missing { what: "face", id: f.0 }) }
    }

    pub fn position(&self, v: VertexId) -> Option<[f32; 3]> {
        self.verts.get(v.index()).filter(|x| x.alive).map(|x| x.pos)
    }

    pub fn set_position(&mut self, v: VertexId, pos: [f32; 3]) -> Result<(), KernelError> {
        self.need_vertex(v)?;
        self.verts[v.index()].pos = pos;
        Ok(())
    }

    /// The vertex a half-edge points at.
    pub fn to(&self, h: HalfEdgeId) -> VertexId {
        VertexId(self.halfs[h.index()].to)
    }
    /// The vertex a half-edge starts from.
    pub fn from(&self, h: HalfEdgeId) -> VertexId {
        VertexId(self.halfs[h.index() ^ 1].to)
    }
    pub fn next(&self, h: HalfEdgeId) -> HalfEdgeId {
        HalfEdgeId(self.halfs[h.index()].next)
    }
    pub fn prev(&self, h: HalfEdgeId) -> HalfEdgeId {
        HalfEdgeId(self.halfs[h.index()].prev)
    }
    /// The face on this side; `None` on a border.
    pub fn face(&self, h: HalfEdgeId) -> Option<FaceId> {
        let f = self.halfs[h.index()].face;
        (f != NONE).then_some(FaceId(f))
    }
    pub fn is_border_half(&self, h: HalfEdgeId) -> bool {
        self.halfs[h.index()].face == NONE
    }
    pub fn is_border_edge(&self, e: EdgeId) -> bool {
        self.is_border_half(e.half(0)) || self.is_border_half(e.half(1))
    }
    /// The two ends of an edge.
    pub fn edge_vertices(&self, e: EdgeId) -> (VertexId, VertexId) {
        (self.from(e.half(0)), self.to(e.half(0)))
    }

    /// The half-edges around a face, starting so that the corners come out
    /// in the order the face was given.
    pub fn face_halfedges(&self, f: FaceId) -> Loop<'_> {
        let start = match self.faces.get(f.index()) {
            Some(x) if x.alive => self.halfs[x.half as usize].next,
            _ => NONE,
        };
        Loop { mesh: self, start, at: start, left: self.halfs.len() }
    }

    /// The corners of a face, in order.
    pub fn face_vertices(&self, f: FaceId) -> impl Iterator<Item = VertexId> + '_ {
        self.face_halfedges(f).map(|h| self.from(h))
    }

    /// The loop a half-edge belongs to (a face's, or a border's).
    pub fn loop_from(&self, h: HalfEdgeId) -> Loop<'_> {
        Loop { mesh: self, start: h.0, at: h.0, left: self.halfs.len() }
    }

    /// The half-edges leaving a vertex.
    pub fn outgoing(&self, v: VertexId) -> Outgoing<'_> {
        let start = self.verts.get(v.index()).filter(|x| x.alive).map_or(NONE, |x| x.out);
        Outgoing { mesh: self, start, at: start, left: self.halfs.len() }
    }

    /// How many edges meet at a vertex.
    pub fn valence(&self, v: VertexId) -> usize {
        self.outgoing(v).count()
    }

    /// Whether a vertex lies on a border (or has no faces at all).
    pub fn is_border_vertex(&self, v: VertexId) -> bool {
        let out = self.verts[v.index()].out;
        out == NONE || self.halfs[out as usize].face == NONE
    }

    /// The half-edge from `a` to `b`, if they are joined.
    pub fn find_halfedge(&self, a: VertexId, b: VertexId) -> Option<HalfEdgeId> {
        self.outgoing(a).find(|&h| self.to(h) == b)
    }

    /// Vertices where two fans of faces meet only at that point.
    pub fn pinched_vertices(&self) -> Vec<VertexId> {
        self.vertices()
            .filter(|&v| self.outgoing(v).filter(|&h| self.is_border_half(h)).count() > 1)
            .collect()
    }

    // ----- low-level links -----

    fn link(&mut self, a: u32, b: u32) {
        self.halfs[a as usize].next = b;
        self.halfs[b as usize].prev = a;
    }

    fn new_edge(&mut self, from: u32, to: u32) -> u32 {
        let h = self.halfs.len() as u32;
        self.halfs.push(Half { to, face: NONE, next: NONE, prev: NONE });
        self.halfs.push(Half { to: from, face: NONE, next: NONE, prev: NONE });
        self.edge_alive.push(true);
        self.live_edges += 1;
        h
    }

    fn kill_edge(&mut self, e: u32) {
        self.edge_alive[e as usize] = false;
        self.live_edges -= 1;
    }

    /// Makes the vertex's stored half-edge a border one when it has one.
    fn prefer_border(&mut self, v: u32) {
        let border = self.outgoing(VertexId(v)).find(|&h| self.is_border_half(h));
        if let Some(h) = border {
            self.verts[v as usize].out = h.0;
        }
    }

    // ----- edits -----

    pub fn add_vertex(&mut self, pos: [f32; 3]) -> VertexId {
        self.verts.push(Vert { pos, out: NONE, alive: true });
        self.live_verts += 1;
        VertexId(self.verts.len() as u32 - 1)
    }

    /// Removes a vertex that has no edges.
    pub fn remove_isolated_vertex(&mut self, v: VertexId) -> Result<(), KernelError> {
        self.need_vertex(v)?;
        if self.verts[v.index()].out != NONE {
            return Err(KernelError::VertexInUse { vertex: v });
        }
        self.verts[v.index()].alive = false;
        self.live_verts -= 1;
        Ok(())
    }

    /// Adds a face over existing vertices, counter-clockwise seen from
    /// outside. Edges between consecutive corners are reused when they
    /// exist and have this side free.
    pub fn add_face(&mut self, corners: &[VertexId]) -> Result<FaceId, KernelError> {
        let n = corners.len();
        if n < 3 {
            return Err(KernelError::TooFewCorners { given: n });
        }
        for (i, &v) in corners.iter().enumerate() {
            self.need_vertex(v)?;
            if corners[..i].contains(&v) {
                return Err(KernelError::RepeatedVertex { vertex: v });
            }
        }
        // Everything is checked before anything changes. The usual small
        // faces are worked out on the stack: building a mesh adds many.
        let mut small = ([NONE; SMALL], [false; SMALL], [false; SMALL]);
        let mut large;
        let (halfs, is_new, adjust) = if n <= SMALL {
            (&mut small.0[..n], &mut small.1[..n], &mut small.2[..n])
        } else {
            large = (vec![NONE; n], vec![false; n], vec![false; n]);
            (&mut large.0[..], &mut large.1[..], &mut large.2[..])
        };
        for i in 0..n {
            let (v, w) = (corners[i], corners[(i + 1) % n]);
            if !self.is_border_vertex(v) {
                return Err(KernelError::VertexFull { vertex: v });
            }
            match self.find_halfedge(v, w) {
                Some(h) if !self.is_border_half(h) => {
                    return Err(KernelError::EdgeFull { from: v, to: w });
                }
                Some(h) => halfs[i] = h.0,
                None => is_new[i] = true,
            }
        }
        // Where two existing edges meet at a corner but are not yet
        // neighbours on the border, the fan between them is moved aside.
        let mut links = Links { small: [(0, 0); SMALL * 3], count: 0, more: Vec::new() };
        for i in 0..n {
            let ii = (i + 1) % n;
            if is_new[i] || is_new[ii] {
                continue;
            }
            let (inner_prev, inner_next) = (halfs[i], halfs[ii]);
            if self.halfs[inner_prev as usize].next == inner_next {
                continue;
            }
            let outer_prev = inner_next ^ 1;
            let mut border_prev = outer_prev;
            let mut guard = self.halfs.len();
            loop {
                border_prev = self.halfs[border_prev as usize].next ^ 1;
                guard -= 1;
                if self.halfs[border_prev as usize].face == NONE || guard == 0 {
                    break;
                }
            }
            // The fan that starts at `inner_next` ends at `inner_prev`: this
            // face would close it into a full ring while other fans still
            // hang on the same vertex.
            let border_next = self.halfs[border_prev as usize].next;
            if guard == 0 || border_prev == inner_prev || border_next == inner_next {
                return Err(KernelError::CannotLink { vertex: corners[ii] });
            }
            let patch_start = self.halfs[inner_prev as usize].next;
            let patch_end = self.halfs[inner_next as usize].prev;
            links.push((border_prev, patch_start));
            links.push((patch_end, border_next));
            links.push((inner_prev, inner_next));
        }

        for i in 0..n {
            if is_new[i] {
                halfs[i] = self.new_edge(corners[i].0, corners[(i + 1) % n].0);
            }
        }
        let face = self.faces.len() as u32;
        self.faces.push(Face { half: halfs[n - 1], alive: true });
        self.live_faces += 1;

        for i in 0..n {
            let ii = (i + 1) % n;
            let v = corners[ii].0;
            let (inner_prev, inner_next) = (halfs[i], halfs[ii]);
            if is_new[i] || is_new[ii] {
                let outer_prev = inner_next ^ 1;
                let outer_next = inner_prev ^ 1;
                match (is_new[i], is_new[ii]) {
                    (true, false) => {
                        let border_prev = self.halfs[inner_next as usize].prev;
                        links.push((border_prev, outer_next));
                        self.verts[v as usize].out = outer_next;
                    }
                    (false, true) => {
                        let border_next = self.halfs[inner_prev as usize].next;
                        links.push((outer_prev, border_next));
                        self.verts[v as usize].out = border_next;
                    }
                    _ => {
                        let out = self.verts[v as usize].out;
                        if out == NONE {
                            self.verts[v as usize].out = outer_next;
                            links.push((outer_prev, outer_next));
                        } else {
                            let border_next = out;
                            let border_prev = self.halfs[border_next as usize].prev;
                            links.push((border_prev, outer_next));
                            links.push((outer_prev, border_next));
                        }
                    }
                }
                links.push((inner_prev, inner_next));
            } else {
                adjust[ii] = self.verts[v as usize].out == inner_next;
            }
            self.halfs[halfs[i] as usize].face = face;
        }
        for (a, b) in links.all() {
            self.link(a, b);
        }
        for i in 0..n {
            if adjust[i] {
                self.prefer_border(corners[i].0);
            }
        }
        Ok(FaceId(face))
    }

    /// Removes a face. Edges left with no face on either side go with it,
    /// and so do vertices left with no edges.
    pub fn remove_face(&mut self, f: FaceId) -> Result<(), KernelError> {
        self.need_face(f)?;
        let loop_halfs: Vec<u32> = self.face_halfedges(f).map(|h| h.0).collect();
        let mut dead_edges = Vec::new();
        let mut touched = Vec::with_capacity(loop_halfs.len());
        for &h in &loop_halfs {
            self.halfs[h as usize].face = NONE;
            if self.halfs[(h ^ 1) as usize].face == NONE {
                dead_edges.push(h / 2);
            }
            touched.push(self.halfs[h as usize].to);
        }
        self.faces[f.index()].alive = false;
        self.live_faces -= 1;
        for e in dead_edges {
            let (h0, h1) = (e * 2, e * 2 + 1);
            let (v0, v1) = (self.halfs[h0 as usize].to, self.halfs[h1 as usize].to);
            let (next0, prev0) = (self.halfs[h0 as usize].next, self.halfs[h0 as usize].prev);
            let (next1, prev1) = (self.halfs[h1 as usize].next, self.halfs[h1 as usize].prev);
            self.link(prev0, next1);
            self.link(prev1, next0);
            self.kill_edge(e);
            for (v, mine, next) in [(v0, h1, next0), (v1, h0, next1)] {
                if self.verts[v as usize].out == mine {
                    if next == mine {
                        self.verts[v as usize].out = NONE;
                        self.verts[v as usize].alive = false;
                        self.live_verts -= 1;
                    } else {
                        self.verts[v as usize].out = next;
                    }
                }
            }
        }
        for v in touched {
            if self.verts[v as usize].alive {
                self.prefer_border(v);
            }
        }
        Ok(())
    }

    /// Puts a new vertex on an edge, splitting it in two. Faces on either
    /// side gain a corner.
    pub fn split_edge(&mut self, e: EdgeId, pos: [f32; 3]) -> Result<VertexId, KernelError> {
        self.need_edge(e)?;
        let h0 = e.0 * 2;
        let o0 = h0 + 1;
        let v1 = self.halfs[h0 as usize].to;
        let m = self.add_vertex(pos).0;
        let h2 = self.halfs[h0 as usize].next;
        let o2 = self.halfs[o0 as usize].prev;
        // h1: m → v1, o1: v1 → m. h0 now ends at m; o0 now starts at m.
        let h1 = self.new_edge(m, v1);
        let o1 = h1 + 1;
        self.halfs[h0 as usize].to = m;
        self.halfs[h1 as usize].face = self.halfs[h0 as usize].face;
        self.halfs[o1 as usize].face = self.halfs[o0 as usize].face;
        self.link(h1, h2);
        self.link(h0, h1);
        self.link(o2, o1);
        self.link(o1, o0);
        self.verts[m as usize].out = if self.halfs[o0 as usize].face == NONE { o0 } else { h1 };
        if self.verts[v1 as usize].out == o0 {
            self.verts[v1 as usize].out = o1;
        }
        Ok(VertexId(m))
    }

    /// Cuts a face in two with a new edge between two of its corners that
    /// are not neighbours. Returns the new edge and the new face: the
    /// corners from `b` round to `a` stay in the old face, those from `a`
    /// round to `b` form the new one.
    pub fn split_face(
        &mut self,
        f: FaceId,
        a: VertexId,
        b: VertexId,
    ) -> Result<(EdgeId, FaceId), KernelError> {
        self.need_face(f)?;
        let into = |v: VertexId| {
            self.face_halfedges(f)
                .find(|&h| self.to(h) == v)
                .ok_or(KernelError::NotInFace { vertex: v, face: f })
        };
        let (h0, h1) = (into(a)?.0, into(b)?.0);
        let (n0, n1) = (self.halfs[h0 as usize].next, self.halfs[h1 as usize].next);
        if a == b || n0 == h1 || n1 == h0 || self.find_halfedge(a, b).is_some() {
            return Err(KernelError::AlreadyJoined { a, b });
        }
        let h2 = self.new_edge(a.0, b.0);
        let o2 = h2 + 1;
        self.link(h0, h2);
        self.link(h2, n1);
        self.link(h1, o2);
        self.link(o2, n0);
        let new_face = self.faces.len() as u32;
        self.faces.push(Face { half: o2, alive: true });
        self.live_faces += 1;
        self.halfs[h2 as usize].face = f.0;
        self.faces[f.index()].half = h2;
        let side: Vec<u32> = self.loop_from(HalfEdgeId(o2)).map(|h| h.0).collect();
        for h in side {
            self.halfs[h as usize].face = new_face;
        }
        Ok((EdgeId(h2 / 2), FaceId(new_face)))
    }

    /// Removes an edge between two faces, making them one. Returns the face
    /// that remains.
    pub fn join_faces(&mut self, e: EdgeId) -> Result<FaceId, KernelError> {
        self.need_edge(e)?;
        let (h0, h1) = (e.0 * 2, e.0 * 2 + 1);
        let (f0, f1) = (self.halfs[h0 as usize].face, self.halfs[h1 as usize].face);
        if f0 == NONE || f1 == NONE {
            return Err(KernelError::BorderEdge { edge: e });
        }
        let (v0, v1) = (self.halfs[h1 as usize].to, self.halfs[h0 as usize].to);
        // The faces may share this edge only, and no other corner; both ends
        // must keep at least two edges.
        let other: Vec<u32> = self
            .loop_from(HalfEdgeId(h1))
            .map(|h| self.halfs[h.index()].to)
            .filter(|&v| v != v0 && v != v1)
            .collect();
        let touches_elsewhere = f0 == f1
            || self.loop_from(HalfEdgeId(h0)).any(|h| other.contains(&self.halfs[h.index()].to));
        if touches_elsewhere || self.valence(VertexId(v0)) < 3 || self.valence(VertexId(v1)) < 3 {
            return Err(KernelError::WouldBreakFace { edge: e });
        }
        let (p0, n0) = (self.halfs[h0 as usize].prev, self.halfs[h0 as usize].next);
        let (p1, n1) = (self.halfs[h1 as usize].prev, self.halfs[h1 as usize].next);
        let moved: Vec<u32> =
            self.loop_from(HalfEdgeId(h1)).map(|h| h.0).filter(|&h| h != h1).collect();
        for h in moved {
            self.halfs[h as usize].face = f0;
        }
        self.link(p0, n1);
        self.link(p1, n0);
        self.faces[f0 as usize].half = p0;
        self.faces[f1 as usize].alive = false;
        self.live_faces -= 1;
        if self.verts[v0 as usize].out == h0 {
            self.verts[v0 as usize].out = n1;
        }
        if self.verts[v1 as usize].out == h1 {
            self.verts[v1 as usize].out = n0;
        }
        self.kill_edge(e.0);
        Ok(FaceId(f0))
    }

    /// Turns every face inside out.
    pub fn flip(&mut self) {
        let old = self.halfs.clone();
        for (i, h) in self.halfs.iter_mut().enumerate() {
            if !self.edge_alive[i / 2] {
                continue;
            }
            // Each half-edge now runs the other way along the same loop.
            h.to = old[i ^ 1].to;
            h.next = old[i].prev;
            h.prev = old[i].next;
        }
        for v in 0..self.verts.len() as u32 {
            if self.verts[v as usize].alive && self.verts[v as usize].out != NONE {
                // The stored half-edge now points at `v`; its twin leaves it.
                self.verts[v as usize].out ^= 1;
                self.prefer_border(v);
            }
        }
    }

    // ----- measures -----

    /// V − E + F.
    pub fn euler(&self) -> i64 {
        self.live_verts as i64 - self.live_edges as i64 + self.live_faces as i64
    }

    /// Separate connected pieces (a vertex with no edges is a piece).
    pub fn shell_count(&self) -> usize {
        let mut parent: Vec<u32> = (0..self.verts.len() as u32).collect();
        fn root(parent: &mut [u32], mut x: u32) -> u32 {
            while parent[x as usize] != x {
                parent[x as usize] = parent[parent[x as usize] as usize];
                x = parent[x as usize];
            }
            x
        }
        for e in self.edges() {
            let (a, b) = self.edge_vertices(e);
            let (ra, rb) = (root(&mut parent, a.0), root(&mut parent, b.0));
            parent[ra as usize] = rb;
        }
        self.vertices().filter(|v| root(&mut parent, v.0) == v.0).count()
    }

    /// Border loops (holes and open rims).
    pub fn border_loop_count(&self) -> usize {
        let mut seen = vec![false; self.halfs.len()];
        let mut loops = 0;
        for e in self.edges() {
            for side in 0..2 {
                let h = e.half(side);
                if self.is_border_half(h) && !seen[h.index()] {
                    loops += 1;
                    for x in self.loop_from(h) {
                        seen[x.index()] = true;
                    }
                }
            }
        }
        loops
    }

    /// Whether no edge is a border.
    pub fn is_closed(&self) -> bool {
        self.live_faces > 0 && self.edges().all(|e| !self.is_border_edge(e))
    }

    /// The face's normal times twice its area (Newell's method), which
    /// works for n-gons that are not quite flat.
    pub fn face_area_normal(&self, f: FaceId) -> [f64; 3] {
        let pts: Vec<[f32; 3]> = self.face_vertices(f).map(|v| self.verts[v.index()].pos).collect();
        let mut n = [0f64; 3];
        for (i, p) in pts.iter().enumerate() {
            let q = pts[(i + 1) % pts.len()];
            let (p, q) = (p.map(f64::from), q.map(f64::from));
            n[0] += (p[1] - q[1]) * (p[2] + q[2]);
            n[1] += (p[2] - q[2]) * (p[0] + q[0]);
            n[2] += (p[0] - q[0]) * (p[1] + q[1]);
        }
        n
    }

    pub fn face_area(&self, f: FaceId) -> f64 {
        let n = self.face_area_normal(f);
        0.5 * (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt()
    }

    /// The volume enclosed (positive when faces point outwards). Only
    /// meaningful for a closed mesh.
    pub fn volume(&self) -> f64 {
        let mut six = 0f64;
        for f in self.faces() {
            let pts: Vec<[f64; 3]> =
                self.face_vertices(f).map(|v| self.verts[v.index()].pos.map(f64::from)).collect();
            for i in 1..pts.len() - 1 {
                let (a, b, c) = (pts[0], pts[i], pts[i + 1]);
                six += a[0] * (b[1] * c[2] - b[2] * c[1])
                    + a[1] * (b[2] * c[0] - b[0] * c[2])
                    + a[2] * (b[0] * c[1] - b[1] * c[0]);
            }
        }
        six / 6.0
    }

    // ----- the invariants -----

    /// Every rule the kernel promises. An empty list means the mesh is sound.
    pub fn validate(&self) -> Vec<String> {
        let mut bad = Vec::new();
        let nh = self.halfs.len() as u32;
        if self.halfs.len() != self.edge_alive.len() * 2 {
            bad.push("half-edge and edge arrays disagree".to_string());
            return bad;
        }
        let live = |h: u32| h < nh && self.edge_alive[(h / 2) as usize];
        let mut incoming = vec![0u32; self.verts.len()];
        let mut in_faces = 0usize;
        let mut pairs = Vec::with_capacity(self.live_edges);
        for e in 0..self.edge_alive.len() as u32 {
            if !self.edge_alive[e as usize] {
                continue;
            }
            for h in [e * 2, e * 2 + 1] {
                let x = &self.halfs[h as usize];
                if !self.has_vertex(VertexId(x.to)) {
                    bad.push(format!("half-edge {h} points at missing vertex {}", x.to));
                    continue;
                }
                incoming[x.to as usize] += 1;
                if !live(x.next) || !live(x.prev) {
                    bad.push(format!("half-edge {h} links to a missing half-edge"));
                    continue;
                }
                if self.halfs[x.next as usize].prev != h || self.halfs[x.prev as usize].next != h {
                    bad.push(format!("half-edge {h}: next and prev do not agree"));
                }
                if self.halfs[x.next as usize].face != x.face {
                    bad.push(format!("half-edge {h} and its next are in different faces"));
                }
                if self.halfs[x.prev as usize].to != self.halfs[(h ^ 1) as usize].to {
                    bad.push(format!("half-edge {h} does not start where the one before ends"));
                }
                if x.face != NONE {
                    in_faces += 1;
                    if !self.has_face(FaceId(x.face)) {
                        bad.push(format!("half-edge {h} is in missing face {}", x.face));
                    }
                }
            }
            let (a, b) = (self.halfs[(e * 2) as usize].to, self.halfs[(e * 2 + 1) as usize].to);
            if a == b {
                bad.push(format!("edge {e} joins vertex {a} to itself"));
            }
            pairs.push((a.min(b), a.max(b)));
        }
        pairs.sort_unstable();
        if pairs.windows(2).any(|w| w[0] == w[1]) {
            bad.push("two edges join the same pair of vertices".to_string());
        }
        if !bad.is_empty() {
            // The walks below need sound links.
            return bad;
        }
        let mut loop_total = 0usize;
        for f in self.faces() {
            let start = self.faces[f.index()].half;
            if !live(start) || self.halfs[start as usize].face != f.0 {
                bad.push(format!("face {f} does not own its half-edge"));
                continue;
            }
            let mut corners: Vec<u32> = Vec::new();
            for h in self.loop_from(HalfEdgeId(start)) {
                if self.halfs[h.index()].face != f.0 {
                    bad.push(format!("face {f}: half-edge {h} belongs to another face"));
                }
                corners.push(self.halfs[h.index()].to);
            }
            loop_total += corners.len();
            if corners.len() < 3 {
                bad.push(format!("face {f} has {} corners", corners.len()));
            }
            corners.sort_unstable();
            if corners.windows(2).any(|w| w[0] == w[1]) {
                bad.push(format!("face {f} visits a vertex twice"));
            }
        }
        if loop_total != in_faces {
            bad.push("some half-edges claim a face whose loop does not reach them".to_string());
        }
        for v in self.vertices() {
            let out = self.verts[v.index()].out;
            if out == NONE {
                if incoming[v.index()] != 0 {
                    bad.push(format!("vertex {v} has edges but no half-edge stored"));
                }
                continue;
            }
            if !live(out) || self.from(HalfEdgeId(out)) != v {
                bad.push(format!("vertex {v}: stored half-edge does not leave it"));
                continue;
            }
            let around: Vec<HalfEdgeId> = self.outgoing(v).collect();
            if around.len() as u32 != incoming[v.index()] {
                bad.push(format!(
                    "vertex {v}: {} edges reached by walking round it, {} attached",
                    around.len(),
                    incoming[v.index()]
                ));
            }
            if around.iter().any(|&h| self.is_border_half(h))
                && !self.is_border_half(HalfEdgeId(out))
            {
                bad.push(format!("vertex {v} is on a border but its stored half-edge is not"));
            }
        }
        let counts = (
            self.verts.iter().filter(|v| v.alive).count(),
            self.edge_alive.iter().filter(|a| **a).count(),
            self.faces.iter().filter(|f| f.alive).count(),
        );
        if counts != (self.live_verts, self.live_edges, self.live_faces) {
            bad.push("the element counts are wrong".to_string());
        }
        bad
    }

    // ----- text -----

    /// The mesh as text: one `v x y z` line per vertex and one `f a b c …`
    /// line per face, numbered from 0 in id order with removed elements
    /// left out. Reading it back and writing again gives the same bytes.
    pub fn to_text(&self) -> String {
        use fmt::Write as _;
        let mut number = vec![NONE; self.verts.len()];
        let mut out = String::from("bhippi-mesh 1\n");
        for (n, v) in self.vertices().enumerate() {
            number[v.index()] = n as u32;
            let p = self.verts[v.index()].pos;
            let _ = writeln!(out, "v {} {} {}", p[0], p[1], p[2]);
        }
        for f in self.faces() {
            out.push('f');
            for v in self.face_vertices(f) {
                let _ = write!(out, " {}", number[v.index()]);
            }
            out.push('\n');
        }
        // Marked edges, sorted by their ends' numbers so the text does not
        // hang on edge ids.
        let mut marked: Vec<(u32, u32, crate::edges::Mark)> = self
            .marks
            .iter()
            .filter(|(e, _)| self.has_edge(*e))
            .map(|(e, m)| {
                let (a, b) = self.edge_vertices(e);
                let (a, b) = (number[a.index()], number[b.index()]);
                (a.min(b), a.max(b), m)
            })
            .collect();
        marked.sort_by_key(|x| (x.0, x.1));
        for (a, b, m) in marked {
            let _ = write!(out, "e {a} {b}");
            if m.sharp {
                out.push_str(" sharp");
            }
            if m.seam {
                out.push_str(" seam");
            }
            if m.crease > 0.0 {
                let _ = write!(out, " crease={}", m.crease);
            }
            out.push('\n');
        }
        out
    }

    /// Reads [`Mesh::to_text`]'s form.
    pub fn from_text(text: &str) -> Result<Self, KernelError> {
        let bad = |line: usize, why: &str| KernelError::BadText { line, why: why.to_string() };
        let mut lines = text.lines().enumerate().map(|(i, l)| (i + 1, l.trim()));
        match lines.next() {
            Some((_, "bhippi-mesh 1")) => {}
            _ => return Err(bad(1, "expected the header `bhippi-mesh 1`")),
        }
        let mut m = Self::new();
        for (n, line) in lines {
            if line.is_empty() {
                continue;
            }
            let mut words = line.split_ascii_whitespace();
            match words.next() {
                Some("v") => {
                    let mut p = [0f32; 3];
                    for c in &mut p {
                        *c = words
                            .next()
                            .and_then(|w| w.parse().ok())
                            .ok_or_else(|| bad(n, "a vertex needs three numbers"))?;
                    }
                    if words.next().is_some() {
                        return Err(bad(n, "a vertex needs three numbers"));
                    }
                    m.add_vertex(p);
                }
                Some("f") => {
                    let corners = words
                        .map(|w| w.parse().map(VertexId))
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(|_| bad(n, "a face lists vertex numbers"))?;
                    m.add_face(&corners).map_err(|e| bad(n, &e.to_string()))?;
                }
                Some("e") => {
                    let mut ends = [VertexId(0); 2];
                    for end in &mut ends {
                        *end = words
                            .next()
                            .and_then(|w| w.parse().ok())
                            .map(VertexId)
                            .ok_or_else(|| bad(n, "an edge mark needs two vertex numbers"))?;
                    }
                    let h = m
                        .find_halfedge(ends[0], ends[1])
                        .ok_or_else(|| bad(n, "the marked edge is not in the mesh"))?;
                    let mut mark = crate::edges::Mark::default();
                    for w in words {
                        match w {
                            "sharp" => mark.sharp = true,
                            "seam" => mark.seam = true,
                            _ => {
                                match w.strip_prefix("crease=").and_then(|x| x.parse::<f32>().ok())
                                {
                                    Some(c) if (0.0..=1.0).contains(&c) => mark.crease = c,
                                    _ => {
                                        return Err(bad(
                                            n,
                                            "an edge mark is sharp, seam or crease=0..1",
                                        ));
                                    }
                                }
                            }
                        }
                    }
                    m.marks.set(h.edge(), mark);
                }
                _ => return Err(bad(n, "a line starts with `v`, `f` or `e`")),
            }
        }
        Ok(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(i: u32) -> VertexId {
        VertexId(i)
    }

    fn sound(m: &Mesh) {
        assert_eq!(m.validate(), Vec::<String>::new());
    }

    pub(crate) fn cube() -> Mesh {
        let p = [
            [0., 0., 0.],
            [1., 0., 0.],
            [1., 1., 0.],
            [0., 1., 0.],
            [0., 0., 1.],
            [1., 0., 1.],
            [1., 1., 1.],
            [0., 1., 1.],
        ];
        let f = [
            vec![0, 3, 2, 1],
            vec![4, 5, 6, 7],
            vec![0, 1, 5, 4],
            vec![1, 2, 6, 5],
            vec![2, 3, 7, 6],
            vec![3, 0, 4, 7],
        ];
        Mesh::build(&p, &f).unwrap()
    }

    #[test]
    fn a_cube_is_closed_sound_and_measures_right() {
        let m = cube();
        sound(&m);
        assert_eq!((m.vertex_count(), m.edge_count(), m.face_count()), (8, 12, 6));
        assert_eq!(m.euler(), 2);
        assert!(m.is_closed());
        assert_eq!((m.shell_count(), m.border_loop_count()), (1, 0));
        assert!((m.volume() - 1.0).abs() < 1e-9);
        for f in m.faces() {
            assert!((m.face_area(f) - 1.0).abs() < 1e-9);
            assert_eq!(m.face_vertices(f).count(), 4);
        }
        for x in m.vertices() {
            assert_eq!(m.valence(x), 3);
        }
        assert!(m.pinched_vertices().is_empty());
    }

    #[test]
    fn faces_keep_the_corner_order_they_were_given() {
        let m = cube();
        let got: Vec<u32> = m.face_vertices(FaceId(2)).map(|x| x.0).collect();
        assert_eq!(got, [0, 1, 5, 4]);
    }

    #[test]
    fn ngons_borders_and_several_shells_round_trip_as_text() {
        let mut m = cube();
        // A separate open pentagon and a stray vertex.
        let base = m.vertex_count() as u32;
        for i in 0..5 {
            let a = i as f32 * std::f32::consts::TAU / 5.0;
            m.add_vertex([3.0 + a.cos(), a.sin(), 0.25]);
        }
        m.add_face(&(0..5).map(|i| v(base + i)).collect::<Vec<_>>()).unwrap();
        m.add_vertex([-0.0, 1.5e-7, 9.0]);
        sound(&m);
        assert_eq!((m.shell_count(), m.border_loop_count()), (3, 1));
        let text = m.to_text();
        let back = Mesh::from_text(&text).unwrap();
        sound(&back);
        assert_eq!(back.to_text(), text);
        assert_eq!(back, m);
    }

    #[test]
    fn a_third_face_on_an_edge_is_refused_and_names_the_edge() {
        let mut m = Mesh::new();
        for p in [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., -1., 0.], [0., 0., 1.]] {
            m.add_vertex(p);
        }
        m.add_face(&[v(0), v(1), v(2)]).unwrap();
        m.add_face(&[v(1), v(0), v(3)]).unwrap();
        let before = m.clone();
        let err = m.add_face(&[v(0), v(1), v(4)]).unwrap_err();
        assert_eq!(err, KernelError::EdgeFull { from: v(0), to: v(1) });
        assert_eq!(err.code(), "non_manifold_edge");
        assert_eq!(m, before, "a refused edit changes nothing");
        // Wound the other way round is the same fault.
        assert!(matches!(m.add_face(&[v(1), v(0), v(4)]), Err(KernelError::EdgeFull { .. })));
        sound(&m);
    }

    #[test]
    fn a_bow_tie_is_reported_while_building_and_refused_by_build() {
        let pts = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [-1., 0., 0.], [0., -1., 0.]];
        let faces = [vec![0, 1, 2], vec![0, 3, 4]];
        let mut m = Mesh::new();
        for p in pts {
            m.add_vertex(p);
        }
        for f in &faces {
            m.add_face(&f.iter().map(|&i| v(i)).collect::<Vec<_>>()).unwrap();
        }
        sound(&m);
        assert_eq!(m.pinched_vertices(), [v(0)]);
        assert_eq!(Mesh::build(&pts, &faces), Err(KernelError::Pinched { vertex: v(0) }));
    }

    #[test]
    fn bad_faces_are_refused_with_the_reason() {
        let mut m = cube();
        assert_eq!(m.add_face(&[v(0), v(1)]), Err(KernelError::TooFewCorners { given: 2 }));
        assert_eq!(
            m.add_face(&[v(0), v(1), v(0)]),
            Err(KernelError::RepeatedVertex { vertex: v(0) })
        );
        assert_eq!(
            m.add_face(&[v(0), v(1), v(99)]),
            Err(KernelError::Missing { what: "vertex", id: 99 })
        );
        // Every vertex of a closed cube is full.
        assert_eq!(m.add_face(&[v(0), v(2), v(5)]), Err(KernelError::VertexFull { vertex: v(0) }));
        sound(&m);
        assert_eq!(m, cube());
    }

    #[test]
    fn removing_a_face_opens_a_hole_and_adding_it_back_closes_it() {
        let mut m = cube();
        let corners: Vec<VertexId> = m.face_vertices(FaceId(1)).collect();
        m.remove_face(FaceId(1)).unwrap();
        sound(&m);
        assert_eq!((m.face_count(), m.edge_count(), m.vertex_count()), (5, 12, 8));
        assert_eq!(m.border_loop_count(), 1);
        assert!(!m.is_closed());
        assert!(corners.iter().all(|&c| m.is_border_vertex(c)));
        m.add_face(&corners).unwrap();
        sound(&m);
        assert!(m.is_closed());
        assert!((m.volume() - 1.0).abs() < 1e-9);
        assert_eq!(m.remove_face(FaceId(1)), Err(KernelError::Missing { what: "face", id: 1 }));
    }

    #[test]
    fn removing_every_face_leaves_nothing() {
        let mut m = cube();
        for f in m.faces().collect::<Vec<_>>() {
            m.remove_face(f).unwrap();
            sound(&m);
        }
        assert_eq!((m.vertex_count(), m.edge_count(), m.face_count()), (0, 0, 0));
    }

    #[test]
    fn splitting_an_edge_adds_a_corner_to_both_faces() {
        let mut m = cube();
        let e = m.find_halfedge(v(0), v(1)).unwrap().edge();
        let mid = m.split_edge(e, [0.5, 0., 0.]).unwrap();
        sound(&m);
        assert_eq!((m.vertex_count(), m.edge_count(), m.face_count()), (9, 13, 6));
        assert_eq!(m.euler(), 2);
        assert_eq!(m.valence(mid), 2);
        let sizes: Vec<usize> = m.faces().map(|f| m.face_vertices(f).count()).collect();
        assert_eq!(sizes.iter().filter(|&&n| n == 5).count(), 2);
        assert!((m.volume() - 1.0).abs() < 1e-9);
        assert!(m.find_halfedge(v(0), mid).is_some() && m.find_halfedge(mid, v(1)).is_some());
        assert!(m.find_halfedge(v(0), v(1)).is_none());
    }

    #[test]
    fn splitting_and_joining_a_face_are_opposites() {
        let mut m = cube();
        let before = m.to_text();
        let (e, new_face) = m.split_face(FaceId(1), v(4), v(6)).unwrap();
        sound(&m);
        assert_eq!((m.edge_count(), m.face_count()), (13, 7));
        assert_eq!(m.face_vertices(FaceId(1)).count(), 3);
        assert_eq!(m.face_vertices(new_face).count(), 3);
        assert!((m.volume() - 1.0).abs() < 1e-9);
        // Face 1 kept corners 6, 7, 4; corner 5 went to the new face.
        assert_eq!(
            m.split_face(FaceId(1), v(4), v(7)),
            Err(KernelError::AlreadyJoined { a: v(4), b: v(7) })
        );
        assert_eq!(
            m.split_face(FaceId(1), v(4), v(5)),
            Err(KernelError::NotInFace { vertex: v(5), face: FaceId(1) })
        );
        assert_eq!(
            m.split_face(FaceId(1), v(4), v(0)),
            Err(KernelError::NotInFace { vertex: v(0), face: FaceId(1) })
        );
        let kept = m.join_faces(e).unwrap();
        sound(&m);
        assert_eq!(kept, FaceId(1));
        assert_eq!((m.edge_count(), m.face_count()), (12, 6));
        assert_eq!(m.face_vertices(kept).count(), 4);
        assert!((m.volume() - 1.0).abs() < 1e-9);
        // Same mesh up to where face 1's corner list starts.
        let mut a: Vec<&str> = before.lines().collect();
        let after = m.to_text();
        let mut b: Vec<&str> = after.lines().collect();
        a.retain(|l| l.starts_with('v'));
        b.retain(|l| l.starts_with('v'));
        assert_eq!(a, b);
    }

    #[test]
    fn joins_that_would_break_a_face_are_refused() {
        let mut m = cube();
        let border = {
            let mut open = cube();
            open.remove_face(FaceId(1)).unwrap();
            let e = open.find_halfedge(v(4), v(5)).unwrap().edge();
            open.join_faces(e)
        };
        assert!(matches!(border, Err(KernelError::BorderEdge { .. })));
        // A vertex with two edges: removing one would leave the other dangling.
        let e = m.find_halfedge(v(0), v(1)).unwrap().edge();
        let mid = m.split_edge(e, [0.5, 0., 0.]).unwrap();
        let dangling = m.find_halfedge(v(0), mid).unwrap().edge();
        let before = m.clone();
        assert_eq!(m.join_faces(dangling), Err(KernelError::WouldBreakFace { edge: dangling }));
        assert_eq!(m, before);
    }

    #[test]
    fn flipping_turns_the_volume_negative_and_back() {
        let mut m = cube();
        m.flip();
        sound(&m);
        assert!((m.volume() + 1.0).abs() < 1e-9);
        m.flip();
        sound(&m);
        assert!((m.volume() - 1.0).abs() < 1e-9);
        // With a hole, border vertices keep a border half-edge stored.
        m.remove_face(FaceId(0)).unwrap();
        m.flip();
        sound(&m);
    }

    #[test]
    fn two_fans_meeting_at_a_corner_are_linked_when_a_face_joins_them() {
        // Faces round vertex 0 added out of order, so fans must be re-linked.
        let mut m = Mesh::new();
        m.add_vertex([0., 0., 0.]);
        for i in 0..6 {
            let a = i as f32 * std::f32::consts::TAU / 6.0;
            m.add_vertex([a.cos(), a.sin(), 0.]);
        }
        for i in [0u32, 2, 4, 1, 3, 5] {
            m.add_face(&[v(0), v(1 + i), v(1 + (i + 1) % 6)]).unwrap();
            sound(&m);
        }
        assert!(!m.is_border_vertex(v(0)));
        assert_eq!(m.valence(v(0)), 6);
        assert!(m.pinched_vertices().is_empty());
        assert_eq!(m.border_loop_count(), 1);
        assert_eq!(m.euler(), 1);
    }

    #[test]
    fn text_that_is_not_a_mesh_is_refused_with_the_line() {
        assert!(matches!(Mesh::from_text("nope"), Err(KernelError::BadText { line: 1, .. })));
        let e = Mesh::from_text("bhippi-mesh 1\nv 0 0\n").unwrap_err();
        assert!(matches!(e, KernelError::BadText { line: 2, .. }));
        let e = Mesh::from_text("bhippi-mesh 1\nv 0 0 0\nf 0 1 2\n").unwrap_err();
        assert!(matches!(e, KernelError::BadText { line: 3, .. }), "{e}");
    }
}
