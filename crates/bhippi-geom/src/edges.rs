//! Edge and vertex tools (engine plan G4.23), as Blender and Maya have
//! them: subdivide and connect edges, offset an edge loop, split and rip,
//! un-subdivide, target weld, spin and screw, grid fill, bridge loops with
//! segments and twist, and the marks an edge carries (sharp, seam and
//! crease).
//!
//! The rules are those of [`crate::ops`]: an operation reads ids and returns
//! a new mesh built through the kernel ([`Polys::to_mesh`] checks every
//! invariant), or says why not in an [`OpError`] with a stable code. The
//! marks live on the mesh ([`Mesh::marks`]); [`carry_marks`] moves them onto
//! a rebuilt mesh, so they survive the other tools, saving and replay.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::edit::turned;
use crate::mesh::{EdgeId, FaceId, HalfEdgeId, Mesh, VertexId};
use crate::ops::{OpError, remove_face_pairs, tidy_faces};
use crate::polys::{Polys, V3, add, dot, length, lerp, normalize, scale, sub};

/// Most cuts one edge takes.
pub const MAX_CUTS: u32 = 100;
/// Most steps of a spin or screw.
pub const MAX_STEPS: u32 = 4096;
/// Most segments across a bridge.
pub const MAX_SEGMENTS: u32 = 64;

// ----- marks -----

/// What one edge is marked with.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Mark {
    /// Shading breaks here (Blender's sharp, Maya's hard edge).
    pub sharp: bool,
    /// UV charts are cut here.
    pub seam: bool,
    /// How much subdivision keeps this edge: 0 smooth, 1 fully sharp.
    pub crease: f32,
}

impl Mark {
    pub fn is_plain(&self) -> bool {
        !self.sharp && !self.seam && self.crease <= 0.0
    }
}

/// The marks on a mesh's edges, by edge id. Unmarked edges are not stored.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Marks {
    by_edge: BTreeMap<u32, Mark>,
}

impl Marks {
    pub fn is_empty(&self) -> bool {
        self.by_edge.is_empty()
    }
    pub fn len(&self) -> usize {
        self.by_edge.len()
    }
    pub fn get(&self, e: EdgeId) -> Mark {
        self.by_edge.get(&e.0).copied().unwrap_or_default()
    }
    pub fn set(&mut self, e: EdgeId, mark: Mark) {
        if mark.is_plain() {
            self.by_edge.remove(&e.0);
        } else {
            self.by_edge.insert(e.0, mark);
        }
    }
    pub fn sharp(&self, e: EdgeId) -> bool {
        self.get(e).sharp
    }
    pub fn seam(&self, e: EdgeId) -> bool {
        self.get(e).seam
    }
    pub fn crease(&self, e: EdgeId) -> f32 {
        self.get(e).crease
    }
    /// Every marked edge with its mark, in id order.
    pub fn iter(&self) -> impl Iterator<Item = (EdgeId, Mark)> + '_ {
        self.by_edge.iter().map(|(e, m)| (EdgeId(*e), *m))
    }
    pub fn seams(&self) -> Vec<EdgeId> {
        self.iter().filter(|(_, m)| m.seam).map(|(e, _)| e).collect()
    }
    pub fn sharp_edges(&self) -> Vec<EdgeId> {
        self.iter().filter(|(_, m)| m.sharp).map(|(e, _)| e).collect()
    }
    pub fn creased(&self) -> Vec<(EdgeId, f32)> {
        self.iter().filter(|(_, m)| m.crease > 0.0).map(|(e, m)| (e, m.crease)).collect()
    }
}

/// Drops the marks of edges the mesh no longer has.
pub fn prune_marks(mesh: &mut Mesh) {
    if mesh.marks.is_empty() {
        return;
    }
    let mut marks = std::mem::take(&mut mesh.marks);
    marks.by_edge.retain(|e, _| mesh.has_edge(EdgeId(*e)));
    mesh.marks = marks;
}

/// The vertex positions an edge joins, as bits, smaller first.
type EdgeKey = ([u32; 3], [u32; 3]);

fn key_of(a: [f32; 3], b: [f32; 3]) -> EdgeKey {
    let (a, b) = (a.map(f32::to_bits), b.map(f32::to_bits));
    if a <= b { (a, b) } else { (b, a) }
}

fn on_segment(q: V3, a: V3, b: V3) -> bool {
    let ab = sub(b, a);
    let l2 = dot(ab, ab);
    if l2 <= 0.0 {
        return false;
    }
    let t = dot(sub(q, a), ab) / l2;
    if !(-1e-6..=1.0 + 1e-6).contains(&t) {
        return false;
    }
    let d = sub(q, add(a, scale(ab, t)));
    dot(d, d) <= l2 * 1e-10
}

/// Puts the marks of `old` onto `new`, a mesh rebuilt from it with fresh
/// ids. An edge keeps its mark when an edge of `new` joins the same two
/// positions; an edge that was cut into pieces passes its mark to every
/// piece lying along it. Edges that moved lose their marks.
pub fn carry_marks(old: &Mesh, new: &mut Mesh) {
    if old.marks.is_empty() {
        return;
    }
    let at = |m: &Mesh, v: VertexId| m.position(v).unwrap_or_default();
    let mut wanted: HashMap<EdgeKey, Mark> = HashMap::new();
    let mut segments = Vec::new();
    for (e, mark) in old.marks.iter() {
        if !old.has_edge(e) {
            continue;
        }
        let (a, b) = old.edge_vertices(e);
        let (pa, pb) = (at(old, a), at(old, b));
        wanted.insert(key_of(pa, pb), mark);
        segments.push((key_of(pa, pb), pa.map(f64::from), pb.map(f64::from), mark));
    }
    let mut out = Marks::default();
    let mut found = HashSet::new();
    let mut rest = Vec::new();
    for e in new.edges() {
        let (a, b) = new.edge_vertices(e);
        let k = key_of(at(new, a), at(new, b));
        match wanted.get(&k) {
            Some(mark) => {
                out.set(e, *mark);
                found.insert(k);
            }
            None => rest.push(e),
        }
    }
    let open: Vec<_> = segments.iter().filter(|s| !found.contains(&s.0)).collect();
    // Past this many pairs the look along cut edges takes too long.
    if !open.is_empty() && open.len().saturating_mul(rest.len()) <= 20_000_000 {
        for e in rest {
            let (a, b) = new.edge_vertices(e);
            let (pa, pb) = (at(new, a).map(f64::from), at(new, b).map(f64::from));
            if let Some(s) =
                open.iter().find(|s| on_segment(pa, s.1, s.2) && on_segment(pb, s.1, s.2))
            {
                out.set(e, s.3);
            }
        }
    }
    new.marks = out;
}

/// The sharpness subdivision gives a crease weight: 1 is sharp at every
/// level; below it, `w / (1 - w)` levels (0.5 keeps one level sharp, 0.75
/// three). This mapping is Bhippi's own.
pub fn sharpness(weight: f32) -> f64 {
    let w = f64::from(weight);
    if w >= 1.0 {
        f64::INFINITY
    } else if w <= 0.0 {
        0.0
    } else {
        w / (1.0 - w)
    }
}

/// The creases of a mesh by point pair of [`Polys::from_mesh`] (`map` is
/// its vertex map), smaller index first, as sharpness.
pub fn crease_map(mesh: &Mesh, map: &[u32]) -> HashMap<(u32, u32), f64> {
    let mut out = HashMap::new();
    for (e, w) in mesh.marks.creased() {
        if !mesh.has_edge(e) {
            continue;
        }
        let (a, b) = mesh.edge_vertices(e);
        let (a, b) = (map[a.index()], map[b.index()]);
        out.insert((a.min(b), a.max(b)), sharpness(w));
    }
    out
}

/// Marks or clears edges. The ids stay.
pub fn set_marks(
    mesh: &mut Mesh,
    edges: &[EdgeId],
    change: impl Fn(&mut Mark),
) -> Result<(), OpError> {
    let edges = edges_of(mesh, edges)?;
    for e in edges {
        let mut m = mesh.marks.get(e);
        change(&mut m);
        mesh.marks.set(e, m);
    }
    Ok(())
}

// ----- shared helpers -----

fn build(p: &Polys) -> Result<Mesh, OpError> {
    p.to_mesh().map_err(OpError::from)
}

fn edges_of(mesh: &Mesh, ids: &[EdgeId]) -> Result<Vec<EdgeId>, OpError> {
    if ids.is_empty() {
        return Err(OpError::new("nothing_selected", "select at least one edge"));
    }
    if let Some(e) = ids.iter().find(|e| !mesh.has_edge(**e)) {
        return Err(OpError::new("missing_edge", format!("there is no edge {e}")));
    }
    let mut out = ids.to_vec();
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

fn points_of(mesh: &Mesh, ids: &[VertexId]) -> Result<Vec<VertexId>, OpError> {
    if ids.is_empty() {
        return Err(OpError::new("nothing_selected", "select at least one vertex"));
    }
    if let Some(v) = ids.iter().find(|v| !mesh.has_vertex(**v)) {
        return Err(OpError::new("missing_vertex", format!("there is no vertex {v}")));
    }
    let mut out = ids.to_vec();
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

fn pos(mesh: &Mesh, v: VertexId) -> V3 {
    mesh.position(v).unwrap_or_default().map(f64::from)
}

fn need_finite(name: &str, values: &[f64]) -> Result<(), OpError> {
    if values.iter().all(|v| v.is_finite()) {
        Ok(())
    } else {
        Err(OpError::new("bad_value", format!("{name} must be finite")))
    }
}

/// The index in [`Polys::faces`] of each live face, by face slot.
fn places(mesh: &Mesh) -> Vec<usize> {
    let mut out = vec![usize::MAX; mesh.face_slots()];
    mesh.faces().enumerate().for_each(|(i, f)| out[f.index()] = i);
    out
}

/// Corners `x` to `y` of a ring, both included, going round.
fn cyclic(q: &[u32], x: usize, y: usize) -> Vec<u32> {
    let n = q.len();
    let mut out = Vec::new();
    let mut i = x;
    loop {
        out.push(q[i]);
        if i == y || out.len() > n {
            break;
        }
        i = (i + 1) % n;
    }
    out
}

/// Cuts the piece holding both `a` and `b` in two along a new edge between
/// them. False when no piece has them apart.
fn split_between(pieces: &mut Vec<Vec<u32>>, a: u32, b: u32) -> bool {
    let found = pieces.iter().enumerate().find_map(|(n, q)| {
        let x = q.iter().position(|v| *v == a)?;
        let y = q.iter().position(|v| *v == b)?;
        let gap = (y + q.len() - x) % q.len();
        (gap > 1 && gap < q.len() - 1).then_some((n, x, y))
    });
    let Some((n, x, y)) = found else { return false };
    let q = pieces[n].clone();
    pieces[n] = cyclic(&q, x, y);
    pieces.push(cyclic(&q, y, x));
    true
}

/// Drops corners repeated next to each other (going round).
fn dedup_ring(mut f: Vec<u32>) -> Vec<u32> {
    f.dedup();
    while f.len() > 1 && f.first() == f.last() {
        f.pop();
    }
    f
}

/// Gives each fan of faces that meet at a point only there its own copy
/// of the point, so no vertex is pinched.
fn unpinch(p: &mut Polys) {
    let mut at: Vec<Vec<(usize, usize)>> = vec![Vec::new(); p.points.len()];
    for (fi, f) in p.faces.iter().enumerate() {
        for (k, &v) in f.iter().enumerate() {
            at[v as usize].push((fi, k));
        }
    }
    for (v, list) in at.iter().enumerate() {
        if list.len() < 2 {
            continue;
        }
        let mut parent: Vec<usize> = (0..list.len()).collect();
        fn root(parent: &mut [usize], mut x: usize) -> usize {
            while parent[x] != x {
                parent[x] = parent[parent[x]];
                x = parent[x];
            }
            x
        }
        let mut by_next: HashMap<u32, usize> = HashMap::new();
        for (i, &(fi, k)) in list.iter().enumerate() {
            let f = &p.faces[fi];
            let n = f.len();
            for w in [f[(k + 1) % n], f[(k + n - 1) % n]] {
                match by_next.get(&w) {
                    Some(&j) => {
                        let (ri, rj) = (root(&mut parent, i), root(&mut parent, j));
                        parent[ri.max(rj)] = ri.min(rj);
                    }
                    None => {
                        by_next.insert(w, i);
                    }
                }
            }
        }
        let mut copy: BTreeMap<usize, u32> = BTreeMap::new();
        let keep = root(&mut parent, 0);
        for (i, &(fi, k)) in list.iter().enumerate() {
            let r = root(&mut parent, i);
            if r == keep {
                continue;
            }
            let point = p.points[v];
            let id = *copy.entry(r).or_insert_with(|| {
                p.points.push(point);
                (p.points.len() - 1) as u32
            });
            p.faces[fi][k] = id;
        }
    }
}

// ----- subdivide and connect edges -----

/// `cuts` evenly spaced new points on each edge, in the direction of the
/// edge's first half-edge.
fn cut_points(
    mesh: &Mesh,
    p: &mut Polys,
    edges: &[EdgeId],
    cuts: u32,
) -> Result<HashMap<EdgeId, Vec<u32>>, OpError> {
    if !(1..=MAX_CUTS).contains(&cuts) {
        return Err(OpError::new("bad_value", format!("cuts must be 1 to {MAX_CUTS}")));
    }
    let mut on = HashMap::new();
    for &e in edges {
        let h = e.half(0);
        let (a, b) = (pos(mesh, mesh.from(h)), pos(mesh, mesh.to(h)));
        let pts = (1..=cuts).map(|k| p.add_point(lerp(a, b, f64::from(k) / f64::from(cuts + 1))));
        on.insert(e, pts.collect());
    }
    Ok(on)
}

/// The new points on a half-edge's edge, in the half-edge's direction.
fn along(on: &HashMap<EdgeId, Vec<u32>>, h: HalfEdgeId) -> Vec<u32> {
    let pts = on.get(&h.edge()).cloned().unwrap_or_default();
    if h == h.edge().half(0) { pts } else { pts.into_iter().rev().collect() }
}

/// A face's corners with the new points put into its edges.
fn with_points(
    mesh: &Mesh,
    map: &[u32],
    on: &HashMap<EdgeId, Vec<u32>>,
    hs: &[HalfEdgeId],
) -> Vec<u32> {
    let mut ring = Vec::new();
    for &h in hs {
        ring.push(map[mesh.from(h).index()]);
        ring.extend(along(on, h));
    }
    ring
}

/// Cuts each edge into `cuts + 1` even pieces (Blender's Subdivide). A
/// four-sided face with two opposite edges cut is cut across into strips;
/// other faces gain corners.
pub fn subdivide_edges(mesh: &Mesh, edges: &[EdgeId], cuts: u32) -> Result<Mesh, OpError> {
    let edges = edges_of(mesh, edges)?;
    let (mut p, map) = Polys::from_mesh(mesh);
    let on = cut_points(mesh, &mut p, &edges, cuts)?;
    for (i, f) in mesh.faces().enumerate() {
        let hs: Vec<HalfEdgeId> = mesh.face_halfedges(f).collect();
        let cut: Vec<usize> = (0..hs.len()).filter(|k| on.contains_key(&hs[*k].edge())).collect();
        if hs.len() == 4 && cut.len() == 2 && cut[1] - cut[0] == 2 {
            let (h0, h2) = (hs[cut[0]], hs[cut[1]]);
            let at = |v: VertexId| map[v.index()];
            let mut xs = vec![at(mesh.from(h0))];
            xs.extend(along(&on, h0));
            xs.push(at(mesh.to(h0)));
            let mut ys = vec![at(mesh.to(h2))];
            ys.extend(along(&on, h2).into_iter().rev());
            ys.push(at(mesh.from(h2)));
            let strips: Vec<Vec<u32>> =
                (0..xs.len() - 1).map(|k| vec![xs[k], xs[k + 1], ys[k + 1], ys[k]]).collect();
            let mut strips = strips.into_iter();
            p.faces[i] = strips.next().expect("a strip");
            p.faces.extend(strips);
        } else {
            p.faces[i] = with_points(mesh, &map, &on, &hs);
        }
    }
    build(&p)
}

/// Puts `cuts` points on each edge and joins them across every face that
/// has two of the edges (Maya's Connect). A face with more than two takes
/// one cut each, joined to its middle.
pub fn connect_edges(mesh: &Mesh, edges: &[EdgeId], cuts: u32) -> Result<Mesh, OpError> {
    let edges = edges_of(mesh, edges)?;
    let (mut p, map) = Polys::from_mesh(mesh);
    let on = cut_points(mesh, &mut p, &edges, cuts)?;
    let mut joined = false;
    for (i, f) in mesh.faces().enumerate() {
        let hs: Vec<HalfEdgeId> = mesh.face_halfedges(f).collect();
        let ring = with_points(mesh, &map, &on, &hs);
        let cut: Vec<HalfEdgeId> =
            hs.iter().copied().filter(|h| on.contains_key(&h.edge())).collect();
        match cut.len() {
            0 | 1 => p.faces[i] = ring,
            2 => {
                let (x, y) = (along(&on, cut[0]), along(&on, cut[1]));
                let n = x.len();
                let mut pieces = vec![ring];
                for k in 0..n {
                    split_between(&mut pieces, x[k], y[n - 1 - k]);
                }
                let mut pieces = pieces.into_iter();
                p.faces[i] = pieces.next().expect("a piece");
                p.faces.extend(pieces);
                joined = true;
            }
            _ if cuts == 1 => {
                let mids: HashSet<u32> = cut.iter().map(|h| along(&on, *h)[0]).collect();
                let mut c = [0.0; 3];
                for &v in &ring {
                    c = add(c, p.p(v));
                }
                let centre = p.add_point(scale(c, 1.0 / ring.len() as f64));
                let at: Vec<usize> = (0..ring.len()).filter(|k| mids.contains(&ring[*k])).collect();
                let mut pieces = Vec::new();
                for (n, &x) in at.iter().enumerate() {
                    let y = at[(n + 1) % at.len()];
                    let mut piece = cyclic(&ring, x, y);
                    piece.push(centre);
                    pieces.push(piece);
                }
                let mut pieces = pieces.into_iter();
                p.faces[i] = pieces.next().expect("a piece");
                p.faces.extend(pieces);
                joined = true;
            }
            _ => {
                return Err(OpError::new(
                    "too_many_cuts",
                    format!("face {f} has more than two chosen edges; connect them with one cut"),
                ));
            }
        }
    }
    if !joined {
        return Err(OpError::new(
            "nothing_to_connect",
            "choose two or more edges of one face to connect across it",
        ));
    }
    build(&p)
}

// ----- offset edge loop -----

/// Two new loops beside the chosen edges, `fraction` of the way along the
/// edges that cross them (Blender's Offset Edge Slide). The loop's ends
/// stop on the faces beyond, which gain a corner.
pub fn offset_edge_loop(mesh: &Mesh, edges: &[EdgeId], fraction: f64) -> Result<Mesh, OpError> {
    let edges = edges_of(mesh, edges)?;
    if !(fraction > 0.0 && fraction < 0.5) {
        return Err(OpError::new("bad_value", "fraction must be between 0 and 0.5"));
    }
    let chosen: HashSet<EdgeId> = edges.iter().copied().collect();
    let (mut p, map) = Polys::from_mesh(mesh);
    let mut near: HashMap<(EdgeId, VertexId), u32> = HashMap::new();
    let mut cuts: BTreeMap<FaceId, Vec<(u32, u32)>> = BTreeMap::new();
    for &e in &edges {
        for h in [e.half(0), e.half(1)] {
            let Some(f) = mesh.face(h) else { continue };
            let (hp, hn) = (mesh.prev(h), mesh.next(h));
            if chosen.contains(&hp.edge()) || chosen.contains(&hn.edge()) {
                return Err(OpError::new(
                    "loop_turns",
                    format!(
                        "the chosen edges turn a corner inside face {f}; offset needs edges that run across faces"
                    ),
                ));
            }
            let (a, b) = (mesh.from(h), mesh.to(h));
            let (pa, pp) = (pos(mesh, a), pos(mesh, mesh.from(hp)));
            let (pb, pn) = (pos(mesh, b), pos(mesh, mesh.to(hn)));
            let ap =
                *near.entry((hp.edge(), a)).or_insert_with(|| p.add_point(lerp(pa, pp, fraction)));
            let bp =
                *near.entry((hn.edge(), b)).or_insert_with(|| p.add_point(lerp(pb, pn, fraction)));
            cuts.entry(f).or_default().push((ap, bp));
        }
    }
    if cuts.is_empty() {
        return Err(OpError::new("nothing_selected", "the chosen edges have no faces"));
    }
    let index = places(mesh);
    for f in mesh.faces() {
        let mut ring = Vec::new();
        for h in mesh.face_halfedges(f) {
            ring.push(map[mesh.from(h).index()]);
            ring.extend(near.get(&(h.edge(), mesh.from(h))));
            ring.extend(near.get(&(h.edge(), mesh.to(h))));
        }
        let mut pieces = vec![ring];
        for &(a, b) in cuts.get(&f).map(Vec::as_slice).unwrap_or_default() {
            if !split_between(&mut pieces, a, b) {
                return Err(OpError::new("loop_turns", format!("face {f} is too small to offset")));
            }
        }
        let mut pieces = pieces.into_iter();
        p.faces[index[f.index()]] = pieces.next().expect("a piece");
        p.faces.extend(pieces);
    }
    build(&p)
}

// ----- split and rip -----

/// The faces round `v` grouped into wedges, cut where `cut` says and at
/// gaps on a border, each with its wedge number (from 0, in order round).
fn wedges(mesh: &Mesh, v: VertexId, cut: &dyn Fn(EdgeId) -> bool) -> Vec<(FaceId, usize)> {
    let hs: Vec<HalfEdgeId> = mesh.outgoing(v).collect();
    let n = hs.len();
    if n == 0 {
        return Vec::new();
    }
    // Going round, the face after half-edge i's edge is face(hs[i]).
    let boundary = |i: usize| cut(hs[i].edge()) || mesh.face(hs[(i + n - 1) % n]).is_none();
    let start = (0..n).find(|&i| boundary(i) && mesh.face(hs[i]).is_some());
    let Some(s) = start else {
        return hs.iter().filter_map(|h| mesh.face(*h)).map(|f| (f, 0)).collect();
    };
    let mut out = Vec::new();
    let mut wedge: Option<usize> = None;
    let mut next = 0;
    for j in 0..n {
        let i = (s + j) % n;
        if boundary(i) {
            wedge = None;
        }
        if let Some(f) = mesh.face(hs[i]) {
            let w = *wedge.get_or_insert_with(|| {
                next += 1;
                next - 1
            });
            out.push((f, w));
        }
    }
    out
}

/// Gives the faces of each wedge round the vertices their own copy of the
/// vertex; the first wedge keeps it. Returns how many vertices were split.
fn split_wedges(
    mesh: &Mesh,
    p: &mut Polys,
    map: &[u32],
    vertices: impl IntoIterator<Item = VertexId>,
    cut: &dyn Fn(EdgeId) -> bool,
) -> usize {
    let mut corner: HashMap<(FaceId, VertexId), u32> = HashMap::new();
    let mut split = 0;
    for v in vertices {
        let ws = wedges(mesh, v, cut);
        if ws.iter().all(|(_, w)| *w == 0) {
            continue;
        }
        split += 1;
        let mut copy: HashMap<usize, u32> = HashMap::new();
        for (f, w) in ws {
            let id = if w == 0 {
                map[v.index()]
            } else {
                *copy.entry(w).or_insert_with(|| p.add_point(pos(mesh, v)))
            };
            corner.insert((f, v), id);
        }
    }
    for (i, f) in mesh.faces().enumerate() {
        for (k, v) in mesh.face_vertices(f).enumerate() {
            if let Some(id) = corner.get(&(f, v)) {
                p.faces[i][k] = *id;
            }
        }
    }
    split
}

/// Cuts the surface open along the edges (Blender's Edge Split): each
/// becomes two border edges where its ends can come apart, which is where
/// they meet a border or another chosen edge.
pub fn edge_split(mesh: &Mesh, edges: &[EdgeId]) -> Result<Mesh, OpError> {
    let edges = edges_of(mesh, edges)?;
    let chosen: HashSet<EdgeId> = edges.iter().copied().collect();
    let ends: BTreeSet<VertexId> = edges
        .iter()
        .flat_map(|e| {
            let (a, b) = mesh.edge_vertices(*e);
            [a, b]
        })
        .collect();
    let (mut p, map) = Polys::from_mesh(mesh);
    let split = split_wedges(mesh, &mut p, &map, ends, &|e| chosen.contains(&e));
    if split == 0 {
        return Err(OpError::new(
            "nothing_to_split",
            "an edge splits where its ends meet a border or another chosen edge; choose a path of edges",
        ));
    }
    build(&p)
}

/// Tears the faces apart at each vertex (Maya's Detach, Blender's Rip):
/// every face round it gets its own copy. Neighbours left touching at a
/// point only are given a copy each too.
pub fn rip_vertices(mesh: &Mesh, vertices: &[VertexId]) -> Result<Mesh, OpError> {
    let ids = points_of(mesh, vertices)?;
    let (mut p, map) = Polys::from_mesh(mesh);
    let split = split_wedges(mesh, &mut p, &map, ids, &|_| true);
    if split == 0 {
        return Err(OpError::new("nothing_to_rip", "those vertices have one face or none"));
    }
    unpinch(&mut p);
    build(&p)
}

// ----- un-subdivide -----

/// Undoes subdivision on four-sided faces (Blender's Un-Subdivide): every
/// face round a face point becomes one face over the original corners,
/// which keep their positions. Refused when the faces are not the pattern
/// one subdivision leaves.
pub fn unsubdivide(mesh: &Mesh, levels: u32) -> Result<Mesh, OpError> {
    if !(1..=4).contains(&levels) {
        return Err(OpError::new("bad_value", "levels must be 1 to 4"));
    }
    let mut m = unsubdivide_once(mesh)?;
    for _ in 1..levels {
        m = unsubdivide_once(&m)?;
    }
    Ok(m)
}

const KEEP: u8 = 0;
const EDGE: u8 = 1;
const FACE: u8 = 2;

fn not_subdivided() -> OpError {
    OpError::new("not_subdivided", "these faces are not what one subdivision leaves")
}

fn unsubdivide_once(mesh: &Mesh) -> Result<Mesh, OpError> {
    if mesh.face_count() == 0 {
        return Err(OpError::new("nothing_selected", "the mesh has no faces"));
    }
    if mesh.faces().any(|f| mesh.face_vertices(f).count() != 4) {
        return Err(OpError::new("not_quads", "un-subdivide needs four-sided faces only"));
    }
    // Two colours along edges: original corners and face points against
    // edge points.
    let slots = mesh.vertex_slots();
    let mut colour = vec![u8::MAX; slots];
    let mut pieces: Vec<Vec<VertexId>> = Vec::new();
    for v in mesh.vertices() {
        if colour[v.index()] != u8::MAX || mesh.valence(v) == 0 {
            continue;
        }
        colour[v.index()] = 0;
        let mut piece = vec![v];
        let mut i = 0;
        while i < piece.len() {
            let at = piece[i];
            i += 1;
            for h in mesh.outgoing(at) {
                let w = mesh.to(h);
                let want = 1 - colour[at.index()];
                if colour[w.index()] == u8::MAX {
                    colour[w.index()] = want;
                    piece.push(w);
                } else if colour[w.index()] != want {
                    return Err(not_subdivided());
                }
            }
        }
        pieces.push(piece);
    }
    let mut label = vec![u8::MAX; slots];
    for piece in &pieces {
        let mut best: Option<(i64, Vec<(VertexId, u8)>)> = None;
        for corners in [0u8, 1] {
            let Some(lab) = diagonal_labels(mesh, piece, &colour, corners) else { continue };
            let swapped: Vec<(VertexId, u8)> = lab
                .iter()
                .map(|&(v, l)| {
                    (
                        v,
                        match l {
                            KEEP => FACE,
                            FACE => KEEP,
                            x => x,
                        },
                    )
                })
                .collect();
            for cand in [lab, swapped] {
                // Face points are inside the surface.
                if cand.iter().any(|&(v, l)| l == FACE && mesh.is_border_vertex(v)) {
                    continue;
                }
                let odd = |v: VertexId| mesh.valence(v) != 4 || mesh.is_border_vertex(v);
                let score: i64 = cand
                    .iter()
                    .map(|&(v, l)| match l {
                        KEEP => i64::from(odd(v)),
                        FACE => -i64::from(odd(v)),
                        _ => 0,
                    })
                    .sum();
                if best.as_ref().is_none_or(|(s, _)| score > *s) {
                    best = Some((score, cand));
                }
            }
        }
        let (_, lab) = best.ok_or_else(not_subdivided)?;
        for (v, l) in lab {
            label[v.index()] = l;
        }
    }
    let mut p = Polys::new();
    let mut index = vec![u32::MAX; slots];
    for v in mesh.vertices().filter(|v| label[v.index()] == KEEP) {
        index[v.index()] = p.add_point(pos(mesh, v));
    }
    for v in mesh.vertices().filter(|v| label[v.index()] == FACE) {
        let ring: Vec<u32> =
            mesh.outgoing(v).map(|h| index[mesh.to(mesh.next(h)).index()]).collect();
        if ring.contains(&u32::MAX) || ring.len() < 3 {
            return Err(not_subdivided());
        }
        p.faces.push(ring);
    }
    p.drop_unused();
    build(&p)
}

/// Labels one piece: vertices of colour `corners` are originals and face
/// points, alternating across each face's diagonal; the rest are edge
/// points. `None` when the diagonals do not alternate.
fn diagonal_labels(
    mesh: &Mesh,
    piece: &[VertexId],
    colour: &[u8],
    corners: u8,
) -> Option<Vec<(VertexId, u8)>> {
    let mut side: HashMap<VertexId, u8> = HashMap::new();
    let mut order: Vec<VertexId> =
        piece.iter().copied().filter(|v| colour[v.index()] == corners).collect();
    order.sort_unstable();
    for &seed in &order {
        if side.contains_key(&seed) {
            continue;
        }
        side.insert(seed, KEEP);
        let mut queue = vec![seed];
        while let Some(at) = queue.pop() {
            let want = if side[&at] == KEEP { FACE } else { KEEP };
            for h in mesh.outgoing(at) {
                if mesh.face(h).is_none() {
                    continue;
                }
                let across = mesh.to(mesh.next(h));
                match side.get(&across) {
                    None => {
                        side.insert(across, want);
                        queue.push(across);
                    }
                    Some(&s) if s != want => return None,
                    Some(_) => {}
                }
            }
        }
    }
    let mut out: Vec<(VertexId, u8)> = side.into_iter().collect();
    out.extend(piece.iter().filter(|v| colour[v.index()] != corners).map(|v| (*v, EDGE)));
    out.sort_unstable();
    Some(out)
}

// ----- target weld -----

/// Moves vertex `from` onto vertex `to` and makes them one (Maya's Target
/// Weld); `to` keeps its place. Faces that lose corners shrink; faces left
/// with fewer than three go.
pub fn target_weld(mesh: &Mesh, from: VertexId, to: VertexId) -> Result<Mesh, OpError> {
    points_of(mesh, &[from, to])?;
    if from == to {
        return Err(OpError::new("same_vertex", "weld a vertex onto another one"));
    }
    let (mut p, map) = Polys::from_mesh(mesh);
    let (a, b) = (map[from.index()], map[to.index()]);
    for f in &mut p.faces {
        for i in f.iter_mut() {
            if *i == a {
                *i = b;
            }
        }
    }
    tidy_faces(&mut p);
    remove_face_pairs(&mut p);
    p.drop_unused();
    build(&p)
}

// ----- spin and screw -----

fn border_sides(mesh: &Mesh, edges: &[EdgeId]) -> Result<Vec<HalfEdgeId>, OpError> {
    if let Some(e) = edges.iter().find(|e| !mesh.is_border_edge(**e)) {
        return Err(OpError::new(
            "not_a_border",
            format!("edge {e} has a face on both sides; only border edges can be swept"),
        ));
    }
    Ok(edges
        .iter()
        .flat_map(|e| [e.half(0), e.half(1)])
        .filter(|h| mesh.is_border_half(*h))
        .collect())
}

/// Sweeps border edges round an axis through `centre`, `degrees` in
/// `steps` (Blender's Spin). A full turn is refused: it would end on the
/// edges it started from, which already have faces on both sides.
pub fn spin(
    mesh: &Mesh,
    edges: &[EdgeId],
    centre: V3,
    axis: V3,
    degrees: f64,
    steps: u32,
) -> Result<Mesh, OpError> {
    need_finite("degrees", &[degrees])?;
    if degrees == 0.0 || degrees.abs() >= 360.0 {
        return Err(OpError::new(
            "full_turn",
            "spin needs an angle above 0 and below 360 degrees; for a full turn from an outline use lathe",
        ));
    }
    sweep(mesh, edges, centre, axis, degrees, steps, 0.0)
}

/// Sweeps border edges round an axis while rising along it (Blender's
/// Screw): `turns` turns of `steps` steps each, `height` per turn.
pub fn screw(
    mesh: &Mesh,
    edges: &[EdgeId],
    centre: V3,
    axis: V3,
    turns: f64,
    steps: u32,
    height: f64,
) -> Result<Mesh, OpError> {
    need_finite("turns and height", &[turns, height])?;
    if !(turns > 0.0 && turns <= 64.0) {
        return Err(OpError::new("bad_value", "turns must be above 0 and at most 64"));
    }
    if !(3..=256).contains(&steps) {
        return Err(OpError::new("bad_value", "steps must be 3 to 256 a turn"));
    }
    if height == 0.0 && turns >= 1.0 {
        return Err(OpError::new(
            "full_turn",
            "a screw of a whole turn needs a height, or it ends where it began",
        ));
    }
    let total = (f64::from(steps) * turns).round().max(1.0) as u32;
    sweep(mesh, edges, centre, axis, 360.0 * turns, total, height * turns)
}

fn sweep(
    mesh: &Mesh,
    edges: &[EdgeId],
    centre: V3,
    axis: V3,
    degrees: f64,
    steps: u32,
    rise: f64,
) -> Result<Mesh, OpError> {
    let edges = edges_of(mesh, edges)?;
    let sides = border_sides(mesh, &edges)?;
    need_finite("centre and axis", &[centre, axis].concat())?;
    if length(axis) < 1e-12 {
        return Err(OpError::new("bad_value", "the axis must not be zero"));
    }
    if !(1..=MAX_STEPS).contains(&steps) {
        return Err(OpError::new("bad_value", format!("steps must be 1 to {MAX_STEPS}")));
    }
    let k = normalize(axis);
    let (mut p, map) = Polys::from_mesh(mesh);
    let used: BTreeSet<u32> =
        sides.iter().flat_map(|h| [map[mesh.from(*h).index()], map[mesh.to(*h).index()]]).collect();
    let reach = used.iter().map(|i| length(sub(p.p(*i), centre))).fold(1.0, f64::max);
    let mut ring: HashMap<u32, Vec<u32>> = HashMap::new();
    for &i in &used {
        let q = p.p(i);
        let d = sub(q, centre);
        let off = sub(d, scale(k, dot(d, k)));
        let on_axis = rise == 0.0 && length(off) <= reach * 1e-9;
        let mut copies = vec![i];
        for s in 1..=steps {
            let t = f64::from(s) / f64::from(steps);
            copies.push(if on_axis {
                i
            } else {
                p.add_point(add(turned(q, centre, k, degrees * t), scale(k, rise * t)))
            });
        }
        ring.insert(i, copies);
    }
    for h in sides {
        let (a, b) = (&ring[&map[mesh.from(h).index()]], &ring[&map[mesh.to(h).index()]]);
        for s in 0..steps as usize {
            let face = dedup_ring(vec![a[s], b[s], b[s + 1], a[s + 1]]);
            if face.len() >= 3 {
                p.faces.push(face);
            }
        }
    }
    build(&p)
}

// ----- grid fill -----

/// Fills the hole whose border runs through `edge` with a grid of
/// four-sided faces (Blender's Grid Fill). The border, from the edge's
/// start, is taken as four sides: `span` edges, the rest of half, `span`
/// again and the rest. Inside points blend the sides (a Coons patch).
pub fn grid_fill(mesh: &Mesh, edge: EdgeId, span: u32) -> Result<Mesh, OpError> {
    if !mesh.has_edge(edge) {
        return Err(OpError::new("missing_edge", format!("there is no edge {edge}")));
    }
    let start = [edge.half(0), edge.half(1)]
        .into_iter()
        .find(|h| mesh.is_border_half(*h))
        .ok_or_else(|| OpError::new("not_a_border", format!("edge {edge} is not on a border")))?;
    let (mut p, map) = Polys::from_mesh(mesh);
    let ring: Vec<u32> = mesh.loop_from(start).map(|h| map[mesh.from(h).index()]).collect();
    let n = ring.len();
    if n < 4 || n % 2 == 1 {
        return Err(OpError::new(
            "odd_border",
            format!(
                "grid fill needs an even number of edges round the hole, 4 or more; it has {n}"
            ),
        ));
    }
    let half = n / 2;
    let s = span as usize;
    if s < 1 || s >= half {
        return Err(OpError::new("bad_value", format!("span must be 1 to {}", half - 1)));
    }
    let t = half - s;
    let w = s + 1;
    let mut grid = vec![u32::MAX; w * (t + 1)];
    let id = |i: usize, j: usize| j * w + i;
    for i in 0..=s {
        grid[id(i, 0)] = ring[i];
        grid[id(i, t)] = ring[(2 * s + t - i) % n];
    }
    for j in 0..=t {
        grid[id(s, j)] = ring[s + j];
        grid[id(0, j)] = ring[(2 * s + 2 * t - j) % n];
    }
    let corner = [grid[id(0, 0)], grid[id(s, 0)], grid[id(0, t)], grid[id(s, t)]].map(|c| p.p(c));
    for j in 1..t {
        for i in 1..s {
            let (u, v) = (i as f64 / s as f64, j as f64 / t as f64);
            let (b, top) = (p.p(grid[id(i, 0)]), p.p(grid[id(i, t)]));
            let (l, r) = (p.p(grid[id(0, j)]), p.p(grid[id(s, j)]));
            let sides =
                add(add(scale(b, 1.0 - v), scale(top, v)), add(scale(l, 1.0 - u), scale(r, u)));
            let corners = add(
                add(scale(corner[0], (1.0 - u) * (1.0 - v)), scale(corner[1], u * (1.0 - v))),
                add(scale(corner[2], (1.0 - u) * v), scale(corner[3], u * v)),
            );
            grid[id(i, j)] = p.add_point(sub(sides, corners));
        }
    }
    for j in 0..t {
        for i in 0..s {
            p.faces.push(vec![
                grid[id(i, j)],
                grid[id(i + 1, j)],
                grid[id(i + 1, j + 1)],
                grid[id(i, j + 1)],
            ]);
        }
    }
    build(&p)
}

// ----- bridge loops -----

/// The chosen border sides chained into rows, each with whether it closes.
fn rows(mesh: &Mesh, sides: &[HalfEdgeId]) -> Vec<(Vec<HalfEdgeId>, bool)> {
    let next: BTreeMap<VertexId, HalfEdgeId> = sides.iter().map(|h| (mesh.from(*h), *h)).collect();
    let reached: HashSet<VertexId> = sides.iter().map(|h| mesh.to(*h)).collect();
    let mut used = HashSet::new();
    let mut rows = Vec::new();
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
    rows
}

/// Joins two rows of border edges (or two whole border loops) with a band
/// `segments` faces long (Blender's Bridge Edge Loops). Closed loops are
/// paired to keep the band shortest, then turned `twist` steps.
pub fn bridge_loops(
    mesh: &Mesh,
    edges: &[EdgeId],
    segments: u32,
    twist: u32,
) -> Result<Mesh, OpError> {
    let edges = edges_of(mesh, edges)?;
    if !(1..=MAX_SEGMENTS).contains(&segments) {
        return Err(OpError::new("bad_value", format!("segments must be 1 to {MAX_SEGMENTS}")));
    }
    let sides = border_sides(mesh, &edges)?;
    let rows = rows(mesh, &sides);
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
    let n = a.len();
    let (mut p, map) = Polys::from_mesh(mesh);
    let at = |v: VertexId| map[v.index()];
    let (ra, rb): (Vec<u32>, Vec<u32>) = if *closed_a {
        let la: Vec<u32> = a.iter().map(|h| at(mesh.from(*h))).collect();
        let lb: Vec<u32> = b.iter().map(|h| at(mesh.from(*h))).collect();
        let cost = |off: usize| -> f64 {
            (0..n).map(|i| length(sub(p.p(la[i]), p.p(lb[(off + n - i) % n])))).sum()
        };
        let best = (0..n).min_by(|&x, &y| cost(x).total_cmp(&cost(y))).expect("a loop");
        let off = best + twist as usize % n;
        (la, (0..n).map(|i| lb[(off + n - i) % n]).collect())
    } else {
        if twist != 0 {
            return Err(OpError::new("twist_open", "only closed loops can be twisted"));
        }
        let mut la = vec![at(mesh.from(a[0]))];
        la.extend(a.iter().map(|h| at(mesh.to(*h))));
        let mut lb: Vec<u32> = (0..n).map(|i| at(mesh.to(b[n - 1 - i]))).collect();
        lb.push(at(mesh.from(b[0])));
        (la, lb)
    };
    let m = ra.len();
    let seg = segments as usize;
    let mut rings: Vec<Vec<u32>> = vec![ra.clone()];
    for s in 1..seg {
        let t = s as f64 / seg as f64;
        let ring =
            (0..m)
                .map(|i| {
                    if ra[i] == rb[i] {
                        ra[i]
                    } else {
                        p.add_point(lerp(p.p(ra[i]), p.p(rb[i]), t))
                    }
                })
                .collect();
        rings.push(ring);
    }
    rings.push(rb);
    let across = if *closed_a { m } else { m - 1 };
    for s in 0..seg {
        for i in 0..across {
            let j = (i + 1) % m;
            let face = dedup_ring(vec![rings[s][i], rings[s][j], rings[s + 1][j], rings[s + 1][i]]);
            if face.len() >= 3 {
                p.faces.push(face);
            }
        }
    }
    build(&p)
}
