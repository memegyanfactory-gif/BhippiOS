//! What is chosen in the Model editor: vertices, edges and faces by id, how
//! a click or a rectangle changes it (Maya's keys: Shift toggles, Ctrl
//! takes away, both add), and how one kind turns into another.

use std::collections::BTreeSet;

use bhippi_geom::{EdgeId, FaceId, Mesh, VertexId, ops};
use bhippi_texture::pick::Kind;

pub type Ids = BTreeSet<u32>;

/// What a click picks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Whole parts.
    #[default]
    Object,
    Vertex,
    Edge,
    Face,
    /// Whichever component is nearest.
    Multi,
}

impl Mode {
    /// The kind the mode picks, where it is one.
    pub fn kind(self) -> Option<Kind> {
        match self {
            Self::Vertex => Some(Kind::Vertex),
            Self::Edge => Some(Kind::Edge),
            Self::Face | Self::Object => Some(Kind::Face),
            Self::Multi => None,
        }
    }
}

/// What picking does to what was chosen before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Replace,
    Add,
    Remove,
    Toggle,
}

impl How {
    pub fn of(shift: bool, ctrl: bool) -> Self {
        match (shift, ctrl) {
            (false, false) => Self::Replace,
            (true, false) => Self::Toggle,
            (false, true) => Self::Remove,
            (true, true) => Self::Add,
        }
    }

    pub fn change(self, chosen: &mut Ids, found: impl IntoIterator<Item = u32>) {
        match self {
            Self::Replace => *chosen = found.into_iter().collect(),
            Self::Add => chosen.extend(found),
            Self::Remove => found.into_iter().for_each(|i| {
                chosen.remove(&i);
            }),
            Self::Toggle => {
                for i in found.into_iter().collect::<Ids>() {
                    if !chosen.remove(&i) {
                        chosen.insert(i);
                    }
                }
            }
        }
    }
}

/// Each kind keeps its own choice, so going back to a mode finds it again.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chosen {
    pub vertices: Ids,
    pub edges: Ids,
    /// In object mode: every face of the chosen parts.
    pub faces: Ids,
}

impl Chosen {
    pub fn kind(&self, kind: Kind) -> &Ids {
        match kind {
            Kind::Vertex => &self.vertices,
            Kind::Edge => &self.edges,
            Kind::Face => &self.faces,
        }
    }
    pub fn kind_mut(&mut self, kind: Kind) -> &mut Ids {
        match kind {
            Kind::Vertex => &mut self.vertices,
            Kind::Edge => &mut self.edges,
            Kind::Face => &mut self.faces,
        }
    }
    pub fn one(kind: Kind, ids: impl IntoIterator<Item = u32>) -> Self {
        let mut out = Self::default();
        *out.kind_mut(kind) = ids.into_iter().collect();
        out
    }

    /// What of it counts in a mode.
    pub fn in_mode(&self, mode: Mode) -> Self {
        match mode.kind() {
            Some(kind) => Self::one(kind, self.kind(kind).iter().copied()),
            None => self.clone(),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty() && self.edges.is_empty() && self.faces.is_empty()
    }
    pub fn len(&self) -> usize {
        self.vertices.len() + self.edges.len() + self.faces.len()
    }

    /// Drops what the mesh no longer has.
    pub fn keep(&mut self, mesh: &Mesh) {
        self.vertices.retain(|v| mesh.has_vertex(VertexId(*v)));
        self.edges.retain(|e| mesh.has_edge(EdgeId(*e)));
        self.faces.retain(|f| mesh.has_face(FaceId(*f)));
    }

    /// Every vertex that moves when it moves.
    pub fn points(&self, mesh: &Mesh) -> Ids {
        let mut out = self.vertices.clone();
        for e in &self.edges {
            let (a, b) = mesh.edge_vertices(EdgeId(*e));
            out.extend([a.0, b.0]);
        }
        out.extend(self.faces.iter().flat_map(|f| mesh.face_vertices(FaceId(*f))).map(|v| v.0));
        out
    }

    /// The same place as another kind: all that touches it.
    pub fn to(&self, kind: Kind, mesh: &Mesh) -> Ids {
        match kind {
            Kind::Vertex => self.points(mesh),
            Kind::Edge => {
                let mut out = self.edges.clone();
                let round = self.vertices.iter().flat_map(|v| mesh.outgoing(VertexId(*v)));
                out.extend(round.map(|h| h.edge().0));
                let sides = self.faces.iter().flat_map(|f| mesh.face_halfedges(FaceId(*f)));
                out.extend(sides.map(|h| h.edge().0));
                out
            }
            Kind::Face => {
                let mut out = self.faces.clone();
                let round = self.vertices.iter().flat_map(|v| mesh.outgoing(VertexId(*v)));
                out.extend(round.filter_map(|h| mesh.face(h)).map(|f| f.0));
                let sides = self.edges.iter().flat_map(|e| [0, 1].map(|s| EdgeId(*e).half(s)));
                out.extend(sides.filter_map(|h| mesh.face(h)).map(|f| f.0));
                out
            }
        }
    }

    /// Edges or faces that lie wholly within it.
    pub fn within(&self, kind: Kind, mesh: &Mesh) -> Ids {
        let points = self.points(mesh);
        let all = |mut vs: Vec<VertexId>| vs.drain(..).all(|v| points.contains(&v.0));
        match kind {
            Kind::Vertex => points,
            Kind::Edge => {
                let inside = |e: &EdgeId| {
                    let (a, b) = mesh.edge_vertices(*e);
                    all(vec![a, b])
                };
                mesh.edges().filter(inside).map(|e| e.0).collect()
            }
            Kind::Face => {
                let inside = |f: &FaceId| all(mesh.face_vertices(*f).collect());
                mesh.faces().filter(inside).map(|f| f.0).collect()
            }
        }
    }

    /// The edges round the chosen faces (or the faces within the choice).
    pub fn perimeter(&self, mesh: &Mesh) -> Ids {
        let faces =
            if self.faces.is_empty() { self.within(Kind::Face, mesh) } else { self.faces.clone() };
        let on = |e: EdgeId, s| mesh.face(e.half(s)).is_some_and(|f| faces.contains(&f.0));
        let sides = faces.iter().flat_map(|f| mesh.face_halfedges(FaceId(*f))).map(|h| h.edge());
        sides.filter(|e| on(*e, 0) != on(*e, 1)).map(|e| e.0).collect()
    }

    /// One step wider: everything that shares a vertex with it.
    pub fn grow(&self, mesh: &Mesh) -> Self {
        let mut out = self.clone();
        if !self.vertices.is_empty() {
            let edges = Self::one(Kind::Vertex, self.vertices.clone()).to(Kind::Edge, mesh);
            out.vertices = Self::one(Kind::Edge, edges).points(mesh);
        }
        for kind in [Kind::Edge, Kind::Face] {
            if !self.kind(kind).is_empty() {
                let part = Self::one(kind, self.kind(kind).clone());
                let points = Self::one(Kind::Vertex, part.points(mesh));
                *out.kind_mut(kind) = points.to(kind, mesh);
            }
        }
        out
    }

    /// One step narrower: what has none of the rest beside it.
    pub fn shrink(&self, mesh: &Mesh) -> Self {
        let mut out = self.clone();
        for kind in [Kind::Vertex, Kind::Edge, Kind::Face] {
            if !self.kind(kind).is_empty() {
                let rest = Self::one(kind, &all(kind, mesh) - self.kind(kind)).grow(mesh);
                *out.kind_mut(kind) = self.kind(kind) - rest.kind(kind);
            }
        }
        out
    }

    /// Whole parts it touches.
    pub fn parts(&self, mesh: &Mesh) -> Ids {
        let mut out = Ids::new();
        for f in self.to(Kind::Face, mesh) {
            if !out.contains(&f) {
                out.extend(ops::linked(mesh, FaceId(f)).iter().map(|f| f.0));
            }
        }
        out
    }
}

/// Every element of a kind.
pub fn all(kind: Kind, mesh: &Mesh) -> Ids {
    match kind {
        Kind::Vertex => mesh.vertices().map(|v| v.0).collect(),
        Kind::Edge => mesh.edges().map(|e| e.0).collect(),
        Kind::Face => mesh.faces().map(|f| f.0).collect(),
    }
}

pub fn edge_loops(mesh: &Mesh, edges: &Ids) -> Ids {
    edges.iter().flat_map(|e| ops::edge_loop(mesh, EdgeId(*e))).map(|e| e.0).collect()
}
pub fn edge_rings(mesh: &Mesh, edges: &Ids) -> Ids {
    edges.iter().flat_map(|e| ops::edge_ring(mesh, EdgeId(*e))).map(|e| e.0).collect()
}

/// The row of four-sided faces that runs on from one face through the next.
pub fn face_loop(mesh: &Mesh, from: u32, to: u32) -> Option<Ids> {
    let mut sides = mesh.face_halfedges(FaceId(from));
    let shared = sides.find(|h| mesh.face(h.twin()) == Some(FaceId(to)))?.edge();
    let ring = edge_rings(mesh, &[shared.0].into());
    let faces = Chosen::one(Kind::Edge, ring.clone()).to(Kind::Face, mesh);
    let crossed = |f: &u32| {
        mesh.face_vertices(FaceId(*f)).count() == 4
            && mesh.face_halfedges(FaceId(*f)).filter(|h| ring.contains(&h.edge().0)).count() >= 2
    };
    Some(faces.into_iter().filter(crossed).collect())
}

/// The holes' borders that run through any of the edges; all holes of the
/// faces' parts when no edge is given.
pub fn borders(mesh: &Mesh, of: &Chosen) -> Ids {
    let edges = if of.edges.is_empty() {
        Chosen::one(Kind::Face, of.parts(mesh)).to(Kind::Edge, mesh)
    } else {
        of.edges.clone()
    };
    let sides = edges.iter().flat_map(|e| [0, 1].map(|s| EdgeId(*e).half(s)));
    sides
        .filter(|h| mesh.is_border_half(*h))
        .flat_map(|h| mesh.loop_from(h))
        .map(|h| h.edge().0)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bhippi_geom::Command;

    fn made(line: &str) -> Mesh {
        let mut m = Mesh::new();
        Command::parse(line).unwrap().apply(&mut m).unwrap();
        m
    }
    fn ids(list: &[u32]) -> Ids {
        list.iter().copied().collect()
    }

    #[test]
    fn the_keys_change_a_selection_as_in_maya() {
        let run = |shift, ctrl| {
            let mut c = ids(&[1, 2]);
            How::of(shift, ctrl).change(&mut c, [2, 3]);
            c
        };
        assert_eq!(run(false, false), ids(&[2, 3]));
        assert_eq!(run(true, false), ids(&[1, 3]), "Shift toggles");
        assert_eq!(run(false, true), ids(&[1]), "Ctrl takes away");
        assert_eq!(run(true, true), ids(&[1, 2, 3]), "both add");
    }

    #[test]
    fn one_kind_turns_into_another() {
        let m = made("cube position=[0, 0, 0] size=1");
        let face = Chosen::one(Kind::Face, [0]);
        assert_eq!(face.to(Kind::Vertex, &m).len(), 4);
        assert_eq!(face.to(Kind::Edge, &m).len(), 4);
        assert_eq!(face.perimeter(&m).len(), 4);
        let corner = Chosen::one(Kind::Vertex, [0]);
        assert_eq!(corner.to(Kind::Edge, &m).len(), 3);
        assert_eq!(corner.to(Kind::Face, &m).len(), 3);
        assert!(corner.within(Kind::Edge, &m).is_empty());
        let four = Chosen::one(Kind::Vertex, face.points(&m));
        assert_eq!(four.within(Kind::Face, &m), ids(&[0]));
        assert_eq!(four.within(Kind::Edge, &m).len(), 4);
        assert_eq!(corner.parts(&m).len(), 6);
    }

    #[test]
    fn it_grows_and_shrinks_back() {
        let m = made("grid position=[0, 0, 0] size=6 columns=6 rows=6");
        // The middle vertex has the number in the middle.
        let mid = Chosen::one(Kind::Vertex, [24]);
        let wide = mid.grow(&m);
        assert_eq!(wide.vertices.len(), 5);
        assert_eq!(wide.shrink(&m), mid);
        let face = Chosen::one(Kind::Face, [14]);
        assert_eq!(face.grow(&m).faces.len(), 9);
        assert_eq!(face.grow(&m).shrink(&m), face);
        // At a border the outside does not eat into it.
        let every = Chosen::one(Kind::Face, all(Kind::Face, &m));
        assert_eq!(every.shrink(&m), every);
    }

    #[test]
    fn loops_rings_and_borders_run_on() {
        let m = made("grid position=[0, 0, 0] size=6 columns=6 rows=6");
        let row = face_loop(&m, 14, 15).unwrap();
        assert_eq!(row, ids(&[12, 13, 14, 15, 16, 17]));
        assert_eq!(face_loop(&m, 14, 20).unwrap().len(), 6, "the column");
        assert_eq!(face_loop(&m, 0, 35), None);
        assert_eq!(borders(&m, &Chosen::one(Kind::Face, [14])).len(), 24);
        let shared = m
            .face_halfedges(FaceId(14))
            .find(|h| m.face(h.twin()) == Some(FaceId(15)))
            .unwrap()
            .edge()
            .0;
        assert_eq!(edge_rings(&m, &ids(&[shared])).len(), 7);
        assert_eq!(edge_loops(&m, &ids(&[shared])).len(), 6);
    }

    #[test]
    fn a_mode_counts_only_its_own_kind() {
        let c = Chosen { vertices: ids(&[1]), edges: ids(&[2, 3]), faces: ids(&[4]) };
        assert_eq!(c.in_mode(Mode::Edge).len(), 2);
        assert_eq!(c.in_mode(Mode::Multi).len(), 4);
        assert_eq!(c.in_mode(Mode::Object), Chosen::one(Kind::Face, [4]));
    }
}
