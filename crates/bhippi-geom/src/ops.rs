//! Modelling operations (task G3.3, acceptance C8): selection helpers,
//! extrude, inset, bevel, loop cut, knife, bridge, fill, merge, dissolve
//! and mirror.
//!
//! Every operation reads a mesh and a selection by id, and returns a new
//! mesh built through the kernel ([`Polys::to_mesh`]), so a result that
//! would break an invariant is refused instead of returned. The result's
//! ids are numbered afresh (live vertices and faces first in id order of
//! the input, new ones after), and the same input always gives the same
//! bytes. Operations that take points away also drop loose vertices. A
//! refused operation names why in an [`OpError`] with a stable code.

use std::collections::{HashMap, HashSet};
use std::fmt;

use crate::boolean::{BoolOp, boolean};
use crate::carry::{FaceTr, Trace};
use crate::curve;
use crate::mesh::{EdgeId, FaceId, HalfEdgeId, KernelError, Mesh, VertexId};
use crate::polys::{Polys, V3, add, cross, dot, length, lerp, normalize, scale, sub};
use crate::primitive::{MAX_FACES, Primitive};

/// Most faces round a pipe or a lathe shape.
const MAX_ROUND: u32 = 1024;

/// Why an operation was refused.
#[derive(Debug, Clone, PartialEq)]
pub struct OpError {
    /// A stable machine name, such as `nothing_selected`.
    pub code: &'static str,
    pub message: String,
}

impl OpError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

impl fmt::Display for OpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for OpError {}

impl From<KernelError> for OpError {
    fn from(e: KernelError) -> Self {
        OpError::new("result_not_manifold", format!("the result would break the mesh: {e}"))
    }
}

fn build(p: &Polys) -> Result<Mesh, OpError> {
    p.to_mesh().map_err(OpError::from)
}

fn need_faces(mesh: &Mesh, faces: &[FaceId]) -> Result<(), OpError> {
    if faces.is_empty() {
        return Err(OpError::new("nothing_selected", "select at least one face"));
    }
    if let Some(f) = faces.iter().find(|f| !mesh.has_face(**f)) {
        return Err(OpError::new("missing_face", format!("there is no face {f}")));
    }
    Ok(())
}

fn need_edges(mesh: &Mesh, edges: &[EdgeId]) -> Result<(), OpError> {
    if edges.is_empty() {
        return Err(OpError::new("nothing_selected", "select at least one edge"));
    }
    if let Some(e) = edges.iter().find(|e| !mesh.has_edge(**e)) {
        return Err(OpError::new("missing_edge", format!("there is no edge {e}")));
    }
    Ok(())
}

fn need_vertices(mesh: &Mesh, verts: &[VertexId]) -> Result<(), OpError> {
    if verts.is_empty() {
        return Err(OpError::new("nothing_selected", "select at least one vertex"));
    }
    if let Some(v) = verts.iter().find(|v| !mesh.has_vertex(**v)) {
        return Err(OpError::new("missing_vertex", format!("there is no vertex {v}")));
    }
    Ok(())
}

fn need_finite(name: &str, v: f64) -> Result<(), OpError> {
    if v.is_finite() {
        Ok(())
    } else {
        Err(OpError::new("bad_value", format!("{name} must be finite")))
    }
}

fn unique<T: Copy + Ord>(ids: &[T]) -> Vec<T> {
    let mut out = ids.to_vec();
    out.sort();
    out.dedup();
    out
}

/// The index in [`Polys::faces`] of each live face, by face id.
fn face_index(mesh: &Mesh) -> HashMap<FaceId, usize> {
    mesh.faces().enumerate().map(|(i, f)| (f, i)).collect()
}

// ----- selection -----

/// Every face.
pub fn all_faces(mesh: &Mesh) -> Vec<FaceId> {
    mesh.faces().collect()
}

/// Faces whose normal is within `max_angle` radians of `direction`.
pub fn faces_facing(mesh: &Mesh, direction: V3, max_angle: f64) -> Vec<FaceId> {
    let d = normalize(direction);
    let cos = max_angle.cos();
    mesh.faces().filter(|&f| dot(normalize(mesh.face_area_normal(f)), d) >= cos - 1e-9).collect()
}

/// The selection and every face sharing an edge with it.
pub fn grow(mesh: &Mesh, faces: &[FaceId]) -> Vec<FaceId> {
    let mut out: HashSet<FaceId> = faces.iter().copied().collect();
    for &f in faces {
        if !mesh.has_face(f) {
            continue;
        }
        for h in mesh.face_halfedges(f) {
            if let Some(g) = mesh.face(h.twin()) {
                out.insert(g);
            }
        }
    }
    let mut v: Vec<FaceId> = out.into_iter().collect();
    v.sort();
    v
}

/// Every face connected to `face` through edges.
pub fn linked(mesh: &Mesh, face: FaceId) -> Vec<FaceId> {
    let mut seen = HashSet::new();
    let mut stack = vec![face];
    while let Some(f) = stack.pop() {
        if !mesh.has_face(f) || !seen.insert(f) {
            continue;
        }
        for h in mesh.face_halfedges(f) {
            if let Some(g) = mesh.face(h.twin()) {
                stack.push(g);
            }
        }
    }
    let mut v: Vec<FaceId> = seen.into_iter().collect();
    v.sort();
    v
}

/// The edge loop through `edge`: from each end, straight on through
/// vertices with four edges, until it closes or stops.
pub fn edge_loop(mesh: &Mesh, edge: EdgeId) -> Vec<EdgeId> {
    if !mesh.has_edge(edge) {
        return Vec::new();
    }
    let mut out = vec![edge];
    let mut seen: HashSet<EdgeId> = [edge].into();
    for start in [edge.half(0), edge.half(1)] {
        let mut h = start;
        loop {
            let v = mesh.to(h);
            if mesh.valence(v) != 4 || mesh.is_border_vertex(v) {
                break;
            }
            // Straight on: two turns round the vertex from the incoming edge
            // (an outgoing half turns to the next by `next(twin)`).
            let next = mesh.next(mesh.next(h).twin());
            if !seen.insert(next.edge()) {
                break;
            }
            out.push(next.edge());
            h = next;
        }
    }
    out
}

/// The edge ring through `edge`: across quads, to the opposite edge each
/// time, until it closes or meets a face that is not a quad.
pub fn edge_ring(mesh: &Mesh, edge: EdgeId) -> Vec<EdgeId> {
    ring_walk(mesh, edge).0
}

/// The ring's edges and the quads it crosses (each with the half-edge of
/// the ring edge it enters by).
pub(crate) fn ring_walk(mesh: &Mesh, edge: EdgeId) -> (Vec<EdgeId>, Vec<HalfEdgeId>) {
    if !mesh.has_edge(edge) {
        return (Vec::new(), Vec::new());
    }
    let mut edges = vec![edge];
    let mut quads = Vec::new();
    let mut seen_e: HashSet<EdgeId> = [edge].into();
    let mut seen_f: HashSet<FaceId> = HashSet::new();
    for start in [edge.half(0), edge.half(1)] {
        let mut h = start;
        while let Some(f) = mesh.face(h) {
            if mesh.face_halfedges(f).count() != 4 || !seen_f.insert(f) {
                break;
            }
            quads.push(h);
            let opposite = mesh.next(mesh.next(h));
            if !seen_e.insert(opposite.edge()) {
                break;
            }
            edges.push(opposite.edge());
            h = opposite.twin();
        }
    }
    (edges, quads)
}

// ----- extrude and inset -----

/// Extrudes the faces as one region along their averaged normals: the
/// region moves `distance` and walls join it to where it was.
pub fn extrude_faces(mesh: &Mesh, faces: &[FaceId], distance: f64) -> Result<Mesh, OpError> {
    need_faces(mesh, faces)?;
    need_finite("distance", distance)?;
    let (mut p, map) = Polys::from_mesh(mesh);
    let index = face_index(mesh);
    // In id order, so a replay gives the same bytes.
    let faces = unique(faces);
    let selected: HashSet<FaceId> = faces.iter().copied().collect();
    // Vertex normals over the region.
    let mut normal: HashMap<u32, V3> = HashMap::new();
    for &f in &faces {
        let n = normalize(mesh.face_area_normal(f));
        for v in mesh.face_vertices(f) {
            let e = normal.entry(map[v.index()]).or_insert([0.0; 3]);
            *e = add(*e, n);
        }
    }
    let mut copy: HashMap<u32, u32> = HashMap::new();
    let mut keys: Vec<u32> = normal.keys().copied().collect();
    keys.sort();
    for v in keys {
        let n = normalize(normal[&v]);
        let q = add(p.p(v), scale(n, distance));
        copy.insert(v, p.add_point(q));
    }
    let mut walls = Vec::new();
    for &f in &faces {
        for h in mesh.face_halfedges(f) {
            let twin_selected = mesh.face(h.twin()).is_some_and(|g| selected.contains(&g));
            if !twin_selected {
                let (a, b) = (map[mesh.from(h).index()], map[mesh.to(h).index()]);
                walls.push(vec![a, b, copy[&b], copy[&a]]);
            }
        }
    }
    for &f in &faces {
        for i in p.faces[index[&f]].iter_mut() {
            *i = copy[i];
        }
    }
    p.faces.extend(walls);
    p.drop_unused();
    build(&p)
}

/// Insets each face on its own: a smaller copy of the face, `fraction` of
/// the way to its centre, joined to its edges by a ring of quads.
pub fn inset_faces(mesh: &Mesh, faces: &[FaceId], fraction: f64) -> Result<Mesh, OpError> {
    need_faces(mesh, faces)?;
    if !(fraction > 0.0 && fraction < 1.0) {
        return Err(OpError::new("bad_value", "fraction must be between 0 and 1"));
    }
    let (mut p, _) = Polys::from_mesh(mesh);
    let index = face_index(mesh);
    for f in unique(faces) {
        let fi = index[&f];
        let outer = p.faces[fi].clone();
        let c = p.centroid(&outer);
        let inner: Vec<u32> =
            outer.iter().map(|&v| p.add_point(lerp(p.p(v), c, fraction))).collect();
        let n = outer.len();
        for i in 0..n {
            let j = (i + 1) % n;
            p.faces.push(vec![outer[i], outer[j], inner[j], inner[i]]);
        }
        p.faces[fi] = inner;
    }
    build(&p)
}

// ----- bevel -----

/// Bevels the edges with one segment: each edge becomes a face `width`
/// wide, and where that leaves a gap round a vertex a corner face closes it.
/// New corners slide `width` along the neighbouring edges (at most just
/// under half their length) or, between two bevelled edges of one face, sit
/// inside that face.
pub fn bevel_edges(mesh: &Mesh, edges: &[EdgeId], width: f64) -> Result<Mesh, OpError> {
    need_edges(mesh, edges)?;
    if !(width.is_finite() && width > 0.0) {
        return Err(OpError::new("bad_value", "width must be above 0"));
    }
    let sel: HashSet<EdgeId> = edges.iter().copied().collect();
    if let Some(e) = sel.iter().find(|e| mesh.is_border_edge(**e)) {
        return Err(OpError::new(
            "border_edge",
            format!("edge {e} is on a border; bevel needs a face on both sides"),
        ));
    }
    let (mut p, map) = Polys::from_mesh(mesh);
    let index = face_index(mesh);
    let pos = |v: VertexId| mesh.position(v).expect("live").map(f64::from);

    // For each (face, corner vertex) touching a bevelled edge: the list of
    // new points replacing that corner, in the face's order.
    let mut corner: HashMap<(FaceId, VertexId), Vec<u32>> = HashMap::new();
    // Points made sliding along a plain edge, keyed by the outgoing half.
    let mut slide: HashMap<HalfEdgeId, u32> = HashMap::new();

    // Round each vertex, the edges the faces and bevels leave open, each as
    // (from, to) the way the face there runs.
    let mut ends: HashMap<VertexId, Vec<(u32, u32)>> = HashMap::new();

    let touched: Vec<VertexId> = unique(
        &sel.iter()
            .flat_map(|&e| {
                let (a, b) = mesh.edge_vertices(e);
                [a, b]
            })
            .collect::<Vec<_>>(),
    );
    for v in touched {
        if mesh.is_border_vertex(v) {
            return Err(OpError::new("border_vertex", format!("vertex {v} is on a border")));
        }
        // Outgoing halves round the vertex: the face of each lies between
        // it and the next.
        let ring: Vec<HalfEdgeId> = mesh.outgoing(v).collect();
        let n = ring.len();
        let is_sel = |h: HalfEdgeId| sel.contains(&h.edge());
        let first = (0..n).find(|&i| is_sel(ring[i])).expect("touched vertex");
        // Sectors: from a selected half to the next selected half.
        let mut i = first;
        loop {
            let s = ring[i];
            let mut plain = Vec::new();
            let mut j = (i + 1) % n;
            while !is_sel(ring[j]) {
                plain.push(ring[j]);
                j = (j + 1) % n;
            }
            let e = ring[j];
            let fan: Vec<FaceId> = (0..=plain.len())
                .map(|k| mesh.face(ring[(i + k) % n]).expect("no border here"))
                .collect();
            if plain.is_empty() {
                let d = add(
                    normalize(sub(pos(mesh.to(s)), pos(v))),
                    normalize(sub(pos(mesh.to(e)), pos(v))),
                );
                let q = p.add_point(add(pos(v), scale(d, width)));
                corner.insert((fan[0], v), vec![q]);
            } else {
                let qs: Vec<u32> = plain
                    .iter()
                    .map(|&u| slide_point(mesh, &mut p, &mut slide, u, width))
                    .collect();
                corner.insert((fan[0], v), vec![qs[0]]);
                corner.insert((fan[plain.len()], v), vec![qs[qs.len() - 1]]);
                // A face between two plain edges loses its corner and runs
                // from the later edge to the earlier one instead.
                for k in 1..plain.len() {
                    corner.insert((fan[k], v), vec![qs[k], qs[k - 1]]);
                    ends.entry(v).or_default().push((qs[k], qs[k - 1]));
                }
            }
            if j == first {
                break;
            }
            i = j;
        }
    }
    // Rewrite the faces.
    for f in mesh.faces() {
        let mut out = Vec::new();
        let mut changed = false;
        for v in mesh.face_vertices(f) {
            match corner.get(&(f, v)) {
                Some(list) => {
                    out.extend_from_slice(list);
                    changed = true;
                }
                None => out.push(map[v.index()]),
            }
        }
        if changed {
            p.faces[index[&f]] = out;
        }
    }
    // A bevel face per edge.
    for e in unique(edges) {
        let (h0, h1) = (e.half(0), e.half(1));
        let (v, w) = (mesh.from(h0), mesh.to(h0));
        // Points on the side of h0's face (left) and h1's face (right).
        let l_v = side_point(mesh, &corner, h0, true);
        let l_w = side_point(mesh, &corner, h0, false);
        let r_v = side_point(mesh, &corner, h1, false);
        let r_w = side_point(mesh, &corner, h1, true);
        // The quad's edge at v runs l_v → r_v; at w, r_w → l_w. At a vertex
        // with only one other edge both sides share a point.
        let mut quad = vec![l_w, l_v];
        if r_v != l_v {
            quad.push(r_v);
            ends.entry(v).or_default().push((l_v, r_v));
        }
        if r_w != l_w {
            quad.push(r_w);
            ends.entry(w).or_default().push((r_w, l_w));
        }
        if quad.len() >= 3 {
            p.faces.push(quad);
        }
    }
    // Corner faces where the open edges leave a gap (two close each other).
    let mut verts: Vec<VertexId> = ends.keys().copied().collect();
    verts.sort();
    for v in verts {
        let list = &ends[&v];
        if list.len() < 3 {
            continue;
        }
        // The cap holds each end edge reversed; chain them.
        let next: HashMap<u32, u32> = list.iter().map(|&(a, b)| (b, a)).collect();
        let start = list[0].1;
        let mut cap = vec![start];
        let mut at = next[&start];
        while at != start {
            cap.push(at);
            at = *next.get(&at).ok_or_else(|| {
                OpError::new("bevel_failed", format!("corner at vertex {v} does not close"))
            })?;
            if cap.len() > list.len() {
                return Err(OpError::new(
                    "bevel_failed",
                    format!("corner at vertex {v} does not close"),
                ));
            }
        }
        p.faces.push(cap);
    }
    p.drop_unused();
    build(&p)
}

/// The point `width` along the plain outgoing half `u` (made once).
fn slide_point(
    mesh: &Mesh,
    p: &mut Polys,
    slide: &mut HashMap<HalfEdgeId, u32>,
    u: HalfEdgeId,
    width: f64,
) -> u32 {
    *slide.entry(u).or_insert_with(|| {
        let a = mesh.position(mesh.from(u)).expect("live").map(f64::from);
        let b = mesh.position(mesh.to(u)).expect("live").map(f64::from);
        let d = sub(b, a);
        let t = (width / length(d).max(1e-300)).min(0.49);
        p.add_point(add(a, scale(d, t)))
    })
}

/// The new point at the start (`at_start`) or end of bevelled half `h`,
/// on the side of `h`'s face: the corner point next to `h`.
fn side_point(
    mesh: &Mesh,
    corner: &HashMap<(FaceId, VertexId), Vec<u32>>,
    h: HalfEdgeId,
    at_start: bool,
) -> u32 {
    let f = mesh.face(h).expect("bevelled edges are not borders");
    if at_start {
        *corner[&(f, mesh.from(h))].last().expect("point")
    } else {
        corner[&(f, mesh.to(h))][0]
    }
}

// ----- loop cut and knife -----

/// Which way along each ring edge a cut is measured: side by side with the
/// first edge's own direction.
pub(crate) fn ring_ways(
    mesh: &Mesh,
    edge: EdgeId,
    quads: &[HalfEdgeId],
) -> HashMap<EdgeId, (VertexId, VertexId)> {
    let mut dir = HashMap::new();
    // Orient: the first edge runs from(h0) → to(h0); across a quad entered
    // by h, the opposite edge runs parallel as to(opp) → from(opp).
    dir.insert(edge, mesh.edge_vertices(edge));
    for &h in quads {
        let opp = mesh.next(mesh.next(h));
        let (a, b) = dir.get(&h.edge()).copied().unwrap_or((mesh.from(h), mesh.to(h)));
        let parallel = if mesh.from(h) == a && mesh.to(h) == b {
            (mesh.to(opp), mesh.from(opp))
        } else {
            (mesh.from(opp), mesh.to(opp))
        };
        dir.entry(opp.edge()).or_insert(parallel);
    }
    dir
}

/// The lines [`loop_cut`] would add, to show before it is run.
pub fn loop_lines(mesh: &Mesh, edge: EdgeId, fraction: f64) -> Vec<[V3; 2]> {
    let (_, quads) = ring_walk(mesh, edge);
    let dir = ring_ways(mesh, edge, &quads);
    let at = |e: EdgeId| {
        let (a, b) = dir[&e];
        let [a, b] = [a, b].map(|v| mesh.position(v).unwrap_or_default().map(f64::from));
        lerp(a, b, fraction)
    };
    quads.iter().map(|h| [at(h.edge()), at(mesh.next(mesh.next(*h)).edge())]).collect()
}

/// Cuts the quads of the edge ring through `edge` in two, `fraction` of
/// the way along each ring edge (measured from the side of `edge`'s first
/// half). A face that is not a quad where the ring stops gains the new
/// corner.
pub fn loop_cut(mesh: &Mesh, edge: EdgeId, fraction: f64) -> Result<Mesh, OpError> {
    need_edges(mesh, &[edge])?;
    if !(fraction > 0.0 && fraction < 1.0) {
        return Err(OpError::new("bad_value", "fraction must be between 0 and 1"));
    }
    let (edges, quads) = ring_walk(mesh, edge);
    if quads.is_empty() {
        return Err(OpError::new(
            "no_ring",
            format!("no four-sided face touches edge {edge}; a loop cut runs across quads"),
        ));
    }
    let (mut p, map) = Polys::from_mesh(mesh);
    let index = face_index(mesh);
    // The cut point on each ring edge, keyed by the edge.
    let mut cut: HashMap<EdgeId, u32> = HashMap::new();
    let dir = ring_ways(mesh, edge, &quads);
    for &e in &edges {
        let (a, b) = dir[&e];
        let q = lerp(p.p(map[a.index()]), p.p(map[b.index()]), fraction);
        cut.insert(e, p.add_point(q));
    }
    let ring_faces: HashSet<FaceId> = quads.iter().map(|&h| mesh.face(h).expect("quad")).collect();
    // Split ring quads.
    for &h in &quads {
        let f = mesh.face(h).expect("quad");
        let h1 = mesh.next(h);
        let h2 = mesh.next(h1);
        let h3 = mesh.next(h2);
        let (a, b, c, d) = (
            map[mesh.from(h).index()],
            map[mesh.to(h).index()],
            map[mesh.to(h1).index()],
            map[mesh.to(h2).index()],
        );
        let (m1, m2) = (cut[&h.edge()], cut[&h2.edge()]);
        // A ring that crosses itself also cuts the quad's other two edges.
        let mut first = vec![a, m1, m2, d];
        first.extend(cut.get(&h3.edge()));
        let mut second = vec![m1, b];
        second.extend(cut.get(&h1.edge()));
        second.extend([c, m2]);
        p.faces[index[&f]] = first;
        p.faces.push(second);
    }
    // Other faces on a ring edge gain the corner.
    let cut_edges: HashSet<EdgeId> = edges.iter().copied().collect();
    for f in mesh.faces() {
        if ring_faces.contains(&f) {
            continue;
        }
        let mut out = Vec::new();
        let mut changed = false;
        for h in mesh.face_halfedges(f) {
            out.push(map[mesh.from(h).index()]);
            if cut_edges.contains(&h.edge()) {
                out.push(cut[&h.edge()]);
                changed = true;
            }
        }
        if changed {
            p.faces[index[&f]] = out;
        }
    }
    build(&p)
}

/// Cuts every face the plane through `point` with `normal` crosses, adding
/// the edges along the cut (a knife across the whole mesh).
pub fn knife_plane(mesh: &Mesh, point: V3, normal: V3) -> Result<Mesh, OpError> {
    let n = normalize(normal);
    if length(n) == 0.0 {
        return Err(OpError::new("bad_value", "normal must not be zero"));
    }
    let (mut p, _) = Polys::from_mesh(mesh);
    let eps = 1e-7;
    let side = |p: &Polys, i: u32| {
        let d = dot(sub(p.p(i), point), n);
        if d.abs() <= eps {
            0
        } else if d > 0.0 {
            1
        } else {
            -1
        }
    };
    let mut cut: HashMap<(u32, u32), u32> = HashMap::new();
    let count = p.faces.len();
    for fi in 0..count {
        let f = p.faces[fi].clone();
        let face_n = p.face_normal(&f);
        let along = cross(n, face_n);
        let mut out = Vec::new();
        let mut on = Vec::new();
        for (i, &a) in f.iter().enumerate() {
            let b = f[(i + 1) % f.len()];
            let (sa, sb) = (side(&p, a), side(&p, b));
            if sa == 0 {
                on.push(a);
            }
            out.push(a);
            if sa * sb < 0 {
                let key = (a.min(b), a.max(b));
                let m = match cut.get(&key) {
                    Some(&m) => m,
                    None => {
                        let (da, db) = (dot(sub(p.p(a), point), n), dot(sub(p.p(b), point), n));
                        let q = lerp(p.p(a), p.p(b), da / (da - db));
                        let m = p.add_point(q);
                        cut.insert(key, m);
                        m
                    }
                };
                on.push(m);
                out.push(m);
            }
        }
        // Along the cut, each stretch between two crossings that lies inside
        // the face splits it (a dented face can be crossed several times).
        on.sort_by(|&a, &b| dot(p.p(a), along).total_cmp(&dot(p.p(b), along)));
        let mut pieces = vec![out];
        for w in on.windows(2) {
            let middle = lerp(p.p(w[0]), p.p(w[1]), 0.5);
            let Some((k, i, j)) = pieces.iter().enumerate().find_map(|(k, q)| {
                let i = q.iter().position(|x| *x == w[0])?;
                let j = q.iter().position(|x| *x == w[1])?;
                inside(&p, q, face_n, middle).then_some((k, i.min(j), i.max(j)))
            }) else {
                continue;
            };
            let q = pieces[k].clone();
            if j - i < 2 || i + q.len() - j < 2 {
                continue; // Already an edge.
            }
            pieces[k] = q[i..=j].to_vec();
            pieces.push(q[j..].iter().chain(&q[..=i]).copied().collect());
        }
        let mut pieces = pieces.into_iter();
        p.faces[fi] = pieces.next().expect("a piece");
        p.faces.extend(pieces);
    }
    build(&p)
}

/// Whether `q`, in the plane of the face, lies inside it (seen along the
/// axis the normal leans to most).
fn inside(p: &Polys, face: &[u32], normal: V3, q: V3) -> bool {
    let axis = (0..3).max_by(|&a, &b| normal[a].abs().total_cmp(&normal[b].abs())).expect("axes");
    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
    let mut odd = false;
    for (i, &a) in face.iter().enumerate() {
        let (a, b) = (p.p(a), p.p(face[(i + 1) % face.len()]));
        if (a[v] > q[v]) != (b[v] > q[v])
            && q[u] < a[u] + (b[u] - a[u]) * (q[v] - a[v]) / (b[v] - a[v])
        {
            odd = !odd;
        }
    }
    odd
}

// ----- borders: fill and bridge -----

/// The border loop through a border edge, as point indices in the
/// direction of the border half-edges (the way a filling face runs).
fn border_loop(mesh: &Mesh, map: &[u32], edge: EdgeId) -> Result<Vec<u32>, OpError> {
    if !mesh.has_edge(edge) {
        return Err(OpError::new("missing_edge", format!("there is no edge {edge}")));
    }
    let start = [edge.half(0), edge.half(1)]
        .into_iter()
        .find(|&h| mesh.is_border_half(h))
        .ok_or_else(|| OpError::new("not_a_border", format!("edge {edge} is not on a border")))?;
    Ok(mesh.loop_from(start).map(|h| map[mesh.from(h).index()]).collect())
}

/// Closes the hole whose border runs through `edge` with one face.
pub fn fill(mesh: &Mesh, edge: EdgeId) -> Result<Mesh, OpError> {
    let (mut p, map) = Polys::from_mesh(mesh);
    let ring = border_loop(mesh, &map, edge)?;
    p.faces.push(ring);
    build(&p)
}

/// Joins two border loops (through `a` and `b`) with a band of quads. The
/// loops need the same number of edges; corners are paired to keep the
/// band's total length shortest.
pub fn bridge(mesh: &Mesh, a: EdgeId, b: EdgeId) -> Result<Mesh, OpError> {
    let (mut p, map) = Polys::from_mesh(mesh);
    let la = border_loop(mesh, &map, a)?;
    let lb = border_loop(mesh, &map, b)?;
    if la.contains(&lb[0]) {
        return Err(OpError::new("same_loop", "both edges are on the same border loop"));
    }
    if la.len() != lb.len() {
        return Err(OpError::new(
            "loops_differ",
            format!(
                "the loops have {} and {} edges; bridge needs the same number",
                la.len(),
                lb.len()
            ),
        ));
    }
    let n = la.len();
    // a_i pairs with b_(off - i): the loops run opposite ways across the band.
    let best = (0..n)
        .min_by(|&x, &y| {
            let cost = |off: usize| -> f64 {
                (0..n).map(|i| length(sub(p.p(la[i]), p.p(lb[(off + n - i) % n])))).sum()
            };
            cost(x).total_cmp(&cost(y))
        })
        .expect("loop not empty");
    for i in 0..n {
        let j = (i + 1) % n;
        let bi = lb[(best + n - i) % n];
        let bj = lb[(best + n - j) % n];
        // a_i → a_j along A's border; b_j → b_i along B's border.
        p.faces.push(vec![la[i], la[j], bj, bi]);
    }
    build(&p)
}

// ----- merge and dissolve -----

/// Merges the vertices into one at their centre. Faces that lose corners
/// shrink; faces left with fewer than three go.
pub fn merge_vertices(mesh: &Mesh, verts: &[VertexId]) -> Result<Mesh, OpError> {
    need_vertices(mesh, verts)?;
    let (mut p, map) = Polys::from_mesh(mesh);
    let ids: Vec<u32> = unique(verts).iter().map(|v| map[v.index()]).collect();
    let mut c = [0.0; 3];
    for &i in &ids {
        c = add(c, p.p(i));
    }
    let c = scale(c, 1.0 / ids.len() as f64);
    let keep = ids[0];
    p.points[keep as usize] = c;
    let set: HashSet<u32> = ids.iter().copied().collect();
    for f in &mut p.faces {
        for i in f.iter_mut() {
            if set.contains(i) {
                *i = keep;
            }
        }
    }
    tidy_faces(&mut p);
    remove_face_pairs(&mut p);
    p.drop_unused();
    build(&p)
}

/// Merges vertices closer than `distance`.
pub fn merge_by_distance(mesh: &Mesh, distance: f64) -> Result<Mesh, OpError> {
    if !(distance.is_finite() && distance >= 0.0) {
        return Err(OpError::new("bad_value", "distance must be 0 or more"));
    }
    let (mut p, _) = Polys::from_mesh(mesh);
    p.weld(distance);
    remove_face_pairs(&mut p);
    p.drop_unused();
    build(&p)
}

/// Drops repeated neighbouring corners and faces with fewer than three.
pub(crate) fn tidy_faces(p: &mut Polys) {
    tidy_traced(p, None);
}

/// [`tidy_faces`], keeping a trace of where each face came from in step.
pub(crate) fn tidy_traced(p: &mut Polys, mut tr: Option<&mut Trace>) {
    for (i, f) in p.faces.iter_mut().enumerate() {
        let mut idx: Vec<usize> = Vec::with_capacity(f.len());
        for j in 0..f.len() {
            if idx.last().is_none_or(|&l| f[l] != f[j]) {
                idx.push(j);
            }
        }
        while idx.len() > 1 && f[idx[0]] == f[*idx.last().expect("not empty")] {
            idx.pop();
        }
        if idx.len() != f.len() {
            *f = idx.iter().map(|&j| f[j]).collect();
            if let Some(t) = tr.as_deref_mut() {
                let c = &mut t[i].corners;
                *c = idx.iter().map(|&j| c[j].clone()).collect();
            }
        }
    }
    let keep: Vec<bool> = p.faces.iter().map(|f| f.len() >= 3).collect();
    retain_faces(p, tr, &keep);
}

/// Keeps the faces whose flag is set, and their traces.
pub(crate) fn retain_faces(p: &mut Polys, tr: Option<&mut Trace>, keep: &[bool]) {
    let mut i = 0;
    p.faces.retain(|_| {
        i += 1;
        keep[i - 1]
    });
    if let Some(t) = tr {
        let mut i = 0;
        t.retain(|_| {
            i += 1;
            keep[i - 1]
        });
    }
}

/// Removes pairs of faces over the same corners facing opposite ways (two
/// copies of one face pressed together, as merging or mirroring makes).
pub(crate) fn remove_face_pairs(p: &mut Polys) {
    remove_face_pairs_traced(p, None);
}

pub(crate) fn remove_face_pairs_traced(p: &mut Polys, tr: Option<&mut Trace>) {
    let mut by_set: HashMap<Vec<u32>, Vec<usize>> = HashMap::new();
    for (i, f) in p.faces.iter().enumerate() {
        let mut k = f.clone();
        k.sort();
        by_set.entry(k).or_default().push(i);
    }
    let mut keep = vec![true; p.faces.len()];
    for list in by_set.values() {
        if list.len() == 2 {
            keep[list[0]] = false;
            keep[list[1]] = false;
        }
    }
    retain_faces(p, tr, &keep);
}

/// Removes the edges, joining the faces on each side into one.
pub fn dissolve_edges(mesh: &Mesh, edges: &[EdgeId]) -> Result<Mesh, OpError> {
    need_edges(mesh, edges)?;
    let mut m = mesh.clone();
    for &e in edges {
        if !m.has_edge(e) {
            continue; // Already gone with an earlier join.
        }
        m.join_faces(e)
            .map_err(|err| OpError::new("cannot_dissolve", format!("edge {e}: {err}")))?;
    }
    let (p, _) = Polys::from_mesh(&m);
    build(&p)
}

/// Removes the vertices: the faces round each become one face over its
/// neighbours. On a border the open fan becomes one face whose new edge
/// runs between the vertex's two border neighbours (G4.23: no hole). A
/// vertex alone, or one that would leave fewer than three corners, is
/// refused.
pub fn dissolve_vertices(mesh: &Mesh, verts: &[VertexId]) -> Result<Mesh, OpError> {
    need_vertices(mesh, verts)?;
    let (mut p, map) = Polys::from_mesh(mesh);
    let index = face_index(mesh);
    let mut dead_faces: HashSet<usize> = HashSet::new();
    let mut gone: HashSet<VertexId> = HashSet::new();
    for &v in verts {
        if !gone.insert(v) {
            continue;
        }
        if mesh.valence(v) == 0 {
            return Err(OpError::new("cannot_dissolve", format!("vertex {v} has no edges")));
        }
        let fan: Vec<FaceId> = mesh.outgoing(v).filter_map(|h| mesh.face(h)).collect();
        if fan.iter().any(|f| dead_faces.contains(&index[f])) {
            return Err(OpError::new(
                "cannot_dissolve",
                format!("vertex {v} shares a face with another dissolved vertex"),
            ));
        }
        // Each face contributes the path from v's next corner round to v's previous one.
        let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
        let vi = map[v.index()];
        for &f in &fan {
            let corners = &p.faces[index[&f]];
            let at = corners.iter().position(|&c| c == vi).expect("corner");
            let k = corners.len();
            let path: Vec<u32> = (1..k).map(|s| corners[(at + s) % k]).collect();
            next.insert(path[0], path);
        }
        // On a border the fan is open: from the path nothing leads into.
        let reached: HashSet<u32> = next.values().map(|path| path[path.len() - 1]).collect();
        let open = next.keys().filter(|k| !reached.contains(k)).min().copied();
        let start = open.unwrap_or_else(|| *next.keys().min().expect("fan"));
        let mut out = Vec::new();
        let mut at = start;
        loop {
            let Some(path) = next.get(&at) else {
                if open.is_some() {
                    out.push(at);
                    break;
                }
                return Err(OpError::new(
                    "cannot_dissolve",
                    format!("faces round vertex {v} do not close"),
                ));
            };
            out.extend_from_slice(&path[..path.len() - 1]);
            at = *path.last().expect("path");
            if at == start || out.len() > p.points.len() {
                break;
            }
        }
        if out.len() < 3 {
            return Err(OpError::new(
                "cannot_dissolve",
                format!("removing vertex {v} would leave fewer than three corners"),
            ));
        }
        for &f in &fan {
            dead_faces.insert(index[&f]);
        }
        p.faces.push(out);
    }
    let mut i = 0;
    p.faces.retain(|_| {
        i += 1;
        !dead_faces.contains(&(i - 1))
    });
    p.drop_unused();
    build(&p)
}

// ----- mirror -----

/// An axis of the object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    pub fn index(self) -> usize {
        self as usize
    }
    pub fn name(self) -> &'static str {
        ["x", "y", "z"][self.index()]
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "x" | "X" => Some(Axis::X),
            "y" | "Y" => Some(Axis::Y),
            "z" | "Z" => Some(Axis::Z),
            _ => None,
        }
    }
}

/// Polys plus their mirror image across the plane `axis = 0`; points within
/// `merge` of the plane are snapped onto it and welded, and faces lying
/// on the plane twice go.
pub(crate) fn mirror_polys(p: &Polys, axis: Axis, merge: f64) -> Polys {
    mirror_traced(p, axis, merge, None)
}

/// [`mirror_polys`]; `tr` comes in as the trace of `p` and leaves as the
/// trace of the result.
pub(crate) fn mirror_traced(
    p: &Polys,
    axis: Axis,
    merge: f64,
    mut tr: Option<&mut Trace>,
) -> Polys {
    if let Some(t) = tr.as_deref_mut() {
        let copies: Vec<_> = t.iter().map(FaceTr::reversed).collect();
        t.extend(copies);
    }
    let k = axis.index();
    let mut a = p.clone();
    for q in &mut a.points {
        if q[k].abs() <= merge {
            q[k] = 0.0;
        }
    }
    let mut b = a.clone();
    b.map_points(|mut q| {
        q[k] = -q[k];
        q
    });
    b.flip();
    a.append(&b);
    if merge > 0.0 {
        // Weld only the points on the plane, by exact coordinates.
        let mut first: HashMap<[u64; 3], u32> = HashMap::new();
        let mut map: Vec<u32> = (0..a.points.len() as u32).collect();
        for (i, q) in a.points.iter().enumerate() {
            if q[k] == 0.0 {
                let key = q.map(|c| (c + 0.0).to_bits());
                map[i] = *first.entry(key).or_insert(i as u32);
            }
        }
        for f in &mut a.faces {
            for i in f.iter_mut() {
                *i = map[*i as usize];
            }
        }
        tidy_traced(&mut a, tr.as_deref_mut());
        remove_face_pairs_traced(&mut a, tr);
        a.drop_unused();
    }
    a
}

/// The mesh and its mirror image across the plane through the origin
/// square to `axis`, joined where they meet (within `merge`).
pub fn mirror(mesh: &Mesh, axis: Axis, merge: f64) -> Result<Mesh, OpError> {
    if !(merge.is_finite() && merge >= 0.0) {
        return Err(OpError::new("bad_value", "merge must be 0 or more"));
    }
    let (p, _) = Polys::from_mesh(mesh);
    build(&mirror_polys(&p, axis, merge))
}

// ----- parts and solids (G3.14) -----

/// A box with its own length along each axis.
pub fn box_part(position: [f32; 3], size: [f32; 3]) -> Result<Polys, OpError> {
    if size.iter().any(|s| *s <= 0.0) {
        return Err(OpError::new("bad_size", "every length of the box must be more than 0"));
    }
    let mut part =
        Primitive::Cube { size: 1.0 }.polys().map_err(|e| OpError::new(e.code, e.message))?;
    part.map_points(|q| [0, 1, 2].map(|k| q[k] * f64::from(size[k]) + f64::from(position[k])));
    Ok(part)
}

/// A closed cylinder lying along `axis`.
pub fn cylinder_part(
    position: [f32; 3],
    axis: Axis,
    radius: f32,
    depth: f32,
    segments: u32,
) -> Result<Polys, OpError> {
    let mut part =
        Primitive::Cylinder { radius: f64::from(radius), depth: f64::from(depth), segments }
            .polys()
            .map_err(|e| OpError::new(e.code, e.message))?;
    // The axes turned round in order, so the faces keep facing out.
    let turn = axis.index() + 1;
    part.map_points(|q| {
        let mut out = position.map(f64::from);
        for k in 0..3 {
            out[(k + turn) % 3] += q[k];
        }
        out
    });
    Ok(part)
}

/// A round bar along a path.
pub fn pipe_part(path: &[[f32; 3]], radius: f32, segments: u32) -> Result<Polys, OpError> {
    if radius <= 0.0 || !(3..=MAX_ROUND).contains(&segments) {
        return Err(OpError::new(
            "bad_size",
            format!("a pipe needs a radius over 0 and 3 to {MAX_ROUND} segments"),
        ));
    }
    let path: Vec<V3> = path.iter().map(|q| q.map(f64::from)).collect();
    let mesh = curve::sweep(&curve::profile::circle(f64::from(radius), segments), &path, true)
        .map_err(|e| OpError::new(e.code, e.message))?;
    Ok(Polys::from_mesh(&mesh).0)
}

/// An outline of (radius, height) turned a whole turn round the z axis.
pub fn lathe_part(
    position: [f32; 3],
    outline: &[[f32; 2]],
    segments: u32,
) -> Result<Polys, OpError> {
    if !(3..=MAX_ROUND).contains(&segments) {
        return Err(OpError::new("bad_size", format!("give 3 to {MAX_ROUND} segments")));
    }
    let outline: Vec<[f64; 2]> = outline.iter().map(|q| q.map(f64::from)).collect();
    let mesh = curve::revolve(&outline, std::f64::consts::TAU, segments, false)
        .map_err(|e| OpError::new(e.code, e.message))?;
    let mut part = Polys::from_mesh(&mesh).0;
    part.map_points(|q| [0, 1, 2].map(|k| q[k] + f64::from(position[k])));
    Ok(part)
}

/// Seamless object-space displacement. Integer wave frequencies tile a square grid.
pub fn relief(mesh: &Mesh, stone: f64, wave: f64) -> Result<Mesh, OpError> {
    if !stone.is_finite() || !wave.is_finite() {
        return Err(OpError::new("bad_value", "non-finite relief"));
    }
    let mut out = mesh.clone();
    let faces = all_faces(mesh);
    place_faces(&mut out, &faces, |p, m| {
        let [x, y, z] = p;
        let grain = (5. * x + 3. * y + 2. * z).sin() * (7. * y - 4. * z).cos();
        let seam = (16. * z + 2. * x + grain * 1.6).sin().abs();
        let grit = (23. * x - 13. * y + 7. * z).sin() * (17. * y + 21. * z).cos();
        let mut q = add(
            p,
            scale(normalize(sub(p, m)), stone * (grain + 0.55 * (seam - 0.6) + 0.28 * grit)),
        );
        let a = x * std::f64::consts::TAU;
        let b = y * std::f64::consts::TAU;
        q[2] += wave
            * ((2. * a + 6. * b + 0.65 * (a - b).sin()).sin()
                + 0.4 * (11. * b - 3. * a).sin()
                + 0.18 * (21. * b + 8. * a).sin()
                + 0.09 * (17. * a - 26. * b).cos());
        q
    })?;
    Ok(out)
}

/// Moves every corner of `faces` by `to(position, middle of the selection)`.
/// Returns the vertices moved. A missing face changes nothing.
pub fn place_faces(
    mesh: &mut Mesh,
    faces: &[FaceId],
    to: impl Fn(V3, V3) -> V3,
) -> Result<Vec<VertexId>, KernelError> {
    if let Some(f) = faces.iter().find(|f| !mesh.has_face(**f)) {
        return Err(KernelError::Missing { what: "face", id: f.0 });
    }
    let mut ids: Vec<VertexId> = faces.iter().flat_map(|f| mesh.face_vertices(*f)).collect();
    ids.sort();
    ids.dedup();
    let at = |mesh: &Mesh, v: VertexId| mesh.position(v).unwrap_or_default().map(f64::from);
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for &v in &ids {
        let q = at(mesh, v);
        for k in 0..3 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    let middle = lerp(lo, hi, 0.5);
    for &v in &ids {
        let q = to(at(mesh, v), middle);
        mesh.set_position(v, q.map(|c| c as f32))?;
    }
    Ok(ids)
}

/// Catmull–Clark, `levels` times.
pub fn subdivide(mesh: &Mesh, levels: u32) -> Result<Mesh, OpError> {
    if !(1..=4).contains(&levels) {
        return Err(OpError::new("bad_value", "levels must be 1 to 4"));
    }
    if mesh.face_count() == 0 {
        return Err(OpError::new("nothing_selected", "the mesh has no faces"));
    }
    let corners: usize = mesh.faces().map(|f| mesh.face_vertices(f).count()).sum();
    if corners.saturating_mul(4usize.pow(levels - 1)) > MAX_FACES {
        return Err(OpError::new("too_many_faces", "that would make more than 10 million faces"));
    }
    let (mut p, map) = Polys::from_mesh(mesh);
    // Creased edges stay sharp (G4.23).
    let mut creases = crate::edges::crease_map(mesh, &map);
    for _ in 0..levels {
        (p, creases) = crate::modifier::catmull_clark_creased(&p, &creases);
    }
    build(&p)
}

fn closed(mesh: &Mesh) -> Result<(), OpError> {
    if mesh.face_count() == 0 || !mesh.is_closed() {
        return Err(OpError::new(
            "not_closed",
            "only closed parts can be joined or cut; fill the holes first",
        ));
    }
    Ok(())
}

/// Every part of the mesh joined into one solid where they overlap.
pub fn union_parts(mesh: &Mesh) -> Result<Mesh, OpError> {
    closed(mesh)?;
    let mut left: HashSet<FaceId> = mesh.faces().collect();
    let mut parts = Vec::new();
    for f in mesh.faces() {
        if !left.contains(&f) {
            continue;
        }
        let shell = linked(mesh, f);
        shell.iter().for_each(|f| {
            left.remove(f);
        });
        let (mut p, map) = Polys::from_mesh(mesh);
        p.faces = shell
            .iter()
            .map(|f| mesh.face_vertices(*f).map(|v| map[v.index()]).collect())
            .collect();
        p.drop_unused();
        if p.volume() <= 0.0 {
            return Err(OpError::new(
                "inside_out",
                format!("the part with face {f} is inside out"),
            ));
        }
        parts.push(build(&p)?);
    }
    let mut parts = parts.into_iter();
    let (Some(first), Some(second)) = (parts.next(), parts.next()) else {
        return Err(OpError::new("one_part", "there is only one part"));
    };
    std::iter::once(second).chain(parts).try_fold(first, |all, part| {
        boolean(&all, &part, BoolOp::Union).map_err(|e| OpError::new(e.code, e.message))
    })
}

/// The mesh with `tool` cut out of it.
pub fn cut(mesh: &Mesh, tool: &Polys) -> Result<Mesh, OpError> {
    closed(mesh)?;
    let before = mesh.volume();
    let out = boolean(mesh, &build(tool)?, BoolOp::Difference)
        .map_err(|e| OpError::new(e.code, e.message))?;
    if out.face_count() == 0 {
        return Err(OpError::new("nothing_left", "that would cut the whole mesh away"));
    }
    if (before - out.volume()).abs() <= before.abs() * 1e-9 {
        return Err(OpError::new("cuts_nothing", "the cutter does not touch the mesh"));
    }
    Ok(out)
}

/// The unit normal of a face.
pub fn face_normal(mesh: &Mesh, f: FaceId) -> V3 {
    normalize(mesh.face_area_normal(f))
}
