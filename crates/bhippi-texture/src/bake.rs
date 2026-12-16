//! The baker (engine plan G3.9): our own, on the `obvhs` BVH, CPU only.
//!
//! For every texel the low mesh's UVs cover, the baker finds the point on
//! the low mesh, shoots a ray from `max_distance` outside back inward along
//! the cage direction (a normal smooth over every edge, so hard edges leave
//! no gaps), and reads the high mesh where it lands. Without a high mesh the
//! low mesh's own surface is read. Maps:
//!
//! | Map | Value |
//! |---|---|
//! | normal | high normal in the low surface's MikkTSpace frame, `0.5 + 0.5·n`, OpenGL (+Y up) |
//! | world_normal | high normal in object space, `0.5 + 0.5·n` |
//! | ao | share of `ao_samples` cosine-weighted rays from the hit that escape within `ao_distance` (1 = open) |
//! | curvature | `0.5 + 0.5·clamp(curvature_scale · k · r)`, k the normal's turn per unit length met within `r = curvature_radius` (a sphere of radius R gives 1/R, convex > 0.5, flat = 0.5) |
//! | position | hit position mapped through the high mesh's bounding box to [0, 1]³ |
//! | thickness | mean distance through the surface (rays into it), over `max_thickness`, in [0, 1] |
//! | id | a colour per high face id (shell index unless ids are given) |
//! | height | `0.5 + offset / (2·max_distance)`, offset of the high surface along the cage direction |
//!
//! With `antialias` n, each texel is the mean of n × n points (the ID map
//! keeps the first, so ids never mix). Several parts bake into one texture
//! with [`bake_parts`], each low part seeing only the high parts of its name.
//! Every map is grown by `padding` texels past the chart borders so seams do
//! not show when sampled or mip-mapped. The result does not depend on
//! `threads`.

use std::time::Duration;

use bhippi_geom::Mesh;
use glam::Vec3A;
use obvhs::BvhBuildParams;
use obvhs::bvh2::{Bvh2, builder::build_bvh2_from_tris};
use obvhs::ray::{Ray, RayHit};
use obvhs::triangle::Triangle;

use crate::image::{Image, raster_triangle};
use crate::math::{Rng, V3, add, basis, cross, dot, len, lerp3, normalize, scale, sub};
use crate::surface::{SurfaceTri, surface};
use crate::uv::UvMap;

/// Points between two looks at the load limit.
const BREATH: usize = 64;

#[derive(Debug, Clone)]
pub struct BakeOptions {
    pub resolution: u32,
    /// Points per texel side: 1, 2 or 4 (4 = 16 points a texel).
    pub antialias: u32,
    /// How far outside the low surface rays start (the cage), and how far
    /// inside they end.
    pub max_distance: f32,
    /// Edges that turn more than this many degrees shade hard, on the low
    /// mesh. Whatever shows the mesh must use the same normals.
    pub smooth_angle_low: f32,
    /// The same for the high mesh.
    pub smooth_angle_high: f32,
    pub ao_samples: u32,
    pub ao_distance: f32,
    pub thickness_samples: u32,
    pub max_thickness: f32,
    pub curvature_samples: u32,
    /// `None` = 2.5 % of the high mesh's bounding-box diagonal.
    pub curvature_radius: Option<f32>,
    pub curvature_scale: f32,
    pub padding: u32,
    pub seed: u64,
    /// Worker threads. Kept low by default for the owner's power supply.
    pub threads: u32,
}

impl Default for BakeOptions {
    fn default() -> Self {
        Self {
            resolution: 256,
            antialias: 1,
            max_distance: 0.1,
            smooth_angle_low: 40.0,
            smooth_angle_high: 40.0,
            ao_samples: 32,
            ao_distance: 1.0,
            thickness_samples: 16,
            max_thickness: 1.0,
            curvature_samples: 16,
            curvature_radius: None,
            curvature_scale: 2.0,
            padding: 4,
            seed: 1,
            threads: 3,
        }
    }
}

/// The baked maps. All share the resolution; `coverage` is 1 where the low
/// mesh's UVs cover a texel (before padding).
#[derive(Debug, Clone, PartialEq)]
pub struct BakeSet {
    pub normal: Image,
    pub world_normal: Image,
    pub ao: Image,
    pub curvature: Image,
    pub position: Image,
    pub thickness: Image,
    pub id: Image,
    pub height: Image,
    pub coverage: Vec<f32>,
    /// The size of the box the position map spans.
    pub size: V3,
    /// Texels whose ray met no high surface: they show the low surface.
    /// Many of these mean `max_distance` is too small.
    pub missed: usize,
}

impl BakeSet {
    pub fn resolution(&self) -> u32 {
        self.ao.width
    }
    pub fn maps(&self) -> [(&'static str, &Image); 8] {
        [
            ("normal", &self.normal),
            ("world_normal", &self.world_normal),
            ("ao", &self.ao),
            ("curvature", &self.curvature),
            ("position", &self.position),
            ("thickness", &self.thickness),
            ("id", &self.id),
            ("height", &self.height),
        ]
    }
}

/// A mesh to texture: its UVs place it in the shared texture.
#[derive(Debug, Clone, Copy)]
pub struct LowPart<'a> {
    pub name: &'a str,
    pub mesh: &'a Mesh,
    pub uv: &'a UvMap,
}

/// A detailed mesh to read from. `ids`: an id per face slot for the ID map.
#[derive(Debug, Clone, Copy)]
pub struct HighPart<'a> {
    pub name: &'a str,
    pub mesh: &'a Mesh,
    pub ids: Option<&'a [u32]>,
}

/// Why a bake was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BakeError {
    /// A high part's name matches no low part.
    NoLowPart(String),
    BadOption(&'static str),
    /// More memory than the load limit leaves.
    TooBig(String),
    /// The user stopped it.
    Stopped,
}

impl std::fmt::Display for BakeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BakeError::NoLowPart(n) => {
                write!(f, "no_low_part: high part {n:?} matches no low part by name")
            }
            BakeError::BadOption(o) => write!(f, "out_of_range: {o}"),
            BakeError::TooBig(why) => write!(f, "too_big: {why} Bake at a lower resolution."),
            BakeError::Stopped => write!(f, "stopped: the user stopped this bake"),
        }
    }
}
impl std::error::Error for BakeError {}

/// The part of a name that is matched: without `_low`, `_high`, `_lp`,
/// `_hp` and anything after it (`wheel_high_bolts` → `wheel`), lower case.
pub fn match_name(name: &str) -> String {
    let n = name.to_ascii_lowercase();
    let cut = ["_low", "_high", "_lp", "_hp"]
        .iter()
        .filter_map(|s| {
            n.match_indices(s)
                .find(|(i, _)| matches!(n.as_bytes().get(i + s.len()), None | Some(b'_')))
                .map(|(i, _)| i)
        })
        .min();
    n[..cut.unwrap_or(n.len())].to_string()
}

/// Shell index of each face slot (faces joined through edges).
pub fn shells(mesh: &Mesh) -> Vec<u32> {
    let mut id = vec![u32::MAX; mesh.face_slots()];
    let mut next = 0;
    for f in mesh.faces() {
        if id[f.index()] != u32::MAX {
            continue;
        }
        let mut stack = vec![f];
        id[f.index()] = next;
        while let Some(g) = stack.pop() {
            for h in mesh.face_halfedges(g) {
                if let Some(o) = mesh.face(h.twin())
                    && id[o.index()] == u32::MAX
                {
                    id[o.index()] = next;
                    stack.push(o);
                }
            }
        }
        next += 1;
    }
    id
}

/// A colour for an id (stable, well spread hues).
pub fn id_colour(id: u32) -> V3 {
    let h = (id as f32 * 0.618_034).fract() * 6.0;
    let x = 1.0 - (h % 2.0 - 1.0).abs();
    let (r, g, b) = match h as u32 {
        0 => (1.0, x, 0.0),
        1 => (x, 1.0, 0.0),
        2 => (0.0, 1.0, x),
        3 => (0.0, x, 1.0),
        4 => (x, 0.0, 1.0),
        _ => (1.0, 0.0, x),
    };
    [0.15 + 0.8 * r, 0.15 + 0.8 * g, 0.15 + 0.8 * b]
}

/// What rays are shot at: triangles with normals and ids, and their BVH.
struct Target {
    tris: Vec<Triangle>,
    normals: Vec<[V3; 3]>,
    ids: Vec<u32>,
    bvh: Bvh2,
}

fn v3a(v: V3) -> Vec3A {
    Vec3A::new(v[0], v[1], v[2])
}
fn arr(v: Vec3A) -> V3 {
    [v.x, v.y, v.z]
}

/// Triangles with the id of each.
type Tagged = Vec<(SurfaceTri, u32)>;

fn tagged(mesh: &Mesh, ids: Option<&[u32]>, smooth_angle: f32, first_shell: &mut u32) -> Tagged {
    let shell = shells(mesh);
    let base = *first_shell;
    *first_shell += shell.iter().filter(|&&s| s != u32::MAX).max().map_or(0, |m| m + 1);
    surface(mesh, None, smooth_angle)
        .into_iter()
        .map(|t| {
            let f = t.face.index();
            (t, ids.and_then(|i| i.get(f).copied()).unwrap_or(base + shell[f]))
        })
        .collect()
}

impl Target {
    fn new(tagged: &Tagged) -> Self {
        let tris: Vec<Triangle> = tagged
            .iter()
            .map(|(t, _)| Triangle { v0: v3a(t.pos[0]), v1: v3a(t.pos[1]), v2: v3a(t.pos[2]) })
            .collect();
        let bvh =
            build_bvh2_from_tris(&tris, BvhBuildParams::medium_build(), &mut Duration::default());
        Self {
            tris,
            normals: tagged.iter().map(|(t, _)| t.normal).collect(),
            ids: tagged.iter().map(|(_, id)| *id).collect(),
            bvh,
        }
    }

    /// Nearest hit: (triangle, distance).
    fn trace(&self, origin: V3, dir: V3, tmax: f32) -> Option<(usize, f32)> {
        if self.tris.is_empty() {
            return None;
        }
        let ray = Ray::new(v3a(origin), v3a(dir), 0.0, tmax);
        let mut hit = RayHit::none();
        let idx = &self.bvh.primitive_indices;
        let test = |r: &Ray, id: usize| self.tris[idx[id] as usize].intersect(r);
        self.bvh
            .ray_traverse(ray, &mut hit, test)
            .then(|| (idx[hit.primitive_id as usize] as usize, hit.t))
    }

    fn face_normal(&self, tri: usize) -> V3 {
        let t = &self.tris[tri];
        let (a, b, c) = (arr(t.v0), arr(t.v1), arr(t.v2));
        normalize(cross(sub(b, a), sub(c, a)))
    }

    /// The shading normal of a triangle at a point on it.
    fn normal_at(&self, tri: usize, p: V3) -> V3 {
        let t = &self.tris[tri];
        let (a, b, c) = (arr(t.v0), arr(t.v1), arr(t.v2));
        let n = cross(sub(b, a), sub(c, a));
        let nn = dot(n, n).max(1e-30);
        let w0 = dot(cross(sub(c, b), sub(p, b)), n) / nn;
        let w1 = dot(cross(sub(a, c), sub(p, c)), n) / nn;
        let [x, y, z] = self.normals[tri];
        let s = normalize(lerp3(x, y, z, [w0, w1, 1.0 - w0 - w1]));
        if len(s) > 0.5 { s } else { normalize(n) }
    }
}

/// The `i`th of `count` well-spread points in the unit square, shifted.
fn spread(i: u32, count: u32, shift: [f32; 2]) -> [f32; 2] {
    let u = i as f32 / count as f32 + shift[0];
    let v = (i.reverse_bits() >> 8) as f32 / (1u32 << 24) as f32 + shift[1];
    [u.fract(), v.fract()]
}

/// `count` cosine-weighted directions round `n`, kept on the side of the
/// surface that `face` points to.
fn cosine_dirs(n: V3, face: V3, count: u32, rng: &mut Rng) -> impl Iterator<Item = V3> {
    let (t, b) = basis(n);
    let shift = [rng.next_f32(), rng.next_f32()];
    (0..count).map(move |i| {
        let [u, v] = spread(i, count, shift);
        let (r, phi) = (u.sqrt(), std::f32::consts::TAU * v);
        let flat = add(scale(t, r * phi.cos()), scale(b, r * phi.sin()));
        let d = normalize(add(flat, scale(n, (1.0 - u).max(0.0).sqrt())));
        // A smooth normal on a coarse facet can point rays into the facet.
        let below = dot(d, face);
        if below < 0.0 { sub(d, scale(face, 2.0 * below)) } else { d }
    })
}

/// Bakes every map of `low` (with its UVs) from `high` (or from `low`).
/// `high_ids` gives an id per high face slot for the ID map (default: shell).
pub fn bake(
    low: &Mesh,
    uv: &UvMap,
    high: Option<&Mesh>,
    high_ids: Option<&[u32]>,
    options: &BakeOptions,
) -> Result<BakeSet, BakeError> {
    let part = LowPart { name: "part", mesh: low, uv };
    let high: Vec<HighPart> =
        high.map(|mesh| HighPart { name: "part", mesh, ids: high_ids }).into_iter().collect();
    bake_parts(&[part], &high, options)
}

/// One point to bake: where on which low triangle, seen by which group.
struct Point {
    texel: u32,
    tri: u32,
    w: [f32; 3],
}

/// Bakes several low parts into one texture. A low part reads the high parts
/// whose name matches its own ([`match_name`]), or its own surface when none
/// does; AO sees every part.
pub fn bake_parts(
    low: &[LowPart],
    high: &[HighPart],
    options: &BakeOptions,
) -> Result<BakeSet, BakeError> {
    let o = options;
    if o.resolution == 0 || o.resolution > 8192 {
        return Err(BakeError::BadOption("resolution must be from 1 to 8192"));
    }
    if !matches!(o.antialias, 1 | 2 | 4) {
        return Err(BakeError::BadOption("antialias must be 1, 2 or 4"));
    }
    if o.resolution * o.antialias > 8192 {
        return Err(BakeError::BadOption("resolution times antialias must be at most 8192"));
    }
    if [o.ao_samples, o.thickness_samples, o.curvature_samples].iter().any(|&n| n > 4096) {
        return Err(BakeError::BadOption("samples must be at most 4096"));
    }
    if [o.max_distance, o.ao_distance, o.max_thickness].iter().any(|d| !d.is_finite() || *d <= 0.0)
        || o.curvature_radius.is_some_and(|r| !r.is_finite() || r <= 0.0)
    {
        return Err(BakeError::BadOption("distances must be greater than 0"));
    }
    let names: Vec<String> = low.iter().map(|l| match_name(l.name)).collect();
    if let Some(h) = high.iter().find(|h| !names.contains(&match_name(h.name))) {
        return Err(BakeError::NoLowPart(h.name.into()));
    }

    // One target per low part, and one of everything for AO.
    let mut shell = 0;
    let mut everything = Tagged::new();
    let mut lows = Vec::new();
    for (l, name) in low.iter().zip(&names) {
        let tris = surface(l.mesh, Some(l.uv), o.smooth_angle_low);
        let mut own = Tagged::new();
        for h in high.iter().filter(|h| match_name(h.name) == *name) {
            own.extend(tagged(h.mesh, h.ids, o.smooth_angle_high, &mut shell));
        }
        let from_self = own.is_empty();
        if from_self {
            // Built from the same triangles in the same order as `tris`.
            let shells = shells(l.mesh);
            let first = shell;
            shell += shells.iter().filter(|&&s| s != u32::MAX).max().map_or(0, |m| m + 1);
            own = tris.iter().map(|t| (*t, first + shells[t.face.index()])).collect();
        }
        if low.len() > 1 {
            everything.extend_from_slice(&own);
        }
        lows.push((tris, Target::new(&own), from_self));
    }
    let all = (low.len() > 1).then(|| Target::new(&everything));

    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in lows.iter().flat_map(|l| &l.1.tris).flat_map(|t| [t.v0, t.v1, t.v2]) {
        for (k, c) in arr(p).into_iter().enumerate() {
            lo[k] = lo[k].min(c);
            hi[k] = hi[k].max(c);
        }
    }
    let extent = sub(hi, lo).map(|e| e.max(1e-9));
    let radius = o.curvature_radius.unwrap_or(0.025 * len(extent));

    let (res, aa) = (o.resolution, o.antialias);
    if bhippi_governor::current().is_some() {
        // The sums, the maps and one point per sample.
        let texels = u64::from(res) * u64::from(res);
        let point = std::mem::size_of::<Point>() as u64;
        let need = texels * (64 + 80 + u64::from(aa * aa) * point) + (1 << 20) * 64;
        bhippi_governor::fits(need).map_err(BakeError::TooBig)?;
    }
    let mut points: Vec<(usize, Vec<Point>)> = Vec::new();
    for (g, (tris, ..)) in lows.iter().enumerate() {
        let mut list = Vec::new();
        for (i, t) in tris.iter().enumerate() {
            raster_triangle(t.uv, res * aa, res * aa, |x, y, w| {
                list.push(Point { texel: (y / aa) * res + x / aa, tri: i as u32, w });
            });
        }
        points.push((g, list));
    }

    let mut sums = vec![[0.0f32; 16]; (res * res) as usize];
    let all_points = points.iter().map(|p| p.1.len()).sum::<usize>();
    let done = std::sync::atomic::AtomicUsize::new(0);
    for (g, list) in &points {
        let (tris, target, from_self) = &lows[*g];
        let shade = |first: usize, part: &[Point]| -> Result<Vec<[f32; 16]>, BakeError> {
            part.iter()
                .enumerate()
                .map(|(i, p)| {
                    if i.is_multiple_of(BREATH) {
                        bhippi_governor::breathe().map_err(|_| BakeError::Stopped)?;
                        let n = done.fetch_add(BREATH, std::sync::atomic::Ordering::Relaxed);
                        bhippi_governor::progress(n, all_points);
                    }
                    let key = o.seed
                        ^ (((*g as u64) << 48) | (first + i) as u64)
                            .wrapping_mul(0xD6E8_FEB8_6659_FD93);
                    let mut rng = Rng::new(key);
                    let t = &tris[p.tri as usize];
                    let own = from_self.then_some(p.tri as usize);
                    let ao_from = all.as_ref().unwrap_or(target);
                    Ok(sample(target, ao_from, t, p.w, own, radius, (lo, extent), o, &mut rng))
                })
                .collect()
        };
        let threads = bhippi_governor::threads(o.threads.max(1) as usize);
        let work = bhippi_governor::current();
        // A million points at a time keeps large bakes small in memory.
        const PART: usize = 1 << 20;
        for (part, list) in list.chunks(PART).enumerate() {
            let first = part * PART;
            let size = list.len().div_ceil(threads).max(1);
            let values: Vec<[f32; 16]> = if threads == 1 || list.len() < 4096 {
                shade(first, list)?
            } else {
                std::thread::scope(|s| {
                    let (shade, work) = (&shade, &work);
                    let jobs: Vec<_> = list
                        .chunks(size)
                        .enumerate()
                        .map(|(i, c)| {
                            s.spawn(move || {
                                let _in = work.as_ref().map(|w| w.enter());
                                shade(first + i * size, c)
                            })
                        })
                        .collect();
                    let mut all = Vec::with_capacity(list.len());
                    for j in jobs {
                        match j.join() {
                            Ok(v) => all.extend(v?),
                            Err(e) => std::panic::resume_unwind(e),
                        }
                    }
                    Ok::<_, BakeError>(all)
                })?
            };
            for (p, v) in list.iter().zip(values) {
                let s = &mut sums[p.texel as usize];
                let id = if s[15] > 0.0 { s[12] } else { v[12] };
                for (a, b) in s.iter_mut().zip(v) {
                    *a += b;
                }
                s[12] = id;
            }
        }
    }

    let mut set = BakeSet {
        normal: Image::filled(res, res, &[0.5, 0.5, 1.0]),
        world_normal: Image::filled(res, res, &[0.5, 0.5, 1.0]),
        ao: Image::filled(res, res, &[1.0]),
        curvature: Image::filled(res, res, &[0.5]),
        position: Image::new(res, res, 3),
        thickness: Image::filled(res, res, &[1.0]),
        id: Image::new(res, res, 3),
        height: Image::filled(res, res, &[0.5]),
        coverage: vec![0.0; (res * res) as usize],
        size: extent,
        missed: 0,
    };
    for (i, s) in sums.iter().enumerate().filter(|(_, s)| s[15] > 0.0) {
        let (x, y) = (i as u32 % res, i as u32 / res);
        let mean = |k: usize| s[k] / s[15];
        let unit = |k: usize| {
            let n = normalize([s[k], s[k + 1], s[k + 2]]);
            if len(n) > 0.5 { n } else { [0.0, 0.0, 1.0] }.map(|c| (0.5 + 0.5 * c).clamp(0.0, 1.0))
        };
        set.normal.set(x, y, &unit(0));
        set.world_normal.set(x, y, &unit(3));
        set.position.set(x, y, &[mean(6), mean(7), mean(8)]);
        set.ao.set(x, y, &[mean(9)]);
        set.curvature.set(x, y, &[mean(10)]);
        set.thickness.set(x, y, &[mean(11)]);
        set.id.set(x, y, &id_colour(s[12] as u32));
        set.height.set(x, y, &[mean(13)]);
        set.missed += usize::from(s[14] > 0.0);
        set.coverage[i] = 1.0;
    }
    let cover = set.coverage.clone();
    for img in [
        &mut set.normal,
        &mut set.world_normal,
        &mut set.ao,
        &mut set.curvature,
        &mut set.position,
        &mut set.thickness,
        &mut set.id,
        &mut set.height,
    ] {
        img.dilate(&mut cover.clone(), o.padding);
    }
    Ok(set)
}

/// Every map's value at one point: tangent normal (0–2), world normal (3–5),
/// position (6–8), AO, curvature, thickness, id, height, missed, weight 1.
#[allow(clippy::too_many_arguments)]
fn sample(
    target: &Target,
    ao_from: &Target,
    t: &SurfaceTri,
    w: [f32; 3],
    own: Option<usize>,
    radius: f32,
    (lo, extent): (V3, V3),
    o: &BakeOptions,
    rng: &mut Rng,
) -> [f32; 16] {
    let mix = |v: [V3; 3]| lerp3(v[0], v[1], v[2], w);
    let pos = mix(t.pos);
    let n = normalize(mix(t.normal));
    let out = normalize(mix(t.cage));
    let d = o.max_distance;
    let hit = match own {
        Some(tri) => Some((tri, d)),
        None => {
            // A ray exactly along an edge can slip between its triangles:
            // try again a hair to the side before calling it a miss.
            let (a, b) = basis(out);
            let hair = 1e-4 * d;
            [[0.0, 0.0], [1.0, 0.6], [-0.7, 1.0], [-0.8, -0.9], [0.9, -1.0]].iter().find_map(|s| {
                let from = add(add(pos, scale(out, d)), scale(a, s[0] * hair));
                target.trace(add(from, scale(b, s[1] * hair)), scale(out, -1.0), 2.0 * d)
            })
        }
    };
    let (hp, hn, face, depth) = match hit {
        Some((tri, dist)) => {
            let hp = add(pos, scale(out, d - dist));
            (hp, target.normal_at(tri, hp), target.face_normal(tri), dist)
        }
        None => (pos, n, n, d),
    };

    // The low surface's frame, from the interpolated MikkTSpace tangent.
    let xyz = |k: usize| [t.tangent[k][0], t.tangent[k][1], t.tangent[k][2]];
    let tan = mix([xyz(0), xyz(1), xyz(2)]);
    let tan = normalize(sub(tan, scale(n, dot(n, tan))));
    let tan = if len(tan) > 0.5 { tan } else { basis(n).0 };
    let up = scale(cross(n, tan), t.tangent[0][3]);

    let eps = 1e-4 * (1.0 + len(hp));
    let (ao, curvature, thickness) = if hit.is_none() {
        (1.0, 0.5, 1.0)
    } else {
        let lift = add(hp, scale(face, eps));
        let open = cosine_dirs(hn, face, o.ao_samples, rng)
            .filter(|&dir| ao_from.trace(lift, dir, o.ao_distance).is_none())
            .count();
        let sink = sub(hp, scale(face, eps));
        let back = |v: V3| scale(v, -1.0);
        let through: f32 = cosine_dirs(back(hn), back(face), o.thickness_samples, rng)
            .map(|dir| target.trace(sink, dir, o.max_thickness).map_or(o.max_thickness, |h| h.1))
            .sum();
        let share = |v: f32, n: u32| if n == 0 { 1.0 } else { (v / n as f32).clamp(0.0, 1.0) };
        let k = curvature(target, hp, hn, face, radius, o.curvature_samples);
        (
            share(open as f32, o.ao_samples),
            0.5 + 0.5 * (o.curvature_scale * k).clamp(-1.0, 1.0),
            share(through / o.max_thickness, o.thickness_samples),
        )
    };
    let rel = |k: usize| ((hp[k] - lo[k]) / extent[k]).clamp(0.0, 1.0);
    let id = hit.map_or(0, |(tri, _)| target.ids[tri]);
    [
        dot(hn, tan),
        dot(hn, up),
        dot(hn, n),
        hn[0],
        hn[1],
        hn[2],
        rel(0),
        rel(1),
        rel(2),
        ao,
        curvature,
        thickness,
        id as f32,
        (0.5 + (d - depth) / (2.0 * d)).clamp(0.0, 1.0),
        f32::from(u8::from(hit.is_none())),
        1.0,
    ]
}

/// How much the surface bends round a point, times `r`: the mean over
/// directions of `(n_q − n_p)·(q − p) / |q − p|² · r`, with q the surface met
/// about `r` away. It finds a wall (a dent), the ground next to the point,
/// or the side past an edge (a bump), in that order.
fn curvature(target: &Target, p: V3, n: V3, face: V3, r: f32, samples: u32) -> f32 {
    let (t, b) = basis(face);
    let mut sum = 0.0;
    for i in 0..samples {
        let a = std::f32::consts::TAU * (i as f32 + 0.5) / samples as f32;
        let dir = add(scale(t, a.cos()), scale(b, a.sin()));
        let above = add(p, scale(face, r * 0.02));
        let beside = add(above, scale(dir, r));
        let below = sub(add(p, scale(dir, r)), scale(face, r * 0.5));
        let met = target
            .trace(above, dir, r)
            .map(|(tri, d)| (tri, add(above, scale(dir, d))))
            .or_else(|| {
                let down = scale(face, -1.0);
                target.trace(beside, down, r * 1.5).map(|(k, d)| (k, add(beside, scale(down, d))))
            })
            .or_else(|| {
                let back = scale(dir, -1.0);
                target.trace(below, back, r).map(|(tri, d)| (tri, add(below, scale(back, d))))
            });
        if let Some((tri, q)) = met {
            let e = sub(q, p);
            sum += dot(sub(target.normal_at(tri, q), n), e) / dot(e, e).max(0.25 * r * r);
        }
    }
    if samples == 0 { 0.0 } else { sum * r / samples as f32 }
}
