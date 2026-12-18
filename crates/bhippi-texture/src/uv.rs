//! The UV core (engine plan G3.8): automatic unwrap that respects marked
//! seams, packing with padding, texel density, a checker texture, and
//! overlap and stretch maps.
//!
//! Unwrap grows charts face by face from the largest faces. A face joins a
//! chart when it shares a non-seam edge with it, its normal is within
//! `angle_limit` of the chart's direction, and its projection onto the
//! chart's plane does not overlap the chart's faces already there. Each chart
//! is then the projection of its faces onto that plane, so no UV face is
//! flipped or mirrored, charts never overlap themselves, and stretch is bounded by
//! `1 / cos(angle_limit)`. The edges between charts are the seams. Packing
//! places the charts on shelves at one common scale (so texel density is
//! the same everywhere) with the asked padding between them.
//!
//! UVs are in [0, 1] with v pointing down (row 0 of a texture is v = 0, as
//! in glTF). Seen from outside, a texture reads the right way round: such a
//! triangle has negative signed area in (u, v), and a positive one is
//! reported as flipped.

use std::collections::{HashMap, VecDeque};
use std::fmt;

use bhippi_geom::{EdgeId, FaceId, Mesh};

use crate::image::{Image, raster_triangle};
use crate::math::{V2, V3, area2, basis, cross, dot, len, normalize, sub};
use crate::surface::{area_vector, face_points, triangulate};

/// What unwrap may do.
#[derive(Debug, Clone)]
pub struct UnwrapOptions {
    /// Largest angle in degrees between a face and its chart's direction.
    pub angle_limit: f32,
    /// Edges the user marked as seams: charts never cross them. Seams
    /// marked on the mesh ([`bhippi_geom::Mesh::marks`]) are added to these.
    pub seams: Vec<EdgeId>,
    /// Texture size the padding and density refer to (square).
    pub resolution: u32,
    /// Texels kept free between charts (and half of it at the border).
    pub padding: u32,
    /// Texels per unit length. `None` = as large as fits in the square.
    pub texel_density: Option<f32>,
}

impl Default for UnwrapOptions {
    fn default() -> Self {
        Self {
            angle_limit: 60.0,
            seams: Vec::new(),
            resolution: 1024,
            padding: 4,
            texel_density: None,
        }
    }
}

impl UnwrapOptions {
    /// Settings for a lightmap UV set: every face its own place, enough
    /// padding for bilinear filtering of a small map.
    pub fn lightmap(resolution: u32) -> Self {
        Self { resolution, padding: 2, ..Self::default() }
    }
}

/// Why unwrap refused.
#[derive(Debug, Clone, PartialEq)]
pub enum UvError {
    /// The asked texel density needs more than one square.
    DoesNotFit {
        asked: f32,
        largest: f32,
    },
    /// A marked seam edge does not exist.
    UnknownEdge(EdgeId),
    BadOption(&'static str),
}

impl fmt::Display for UvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UvError::DoesNotFit { asked, largest } => write!(
                f,
                "does_not_fit: texel density {asked} does not fit in one texture; the largest that fits is {largest:.3}"
            ),
            UvError::UnknownEdge(e) => write!(f, "unknown_edge: seam edge {e} is not in the mesh"),
            UvError::BadOption(o) => write!(f, "out_of_range: {o}"),
        }
    }
}
impl std::error::Error for UvError {}

/// UVs per face corner, in the order `Mesh::face_vertices` gives them.
#[derive(Debug, Clone, Default)]
pub struct UvMap {
    /// Indexed by face slot; `None` for removed faces.
    pub corners: Vec<Option<Vec<V2>>>,
    /// The chart of each face slot (`u32::MAX` for removed faces).
    pub chart_of: Vec<u32>,
    pub chart_count: u32,
    /// Texels per unit length the packing gave (at `resolution`).
    pub texel_density: f32,
    pub resolution: u32,
}

/// One UV triangle with its 3D corners.
#[derive(Debug, Clone, Copy)]
pub struct UvTri {
    pub face: FaceId,
    pub pos: [V3; 3],
    pub uv: [V2; 3],
}

impl UvMap {
    /// Faces fanned into triangles, with their UVs.
    pub fn triangles(&self, mesh: &Mesh) -> Vec<UvTri> {
        let mut out = Vec::new();
        for f in mesh.faces() {
            let Some(Some(uv)) = self.corners.get(f.index()) else { continue };
            let pos = face_points(mesh, f);
            if uv.len() != pos.len() {
                continue;
            }
            for c in triangulate(&pos) {
                out.push(UvTri { face: f, pos: c.map(|k| pos[k]), uv: c.map(|k| uv[k]) });
            }
        }
        out
    }

    /// Edges whose two faces lie in different charts, and border edges.
    pub fn seams(&self, mesh: &Mesh) -> Vec<EdgeId> {
        mesh.edges()
            .filter(|&e| {
                let (a, b) = (mesh.face(e.half(0)), mesh.face(e.half(1)));
                match (a, b) {
                    (Some(a), Some(b)) => self.chart_of[a.index()] != self.chart_of[b.index()],
                    _ => true,
                }
            })
            .collect()
    }
}

/// Do two 2D triangles overlap by more than `eps` (separating axis test)?
/// Triangles that only touch along an edge or at a corner do not.
pub fn triangles_overlap(a: &[V2; 3], b: &[V2; 3], eps: f32) -> bool {
    for tri in [a, b] {
        for i in 0..3 {
            let (p, q) = (tri[i], tri[(i + 1) % 3]);
            let axis = [q[1] - p[1], p[0] - q[0]];
            let l = (axis[0] * axis[0] + axis[1] * axis[1]).sqrt();
            if l < 1e-20 {
                continue;
            }
            let axis = [axis[0] / l, axis[1] / l];
            let proj = |t: &[V2; 3]| {
                let d = t.map(|v| v[0] * axis[0] + v[1] * axis[1]);
                (d[0].min(d[1]).min(d[2]), d[0].max(d[1]).max(d[2]))
            };
            let (amin, amax) = proj(a);
            let (bmin, bmax) = proj(b);
            if amax <= bmin + eps || bmax <= amin + eps {
                return false;
            }
        }
    }
    true
}

/// A uniform grid of triangle bounding boxes for overlap queries.
struct Grid {
    cell: f32,
    cells: HashMap<(i32, i32), Vec<u32>>,
    tris: Vec<[V2; 3]>,
    /// Triangles far larger than the cells: every query tests them.
    large: Vec<u32>,
}

impl Grid {
    fn new(cell: f32) -> Self {
        Self { cell: cell.max(1e-12), cells: HashMap::new(), tris: Vec::new(), large: Vec::new() }
    }
    fn range(&self, t: &[V2; 3]) -> (i32, i32, i32, i32) {
        let (mut lo, mut hi) = (t[0], t[0]);
        for v in t {
            lo = [lo[0].min(v[0]), lo[1].min(v[1])];
            hi = [hi[0].max(v[0]), hi[1].max(v[1])];
        }
        let c = |x: f32| (x / self.cell).floor() as i32;
        (c(lo[0]), c(lo[1]), c(hi[0]), c(hi[1]))
    }
    /// Is the box too big to list in every cell it touches?
    fn is_large((x0, y0, x1, y1): (i32, i32, i32, i32)) -> bool {
        (x1 as i64 - x0 as i64 + 1) * (y1 as i64 - y0 as i64 + 1) > 4096
    }
    /// The inserted triangles `t` overlaps (each may be given twice), until
    /// `f` says stop.
    fn overlapping(&self, t: &[V2; 3], eps: f32, mut f: impl FnMut(u32) -> bool) {
        let mut test = |i: u32| triangles_overlap(t, &self.tris[i as usize], eps) && f(i);
        let range = self.range(t);
        if Self::is_large(range) {
            let _ = (0..self.tris.len() as u32).any(test);
            return;
        }
        if self.large.iter().any(|&i| test(i)) {
            return;
        }
        let (x0, y0, x1, y1) = range;
        for y in y0..=y1 {
            for x in x0..=x1 {
                if self.cells.get(&(x, y)).is_some_and(|list| list.iter().any(|&i| test(i))) {
                    return;
                }
            }
        }
    }
    fn overlaps(&self, t: &[V2; 3], eps: f32) -> bool {
        let mut found = false;
        self.overlapping(t, eps, |_| {
            found = true;
            true
        });
        found
    }
    fn insert(&mut self, t: [V2; 3]) {
        let id = self.tris.len() as u32;
        let range = self.range(&t);
        if Self::is_large(range) {
            self.large.push(id);
        } else {
            let (x0, y0, x1, y1) = range;
            for y in y0..=y1 {
                for x in x0..=x1 {
                    self.cells.entry((x, y)).or_default().push(id);
                }
            }
        }
        self.tris.push(t);
    }
}

fn mean_edge_length(mesh: &Mesh) -> f32 {
    let (mut sum, mut n) = (0.0, 0usize);
    for e in mesh.edges() {
        let (a, b) = mesh.edge_vertices(e);
        if let (Some(a), Some(b)) = (mesh.position(a), mesh.position(b)) {
            sum += len(sub(a, b));
            n += 1;
        }
    }
    if n == 0 { 1.0 } else { (sum / n as f32).max(1e-6) }
}

/// Unwraps every face of `mesh` and packs the charts into the unit square.
pub fn unwrap(mesh: &Mesh, options: &UnwrapOptions) -> Result<UvMap, UvError> {
    if !(1.0..=89.0).contains(&options.angle_limit) {
        return Err(UvError::BadOption("angle_limit must be between 1 and 89 degrees"));
    }
    if options.resolution == 0 || options.padding * 4 >= options.resolution {
        return Err(UvError::BadOption("resolution must be > 0 and padding below a quarter of it"));
    }
    let slots = mesh.face_slots();
    let mut is_seam = vec![false; mesh.edge_slots()];
    for &e in &options.seams {
        if !mesh.has_edge(e) {
            return Err(UvError::UnknownEdge(e));
        }
        is_seam[e.index()] = true;
    }
    // Seams marked on the mesh itself (G4.23) count as well.
    for e in mesh.marks.seams() {
        if mesh.has_edge(e) {
            is_seam[e.index()] = true;
        }
    }
    let mut normal = vec![[0.0; 3]; slots];
    let mut order: Vec<(FaceId, f32)> = Vec::new();
    for f in mesh.faces() {
        let n = area_vector(&face_points(mesh, f));
        normal[f.index()] = normalize(n);
        order.push((f, len(n)));
    }
    order.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));

    let cos_limit = options.angle_limit.to_radians().cos();
    let cell = mean_edge_length(mesh) * 2.0;
    let eps = cell * 1e-5;
    let mut chart_of = vec![u32::MAX; slots];
    let mut corners: Vec<Option<Vec<V2>>> = vec![None; slots];
    // Per chart: its faces.
    let mut charts: Vec<Vec<FaceId>> = Vec::new();

    for &(seed, _) in &order {
        if chart_of[seed.index()] != u32::MAX {
            continue;
        }
        let id = charts.len() as u32;
        let n = normal[seed.index()];
        let n = if len(n) < 0.5 { [0.0, 0.0, 1.0] } else { n };
        let (t, b) = basis(n);
        let mut grid = Grid::new(cell);
        let mut faces = Vec::new();
        let mut queue = VecDeque::from([seed]);
        let mut tried = HashMap::new();
        while let Some(f) = queue.pop_front() {
            if chart_of[f.index()] != u32::MAX || tried.insert(f, ()).is_some() {
                continue;
            }
            let is_seed = f == seed;
            let p = face_points(mesh, f);
            let corners3 = triangulate(&p);
            // Every triangle of the face (it may not be planar) is in limits.
            let within =
                |c: &[usize; 3]| dot(normalize(area_vector(&c.map(|k| p[k]))), n) >= cos_limit;
            if !is_seed && (dot(normal[f.index()], n) < cos_limit || !corners3.iter().all(within)) {
                continue;
            }
            let uv: Vec<V2> = p.iter().map(|&p| [dot(p, t), dot(p, b)]).collect();
            let tris: Vec<[V2; 3]> = corners3.iter().map(|c| c.map(|k| uv[k])).collect();
            if !is_seed {
                if tris.iter().any(|tri| area2(tri[0], tri[1], tri[2]) <= 0.0) {
                    continue;
                }
                if tris.iter().any(|tri| grid.overlaps(tri, eps)) {
                    continue;
                }
            }
            for tri in tris {
                grid.insert(tri);
            }
            chart_of[f.index()] = id;
            corners[f.index()] = Some(uv);
            faces.push(f);
            for h in mesh.face_halfedges(f) {
                if is_seam[h.edge().index()] {
                    continue;
                }
                if let Some(g) = mesh.face(h.twin())
                    && chart_of[g.index()] == u32::MAX
                {
                    queue.push_back(g);
                }
            }
        }
        charts.push(faces);
    }

    let density = pack(&mut corners, &charts, options, 1.0)?;
    Ok(UvMap {
        corners,
        chart_of,
        chart_count: charts.len() as u32,
        texel_density: density,
        resolution: options.resolution,
    })
}

/// Packs the charts of a map again: another resolution, padding or texel
/// density, without changing the charts (`angle_limit` and `seams` are not
/// used). UVs changed by hand keep their shape.
pub fn repack(mesh: &Mesh, map: &UvMap, options: &UnwrapOptions) -> Result<UvMap, UvError> {
    if options.resolution == 0 || options.padding * 4 >= options.resolution {
        return Err(UvError::BadOption("resolution must be > 0 and padding below a quarter of it"));
    }
    let mut out = map.clone();
    let mut charts = vec![Vec::new(); map.chart_count as usize];
    for f in mesh.faces() {
        if let Some(Some(_)) = map.corners.get(f.index())
            && let Some(chart) = charts.get_mut(map.chart_of[f.index()] as usize)
        {
            chart.push(f);
        }
    }
    for v in out.corners.iter_mut().flatten().flatten() {
        v[1] = 1.0 - v[1];
    }
    let uv_per_unit = map.texel_density / map.resolution.max(1) as f32;
    out.texel_density = pack(&mut out.corners, &charts, options, uv_per_unit)?;
    out.resolution = options.resolution;
    Ok(out)
}

/// Shelf-packs the charts at one scale; returns texels per unit length.
/// `per_unit` is how long one unit of the mesh is in the given corners.
fn pack(
    corners: &mut [Option<Vec<V2>>],
    charts: &[Vec<FaceId>],
    options: &UnwrapOptions,
    per_unit: f32,
) -> Result<f32, UvError> {
    let res = options.resolution as f32;
    let pad = options.padding as f32 / res;
    // Bounding box of each chart; rotate tall charts a quarter turn.
    let mut boxes = Vec::with_capacity(charts.len());
    for faces in charts {
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for f in faces {
            for v in corners[f.index()].as_ref().into_iter().flatten() {
                lo = [lo[0].min(v[0]), lo[1].min(v[1])];
                hi = [hi[0].max(v[0]), hi[1].max(v[1])];
            }
        }
        let (w, h) = (hi[0] - lo[0], hi[1] - lo[1]);
        let rotate = h > w;
        for f in faces {
            for v in corners[f.index()].iter_mut().flatten() {
                let (x, y) = (v[0] - lo[0], v[1] - lo[1]);
                // A quarter turn counter-clockwise keeps the winding.
                *v = if rotate { [h - y, x] } else { [x, y] };
            }
        }
        boxes.push(if rotate { [h, w] } else { [w, h] });
    }
    let mut order: Vec<usize> = (0..boxes.len()).collect();
    order.sort_by(|&a, &b| boxes[b][1].total_cmp(&boxes[a][1]).then(a.cmp(&b)));

    let layout = |s: f32| -> Option<Vec<[f32; 2]>> {
        let mut at = vec![[0.0; 2]; boxes.len()];
        let (mut x, mut y, mut shelf) = (pad * 0.5, pad * 0.5, 0.0f32);
        for &i in &order {
            let (w, h) = (boxes[i][0] * s, boxes[i][1] * s);
            if x + w + pad * 0.5 > 1.0 + 1e-7 {
                x = pad * 0.5;
                y += shelf + pad;
                shelf = 0.0;
            }
            if x + w + pad * 0.5 > 1.0 + 1e-7 || y + h + pad * 0.5 > 1.0 + 1e-7 {
                return None;
            }
            at[i] = [x, y];
            x += w + pad;
            shelf = shelf.max(h);
        }
        Some(at)
    };

    let largest_side = boxes.iter().fold(0.0f32, |m, b| m.max(b[0]).max(b[1])).max(1e-12);
    // Largest scale that fits, by bisection.
    let (mut lo, mut hi) = (0.0f32, (1.0 - pad) / largest_side);
    if layout(hi).is_some() {
        lo = hi;
    } else {
        for _ in 0..40 {
            let mid = 0.5 * (lo + hi);
            if layout(mid).is_some() { lo = mid } else { hi = mid }
        }
    }
    let largest_density = lo * res * per_unit;
    let s = match options.texel_density {
        Some(d) if d.is_nan() || d <= 0.0 => {
            return Err(UvError::BadOption("texel_density must be > 0"));
        }
        Some(d) if d > largest_density * (1.0 + 1e-6) => {
            return Err(UvError::DoesNotFit { asked: d, largest: largest_density });
        }
        Some(d) => d / res / per_unit,
        None => lo,
    };
    let at = layout(s).unwrap_or_else(|| vec![[0.0; 2]; boxes.len()]);
    for (i, faces) in charts.iter().enumerate() {
        for f in faces {
            for v in corners[f.index()].iter_mut().flatten() {
                // v points down in textures: turning it over here keeps the
                // picture the right way round on the surface.
                *v = [at[i][0] + v[0] * s, 1.0 - (at[i][1] + v[1] * s)];
            }
        }
    }
    Ok(s * res * per_unit)
}

/// Stretch of one triangle's 3D → UV map: largest over smallest singular
/// value (1 = no stretch; infinite when the UV triangle is degenerate).
pub fn stretch(pos: [V3; 3], uv: [V2; 3]) -> f32 {
    let e1 = sub(pos[1], pos[0]);
    let e2 = sub(pos[2], pos[0]);
    let l1 = len(e1);
    if l1 < 1e-20 {
        return f32::INFINITY;
    }
    let x = crate::math::scale(e1, 1.0 / l1);
    let y = normalize(cross(cross(e1, e2), e1));
    let (q1, q2) = ([l1, 0.0], [dot(e2, x), dot(e2, y)]);
    let det_q = q1[0] * q2[1] - q2[0] * q1[1];
    if det_q.abs() < 1e-20 {
        return f32::INFINITY;
    }
    let d1 = [uv[1][0] - uv[0][0], uv[1][1] - uv[0][1]];
    let d2 = [uv[2][0] - uv[0][0], uv[2][1] - uv[0][1]];
    // J = [d1 d2] · inverse([q1 q2])
    let inv = [[q2[1] / det_q, -q2[0] / det_q], [-q1[1] / det_q, q1[0] / det_q]];
    let j = [
        [d1[0] * inv[0][0] + d2[0] * inv[1][0], d1[0] * inv[0][1] + d2[0] * inv[1][1]],
        [d1[1] * inv[0][0] + d2[1] * inv[1][0], d1[1] * inv[0][1] + d2[1] * inv[1][1]],
    ];
    let (a, b, c, d) = (j[0][0], j[0][1], j[1][0], j[1][1]);
    let s1 = a * a + b * b + c * c + d * d;
    let det = a * d - b * c;
    let disc = (s1 * s1 - 4.0 * det * det).max(0.0).sqrt();
    let smax = ((s1 + disc) * 0.5).sqrt();
    let smin = ((s1 - disc) * 0.5).max(0.0).sqrt();
    if smin < 1e-12 { f32::INFINITY } else { smax / smin }
}

/// The facts the asset gate and the agent read about a UV map.
#[derive(Debug, Clone, PartialEq)]
pub struct UvReport {
    pub charts: u32,
    pub triangles: usize,
    /// UV triangles that mirror the texture or have no area.
    pub flipped: usize,
    /// Pairs of UV triangles (of different faces) that overlap.
    pub overlapping: usize,
    pub max_stretch: f32,
    /// Area-weighted mean stretch.
    pub mean_stretch: f32,
    /// Texels per unit length, least and most over the triangles.
    pub density_min: f32,
    pub density_max: f32,
    /// Fraction of the square the charts cover.
    pub coverage: f32,
    /// Corners outside [0, 1].
    pub outside: usize,
}

/// Checks a UV map: flips, overlaps, stretch, density, coverage.
pub fn report(mesh: &Mesh, map: &UvMap) -> UvReport {
    let tris = map.triangles(mesh);
    let res = map.resolution.max(1) as f32;
    let mut flipped = 0;
    let (mut max_stretch, mut sum_stretch, mut sum_area) = (1.0f32, 0.0f32, 0.0f32);
    let (mut dmin, mut dmax) = (f32::MAX, 0.0f32);
    let mut coverage = 0.0;
    let mut outside = 0;
    for t in &tris {
        let a2 = area2(t.uv[0], t.uv[1], t.uv[2]);
        if a2 >= 0.0 {
            flipped += 1;
        }
        for v in t.uv {
            if !(-1e-6..=1.0 + 1e-6).contains(&v[0]) || !(-1e-6..=1.0 + 1e-6).contains(&v[1]) {
                outside += 1;
            }
        }
        let area3 = len(cross(sub(t.pos[1], t.pos[0]), sub(t.pos[2], t.pos[0]))) * 0.5;
        coverage += a2.abs() * 0.5;
        if area3 > 1e-20 {
            let s = stretch(t.pos, t.uv);
            max_stretch = max_stretch.max(s);
            if s.is_finite() {
                sum_stretch += s * area3;
                sum_area += area3;
            }
            let d = (a2.abs() * 0.5 / area3).sqrt() * res;
            dmin = dmin.min(d);
            dmax = dmax.max(d);
        }
    }
    UvReport {
        charts: map.chart_count,
        triangles: tris.len(),
        flipped,
        overlapping: overlapping_pairs(&tris, usize::MAX),
        max_stretch,
        mean_stretch: if sum_area > 0.0 { sum_stretch / sum_area } else { 1.0 },
        density_min: if dmin == f32::MAX { 0.0 } else { dmin },
        density_max: dmax,
        coverage,
        outside,
    }
}

/// Pairs of UV triangles of different faces that overlap, counted up to
/// `most` (and then no further).
pub fn overlapping_pairs(tris: &[UvTri], most: usize) -> usize {
    // A grid over the square, with cells the size of the middle triangle,
    // so crowded UVs stay quick.
    let mut areas: Vec<f32> = tris.iter().map(|t| area2(t.uv[0], t.uv[1], t.uv[2]).abs()).collect();
    areas.sort_by(f32::total_cmp);
    let middle = areas.get(areas.len() / 2).copied().unwrap_or(1.0);
    let cell = (middle.sqrt() * 2.0).clamp(1e-5, 1.0);
    let mut grid = Grid::new(cell);
    let mut owner = Vec::with_capacity(tris.len());
    let mut overlapping = 0;
    for t in tris {
        let mut seen = std::collections::HashSet::new();
        grid.overlapping(&t.uv, 1e-7, |i| {
            if owner[i as usize] != t.face && seen.insert(i) {
                overlapping += 1;
            }
            overlapping >= most
        });
        if overlapping >= most {
            break;
        }
        grid.insert(t.uv);
        owner.push(t.face);
    }
    overlapping
}

/// A checker texture for judging stretch and density by eye: `cells` × `cells`
/// squares in two greys, each quarter of the square tinted so turned charts
/// show.
pub fn checker(resolution: u32, cells: u32) -> Image {
    let mut img = Image::new(resolution, resolution, 3);
    let cells = cells.max(1);
    for y in 0..resolution {
        for x in 0..resolution {
            let (cx, cy) = (x * cells / resolution, y * cells / resolution);
            let g = if (cx + cy) % 2 == 0 { 0.85 } else { 0.25 };
            let tint = match (x * 2 / resolution, y * 2 / resolution) {
                (0, 0) => [1.0, 0.85, 0.85],
                (1, 0) => [0.85, 1.0, 0.85],
                (0, _) => [0.85, 0.85, 1.0],
                _ => [1.0, 1.0, 0.85],
            };
            img.set(x, y, &[g * tint[0], g * tint[1], g * tint[2]]);
        }
    }
    img
}

/// How many UV triangles cover each texel (one channel), for the overlap
/// map: 0 = empty, 1 = fine, 2 or more = overlap.
pub fn overlap_counts(mesh: &Mesh, map: &UvMap, resolution: u32) -> Image {
    let mut img = Image::new(resolution, resolution, 1);
    for t in map.triangles(mesh) {
        raster_triangle(t.uv, resolution, resolution, |x, y, _| {
            let v = img.get(x, y)[0];
            img.set(x, y, &[v + 1.0]);
        });
    }
    img
}

/// The overlap map in colour: black empty, green once, red overlapped.
pub fn overlap_map(mesh: &Mesh, map: &UvMap, resolution: u32) -> Image {
    let counts = overlap_counts(mesh, map, resolution);
    let mut img = Image::new(resolution, resolution, 3);
    for y in 0..resolution {
        for x in 0..resolution {
            let c = counts.get(x, y)[0];
            let col = if c == 0.0 {
                [0.0, 0.0, 0.0]
            } else if c == 1.0 {
                [0.1, 0.7, 0.2]
            } else {
                [0.9, 0.1, 0.1]
            };
            img.set(x, y, &col);
        }
    }
    img
}

/// The stretch map: each covered texel coloured from blue (no stretch)
/// through green to red (stretch of 2 or more); empty texels black. The
/// fourth channel holds the raw stretch value.
pub fn stretch_map(mesh: &Mesh, map: &UvMap, resolution: u32) -> Image {
    let mut img = Image::new(resolution, resolution, 4);
    for t in map.triangles(mesh) {
        let s = stretch(t.pos, t.uv);
        let k = if s.is_finite() { (s - 1.0).clamp(0.0, 1.0) } else { 1.0 };
        let col = if k < 0.5 {
            [0.0, k * 2.0, 1.0 - k * 2.0]
        } else {
            [(k - 0.5) * 2.0, 1.0 - (k - 0.5) * 2.0, 0.0]
        };
        raster_triangle(t.uv, resolution, resolution, |x, y, _| {
            img.set(x, y, &[col[0], col[1], col[2], s])
        });
    }
    img
}
