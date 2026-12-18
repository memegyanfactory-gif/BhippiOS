//! Cutting tools (engine plan G4.22): the knife along clicked points, loop
//! cuts with several loops and a slide, Maya's multi-cut from edge to edge,
//! bisect with a side kept and the cut filled, and edge and vertex slide.
//!
//! Every cut is the same step underneath: chords, each joining two places
//! on one face (a vertex, or a point on an edge), split that face. Points
//! on edges are put into the faces on both sides, so the mesh stays one
//! surface; a point no chord uses is not made. Results are built through
//! the kernel ([`Polys::to_mesh`]), so what would break an invariant is
//! refused, never returned. Slides only move vertices and keep every id.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::mesh::{EdgeId, FaceId, Mesh, VertexId};
use crate::ops::{self, OpError, ring_walk, ring_ways};
use crate::polys::{Polys, V3, add, cross, dot, length, lerp, normalize, scale, sub};

/// Most loops one loop cut makes.
pub const MAX_LOOPS: u32 = 64;

/// Closer than this (as a fraction of the edge) to an end is the end.
const END: f64 = 1e-5;

/// A place a cut runs through: a vertex, or a point on an edge, `t` of
/// the way from the edge's first vertex to its second (as
/// [`Mesh::edge_vertices`] gives them).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stop {
    Vertex(VertexId),
    Edge(EdgeId, f64),
}

impl Stop {
    /// A point on an edge; at an end, that end's vertex.
    pub fn on_edge(mesh: &Mesh, e: EdgeId, t: f64) -> Stop {
        let (a, b) = mesh.edge_vertices(e);
        if t <= END {
            Stop::Vertex(a)
        } else if t >= 1.0 - END {
            Stop::Vertex(b)
        } else {
            Stop::Edge(e, t)
        }
    }

    fn tidy(self, mesh: &Mesh) -> Result<Stop, OpError> {
        match self {
            Stop::Vertex(v) if mesh.has_vertex(v) => Ok(self),
            Stop::Vertex(v) => {
                Err(OpError::new("missing_vertex", format!("there is no vertex {v}")))
            }
            Stop::Edge(e, _) if !mesh.has_edge(e) => {
                Err(OpError::new("missing_edge", format!("there is no edge {e}")))
            }
            Stop::Edge(_, t) if !(0.0..=1.0).contains(&t) => {
                Err(OpError::new("bad_value", "a place on an edge is 0 to 1 along it"))
            }
            Stop::Edge(e, t) => Ok(Stop::on_edge(mesh, e, t)),
        }
    }

    /// Where it is.
    pub fn position(self, mesh: &Mesh) -> V3 {
        let at = |v: VertexId| mesh.position(v).unwrap_or_default().map(f64::from);
        match self {
            Stop::Vertex(v) => at(v),
            Stop::Edge(e, t) => {
                let (a, b) = mesh.edge_vertices(e);
                lerp(at(a), at(b), t)
            }
        }
    }

    /// The faces it lies on.
    fn faces(self, mesh: &Mesh) -> Vec<FaceId> {
        let mut out: Vec<FaceId> = match self {
            Stop::Vertex(v) => mesh.outgoing(v).filter_map(|h| mesh.face(h)).collect(),
            Stop::Edge(e, _) => {
                [e.half(0), e.half(1)].iter().filter_map(|h| mesh.face(*h)).collect()
            }
        };
        out.sort();
        out.dedup();
        out
    }

    /// A key that is the same for the same place.
    fn key(self) -> (u8, u32, i64) {
        match self {
            Stop::Vertex(v) => (0, v.0, 0),
            Stop::Edge(e, t) => (1, e.0, (t * 1e9).round() as i64),
        }
    }
}

/// Two places joined across one face (`None`: the face they share).
type Chord = (Stop, Stop, Option<FaceId>);

/// Splits faces along chords. Chords that would run along an edge or cross
/// one made before in the same face are left out; when none is left the
/// cut is refused (`nothing_cut`).
pub fn cut_chords(mesh: &Mesh, chords: &[(Stop, Stop, Option<FaceId>)]) -> Result<Mesh, OpError> {
    let (mut p, map) = Polys::from_mesh(mesh);
    let old = p.points.len();
    let face_at: HashMap<FaceId, usize> = mesh.faces().enumerate().map(|(i, f)| (f, i)).collect();
    // The point of each place, made once.
    let mut index: HashMap<(u8, u32, i64), u32> = HashMap::new();
    let mut on_edge: BTreeMap<EdgeId, Vec<(f64, u32)>> = BTreeMap::new();
    let mut point_of = |p: &mut Polys, s: Stop| -> u32 {
        match s {
            Stop::Vertex(v) => map[v.index()],
            Stop::Edge(e, t) => *index.entry(s.key()).or_insert_with(|| {
                let i = p.add_point(s.position(mesh));
                on_edge.entry(e).or_default().push((t, i));
                i
            }),
        }
    };
    let mut by_face: BTreeMap<usize, Vec<(u32, u32)>> = BTreeMap::new();
    for &(a, b, face) in chords {
        let (a, b) = (a.tidy(mesh)?, b.tidy(mesh)?);
        let face = match face {
            Some(f) if mesh.has_face(f) => f,
            Some(f) => return Err(OpError::new("missing_face", format!("there is no face {f}"))),
            None => {
                let fb = b.faces(mesh);
                let Some(f) = a.faces(mesh).into_iter().find(|f| fb.contains(f)) else {
                    return Err(OpError::new(
                        "not_on_one_face",
                        "each step of a cut joins two places on the same face",
                    ));
                };
                f
            }
        };
        if !(a.faces(mesh).contains(&face) && b.faces(mesh).contains(&face)) {
            return Err(OpError::new(
                "not_on_one_face",
                format!("a chord's ends are not both on face {face}"),
            ));
        }
        let (i, j) = (point_of(&mut p, a), point_of(&mut p, b));
        by_face.entry(face_at[&face]).or_default().push((i, j));
    }
    for points in on_edge.values_mut() {
        points.sort_by(|x, y| x.0.total_cmp(&y.0));
    }
    // Every face gains the points on its edges.
    for (fi, f) in mesh.faces().enumerate() {
        let mut out = Vec::new();
        for h in mesh.face_halfedges(f) {
            out.push(map[mesh.from(h).index()]);
            if let Some(points) = on_edge.get(&h.edge()) {
                let forward = mesh.edge_vertices(h.edge()).0 == mesh.from(h);
                if forward {
                    out.extend(points.iter().map(|x| x.1));
                } else {
                    out.extend(points.iter().rev().map(|x| x.1));
                }
            }
        }
        p.faces[fi] = out;
    }
    // Split the faces.
    let mut used: HashSet<u32> = HashSet::new();
    let mut made = 0;
    for (fi, cuts) in by_face {
        let mut pieces = vec![p.faces[fi].clone()];
        for (i, j) in cuts {
            let Some((k, x, y)) = pieces.iter().enumerate().find_map(|(k, q)| {
                let x = q.iter().position(|c| *c == i)?;
                let y = q.iter().position(|c| *c == j)?;
                Some((k, x.min(y), x.max(y)))
            }) else {
                continue; // Crosses a cut made before.
            };
            let q = pieces[k].clone();
            if y - x < 2 || x + q.len() - y < 2 {
                continue; // Already an edge.
            }
            pieces[k] = q[x..=y].to_vec();
            pieces.push(q[y..].iter().chain(&q[..=x]).copied().collect());
            used.extend([i, j]);
            made += 1;
        }
        let mut pieces = pieces.into_iter();
        p.faces[fi] = pieces.next().expect("a piece");
        p.faces.extend(pieces);
    }
    if made == 0 {
        return Err(OpError::new("nothing_cut", "the cut does not cross any face"));
    }
    // Points no chord used are not made; the rest keep their order.
    let mut renumber: Vec<u32> = (0..old as u32).collect();
    let mut kept = Vec::new();
    for (i, q) in p.points.iter().enumerate().skip(old) {
        if used.contains(&(i as u32)) {
            renumber.push((old + kept.len()) as u32);
            kept.push(*q);
        } else {
            renumber.push(u32::MAX);
        }
    }
    p.points.truncate(old);
    p.points.extend(kept);
    for f in &mut p.faces {
        f.retain(|c| renumber[*c as usize] != u32::MAX);
        f.iter_mut().for_each(|c| *c = renumber[*c as usize]);
    }
    p.to_mesh().map_err(OpError::from)
}

/// Maya's multi-cut: a path from place to place, each next to the one
/// before on a shared face.
pub fn cut_path(mesh: &Mesh, stops: &[Stop]) -> Result<Mesh, OpError> {
    if stops.len() < 2 {
        return Err(OpError::new("nothing_selected", "a cut needs at least two places"));
    }
    let chords: Vec<Chord> = stops.windows(2).map(|w| (w[0], w[1], None)).collect();
    cut_chords(mesh, &chords)
}

// ----- loop cut -----

/// The chords of `count` loops across the ring of quads through `edge`,
/// evenly spaced and moved together by `slide` (-1 to 1: as far as the
/// edges allow towards either side).
fn loop_chords(mesh: &Mesh, edge: EdgeId, count: u32, slide: f64) -> Result<Vec<Chord>, OpError> {
    if !mesh.has_edge(edge) {
        return Err(OpError::new("missing_edge", format!("there is no edge {edge}")));
    }
    if count == 0 || count > MAX_LOOPS {
        return Err(OpError::new("bad_value", format!("loops are 1 to {MAX_LOOPS}")));
    }
    if !(slide.is_finite() && slide.abs() < 1.0) {
        return Err(OpError::new("bad_value", "slide is above -1 and below 1"));
    }
    let (_, quads) = ring_walk(mesh, edge);
    if quads.is_empty() {
        return Err(OpError::new(
            "no_ring",
            format!("no four-sided face touches edge {edge}; a loop cut runs across quads"),
        ));
    }
    let ways = ring_ways(mesh, edge, &quads);
    let at = |e: EdgeId, t: f64| {
        let (a, _) = ways[&e];
        let t = if mesh.edge_vertices(e).0 == a { t } else { 1.0 - t };
        Stop::on_edge(mesh, e, t)
    };
    let gap = 1.0 / f64::from(count + 1);
    let mut chords = Vec::new();
    for &h in &quads {
        let opposite = mesh.next(mesh.next(h)).edge();
        for i in 1..=count {
            let t = (f64::from(i) + slide) * gap;
            chords.push((at(h.edge(), t), at(opposite, t), mesh.face(h)));
        }
    }
    Ok(chords)
}

/// Cuts `count` loops across the ring of quads through `edge`, evenly
/// spaced, all slid by `slide` (-1 to 1) towards one side.
pub fn loop_cuts(mesh: &Mesh, edge: EdgeId, count: u32, slide: f64) -> Result<Mesh, OpError> {
    cut_chords(mesh, &loop_chords(mesh, edge, count, slide)?)
}

/// The lines [`loop_cuts`] would add, to show before it runs.
pub fn loop_cuts_lines(mesh: &Mesh, edge: EdgeId, count: u32, slide: f64) -> Vec<[V3; 2]> {
    let chords = loop_chords(mesh, edge, count, slide).unwrap_or_default();
    chords.iter().map(|(a, b, _)| [a.position(mesh), b.position(mesh)]).collect()
}

// ----- knife -----

/// The knife's chords: each line between two points, seen along `view`,
/// cuts the faces it crosses. Without `through`, only the faces facing the
/// view that the line runs over from its ends (the surface under the
/// line); with it, every face behind as well.
fn knife_chords(
    mesh: &Mesh,
    points: &[V3],
    view: V3,
    through: bool,
) -> Result<Vec<Chord>, OpError> {
    if points.len() < 2 {
        return Err(OpError::new("nothing_selected", "the knife needs at least two points"));
    }
    if points.iter().flatten().any(|c| !c.is_finite()) || !view.iter().all(|c| c.is_finite()) {
        return Err(OpError::new("bad_value", "points and view must be finite"));
    }
    let view = normalize(view);
    if length(view) == 0.0 {
        return Err(OpError::new("bad_value", "the view direction must not be zero"));
    }
    let size = extent(mesh);
    let eps = 1e-6 * size;
    let near = 1e-3 * size.max(1e-9);
    let pos = |v: VertexId| mesh.position(v).unwrap_or_default().map(f64::from);
    let mut chords = Vec::new();
    // Faces with one place from a line: joined to the next line's.
    let mut single: Vec<BTreeMap<FaceId, Stop>> = Vec::new();
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let d = sub(b, a);
        // How far along the line is measured as the view sees it (across
        // the picture), so a face running away from the eye past the line's
        // end is not counted as within it.
        let seen = sub(d, scale(view, dot(d, view)));
        let long = length(seen);
        let n = normalize(cross(d, view));
        if long <= eps || length(n) == 0.0 {
            single.push(BTreeMap::new());
            continue;
        }
        let along = scale(seen, 1.0 / long);
        let side = |q: V3| dot(sub(q, a), n);
        let within = |q: V3| (-near..=long + near).contains(&dot(sub(q, a), along));
        // Where the line crosses each edge, within its length.
        let mut cross_at: HashMap<EdgeId, Stop> = HashMap::new();
        for e in mesh.edges() {
            let (u, v) = mesh.edge_vertices(e);
            let (pu, pv) = (pos(u), pos(v));
            let (su, sv) = (side(pu), side(pv));
            if su.abs() <= eps || sv.abs() <= eps || (su > 0.0) == (sv > 0.0) {
                continue;
            }
            let t = su / (su - sv);
            if within(lerp(pu, pv, t)) {
                cross_at.insert(e, Stop::on_edge(mesh, e, t));
            }
        }
        let on_line = |v: VertexId| side(pos(v)).abs() <= eps && within(pos(v));
        let facing = |f: FaceId| dot(mesh.face_area_normal(f), view) < 0.0;
        let mut per_face: BTreeMap<FaceId, Vec<Stop>> = BTreeMap::new();
        for f in mesh.faces() {
            if !through && !facing(f) {
                continue;
            }
            let mut stops: Vec<Stop> = Vec::new();
            for h in mesh.face_halfedges(f) {
                let v = mesh.from(h);
                if on_line(v) {
                    stops.push(Stop::Vertex(v));
                }
                if let Some(s) = cross_at.get(&h.edge()) {
                    stops.push(*s);
                }
            }
            let mut seen = HashSet::new();
            stops.retain(|s| seen.insert(s.key()));
            if !stops.is_empty() {
                per_face.insert(f, stops);
            }
        }
        if !through {
            keep_reached(mesh, &mut per_face, [a, b], near * 10.0);
        }
        let mut alone = BTreeMap::new();
        for (f, mut stops) in per_face {
            if stops.len() == 1 {
                alone.insert(f, stops[0]);
                continue;
            }
            stops.sort_by(|x, y| {
                dot(x.position(mesh), along).total_cmp(&dot(y.position(mesh), along))
            });
            let mut i = 0;
            while i + 1 < stops.len() {
                let middle = lerp(stops[i].position(mesh), stops[i + 1].position(mesh), 0.5);
                if inside(mesh, f, middle) {
                    chords.push((stops[i], stops[i + 1], Some(f)));
                    i += 2;
                } else {
                    i += 1;
                }
            }
        }
        single.push(alone);
    }
    // A point inside a face: the line in and the line out meet there.
    for k in 1..single.len() {
        for (f, s) in &single[k - 1] {
            if let Some(t) = single[k].get(f)
                && t.key() != s.key()
            {
                chords.push((*s, *t, Some(*f)));
            }
        }
    }
    Ok(chords)
}

/// Keeps the faces joined, through the places the line crosses, to a face
/// under one of the line's ends: the surface the line was drawn on.
fn keep_reached(
    mesh: &Mesh,
    per_face: &mut BTreeMap<FaceId, Vec<Stop>>,
    ends: [V3; 2],
    reach: f64,
) {
    let mut by_place: HashMap<(u8, u32, i64), Vec<FaceId>> = HashMap::new();
    for (f, stops) in per_face.iter() {
        for s in stops {
            by_place.entry(s.key()).or_default().push(*f);
        }
    }
    let mut todo: Vec<FaceId> = per_face
        .keys()
        .copied()
        .filter(|f| ends.iter().any(|e| distance_to_face(mesh, *f, *e) <= reach))
        .collect();
    let mut keep: HashSet<FaceId> = todo.iter().copied().collect();
    while let Some(f) = todo.pop() {
        for s in &per_face[&f] {
            for g in &by_place[&s.key()] {
                if keep.insert(*g) {
                    todo.push(*g);
                }
            }
        }
    }
    per_face.retain(|f, _| keep.contains(f));
}

/// The size of the mesh: its box's longest side.
fn extent(mesh: &Mesh) -> f64 {
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for v in mesh.vertices() {
        let q = mesh.position(v).unwrap_or_default();
        for k in 0..3 {
            lo[k] = lo[k].min(f64::from(q[k]));
            hi[k] = hi[k].max(f64::from(q[k]));
        }
    }
    (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max).max(1e-9)
}

fn corners(mesh: &Mesh, f: FaceId) -> Vec<V3> {
    mesh.face_vertices(f).map(|v| mesh.position(v).unwrap_or_default().map(f64::from)).collect()
}

/// Whether `q`, seen along the face's normal, lies inside it.
fn inside(mesh: &Mesh, f: FaceId, q: V3) -> bool {
    let n = mesh.face_area_normal(f);
    let axis = (0..3).max_by(|&a, &b| n[a].abs().total_cmp(&n[b].abs())).expect("axes");
    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
    let c = corners(mesh, f);
    let mut odd = false;
    for i in 0..c.len() {
        let (a, b) = (c[i], c[(i + 1) % c.len()]);
        if (a[v] > q[v]) != (b[v] > q[v])
            && q[u] < a[u] + (b[u] - a[u]) * (q[v] - a[v]) / (b[v] - a[v])
        {
            odd = !odd;
        }
    }
    odd
}

/// How far `q` is from the face.
fn distance_to_face(mesh: &Mesh, f: FaceId, q: V3) -> f64 {
    let c = corners(mesh, f);
    let n = normalize(mesh.face_area_normal(f));
    let off = dot(sub(q, c[0]), n);
    if inside(mesh, f, sub(q, scale(n, off))) {
        return off.abs();
    }
    (0..c.len())
        .map(|i| {
            let (a, b) = (c[i], c[(i + 1) % c.len()]);
            let ab = sub(b, a);
            let t = (dot(sub(q, a), ab) / dot(ab, ab).max(1e-300)).clamp(0.0, 1.0);
            length(sub(q, lerp(a, b, t)))
        })
        .fold(f64::MAX, f64::min)
}

/// The knife: cuts along the lines between `points` (two or more, on the
/// model), seen along `view`. Without `through` it cuts the surface the
/// lines were drawn on; with it, everything behind too. A point inside a
/// face bends the cut there; the new corners go on edges.
pub fn knife_path(mesh: &Mesh, points: &[V3], view: V3, through: bool) -> Result<Mesh, OpError> {
    cut_chords(mesh, &knife_chords(mesh, points, view, through)?)
}

/// The lines [`knife_path`] would add, to show while points are placed.
pub fn knife_lines(mesh: &Mesh, points: &[V3], view: V3, through: bool) -> Vec<[V3; 2]> {
    let chords = knife_chords(mesh, points, view, through).unwrap_or_default();
    chords.iter().map(|(a, b, _)| [a.position(mesh), b.position(mesh)]).collect()
}

// ----- bisect -----

/// Which side of a bisect stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    Both,
    /// The side the normal points to.
    Front,
    Back,
}

impl Keep {
    pub fn from_number(n: u32) -> Option<Keep> {
        [Keep::Both, Keep::Front, Keep::Back].get(n as usize).copied()
    }
}

/// Cuts the model along the plane through `point` with `normal`; keeps
/// both sides or one, and with `fill` closes the open cut of the side
/// kept with a face per hole.
pub fn bisect(mesh: &Mesh, point: V3, normal: V3, keep: Keep, fill: bool) -> Result<Mesh, OpError> {
    if !point.iter().chain(&normal).all(|c| c.is_finite()) {
        return Err(OpError::new("bad_value", "point and normal must be finite"));
    }
    let n = normalize(normal);
    if length(n) == 0.0 {
        return Err(OpError::new("bad_value", "normal must not be zero"));
    }
    let cut = ops::knife_plane(mesh, point, n)?;
    if keep == Keep::Both {
        return Ok(cut);
    }
    let eps = 1e-5 * extent(mesh);
    let (mut p, _) = Polys::from_mesh(&cut);
    let before = p.faces.len();
    let away = |q: V3| dot(sub(q, point), n);
    p.faces.retain(|f| {
        let middle = f.iter().fold([0.0; 3], |s, c| add(s, p.points[*c as usize]));
        let d = away(scale(middle, 1.0 / f.len() as f64));
        d.abs() <= eps || (d > 0.0) == (keep == Keep::Front)
    });
    if p.faces.is_empty() {
        return Err(OpError::new("nothing_left", "the plane leaves nothing on the side kept"));
    }
    if p.faces.len() == before && !fill {
        return Ok(cut);
    }
    p.drop_unused();
    let kept = p.to_mesh()?;
    if !fill {
        return Ok(kept);
    }
    let (mut p, map) = Polys::from_mesh(&kept);
    let mut seen = HashSet::new();
    for h in kept.edges().flat_map(|e| [e.half(0), e.half(1)]) {
        if !kept.is_border_half(h) || seen.contains(&h) {
            continue;
        }
        let ring: Vec<_> = kept.loop_from(h).collect();
        seen.extend(ring.iter().copied());
        let on_plane = ring.iter().all(|g| {
            let q = kept.position(kept.from(*g)).unwrap_or_default().map(f64::from);
            away(q).abs() <= eps
        });
        if on_plane && ring.len() >= 3 {
            p.faces.push(ring.iter().map(|g| map[kept.from(*g).index()]).collect());
        }
    }
    p.to_mesh().map_err(OpError::from)
}

// ----- slides -----

/// Slides the chosen edges across their faces, each end along the edge
/// beside it: `amount` 0 to 1 towards one side, 0 to -1 towards the other
/// (sides follow the run of the edges). With `even` every point moves the
/// same distance, the shortest rail's share, so the loop keeps its shape.
/// Ids stay; gives the vertices moved.
pub fn edge_slide(
    mesh: &mut Mesh,
    edges: &[EdgeId],
    amount: f64,
    even: bool,
) -> Result<Vec<VertexId>, OpError> {
    if edges.is_empty() {
        return Err(OpError::new("nothing_selected", "select at least one edge"));
    }
    if let Some(e) = edges.iter().find(|e| !mesh.has_edge(**e)) {
        return Err(OpError::new("missing_edge", format!("there is no edge {e}")));
    }
    if !(amount.is_finite() && amount.abs() <= 1.0) {
        return Err(OpError::new("bad_value", "amount is -1 to 1"));
    }
    let chosen: HashSet<EdgeId> = edges.iter().copied().collect();
    // Run each chain of edges one way, so left stays left along it.
    let mut way: BTreeMap<EdgeId, crate::mesh::HalfEdgeId> = BTreeMap::new();
    let mut list: Vec<EdgeId> = chosen.iter().copied().collect();
    list.sort();
    for &start in &list {
        if way.contains_key(&start) {
            continue;
        }
        way.insert(start, start.half(0));
        let mut todo = vec![start];
        while let Some(e) = todo.pop() {
            let h = way[&e];
            for (v, leaving) in [(mesh.to(h), true), (mesh.from(h), false)] {
                for g in mesh.outgoing(v) {
                    if !chosen.contains(&g.edge()) || way.contains_key(&g.edge()) {
                        continue;
                    }
                    // Leaving where h arrives, or arriving where h leaves.
                    way.insert(g.edge(), if leaving { g } else { g.twin() });
                    todo.push(g.edge());
                }
            }
        }
    }
    let pos = |v: VertexId| mesh.position(v).unwrap_or_default().map(f64::from);
    let left = amount >= 0.0;
    // Each moved point and where its rails lead.
    let mut rails: BTreeMap<VertexId, Vec<V3>> = BTreeMap::new();
    for h in way.values() {
        let h = if left { *h } else { h.twin() };
        if mesh.face(h).is_none() {
            continue;
        }
        let (into, out) = (mesh.prev(h), mesh.next(h));
        for (v, rail_end) in [(mesh.from(h), mesh.from(into)), (mesh.to(h), mesh.to(out))] {
            if rail_end != v {
                rails.entry(v).or_default().push(pos(rail_end));
            }
        }
    }
    if rails.is_empty() {
        return Err(OpError::new("no_rail", "there is no face on that side to slide over"));
    }
    let targets: Vec<(VertexId, V3, V3)> = rails
        .iter()
        .map(|(v, ends)| {
            let sum = ends.iter().fold([0.0; 3], |s, q| add(s, *q));
            (*v, pos(*v), scale(sum, 1.0 / ends.len() as f64))
        })
        .collect();
    let shortest =
        targets.iter().map(|(_, from, to)| length(sub(*to, *from))).fold(f64::MAX, f64::min);
    let k = amount.abs();
    let mut moved = Vec::new();
    for (v, from, to) in targets {
        let d = sub(to, from);
        let by = if even { scale(normalize(d), shortest * k) } else { scale(d, k) };
        let q = add(from, by).map(|c| c as f32);
        mesh.set_position(v, q)?;
        moved.push(v);
    }
    Ok(moved)
}

/// Slides a vertex `amount` (0 to 1) of the way along its edge to the
/// neighbour `toward`. Ids stay.
pub fn vertex_slide(
    mesh: &mut Mesh,
    vertex: VertexId,
    toward: VertexId,
    amount: f64,
) -> Result<Vec<VertexId>, OpError> {
    for v in [vertex, toward] {
        if !mesh.has_vertex(v) {
            return Err(OpError::new("missing_vertex", format!("there is no vertex {v}")));
        }
    }
    if mesh.find_halfedge(vertex, toward).is_none() {
        return Err(OpError::new(
            "not_neighbours",
            format!("vertex {vertex} has no edge to vertex {toward}"),
        ));
    }
    if !(amount.is_finite() && (0.0..=1.0).contains(&amount)) {
        return Err(OpError::new("bad_value", "amount is 0 to 1"));
    }
    let at = |v: VertexId| mesh.position(v).unwrap_or_default().map(f64::from);
    let q = lerp(at(vertex), at(toward), amount).map(|c| c as f32);
    mesh.set_position(vertex, q)?;
    Ok(vec![vertex])
}
