//! Editing many vertices, edges or faces at once: what the Model editor's
//! tools write (move, turn and scale points; edge and vertex extrusion,
//! chamfer, connect, delete, detach, duplicate, poke, divide). The rules are
//! those of [`crate::ops`]: an operation reads ids and returns a new mesh
//! built through the kernel, or says why not. The point operations keep
//! every id.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::mesh::{EdgeId, FaceId, HalfEdgeId, Mesh, VertexId};
use crate::ops::{self, OpError};
use crate::polys::{self, Polys, V3, add, cross, dot, length, lerp, normalize, scale, sub};

fn build(p: &Polys) -> Result<Mesh, OpError> {
    p.to_mesh().map_err(OpError::from)
}

fn unique<T: Copy + Ord>(ids: &[T]) -> Vec<T> {
    let mut out = ids.to_vec();
    out.sort_unstable();
    out.dedup();
    out
}

fn check<T: Copy + Ord + std::fmt::Display>(
    what: &'static str,
    missing: &'static str,
    ids: &[T],
    has: impl Fn(T) -> bool,
) -> Result<Vec<T>, OpError> {
    if ids.is_empty() {
        return Err(OpError::new("nothing_selected", format!("select at least one {what}")));
    }
    match ids.iter().find(|i| !has(**i)) {
        Some(i) => Err(OpError::new(missing, format!("there is no {what} {i}"))),
        None => Ok(unique(ids)),
    }
}

fn faces_of(mesh: &Mesh, ids: &[FaceId]) -> Result<Vec<FaceId>, OpError> {
    check("face", "missing_face", ids, |f| mesh.has_face(f))
}
fn edges_of(mesh: &Mesh, ids: &[EdgeId]) -> Result<Vec<EdgeId>, OpError> {
    check("edge", "missing_edge", ids, |e| mesh.has_edge(e))
}
fn points_of(mesh: &Mesh, ids: &[VertexId]) -> Result<Vec<VertexId>, OpError> {
    check("vertex", "missing_vertex", ids, |v| mesh.has_vertex(v))
}

/// The index in [`Polys::faces`] of each live face.
fn places(mesh: &Mesh) -> Vec<usize> {
    let mut out = vec![usize::MAX; mesh.face_slots()];
    mesh.faces().enumerate().for_each(|(i, f)| out[f.index()] = i);
    out
}

// ----- points -----

/// Moves each vertex to `to(position)`. Ids stay; a missing vertex changes
/// nothing.
fn place(
    mesh: &mut Mesh,
    vertices: &[VertexId],
    to: impl Fn(V3) -> V3,
) -> Result<Vec<VertexId>, OpError> {
    let ids = points_of(mesh, vertices)?;
    let put: Vec<[f32; 3]> = ids
        .iter()
        .map(|v| to(mesh.position(*v).unwrap_or_default().map(f64::from)).map(|c| c as f32))
        .collect();
    if put.iter().flatten().any(|c| !c.is_finite()) {
        return Err(OpError::new("bad_value", "that would put a point out of reach"));
    }
    for (v, q) in ids.iter().zip(put) {
        mesh.set_position(*v, q)?;
    }
    Ok(ids)
}

pub fn move_points(
    mesh: &mut Mesh,
    vertices: &[VertexId],
    by: V3,
) -> Result<Vec<VertexId>, OpError> {
    place(mesh, vertices, |q| add(q, by))
}

/// `q` turned by `degrees` round the line through `centre` along `axis`.
pub fn turned(q: V3, centre: V3, axis: V3, degrees: f64) -> V3 {
    let k = normalize(axis);
    let (sin, cos) = degrees.to_radians().sin_cos();
    let d = sub(q, centre);
    let along = scale(k, dot(k, d) * (1.0 - cos));
    add(centre, add(add(scale(d, cos), scale(cross(k, d), sin)), along))
}

pub fn turn_points(
    mesh: &mut Mesh,
    vertices: &[VertexId],
    centre: V3,
    axis: V3,
    degrees: f64,
) -> Result<Vec<VertexId>, OpError> {
    if length(axis) < 1e-9 {
        return Err(OpError::new("bad_value", "the axis must not be zero"));
    }
    place(mesh, vertices, |q| turned(q, centre, axis, degrees))
}

pub fn scale_points(
    mesh: &mut Mesh,
    vertices: &[VertexId],
    centre: V3,
    factor: V3,
) -> Result<Vec<VertexId>, OpError> {
    place(mesh, vertices, |q| [0, 1, 2].map(|k| centre[k] + (q[k] - centre[k]) * factor[k]))
}

/// Moves each vertex `strength` of the way to the middle of its neighbours.
pub fn average_points(
    mesh: &mut Mesh,
    vertices: &[VertexId],
    strength: f64,
) -> Result<Vec<VertexId>, OpError> {
    if !(strength > 0.0 && strength <= 1.0) {
        return Err(OpError::new("bad_value", "strength must be above 0 and at most 1"));
    }
    let before = mesh.clone();
    let at = |v: VertexId| before.position(v).unwrap_or_default().map(f64::from);
    let ids = points_of(mesh, vertices)?;
    for &v in &ids {
        let (mut sum, mut n) = ([0.0; 3], 0.0);
        for h in before.outgoing(v) {
            sum = add(sum, at(before.to(h)));
            n += 1.0;
        }
        if n > 0.0 {
            let q = lerp(at(v), scale(sum, 1.0 / n), strength);
            mesh.set_position(v, q.map(|c| c as f32))?;
        }
    }
    Ok(ids)
}

// ----- merging -----

/// Sets of things joined together, each named by its smallest member.
struct Groups(Vec<u32>);

impl Groups {
    fn new(n: usize) -> Self {
        Self((0..n as u32).collect())
    }
    fn root(&mut self, mut i: u32) -> u32 {
        while self.0[i as usize] != i {
            self.0[i as usize] = self.0[self.0[i as usize] as usize];
            i = self.0[i as usize];
        }
        i
    }
    fn join(&mut self, a: u32, b: u32) {
        let (a, b) = (self.root(a), self.root(b));
        self.0[a.max(b) as usize] = a.min(b);
    }
}

/// Every group's points become one at its middle.
fn merge(mut p: Polys, mut groups: Groups) -> Result<Mesh, OpError> {
    let mut sums: BTreeMap<u32, (V3, f64)> = BTreeMap::new();
    for i in 0..p.points.len() as u32 {
        let s = sums.entry(groups.root(i)).or_insert(([0.0; 3], 0.0));
        *s = (add(s.0, p.p(i)), s.1 + 1.0);
    }
    for (i, (sum, n)) in sums {
        if n > 1.0 {
            p.points[i as usize] = scale(sum, 1.0 / n);
        }
    }
    for i in p.faces.iter_mut().flatten() {
        *i = groups.root(*i);
    }
    for f in &mut p.faces {
        f.dedup();
        while f.len() > 1 && f.first() == f.last() {
            f.pop();
        }
    }
    p.faces.retain(|f| f.len() >= 3);
    ops::remove_face_pairs(&mut p);
    p.drop_unused();
    if p.faces.is_empty() {
        return Err(OpError::new("nothing_left", "that would leave no face"));
    }
    build(&p)
}

/// Merges those of the vertices that are closer together than `distance`.
pub fn merge_near(mesh: &Mesh, vertices: &[VertexId], distance: f64) -> Result<Mesh, OpError> {
    if !(distance.is_finite() && distance >= 0.0) {
        return Err(OpError::new("bad_value", "distance must be 0 or more"));
    }
    let ids = points_of(mesh, vertices)?;
    let (p, map) = Polys::from_mesh(mesh);
    let mut groups = Groups::new(p.points.len());
    let mut order: Vec<u32> = ids.iter().map(|v| map[v.index()]).collect();
    order.sort_by(|a, b| p.p(*a)[0].total_cmp(&p.p(*b)[0]).then(a.cmp(b)));
    let mut joined = false;
    for (n, &a) in order.iter().enumerate() {
        for &b in &order[n + 1..] {
            if p.p(b)[0] - p.p(a)[0] > distance {
                break;
            }
            if length(sub(p.p(a), p.p(b))) <= distance {
                groups.join(a, b);
                joined = true;
            }
        }
    }
    if !joined {
        return Err(OpError::new("nothing_near", "no two of them are that close together"));
    }
    merge(p, groups)
}

/// Shrinks edges to points; edges that touch shrink to one point together.
pub fn collapse_edges(mesh: &Mesh, edges: &[EdgeId]) -> Result<Mesh, OpError> {
    let edges = edges_of(mesh, edges)?;
    let (p, map) = Polys::from_mesh(mesh);
    let mut groups = Groups::new(p.points.len());
    for e in edges {
        let (a, b) = mesh.edge_vertices(e);
        groups.join(map[a.index()], map[b.index()]);
    }
    merge(p, groups)
}

// ----- deleting without leaving holes -----

/// The outline round faces that were joined: `None` when they close up with
/// nothing round them. Refused when the outline is more than one loop.
fn outline(p: &Polys, faces: &[usize]) -> Result<Option<Vec<u32>>, OpError> {
    let mut sides = HashSet::new();
    for f in faces.iter().map(|f| &p.faces[*f]) {
        for (i, a) in f.iter().enumerate() {
            sides.insert((*a, f[(i + 1) % f.len()]));
        }
    }
    let torn = || OpError::new("cannot_delete", "the faces there would not join into one face");
    let mut next = BTreeMap::new();
    for &(a, b) in &sides {
        if !sides.contains(&(b, a)) && next.insert(a, b).is_some() {
            return Err(torn());
        }
    }
    let Some(start) = next.keys().next().copied() else { return Ok(None) };
    let (mut ring, mut at) = (vec![start], next[&start]);
    while at != start {
        ring.push(at);
        at = *next.get(&at).ok_or_else(torn)?;
        if ring.len() > next.len() {
            return Err(torn());
        }
    }
    if ring.len() != next.len() {
        return Err(torn());
    }
    Ok(Some(ring))
}

/// Joins each group of faces into one face, without the points of `gone`.
fn join_regions(
    p: &mut Polys,
    mut groups: Groups,
    gone: &HashSet<u32>,
    touched: &[bool],
) -> Result<(), OpError> {
    let mut regions: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for i in (0..p.faces.len()).filter(|i| touched[*i]) {
        regions.entry(groups.root(i as u32)).or_default().push(i);
    }
    let mut put = Vec::new();
    for (first, faces) in regions {
        let mut ring = outline(p, &faces)?.unwrap_or_default();
        ring.retain(|v| !gone.contains(v));
        put.push((first as usize, ring));
        // Those joined into the first go.
        faces.iter().for_each(|f| p.faces[*f].clear());
    }
    for (i, ring) in put {
        if ring.len() >= 3 {
            p.faces[i] = ring;
        }
    }
    p.faces.retain(|f| f.len() >= 3);
    if p.faces.is_empty() {
        return Err(OpError::new("nothing_left", "that would leave no face"));
    }
    p.drop_unused();
    Ok(())
}

/// Takes vertices away and closes the surface over them: the faces round
/// each become one. Several next to each other go together.
pub fn delete_vertices(mesh: &Mesh, vertices: &[VertexId]) -> Result<Mesh, OpError> {
    let ids = points_of(mesh, vertices)?;
    let (mut p, map) = Polys::from_mesh(mesh);
    let index = places(mesh);
    let mut groups = Groups::new(p.faces.len());
    let mut touched = vec![false; p.faces.len()];
    for &v in &ids {
        let mut first = None;
        for f in mesh.outgoing(v).filter_map(|h| mesh.face(h)) {
            let i = index[f.index()] as u32;
            touched[i as usize] = true;
            groups.join(*first.get_or_insert(i), i);
        }
    }
    let gone = ids.iter().map(|v| map[v.index()]).collect();
    join_regions(&mut p, groups, &gone, &touched)?;
    build(&p)
}

/// Takes edges away, joining the faces beside them, and the vertices that
/// are then only a bend in one line. Border edges stay.
pub fn delete_edges(mesh: &Mesh, edges: &[EdgeId]) -> Result<Mesh, OpError> {
    let edges: Vec<EdgeId> =
        edges_of(mesh, edges)?.into_iter().filter(|e| !mesh.is_border_edge(*e)).collect();
    if edges.is_empty() {
        return Err(OpError::new("border_edge", "an edge on a border has no second face to join"));
    }
    let (mut p, map) = Polys::from_mesh(mesh);
    let index = places(mesh);
    let mut groups = Groups::new(p.faces.len());
    let mut touched = vec![false; p.faces.len()];
    let removed: HashSet<EdgeId> = edges.iter().copied().collect();
    let mut gone = HashSet::new();
    for &e in &edges {
        let [a, b] = [0, 1].map(|s| mesh.face(e.half(s)).expect("not a border"));
        let [a, b] = [a, b].map(|f| index[f.index()] as u32);
        (touched[a as usize], touched[b as usize]) = (true, true);
        groups.join(a, b);
        let (a, b) = mesh.edge_vertices(e);
        for v in [a, b] {
            let left = mesh.outgoing(v).filter(|h| !removed.contains(&h.edge())).count();
            if left <= 2 {
                gone.insert(map[v.index()]);
            }
        }
    }
    // A bend is a corner of the faces beside it too.
    for (f, t) in p.faces.iter().zip(touched.iter_mut()) {
        *t |= f.iter().any(|v| gone.contains(v));
    }
    join_regions(&mut p, groups, &gone, &touched)?;
    build(&p)
}

// ----- parts of the surface -----

/// Gives the chosen faces points of their own, so they come loose from the
/// faces round them.
pub fn detach_faces(mesh: &Mesh, faces: &[FaceId]) -> Result<Mesh, OpError> {
    let faces = faces_of(mesh, faces)?;
    let chosen: HashSet<FaceId> = faces.iter().copied().collect();
    let joined = |f: FaceId| {
        let mut round = mesh.face_vertices(f).flat_map(|v| mesh.outgoing(v));
        round.any(|h| mesh.face(h).is_some_and(|g| !chosen.contains(&g)))
    };
    if !faces.iter().any(|f| joined(*f)) {
        return Err(OpError::new("already_apart", "those faces are a part of their own already"));
    }
    let (mut p, _) = Polys::from_mesh(mesh);
    let index = places(mesh);
    let mut copy = HashMap::new();
    for f in faces {
        let at = index[f.index()];
        let mut ring = std::mem::take(&mut p.faces[at]);
        for i in &mut ring {
            *i = *copy.entry(*i).or_insert_with(|| p.add_point(p.p(*i)));
        }
        p.faces[at] = ring;
    }
    p.drop_unused();
    build(&p)
}

/// Adds a copy of the faces, moved by `by`.
pub fn duplicate_faces(mesh: &Mesh, faces: &[FaceId], by: V3) -> Result<Mesh, OpError> {
    let faces = faces_of(mesh, faces)?;
    let (mut p, _) = Polys::from_mesh(mesh);
    let index = places(mesh);
    let mut copy = HashMap::new();
    for f in faces {
        let mut f = p.faces[index[f.index()]].clone();
        for i in &mut f {
            *i = *copy.entry(*i).or_insert_with(|| p.add_point(add(p.p(*i), by)));
        }
        p.faces.push(f);
    }
    build(&p)
}

/// Turns whole parts inside out.
pub fn flip_faces(mesh: &Mesh, faces: &[FaceId]) -> Result<Mesh, OpError> {
    let faces = faces_of(mesh, faces)?;
    let chosen: HashSet<FaceId> = faces.iter().copied().collect();
    let next_to = |f: &FaceId| mesh.face_halfedges(*f).filter_map(|h| mesh.face(h.twin()));
    if faces.iter().flat_map(next_to).any(|f| !chosen.contains(&f)) {
        return Err(OpError::new("part_of_a_shell", "choose every face of the part to turn it"));
    }
    let (mut p, _) = Polys::from_mesh(mesh);
    let index = places(mesh);
    faces.iter().for_each(|f| p.faces[index[f.index()]].reverse());
    build(&p)
}

/// Extrudes each face on its own along its normal, with its own walls.
pub fn extrude_each(mesh: &Mesh, faces: &[FaceId], distance: f64) -> Result<Mesh, OpError> {
    let faces = faces_of(mesh, faces)?;
    let (mut p, _) = Polys::from_mesh(mesh);
    let index = places(mesh);
    for f in faces {
        let n = scale(normalize(mesh.face_area_normal(f)), distance);
        let outer = p.faces[index[f.index()]].clone();
        let inner: Vec<u32> = outer.iter().map(|i| p.add_point(add(p.p(*i), n))).collect();
        for i in 0..outer.len() {
            let j = (i + 1) % outer.len();
            p.faces.push(vec![outer[i], outer[j], inner[j], inner[i]]);
        }
        p.faces[index[f.index()]] = inner;
    }
    p.drop_unused();
    build(&p)
}

/// Gives each face a point in its middle, joined to its corners.
pub fn poke_faces(mesh: &Mesh, faces: &[FaceId]) -> Result<Mesh, OpError> {
    let faces = faces_of(mesh, faces)?;
    let (mut p, _) = Polys::from_mesh(mesh);
    let index = places(mesh);
    for f in faces {
        let ring = p.faces[index[f.index()]].clone();
        let middle = p.add_point(p.centroid(&ring));
        for i in 0..ring.len() {
            let t = vec![ring[i], ring[(i + 1) % ring.len()], middle];
            if i == 0 { p.faces[index[f.index()]] = t } else { p.faces.push(t) }
        }
    }
    build(&p)
}

/// Cuts each face into triangles.
pub fn triangulate_faces(mesh: &Mesh, faces: &[FaceId]) -> Result<Mesh, OpError> {
    let faces = faces_of(mesh, faces)?;
    let (mut p, _) = Polys::from_mesh(mesh);
    let index = places(mesh);
    for f in faces {
        let mut cut =
            polys::triangles(&p.points, &p.faces[index[f.index()]]).into_iter().map(Vec::from);
        if let Some(first) = cut.next() {
            p.faces[index[f.index()]] = first;
            p.faces.extend(cut);
        }
    }
    build(&p)
}

/// Cuts each face into one four-sided face per corner, flat: nothing moves.
/// Faces beside them gain the new corners.
pub fn divide_faces(mesh: &Mesh, faces: &[FaceId], levels: u32) -> Result<Mesh, OpError> {
    if !(1..=4).contains(&levels) {
        return Err(OpError::new("bad_value", "levels must be 1 to 4"));
    }
    let index = places(mesh);
    let mut at: Vec<usize> = faces_of(mesh, faces)?.into_iter().map(|f| index[f.index()]).collect();
    let (mut p, _) = Polys::from_mesh(mesh);
    let corners: usize = at.iter().map(|f| p.faces[*f].len()).sum();
    if corners * 4usize.pow(levels - 1) > crate::primitive::MAX_FACES {
        return Err(OpError::new("too_many_faces", "that would make more than 10 million faces"));
    }
    for _ in 0..levels {
        let mut middles: HashMap<(u32, u32), u32> = HashMap::new();
        let mut made = Vec::new();
        for &f in &at {
            let ring = p.faces[f].clone();
            let n = ring.len();
            let centre = p.add_point(p.centroid(&ring));
            let half: Vec<u32> = (0..n)
                .map(|i| {
                    let (a, b) = (ring[i], ring[(i + 1) % n]);
                    *middles
                        .entry((a.min(b), a.max(b)))
                        .or_insert_with(|| p.add_point(lerp(p.p(a), p.p(b), 0.5)))
                })
                .collect();
            for i in 0..n {
                let quad = vec![ring[i], half[i], centre, half[(i + n - 1) % n]];
                if i == 0 {
                    p.faces[f] = quad;
                    made.push(f);
                } else {
                    made.push(p.faces.len());
                    p.faces.push(quad);
                }
            }
        }
        let new: HashSet<usize> = made.iter().copied().collect();
        for (_, f) in p.faces.iter_mut().enumerate().filter(|(i, _)| !new.contains(i)) {
            let mut out = Vec::with_capacity(f.len());
            for (i, &a) in f.iter().enumerate() {
                let b = f[(i + 1) % f.len()];
                out.push(a);
                out.extend(middles.get(&(a.min(b), a.max(b))));
            }
            *f = out;
        }
        at = made;
    }
    build(&p)
}

// ----- vertices -----

/// Joins chosen vertices that are corners of one face with new edges.
pub fn connect(mesh: &Mesh, vertices: &[VertexId]) -> Result<Mesh, OpError> {
    let chosen: HashSet<VertexId> = points_of(mesh, vertices)?.into_iter().collect();
    let (mut p, map) = Polys::from_mesh(mesh);
    let mut cut = false;
    for (i, f) in mesh.faces().enumerate() {
        let corners: Vec<u32> =
            mesh.face_vertices(f).filter(|v| chosen.contains(v)).map(|v| map[v.index()]).collect();
        let pairs = match corners.len() {
            0 | 1 => continue,
            2 => 1,
            n => n,
        };
        let mut pieces = vec![p.faces[i].clone()];
        for k in 0..pairs {
            let (a, b) = (corners[k], corners[(k + 1) % corners.len()]);
            let found = pieces.iter().enumerate().find_map(|(n, q)| {
                let x = q.iter().position(|v| *v == a)?;
                let y = q.iter().position(|v| *v == b)?;
                let (x, y) = (x.min(y), x.max(y));
                (y - x > 1 && x + q.len() - y > 1).then_some((n, x, y))
            });
            let Some((n, x, y)) = found else { continue };
            let q = pieces[n].clone();
            pieces[n] = q[x..=y].to_vec();
            pieces.push(q[y..].iter().chain(&q[..=x]).copied().collect());
            cut = true;
        }
        let mut pieces = pieces.into_iter();
        p.faces[i] = pieces.next().expect("a piece");
        p.faces.extend(pieces);
    }
    if !cut {
        return Err(OpError::new(
            "nothing_to_connect",
            "choose two corners of one face that are not next to each other",
        ));
    }
    build(&p)
}

/// Cuts each vertex off, `fraction` of the way along its edges.
pub fn chamfer_vertices(
    mesh: &Mesh,
    vertices: &[VertexId],
    fraction: f64,
) -> Result<Mesh, OpError> {
    if !(fraction > 0.0 && fraction < 0.5) {
        return Err(OpError::new("bad_value", "fraction must be between 0 and 0.5"));
    }
    let ids: Vec<VertexId> =
        points_of(mesh, vertices)?.into_iter().filter(|v| mesh.valence(*v) > 1).collect();
    if ids.is_empty() {
        return Err(OpError::new("nothing_selected", "those vertices have no faces"));
    }
    let chosen: HashSet<VertexId> = ids.iter().copied().collect();
    let (mut p, map) = Polys::from_mesh(mesh);
    let mut on: HashMap<HalfEdgeId, u32> = HashMap::new();
    for &v in &ids {
        for h in mesh.outgoing(v) {
            let (a, b) = (p.p(map[v.index()]), p.p(map[mesh.to(h).index()]));
            on.insert(h, p.add_point(lerp(a, b, fraction)));
        }
    }
    let mut ends: BTreeMap<VertexId, HashMap<u32, u32>> = BTreeMap::new();
    for (i, f) in mesh.faces().enumerate() {
        let mut out = Vec::new();
        for h in mesh.face_halfedges(f) {
            let v = mesh.from(h);
            if chosen.contains(&v) {
                let (before, after) = (on[&mesh.prev(h).twin()], on[&h]);
                out.extend([before, after]);
                ends.entry(v).or_default().insert(after, before);
            } else {
                out.push(map[v.index()]);
            }
        }
        p.faces[i] = out;
    }
    for next in ends.into_values() {
        let reached: HashSet<u32> = next.values().copied().collect();
        // On a border the fan is open: from its one end to the other.
        let open = next.keys().filter(|k| !reached.contains(k)).min().copied();
        let start = open.unwrap_or_else(|| *next.keys().min().expect("a face"));
        let (mut cap, mut at) = (vec![start], start);
        while let Some(&n) = next.get(&at).filter(|n| **n != start) {
            cap.push(n);
            at = n;
        }
        if cap.len() >= 3 {
            p.faces.push(cap);
        }
    }
    p.drop_unused();
    build(&p)
}

// ----- borders -----

/// The border sides among the edges, each running along the border.
fn border_sides(mesh: &Mesh, edges: &[EdgeId]) -> Vec<HalfEdgeId> {
    edges.iter().flat_map(|e| [e.half(0), e.half(1)]).filter(|h| mesh.is_border_half(*h)).collect()
}

/// Pulls new faces out of border edges.
pub fn extrude_edges(mesh: &Mesh, edges: &[EdgeId], by: V3) -> Result<Mesh, OpError> {
    let edges = edges_of(mesh, edges)?;
    if let Some(e) = edges.iter().find(|e| !mesh.is_border_edge(**e)) {
        return Err(OpError::new(
            "not_a_border",
            format!("edge {e} has a face on both sides; only border edges can be pulled out"),
        ));
    }
    let (mut p, map) = Polys::from_mesh(mesh);
    let mut copy = HashMap::new();
    for h in border_sides(mesh, &edges) {
        let (a, b) = (map[mesh.from(h).index()], map[mesh.to(h).index()]);
        let [a2, b2] =
            [a, b].map(|i| *copy.entry(i).or_insert_with(|| p.add_point(add(p.p(i), by))));
        p.faces.push(vec![a, b, b2, a2]);
    }
    build(&p)
}

/// Closes every hole one of the edges is on.
pub fn fill_holes(mesh: &Mesh, edges: &[EdgeId]) -> Result<Mesh, OpError> {
    let edges = edges_of(mesh, edges)?;
    let (mut p, map) = Polys::from_mesh(mesh);
    let mut done = HashSet::new();
    for h in border_sides(mesh, &edges) {
        if done.contains(&h) {
            continue;
        }
        let ring: Vec<HalfEdgeId> = mesh.loop_from(h).collect();
        p.faces.push(ring.iter().map(|h| map[mesh.from(*h).index()]).collect());
        done.extend(ring);
    }
    if done.is_empty() {
        return Err(OpError::new("not_a_border", "none of the edges is on the border of a hole"));
    }
    build(&p)
}

/// Joins two rows of border edges (or two whole borders) with a band of
/// faces.
pub fn bridge_edges(mesh: &Mesh, edges: &[EdgeId]) -> Result<Mesh, OpError> {
    let edges = edges_of(mesh, edges)?;
    let sides = border_sides(mesh, &edges);
    if sides.len() != edges.len() {
        return Err(OpError::new("not_a_border", "every edge to bridge must be on a border"));
    }
    let next: BTreeMap<VertexId, HalfEdgeId> = sides.iter().map(|h| (mesh.from(*h), *h)).collect();
    let reached: HashSet<VertexId> = sides.iter().map(|h| mesh.to(*h)).collect();
    let mut used = HashSet::new();
    let mut rows: Vec<(Vec<HalfEdgeId>, bool)> = Vec::new();
    // Open rows from their first vertex; what is left are closed borders.
    let starts = next.keys().filter(|v| !reached.contains(v)).chain(next.keys());
    for start in starts {
        let mut row = Vec::new();
        let mut at = *start;
        while let Some(h) = next.get(&at).filter(|h| used.insert(**h)) {
            row.push(*h);
            at = mesh.to(*h);
        }
        if !row.is_empty() {
            rows.push((row, at == *start));
        }
    }
    let [(a, closed_a), (b, closed_b)] = rows.as_slice() else {
        return Err(OpError::new(
            "not_two_rows",
            format!("bridge joins two rows of edges; {} are chosen", rows.len()),
        ));
    };
    if a.len() != b.len() || closed_a != closed_b {
        return Err(OpError::new(
            "loops_differ",
            format!(
                "the rows have {} and {} edges; bridge needs the same number",
                a.len(),
                b.len()
            ),
        ));
    }
    if *closed_a {
        return ops::bridge(mesh, a[0].edge(), b[0].edge());
    }
    let (mut p, map) = Polys::from_mesh(mesh);
    let at = |v: VertexId| map[v.index()];
    for (x, y) in a.iter().zip(b.iter().rev()) {
        // The rows run opposite ways across the band. They may share an end.
        let mut quad = vec![at(mesh.from(*x)), at(mesh.to(*x)), at(mesh.from(*y)), at(mesh.to(*y))];
        quad.dedup();
        if quad.first() == quad.last() {
            quad.pop();
        }
        p.faces.push(quad);
    }
    build(&p)
}
