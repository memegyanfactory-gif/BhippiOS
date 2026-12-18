//! Choosing more cleverly in the Model editor (engine plan G4.25): the
//! shortest path between two picks, everything joined to what is under
//! the pointer, what is like the choice (normal, area, length), every
//! other one (checker), the sharp edges, and hiding parts out of the way.
//! Topology only; the editor turns clicks into ids.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, VecDeque};

use bhippi_geom::soft::vertex_normal;
use bhippi_geom::{EdgeId, FaceId, Mesh, VertexId, ops};
use bhippi_texture::pick::Kind;

use super::select::{Chosen, Ids};

type V3 = [f64; 3];

fn at(mesh: &Mesh, v: u32) -> V3 {
    mesh.position(VertexId(v)).unwrap_or_default().map(f64::from)
}

fn far(a: V3, b: V3) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
}

fn has(kind: Kind, mesh: &Mesh, id: u32) -> bool {
    match kind {
        Kind::Vertex => mesh.has_vertex(VertexId(id)),
        Kind::Edge => mesh.has_edge(EdgeId(id)),
        Kind::Face => mesh.has_face(FaceId(id)),
    }
}

/// Dijkstra's queue entry: smallest cost first.
#[derive(PartialEq)]
struct Step(f64, u32);
impl Eq for Step {}
impl Ord for Step {
    fn cmp(&self, o: &Self) -> Ordering {
        o.0.total_cmp(&self.0).then(o.1.cmp(&self.1))
    }
}
impl PartialOrd for Step {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

/// The cheapest way from any of `from` to any of `to` over `next`; the
/// nodes on it, `from`'s end first.
fn cheapest(from: &[u32], to: &[u32], next: impl Fn(u32) -> Vec<(u32, f64)>) -> Option<Vec<u32>> {
    let mut cost: HashMap<u32, f64> = HashMap::new();
    let mut back: HashMap<u32, u32> = HashMap::new();
    let mut queue = BinaryHeap::new();
    for &f in from {
        cost.insert(f, 0.0);
        queue.push(Step(0.0, f));
    }
    while let Some(Step(c, n)) = queue.pop() {
        if c > cost.get(&n).copied().unwrap_or(f64::MAX) {
            continue;
        }
        if to.contains(&n) {
            let mut path = vec![n];
            let mut at = n;
            while let Some(&b) = back.get(&at) {
                path.push(b);
                at = b;
            }
            path.reverse();
            return Some(path);
        }
        for (m, w) in next(n) {
            let d = c + w;
            if d < cost.get(&m).copied().unwrap_or(f64::MAX) {
                cost.insert(m, d);
                back.insert(m, n);
                queue.push(Step(d, m));
            }
        }
    }
    None
}

fn vertex_steps(mesh: &Mesh, v: u32) -> Vec<(u32, f64)> {
    let p = at(mesh, v);
    mesh.outgoing(VertexId(v)).map(|h| mesh.to(h).0).map(|w| (w, far(p, at(mesh, w)))).collect()
}

fn middle(mesh: &Mesh, f: FaceId) -> V3 {
    let (mut sum, mut n): (V3, f64) = ([0.0; 3], 0.0);
    for v in mesh.face_vertices(f) {
        let p = at(mesh, v.0);
        (0..3).for_each(|k| sum[k] += p[k]);
        n += 1.0;
    }
    sum.map(|c| c / n.max(1.0))
}

/// The shortest way along the surface from one element to another of the
/// same kind, both ends included (Ctrl+click as in Blender). `None` when
/// they are not joined.
pub fn shortest_path(kind: Kind, mesh: &Mesh, from: u32, to: u32) -> Option<Ids> {
    if !has(kind, mesh, from) || !has(kind, mesh, to) {
        return None;
    }
    match kind {
        Kind::Vertex => {
            let path = cheapest(&[from], &[to], |v| vertex_steps(mesh, v))?;
            Some(path.into_iter().collect())
        }
        Kind::Edge => {
            let ends = |e: u32| {
                let (a, b) = mesh.edge_vertices(EdgeId(e));
                [a.0, b.0]
            };
            let path = cheapest(&ends(from), &ends(to), |v| vertex_steps(mesh, v))?;
            let mut out: Ids = [from, to].into();
            for w in path.windows(2) {
                let h = mesh.find_halfedge(VertexId(w[0]), VertexId(w[1]))?;
                out.insert(h.edge().0);
            }
            Some(out)
        }
        Kind::Face => {
            let path = cheapest(&[from], &[to], |f| {
                let c = middle(mesh, FaceId(f));
                mesh.face_halfedges(FaceId(f))
                    .filter_map(|h| mesh.face(h.twin()))
                    .map(|g| (g.0, far(c, middle(mesh, g))))
                    .collect()
            })?;
            Some(path.into_iter().collect())
        }
    }
}

/// Everything of a kind joined to one element (L under the pointer).
pub fn linked(kind: Kind, mesh: &Mesh, id: u32) -> Ids {
    if !has(kind, mesh, id) {
        return Ids::new();
    }
    let faces = Chosen::one(kind, [id]).to(Kind::Face, mesh);
    let mut all = Ids::new();
    for f in faces {
        if !all.contains(&f) {
            all.extend(ops::linked(mesh, FaceId(f)).iter().map(|f| f.0));
        }
    }
    if all.is_empty() {
        // A loose vertex or edge: only itself.
        return [id].into();
    }
    Chosen::one(Kind::Face, all).to(kind, mesh)
}

/// What "alike" is measured by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Like {
    /// Facing the same way (faces and vertices).
    Normal,
    /// As large (faces).
    Area,
    /// As long (edges).
    Length,
}

impl Like {
    /// The measures that make sense for a kind.
    pub fn for_kind(kind: Kind) -> &'static [Like] {
        match kind {
            Kind::Vertex => &[Like::Normal],
            Kind::Edge => &[Like::Length],
            Kind::Face => &[Like::Normal, Like::Area],
        }
    }
}

/// Every element of the kind like one of the chosen: normals within
/// `degrees`, areas or lengths within `fraction` of each other.
pub fn similar(kind: Kind, mesh: &Mesh, chosen: &Ids, like: Like, tolerance: f64) -> Ids {
    let all = super::select::all(kind, mesh);
    let normal = |id: u32| -> V3 {
        match kind {
            Kind::Face => ops::face_normal(mesh, FaceId(id)),
            _ => vertex_normal(mesh, VertexId(id)),
        }
    };
    let size = |id: u32| -> f64 {
        match kind {
            Kind::Face => mesh.face_area(FaceId(id)),
            Kind::Edge => {
                let (a, b) = mesh.edge_vertices(EdgeId(id));
                far(at(mesh, a.0), at(mesh, b.0))
            }
            Kind::Vertex => 0.0,
        }
    };
    let picked: Vec<u32> = chosen.iter().copied().filter(|i| all.contains(i)).collect();
    match like {
        Like::Normal if kind != Kind::Edge => {
            let cos = tolerance.to_radians().cos();
            let want: Vec<V3> = picked.iter().map(|i| normal(*i)).collect();
            let dot = |a: V3, b: V3| (0..3).map(|k| a[k] * b[k]).sum::<f64>();
            all.into_iter().filter(|i| want.iter().any(|w| dot(*w, normal(*i)) >= cos)).collect()
        }
        Like::Area | Like::Length if kind != Kind::Vertex => {
            let want: Vec<f64> = picked.iter().map(|i| size(*i)).collect();
            let close = |a: f64, b: f64| (a - b).abs() <= tolerance * a.abs().max(b.abs()) + 1e-9;
            all.into_iter().filter(|i| want.iter().any(|w| close(*w, size(*i)))).collect()
        }
        _ => picked.into_iter().collect(),
    }
}

/// Elements of a kind that touch one another, for walking the choice.
fn touching(kind: Kind, mesh: &Mesh, id: u32) -> Vec<u32> {
    match kind {
        Kind::Vertex => mesh.outgoing(VertexId(id)).map(|h| mesh.to(h).0).collect(),
        Kind::Face => mesh
            .face_halfedges(FaceId(id))
            .filter_map(|h| mesh.face(h.twin()))
            .map(|f| f.0)
            .collect(),
        Kind::Edge => {
            let (a, b) = mesh.edge_vertices(EdgeId(id));
            [a, b]
                .iter()
                .flat_map(|v| mesh.outgoing(*v))
                .map(|h| h.edge().0)
                .filter(|e| *e != id)
                .collect()
        }
    }
}

/// Every other one of the choice, walking out from its first element
/// (Blender's checker deselect): those an odd number of steps away go.
pub fn checker(kind: Kind, mesh: &Mesh, chosen: &Ids) -> Ids {
    let mut depth: HashMap<u32, usize> = HashMap::new();
    let mut keep = Ids::new();
    for &start in chosen {
        if depth.contains_key(&start) || !has(kind, mesh, start) {
            continue;
        }
        depth.insert(start, 0);
        let mut queue = VecDeque::from([start]);
        while let Some(n) = queue.pop_front() {
            let d = depth[&n];
            if d.is_multiple_of(2) {
                keep.insert(n);
            }
            for m in touching(kind, mesh, n) {
                if chosen.contains(&m) && !depth.contains_key(&m) {
                    depth.insert(m, d + 1);
                    queue.push_back(m);
                }
            }
        }
    }
    keep
}

/// Edges whose two faces meet at more than `degrees` (border edges are
/// not sharp: they have one face).
pub fn sharp_edges(mesh: &Mesh, degrees: f64) -> Ids {
    let cos = degrees.to_radians().cos();
    mesh.edges()
        .filter(|e| match (mesh.face(e.half(0)), mesh.face(e.half(1))) {
            (Some(a), Some(b)) => {
                let (a, b) = (ops::face_normal(mesh, a), ops::face_normal(mesh, b));
                (0..3).map(|k| a[k] * b[k]).sum::<f64>() < cos
            }
            _ => false,
        })
        .map(|e| e.0)
        .collect()
}

/// Faces hidden out of the way (H), and what of the rest that leaves
/// hidden: an edge or a vertex all of whose faces are hidden.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hidden {
    pub faces: Ids,
    pub edges: Ids,
    pub vertices: Ids,
}

impl Hidden {
    pub fn of(mesh: &Mesh, faces: Ids) -> Self {
        let faces: Ids = faces.into_iter().filter(|f| mesh.has_face(FaceId(*f))).collect();
        let hidden = |f: Option<FaceId>| f.is_none_or(|f| faces.contains(&f.0));
        let edges = Chosen::one(Kind::Face, faces.clone()).to(Kind::Edge, mesh);
        let edges: Ids = edges
            .into_iter()
            .filter(|e| [0, 1].iter().all(|s| hidden(mesh.face(EdgeId(*e).half(*s)))))
            .collect();
        let points = Chosen::one(Kind::Face, faces.clone()).points(mesh);
        let vertices: Ids = points
            .into_iter()
            .filter(|v| mesh.outgoing(VertexId(*v)).all(|h| hidden(mesh.face(h))))
            .collect();
        Self { faces, edges, vertices }
    }

    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    /// Whether an element is hidden.
    pub fn hides(&self, kind: Kind, id: u32) -> bool {
        match kind {
            Kind::Vertex => self.vertices.contains(&id),
            Kind::Edge => self.edges.contains(&id),
            Kind::Face => self.faces.contains(&id),
        }
    }

    /// The faces the choice touches go too.
    pub fn hide(&self, mesh: &Mesh, chosen: &Chosen) -> Self {
        let mut faces = self.faces.clone();
        faces.extend(chosen.to(Kind::Face, mesh));
        Self::of(mesh, faces)
    }

    /// Everything but the faces the choice touches goes (Shift+H).
    pub fn hide_rest(&self, mesh: &Mesh, chosen: &Chosen) -> Self {
        let keep = chosen.to(Kind::Face, mesh);
        let faces = mesh.faces().map(|f| f.0).filter(|f| !keep.contains(f)).collect();
        Self::of(mesh, faces)
    }

    /// The choice without what is hidden.
    pub fn strip(&self, chosen: &mut Chosen) {
        chosen.vertices.retain(|v| !self.vertices.contains(v));
        chosen.edges.retain(|e| !self.edges.contains(e));
        chosen.faces.retain(|f| !self.faces.contains(f));
    }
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

    /// A 4 × 4 grid: 25 vertices, 16 faces; vertex `x + 5 y` at (x, y).
    fn grid() -> Mesh {
        made("grid position=[2, 2, 0] size=4 columns=4 rows=4")
    }

    fn vertex_at(m: &Mesh, x: f32, y: f32) -> u32 {
        m.vertices()
            .find(|v| {
                let p = m.position(*v).unwrap();
                (p[0] - x).abs() < 1e-4 && (p[1] - y).abs() < 1e-4
            })
            .unwrap()
            .0
    }

    #[test]
    fn the_shortest_path_between_two_vertices_goes_straight() {
        let m = grid();
        let (a, b) = (vertex_at(&m, 0., 0.), vertex_at(&m, 4., 0.));
        let path = shortest_path(Kind::Vertex, &m, a, b).unwrap();
        assert_eq!(path.len(), 5);
        assert!(path.iter().all(|v| m.position(VertexId(*v)).unwrap()[1].abs() < 1e-4));
    }

    #[test]
    fn the_shortest_path_of_faces_and_edges_joins_both_ends() {
        let m = grid();
        let faces: Vec<u32> = m.faces().map(|f| f.0).collect();
        let (first, last) = (faces[0], *faces.last().unwrap());
        let path = shortest_path(Kind::Face, &m, first, last).unwrap();
        assert!(path.contains(&first) && path.contains(&last));
        // Corner to corner of 4 × 4 faces through shared edges: 7 faces.
        assert_eq!(path.len(), 7);
        let edges: Vec<u32> = m.edges().map(|e| e.0).collect();
        let path = shortest_path(Kind::Edge, &m, edges[0], edges[edges.len() - 1]).unwrap();
        assert!(path.contains(&edges[0]) && path.contains(&edges[edges.len() - 1]));
        assert!(Chosen::one(Kind::Edge, path).points(&m).len() >= 3);
    }

    #[test]
    fn linked_finds_the_whole_part_only() {
        let mut m = made("cube position=[0, 0, 0] size=1");
        Command::parse("cube position=[3, 0, 0] size=1").unwrap().apply(&mut m).unwrap();
        let one = linked(Kind::Face, &m, 0);
        assert_eq!(one.len(), 6);
        assert_eq!(linked(Kind::Vertex, &m, 0).len(), 8);
        assert_eq!(linked(Kind::Edge, &m, 0).len(), 12);
    }

    #[test]
    fn similar_finds_faces_facing_the_same_way_and_edges_as_long() {
        let m = made("cube position=[0, 0, 0] size=1");
        let top = m.faces().find(|f| ops::face_normal(&m, *f)[2] > 0.9).unwrap().0;
        assert_eq!(similar(Kind::Face, &m, &[top].into(), Like::Normal, 5.).len(), 1);
        assert_eq!(similar(Kind::Face, &m, &[top].into(), Like::Area, 0.01).len(), 6);
        assert_eq!(similar(Kind::Edge, &m, &[0].into(), Like::Length, 0.01).len(), 12);
        let b = made("box position=[0, 0, 0] size=[1, 2, 3]");
        assert_eq!(similar(Kind::Edge, &b, &[0].into(), Like::Length, 0.01).len(), 4);
    }

    #[test]
    fn checker_keeps_every_other_face_of_a_grid() {
        let m = grid();
        let all = super::super::select::all(Kind::Face, &m);
        let kept = checker(Kind::Face, &m, &all);
        assert_eq!(kept.len(), 8);
        // No two kept faces share an edge.
        for f in &kept {
            assert!(touching(Kind::Face, &m, *f).iter().all(|g| !kept.contains(g)));
        }
    }

    #[test]
    fn a_cube_has_twelve_sharp_edges_and_a_flat_grid_none() {
        assert_eq!(sharp_edges(&made("cube position=[0, 0, 0] size=1"), 30.).len(), 12);
        assert!(sharp_edges(&grid(), 30.).is_empty());
    }

    #[test]
    fn hiding_a_face_hides_only_what_it_alone_holds() {
        let m = made("cube position=[0, 0, 0] size=1");
        let h = Hidden::default().hide(&m, &Chosen::one(Kind::Face, [0]));
        assert_eq!(h.faces.len(), 1);
        assert!(h.edges.is_empty() && h.vertices.is_empty());
        let rest = h.hide_rest(&m, &Chosen::one(Kind::Face, [0]));
        assert_eq!(rest.faces.len(), 5);
        let all = Hidden::of(&m, super::super::select::all(Kind::Face, &m));
        assert_eq!((all.edges.len(), all.vertices.len()), (12, 8));
        let mut c = Chosen::one(Kind::Face, [0, 1]);
        h.strip(&mut c);
        assert_eq!(c.faces.len(), 1);
    }

    /// Random soundness: paths join their ends, linked holds the start, and
    /// checker drops only what lies next to something it keeps.
    #[test]
    fn random_choices_are_sound() {
        let m = made("sphere position=[0, 0, 0] radius=1 segments=10 rings=7");
        let mut seed = 0x9E37_79B9u64;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) as usize) % n
        };
        let verts: Vec<u32> = m.vertices().map(|v| v.0).collect();
        let faces: Vec<u32> = m.faces().map(|f| f.0).collect();
        for _ in 0..40 {
            let (a, b) = (verts[next(verts.len())], verts[next(verts.len())]);
            let path = shortest_path(Kind::Vertex, &m, a, b).unwrap();
            assert!(path.contains(&a) && path.contains(&b));
            let (f, g) = (faces[next(faces.len())], faces[next(faces.len())]);
            let path = shortest_path(Kind::Face, &m, f, g).unwrap();
            assert!(path.contains(&f) && path.contains(&g));
            assert!(linked(Kind::Face, &m, f).contains(&f));
            let some: Ids = (0..12).map(|_| faces[next(faces.len())]).collect();
            let kept = checker(Kind::Face, &m, &some);
            assert!(kept.is_subset(&some) && !kept.is_empty());
            // Each dropped face touches a kept one: it is one step on.
            for d in some.difference(&kept) {
                assert!(touching(Kind::Face, &m, *d).iter().any(|t| kept.contains(t)));
            }
        }
    }
}
