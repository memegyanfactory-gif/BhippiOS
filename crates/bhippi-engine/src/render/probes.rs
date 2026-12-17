//! Baked light (engine plan G3.27): a grid of probes that hold the soft light
//! of a scene, worked out once on the CPU and read by the game's shader.
//!
//! Each probe shoots rays in every direction and follows them over up to
//! [`BakeOptions::bounces`] bounces. What it keeps is the light arriving
//! there as first-order spherical harmonics: a mean colour and, per axis,
//! how much more comes from that side. At run time a surface reads the grid
//! at its place and its normal, so moving things are lit by it too.
//!
//! In the grid: the sky (shadowed by the scene), light bounced off surfaces,
//! glowing materials, and the point and spot lights that are not `live`
//! (the game skips those, see [`LightGrid::lights`]). Not in it: the sun's
//! direct light and shadow, which stay live.
//!
//! Only things that stay put are seen: see [`stays`]. The grid is coarse
//! (metres), so it gives soft light and no sharp shadows, and some light can
//! leak through walls thinner than a probe's distance.
//!
//! The result does not depend on the number of threads.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use glam::Vec3A;
use obvhs::BvhBuildParams;
use obvhs::bvh2::{Bvh2, builder::build_bvh2_from_tris};
use obvhs::ray::{Ray, RayHit};
use obvhs::triangle::Triangle;
use serde::{Deserialize, Serialize};

use super::components::{Light, LightKind, MeshRenderer, Sky};
use super::math::{self, V3, add, cross, dot, normalize, scale, sub};
use crate::physics::{BodyKind, Character, RigidBody};
use crate::world::{Entity, World};

/// Grids never have more probes than this; the spacing grows to fit.
pub const MAX_PROBES: usize = 24_576;
/// Nor more than this along one side.
pub const MAX_SIDE: u32 = 96;
/// The first bytes of a light file.
const MAGIC: &[u8] = b"BHIPPI-LIGHT 1\n";

#[derive(Clone, Debug, PartialEq)]
pub struct BakeOptions {
    /// Metres between probes.
    pub spacing: f32,
    /// Rays each probe shoots.
    pub rays: u32,
    /// How often light is followed from surface to surface.
    pub bounces: u32,
    /// Names of things a script moves: left out, like moving bodies are.
    pub moving: Vec<String>,
}

impl Default for BakeOptions {
    fn default() -> Self {
        Self { spacing: 1.5, rays: 256, bounces: 3, moving: Vec::new() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BakeError {
    /// Nothing in the scene stays put and can be seen.
    Empty,
    /// Not enough free memory, in words.
    TooBig(String),
    Stopped,
    Bad(String),
}

impl std::fmt::Display for BakeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => write!(f, "The scene has no still meshes to light."),
            Self::TooBig(why) | Self::Bad(why) => write!(f, "{why}"),
            Self::Stopped => write!(f, "The bake was stopped."),
        }
    }
}

/// What a light file says before its numbers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Header {
    /// The corner of the grid and its size, metres.
    pub origin: [f32; 3],
    pub size: [f32; 3],
    /// Probes along x, y and z.
    pub dims: [u32; 3],
    /// Stable ids of the lights in the grid: the game does not draw them again.
    pub lights: Vec<u64>,
    /// What the scene was when it was baked: see [`stamp`].
    pub stamp: String,
    /// The spacing asked for; a large scene gets a coarser grid.
    pub asked: f32,
    pub rays: u32,
    pub bounces: u32,
    #[serde(default)]
    pub moving: Vec<String>,
}

/// A baked grid. Each probe has 4 colours: the mean, then x, y and z.
#[derive(Clone, Debug, PartialEq)]
pub struct LightGrid {
    pub head: Header,
    pub probes: Vec<[[f32; 3]; 4]>,
}

impl LightGrid {
    pub fn lights(&self) -> &[u64] {
        &self.head.lights
    }

    /// The four volumes the shader reads, as half floats (RGBA), x fastest.
    pub fn volumes(&self) -> [Vec<[half::f16; 4]>; 4] {
        std::array::from_fn(|k| {
            self.probes
                .iter()
                .map(|p| {
                    let [r, g, b] = p[k].map(half::f16::from_f32);
                    [r, g, b, half::f16::ONE]
                })
                .collect()
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend(serde_json::to_vec(&self.head).expect("a plain header"));
        out.push(b'\n');
        for v in self.probes.iter().flatten().flatten() {
            out.extend(half::f16::from_f32(*v).to_le_bytes());
        }
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let head = read_header(bytes)?;
        let start = MAGIC.len()
            + bytes[MAGIC.len()..].iter().position(|b| *b == b'\n').ok_or("It is cut short.")?
            + 1;
        let [x, y, z] = head.dims;
        let sides = [x, y, z].iter().all(|n| (1..=MAX_SIDE).contains(n));
        let count = if sides { (x * y * z) as usize } else { usize::MAX };
        if count > MAX_PROBES {
            return Err("Its grid has a wrong size.".into());
        }
        let data = &bytes[start..];
        if data.len() != count * 24 {
            return Err("It is cut short or damaged.".into());
        }
        let value = |i: usize| half::f16::from_le_bytes([data[i * 2], data[i * 2 + 1]]).to_f32();
        let probes = (0..count)
            .map(|p| std::array::from_fn(|k| std::array::from_fn(|c| value(p * 12 + k * 3 + c))))
            .collect::<Vec<[[f32; 3]; 4]>>();
        if probes.iter().flatten().flatten().any(|v| !v.is_finite()) {
            return Err("It holds numbers that are not numbers.".into());
        }
        Ok(Self { head, probes })
    }

    pub fn read(path: &Path) -> Result<Self, String> {
        Self::from_bytes(&std::fs::read(path).map_err(|e| e.to_string())?)
    }

    /// How far off a surface its light is read, so a probe in the surface's
    /// own plane counts as in front of it.
    pub fn lift(&self) -> f32 {
        let step = [0, 1, 2].map(|a| self.head.size[a] / self.head.dims[a] as f32);
        step[0].min(step[1]).min(step[2]) * 0.2
    }

    /// The light falling on a surface at `p` facing `n` (what the shader
    /// works out): 1 under an even sky of brightness 1. Of the 8 probes
    /// round it, those behind the surface count for little: they see the
    /// other side of the wall.
    pub fn at(&self, p: V3, n: V3) -> [f32; 3] {
        let d = self.head.dims;
        let step = [0, 1, 2].map(|a| self.head.size[a] / d[a] as f32);
        let p = add(p, scale(n, self.lift()));
        let (mut lo, mut t) = ([0usize; 3], [0.0f32; 3]);
        for a in 0..3 {
            let f = (p[a] - self.head.origin[a]) / step[a] - 0.5;
            let f = f.clamp(0.0, (d[a] - 1) as f32);
            lo[a] = f.floor() as usize;
            t[a] = f - f.floor();
        }
        let (mut out, mut total) = ([0.0; 3], 0.0);
        for corner in 0..8usize {
            let (mut i, mut w) = ([0usize; 3], 1.0);
            for a in 0..3 {
                let up = corner >> a & 1;
                i[a] = (lo[a] + up).min(d[a] as usize - 1);
                w *= if up == 1 { t[a] } else { 1.0 - t[a] };
            }
            let at: V3 =
                std::array::from_fn(|a| self.head.origin[a] + (i[a] as f32 + 0.5) * step[a]);
            let facing = dot(normalize(sub(at, p)), n) * 0.5 + 0.5;
            let w = w * (facing * facing + 0.15);
            let q = &self.probes[i[0] + d[0] as usize * (i[1] + d[1] as usize * i[2])];
            total += w;
            for c in 0..3 {
                out[c] += w * falling(q[0][c], [q[1][c], q[2][c], q[3][c]], n);
            }
        }
        out.map(|v| v / total.max(1e-6))
    }
}

/// The light on a surface facing `n`, from its mean and sides. Not the plain
/// sum of the two: that turns negative when all light comes from one side
/// (Geomerics' non-linear reconstruction, exact for even light and for one
/// beam).
fn falling(mean: f32, side: V3, n: V3) -> f32 {
    if mean <= 0.0 {
        return 0.0;
    }
    let long = dot(side, side).sqrt();
    let r = (long / (3.0 * mean)).min(1.0);
    let q = 0.5 + 0.5 * dot(side, n) / long.max(1e-9);
    let (a, p) = ((1.0 - r) / (1.0 + r), 1.0 + 2.0 * r);
    mean * (a + (1.0 - a) * (p + 1.0) * q.max(0.0).powf(p))
}

/// Only the part before the numbers.
pub fn read_header(bytes: &[u8]) -> Result<Header, String> {
    let rest = bytes.strip_prefix(MAGIC).ok_or("It is not a Bhippi light file.")?;
    let end = rest.iter().position(|b| *b == b'\n').ok_or("It is cut short.")?;
    let head: Header = serde_json::from_slice(&rest[..end]).map_err(|e| e.to_string())?;
    if head.size.iter().any(|s| !(s.is_finite() && *s > 0.0))
        || head.origin.iter().any(|s| !s.is_finite())
    {
        return Err("Its grid has a wrong size.".into());
    }
    Ok(head)
}

/// Whether an entity is part of the still scene: it and nothing above it has
/// a moving body or a character, or is named in `moving`.
pub fn stays(world: &World, e: Entity, moving: &[String]) -> bool {
    let mut at = Some(e);
    while let Some(e) = at {
        let moves = world.get::<RigidBody>(e).is_some_and(|b| b.kind != BodyKind::Fixed)
            || world.has::<Character>(e)
            || moving.contains(&world.name_of(e));
        if moves {
            return false;
        }
        at = world.parent(e);
    }
    true
}

/// The sky's light from one direction: the live look's ambient, so an open
/// place looks the same baked.
fn sky_light(sky: &Sky) -> impl Fn(V3) -> V3 + Sync + use<> {
    let lin = |c: [f32; 3]| c.map(math::linear);
    let (top, horizon, ground) = (lin(sky.top), lin(sky.horizon), lin(sky.ground));
    let strength = sky.ambient;
    move |d: V3| {
        let up = d[1] * 0.5 + 0.5;
        std::array::from_fn(|c| {
            let overhead = (horizon[c] + top[c]) * 0.5;
            (ground[c] + (overhead - ground[c]) * up) * strength
        })
    }
}

#[derive(Clone)]
struct Picture {
    size: [u32; 2],
    rgba: std::sync::Arc<Vec<u8>>,
}

impl Picture {
    fn at(&self, uv: [f32; 2]) -> [f32; 3] {
        self.raw(uv).map(math::linear)
    }
    fn raw(&self, uv: [f32; 2]) -> V3 {
        let [w, h] = self.size;
        let x = ((uv[0].rem_euclid(1.0) * w as f32) as u32).min(w - 1);
        let y = ((uv[1].rem_euclid(1.0) * h as f32) as u32).min(h - 1);
        let i = (y as usize * w as usize + x as usize) * 4;
        match self.rgba.get(i..i + 3) {
            Some(p) => [p[0], p[1], p[2]].map(|v| f32::from(v) / 255.0),
            None => [1.0; 3],
        }
    }
}

/// Optional ideal specular interface for CPU transport, attached to an entity.
/// Dielectric surfaces must have outward winding and border air.
#[derive(Clone, Copy, Serialize)]
pub enum Interface {
    Mirror,
    Dielectric(f32),
}

impl Interface {
    // Radiance paths include the solid-angle Jacobian. Flux paths do not.
    fn scatter(self, dir: V3, n: V3, exiting: bool, rng: &mut Rng) -> (V3, f32, f32) {
        let cos = (-dot(n, dir)).clamp(0., 1.);
        let reflect = add(dir, scale(n, 2. * cos));
        let mut side = 1.;
        let mut jacobian = 1.;
        let dir = match self {
            Interface::Mirror => reflect,
            Interface::Dielectric(ior) => {
                let eta = if exiting { ior } else { ior.recip() };
                let k = 1. - eta * eta * (1. - cos * cos);
                let ct = k.max(0.).sqrt();
                // Fresnel for unpolarised light, including total internal reflection.
                let rs = (eta * cos - ct) / (eta * cos + ct);
                let rp = (cos - eta * ct) / (cos + eta * ct);
                if k <= 0. || rng.next() < 0.5 * (rs * rs + rp * rp) {
                    reflect
                } else {
                    side = -1.;
                    jacobian = eta * eta;
                    add(scale(dir, eta), scale(n, eta * cos - ct))
                }
            }
        };
        (normalize(dir), side, jacobian)
    }
}

struct Look {
    roughness: f32,
    rough_map: Option<Picture>,
    interface: Option<Interface>,
    color: [f32; 3],
    glow: [f32; 3],
    color_map: Option<Picture>,
    glow_map: Option<Picture>,
    /// A closed shape: its back is only seen from inside it.
    closed: bool,
}

impl Look {
    fn sample_light(&self) -> bool {
        self.glow_map.is_none() && self.glow.iter().any(|&v| v > 0.)
    }
}

struct Lamp {
    pos: V3,
    dir: V3,
    rgb: V3,
    range: f32,
    /// Cosines of the outer and inner angle of a spot.
    cone: Option<[f32; 2]>,
}

impl Lamp {
    // Approximate the integral across a soft cone by its local chord.
    fn shaft(&self, eye: V3, ray: V3, far: f32) -> V3 {
        let Some([outer, _]) = self.cone else { return [0.; 3] };
        let d = sub(self.pos, eye);
        let k = dot(ray, self.dir);
        let sin2 = (1. - k * k).max(0.0001);
        let t = (dot(d, ray) - k * dot(d, self.dir)) / sin2;
        let offset = sub(scale(ray, t), d);
        let axial = dot(offset, self.dir);
        if axial <= 0. || axial >= self.range || t <= 0. {
            return [0.; 3];
        }
        let width = 0.14 + axial * (1. - outer * outer).sqrt() / outer.max(0.01);
        let r = sub(offset, scale(self.dir, axial));
        let r2 = dot(r, r) / (width * width);
        if r2 >= 1. {
            return [0.; 3];
        }
        let half = width * ((1. - r2) / sin2).sqrt();
        let chord = (far.min(t + half) - (t - half).max(0.)).max(0.);
        scale(
            self.rgb,
            0.055 * chord * (1. - r2).powi(2) * (1. - axial / self.range).powi(2)
                / (1. + axial * axial * 0.35),
        )
    }

    /// (direction to the lamp, distance, light arriving at a face turned to it).
    fn reach(&self, p: V3) -> Option<(V3, f32, V3)> {
        let to = sub(self.pos, p);
        let dist = dot(to, to).sqrt();
        if dist >= self.range {
            return None;
        }
        let l = scale(to, 1.0 / dist.max(1e-4));
        let w = (1.0 - (dist / self.range).powi(4)).clamp(0.0, 1.0);
        // Near the lamp one probe must not take it all: 0.5 m at least.
        let mut att = w * w / (dist * dist).max(0.25);
        if let Some([outer, inner]) = self.cone {
            let cd = -dot(l, self.dir);
            let t = ((cd - outer) / (inner - outer).max(1e-4)).clamp(0.0, 1.0);
            att *= t * t * (3.0 - 2.0 * t);
        }
        (att > 0.0).then(|| (l, dist, scale(self.rgb, att)))
    }
}

/// Experimental horizontal caustic receiver for a continuous diffuse floor.
/// Uses closed untextured emitters and ideal, uniformly tinted interfaces.
#[derive(Clone, Copy)]
pub struct FloorReceiver {
    pub center: V3,
    pub half_width: f32,
    pub size: usize,
    pub photons: usize,
}

struct PhotonMap {
    config: FloorReceiver,
    pixels: Vec<V3>,
}

impl PhotonMap {
    fn at(&self, p: V3, n: V3) -> Option<V3> {
        let FloorReceiver { center, half_width, size, .. } = self.config;
        let d = sub(p, center);
        if d[1].abs() >= 0.0001 || n[1] <= 0.999 {
            return None;
        }
        let cell = |x: f32| (x / half_width + 1.) * 0.5 * size as f32 - 0.5;
        let (x, y) = (cell(d[0]), cell(d[2]));
        if x < 0. || y < 0. || x >= (size - 1) as f32 || y >= (size - 1) as f32 {
            return None;
        }
        let i = y as usize * size + x as usize;
        let row = |j: usize| {
            add(scale(self.pixels[j], 1. - x.fract()), scale(self.pixels[j + 1], x.fract()))
        };
        Some(add(scale(row(i), 1. - y.fract()), scale(row(i + size), y.fract())))
    }
}

// RT5 experiment: independent irradiance measurement on a horizontal
// receiver. Count only light paths crossing a specular interface first.
fn floor_flux(scene: &Scene, config: FloorReceiver) -> Result<PhotonMap, BakeError> {
    let FloorReceiver { photons, half_width, size, center } = config;
    if photons == 0
        || !(2..=2048).contains(&size)
        || !half_width.is_finite()
        || half_width <= 0.
        || !center.iter().all(|v| v.is_finite())
        || scene.emitters.is_empty()
    {
        return Err(BakeError::Bad("A floor receiver needs a finite extent, 2-2048 cells per side, photons and an emitter.".into()));
    }
    let mut pixels = vec![[0.; 3]; size * size];
    let mut rng = Rng(92473);
    let pitch = 2. * half_width / size as f32;
    let norm = scene.area() * std::f32::consts::PI / (photons as f32 * pitch * pitch);
    for id in 0..photons {
        if id.is_multiple_of(4096) {
            bhippi_governor::breathe().map_err(|_| BakeError::Stopped)?;
        }
        let (light, origin, normal) = scene.emitter_point(&mut rng);
        let mut power = scale(scene.looks[scene.look_of[light] as usize].glow, norm);
        let mut from = add(origin, scale(normal, 0.0001));
        let mut dir = cosine(normal, &mut rng);
        for bounce in 0..8 {
            let Some((idx, t)) = scene.trace(from, dir, f32::MAX) else { break };
            let hit = add(from, scale(dir, t));
            let tri = &scene.tris[idx];
            let n = normalize((tri.v1 - tri.v0).cross(tri.v2 - tri.v0).to_array());
            let material = &scene.looks[scene.look_of[idx] as usize];
            if let Some(interface) = material.interface {
                let exiting = dot(n, dir) > 0.;
                let facing = if exiting { scale(n, -1.) } else { n };
                let (next, side, _) = interface.scatter(dir, facing, exiting, &mut rng);
                power = [0, 1, 2].map(|c| power[c] * material.color[c]);
                dir = next;
                from = add(hit, scale(facing, side * 0.0001));
                continue;
            }
            if bounce > 0 && (hit[1] - center[1]).abs() < 0.0001 && n[1] > 0.999 {
                let cell = |x: f32| ((x + half_width) / pitch).floor() as i32;
                let (x, y) = (cell(hit[0] - center[0]), cell(hit[2] - center[2]));
                if (0..size as i32).contains(&x) && (0..size as i32).contains(&y) {
                    let i = y as usize * size + x as usize;
                    pixels[i] = add(pixels[i], power);
                }
            }
            break;
        }
    }
    Ok(PhotonMap { config, pixels })
}

/// The scene as the rays see it.
/// Only used for camera paths. Probe bakes must never accumulate camera haze.
struct FilmSky {
    horizon: V3,
    distance: f32,
    background: Option<V3>,
    disc: bool,
}

struct Scene {
    film_sky: Option<FilmSky>,
    floor: Option<PhotonMap>,
    // Cumulative surface area, triangle index. Textured lights still use path hits.
    emitters: Vec<(f32, usize)>,
    tris: Vec<Triangle>,
    normals: Vec<[V3; 3]>,
    uvs: Vec<[[f32; 2]; 3]>,
    look_of: Vec<u32>,
    looks: Vec<Look>,
    bvh: Bvh2,
    sun: Option<(V3, V3)>,
    lamps: Vec<Lamp>,
    lights: Vec<u64>,
    lo: V3,
    hi: V3,
}

fn v3a(v: V3) -> Vec3A {
    Vec3A::new(v[0], v[1], v[2])
}

/// Whether every edge is shared by two triangles (corners compared by place).
fn closed(positions: &[[f32; 3]], indices: &[u32]) -> bool {
    let key = |i: u32| positions.get(i as usize).map(|p| p.map(|v| (v * 1e4).round() as i64));
    let mut edges: std::collections::HashMap<_, i32> = std::collections::HashMap::new();
    for t in indices.as_chunks::<3>().0 {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (a, b) = (key(a), key(b));
            if a != b {
                *edges.entry(if a < b { (a, b) } else { (b, a) }).or_default() += 1;
            }
        }
    }
    !edges.is_empty() && edges.values().all(|n| *n == 2)
}

/// The scene's still entities that are drawn, in a fixed order.
fn still_meshes<'w>(world: &'w World, moving: &[String]) -> Vec<(Entity, &'w MeshRenderer)> {
    let mut list: Vec<_> = world
        .query::<MeshRenderer>()
        .filter(|(e, m)| m.visible && stays(world, *e, moving))
        .collect();
    list.sort_by_key(|(e, _)| world.stable_id(*e));
    list
}

fn scene_lights(world: &World) -> Vec<(Entity, &Light)> {
    let mut list: Vec<_> = world.query::<Light>().collect();
    list.sort_by_key(|(e, _)| world.stable_id(*e));
    list
}

fn baked_light(world: &World, e: Entity, l: &Light, moving: &[String]) -> bool {
    l.kind != LightKind::Directional && !l.live && stays(world, e, moving)
}

impl Scene {
    fn new(world: &World, project: &Path, moving: &[String]) -> Result<Self, BakeError> {
        let mut s = Self {
            film_sky: None,
            floor: None,
            emitters: Vec::new(),
            tris: Vec::new(),
            normals: Vec::new(),
            uvs: Vec::new(),
            look_of: Vec::new(),
            looks: Vec::new(),
            bvh: Bvh2::default(),
            sun: None,
            lamps: Vec::new(),
            lights: Vec::new(),
            lo: [f32::MAX; 3],
            hi: [f32::MIN; 3],
        };
        let mut models = std::collections::HashMap::new();
        for (e, mr) in still_meshes(world, moving) {
            let interface = world.get::<Interface>(e).copied();
            if matches!(interface,Some(Interface::Dielectric(i)) if !i.is_finite() || i<=1.) {
                return Err(BakeError::Bad(
                    "The refractive index must be finite and above one.".into(),
                ));
            }
            let m = world.world_matrix(e);
            if let Some(file) = &mr.model {
                if !models.contains_key(file) {
                    let mut model = bhippi_formats::read(&project.join(file))
                        .map_err(|e| BakeError::Bad(format!("{file}: {e}")))?;
                    model.decode_textures();
                    models.insert(file.clone(), model);
                }
                let model = &models[file];
                let tint = mr.tint.map_or([1.0; 4], math::linear4);
                let picture = |slot: Option<usize>| {
                    let t = model.textures.get(slot?)?;
                    (t.width > 0 && t.height > 0).then(|| Picture {
                        size: [t.width, t.height],
                        rgba: std::sync::Arc::new(t.rgba.to_vec()),
                    })
                };
                let first = s.looks.len();
                for mat in &model.materials {
                    s.looks.push(Look {
                        interface,
                        color: [0, 1, 2].map(|c| mat.base_color[c] * tint[c]),
                        glow: mat.emissive,
                        roughness: mat.roughness,
                        rough_map: picture(mat.metal_rough_texture),
                        color_map: picture(mat.base_color_texture),
                        glow_map: picture(mat.emissive_texture),
                        closed: false,
                    });
                }
                for mesh in &model.meshes {
                    let mat = mesh.material.and_then(|i| model.materials.get(i));
                    if mat.map_or(1.0, |m| m.base_color[3]) * tint[3] < 0.999 {
                        continue;
                    }
                    let shut = closed(&mesh.positions, &mesh.indices);
                    let look = match mesh.material.filter(|i| *i < model.materials.len()) {
                        Some(i) => {
                            let l = &s.looks[first + i];
                            Look {
                                interface,
                                color: l.color,
                                glow: l.glow,
                                roughness: l.roughness,
                                rough_map: l.rough_map.clone(),
                                color_map: l.color_map.clone(),
                                glow_map: l.glow_map.clone(),
                                closed: shut,
                            }
                        }
                        None => Look {
                            interface,
                            color: [0, 1, 2].map(|c| 0.8 * tint[c]),
                            roughness: 1.,
                            rough_map: None,
                            glow: [0.0; 3],
                            color_map: None,
                            glow_map: None,
                            closed: shut,
                        },
                    };
                    s.push(&m, &mesh.positions, &mesh.normals, &mesh.uvs, &mesh.indices, look);
                }
            } else if let Some(p) = mr.primitive {
                let color = math::linear4(mr.surface.color);
                if color[3] < 0.999 {
                    continue;
                }
                let shape = super::shapes::build(p);
                let look = Look {
                    interface,
                    color: [color[0], color[1], color[2]],
                    glow: mr.surface.emissive,
                    roughness: mr.surface.roughness,
                    rough_map: None,
                    color_map: None,
                    glow_map: None,
                    closed: !p.is_flat(),
                };
                s.push(&m, &shape.positions, &shape.normals, &shape.uvs, &shape.indices, look);
            }
        }
        if s.tris.is_empty() {
            return Err(BakeError::Empty);
        }
        for (e, l) in scene_lights(world) {
            let m = world.world_matrix(e);
            let dir = normalize([-m[2][0], -m[2][1], -m[2][2]]);
            let rgb = scale(l.color, l.intensity);
            if l.kind == LightKind::Directional {
                s.sun = s.sun.or(Some((scale(dir, -1.0), rgb)));
            } else if baked_light(world, e, l, moving) {
                let cos = |deg: f32| deg.to_radians().cos();
                s.lamps.push(Lamp {
                    pos: [m[3][0], m[3][1], m[3][2]],
                    dir,
                    rgb,
                    range: l.range,
                    cone: (l.kind == LightKind::Spot)
                        .then(|| [cos(l.outer_angle), cos(l.inner_angle)]),
                });
                s.lights.extend(world.stable_id(e).map(|i| i.0));
            }
        }
        s.bvh =
            build_bvh2_from_tris(&s.tris, BvhBuildParams::medium_build(), &mut Duration::default());
        Ok(s)
    }

    fn push(
        &mut self,
        m: &math::M4,
        positions: &[[f32; 3]],
        normals: &[V3],
        uvs: &[[f32; 2]],
        indices: &[u32],
        look: Look,
    ) {
        let id = self.looks.len() as u32;
        self.looks.push(look);
        let inv = math::invert(m);
        for t in indices.as_chunks::<3>().0 {
            let at = |i: u32| positions.get(i as usize).map(|p| math::point(m, *p));
            let (Some(a), Some(b), Some(c)) = (at(t[0]), at(t[1]), at(t[2])) else { continue };
            let n = cross(sub(b, a), sub(c, a));
            if dot(n, n).is_nan() || dot(n, n) <= 1e-18 {
                continue;
            }
            for p in [a, b, c] {
                for k in 0..3 {
                    self.lo[k] = self.lo[k].min(p[k]);
                    self.hi[k] = self.hi[k].max(p[k]);
                }
            }
            let material = &self.looks[id as usize];
            if material.sample_light() {
                self.emitters.push((self.area() + 0.5 * dot(n, n).sqrt(), self.tris.len()));
            }
            self.tris.push(Triangle { v0: v3a(a), v1: v3a(b), v2: v3a(c) });
            self.uvs.push([0, 1, 2].map(|k| uvs.get(t[k] as usize).copied().unwrap_or([0.0; 2])));
            self.normals.push(t.map(|i| {
                let Some(v) = normals.get(i as usize) else { return normalize(n) };
                let q = [0, 1, 2].map(|j| inv[j][0] * v[0] + inv[j][1] * v[1] + inv[j][2] * v[2]);
                if dot(q, q) > 1e-16 { normalize(q) } else { normalize(n) }
            }));
            self.look_of.push(id);
        }
    }

    fn area(&self) -> f32 {
        self.emitters.last().map_or(0., |x| x.0)
    }

    fn emitter_point(&self, rng: &mut Rng) -> (usize, V3, V3) {
        let area = self.area();
        let pick = area * rng.next();
        let i = self.emitters.partition_point(|x| x.0 < pick);
        let idx = self.emitters[i].1;
        let tri = &self.tris[idx];
        let a = tri.v0.to_array();
        let u = sub(tri.v1.to_array(), a);
        let v = sub(tri.v2.to_array(), a);
        let r = rng.next().sqrt();
        let t = rng.next();

        (idx, add(a, add(scale(u, r * (1. - t)), scale(v, r * t))), normalize(cross(u, v)))
    }

    // Balance heuristic in solid angle. The competing cosine path has
    // density cos(receiver)/pi. Use the complementary weight on a hit.
    fn area_light(&self, p: V3, n: Option<V3>, rng: &mut Rng) -> Option<(V3, V3)> {
        let area = self.area();
        if area <= 0. {
            return None;
        }
        let (idx, point, normal) = self.emitter_point(rng);
        let delta = sub(point, p);
        let d2 = dot(delta, delta);
        if d2 < 1e-10 {
            return None;
        }
        let l = scale(delta, d2.sqrt().recip());
        let light = &self.looks[self.look_of[idx] as usize];
        let cos = -dot(normal, l);
        if light.closed && cos <= 0. {
            return None;
        }
        let factor = n.map_or(0.25, |n| dot(n, l)) * cos.abs() * area / std::f32::consts::PI;
        if factor <= 0. || self.trace(p, l, d2.sqrt() * 0.99999).is_some() {
            return None;
        }
        Some((l, scale(light.glow, factor / (d2 + factor))))
    }

    fn trace(&self, from: V3, dir: V3, far: f32) -> Option<(usize, f32)> {
        let mut hit = RayHit::none();
        let idx = &self.bvh.primitive_indices;
        let test = |r: &Ray, id: usize| self.tris[idx[id] as usize].intersect(r);
        self.bvh
            .ray_traverse(Ray::new(v3a(from), v3a(dir), 0.0, far), &mut hit, test)
            .then(|| (idx[hit.primitive_id as usize] as usize, hit.t))
    }

    /// Light coming from `dir` at `from`, and whether the ray met the inside
    /// of a closed shape first.
    fn look(
        &self,
        mut from: V3,
        mut dir: V3,
        bounces: u32,
        sky: &(impl Fn(V3) -> V3 + Sync),
        rng: &mut Rng,
        mut prev_pdf: f32,
    ) -> (V3, bool) {
        let (mut sum, mut through) = ([0.0f32; 3], [1.0f32; 3]);

        let mut mapped = false;
        let mut specular_chain = false;
        for bounce in 0..=bounces {
            let surface = self.trace(from, dir, f32::MAX);
            if bounce == 0 && self.film_sky.as_ref().is_some_and(|s| s.distance > 0.) {
                for lamp in &self.lamps {
                    sum = add(sum, lamp.shaft(from, dir, surface.map_or(f32::MAX, |s| s.1)));
                }
            }
            let Some((tri, t)) = surface else {
                let mut s = sky(dir);
                if bounce == 0
                    && let Some(air) = &self.film_sky
                {
                    if let Some(bg) = air.background {
                        s = bg;
                    } else if air.disc
                        && let Some((sun, light)) = self.sun
                    {
                        let d = dot(dir, sun).clamp(0., 1.);
                        let disc = ((d - 0.99974) / 0.0001).clamp(0., 1.);
                        s = add(
                            s,
                            scale(light, 0.045 * d.powi(28) + 0.14 * d.powi(380) + disc * 2.),
                        );
                    }
                }
                sum = [0, 1, 2].map(|c| sum[c] + through[c] * s[c]);
                break;
            };
            if bounce == 0
                && let Some(air) = &self.film_sky
                && air.distance > 0.
            {
                let t0 = (t - 6.).max(0.) / air.distance;
                let trans = (-4.60517 * t0 * t0).exp();
                sum = add(sum, scale(air.horizon, 1. - trans));
                through = scale(through, trans);
            }
            let look = &self.looks[self.look_of[tri] as usize];
            let (a, b, c) = {
                let t = &self.tris[tri];
                (t.v0.to_array(), t.v1.to_array(), t.v2.to_array())
            };
            let wide = cross(sub(b, a), sub(c, a));
            let mut n = normalize(wide);
            let exiting = dot(n, dir) > 0.;
            if exiting {
                if look.closed && !matches!(look.interface, Some(Interface::Dielectric(_))) {
                    return (sum, bounce == 0);
                }
                n = scale(n, -1.0);
            }
            let hit = add(from, scale(dir, t));
            let geometric = n;
            let uv = {
                let nn = dot(wide, wide).max(1e-30);
                let w0 = dot(cross(sub(c, b), sub(hit, b)), wide) / nn;
                let w1 = dot(cross(sub(a, c), sub(hit, c)), wide) / nn;
                if self.film_sky.is_some() && look.interface.is_none() {
                    let [na, nb, nc] = self.normals[tri];
                    let mut smooth =
                        normalize(add(add(scale(na, w0), scale(nb, w1)), scale(nc, 1. - w0 - w1)));
                    if dot(smooth, n) < 0. {
                        smooth = scale(smooth, -1.);
                    }
                    if dot(smooth, dir) < 0. && dot(smooth, n) > 0.1 {
                        n = smooth;
                    }
                }
                let u = &self.uvs[tri];
                [0, 1].map(|k| u[0][k] * w0 + u[1][k] * w1 + u[2][k] * (1.0 - w0 - w1))
            };
            let map = |m: &Option<Picture>| m.as_ref().map_or([1.0; 3], |m| m.at(uv));
            let (tex, glow) = (map(&look.color_map), map(&look.glow_map));
            // Paths from a mapped receiver through a specular chain to an
            // emitter are already counted by the flux pass.
            let weight = if mapped && specular_chain && look.sample_light() {
                0.
            } else if prev_pdf > 0. && look.sample_light() {
                let f = prev_pdf * dot(n, dir).abs() * self.area();
                f / (t * t + f)
            } else {
                1.
            };
            sum = [0, 1, 2].map(|c| sum[c] + through[c] * look.glow[c] * glow[c] * weight);
            if let Some(interface) = look.interface {
                specular_chain = true;
                let (next, side, jacobian) = interface.scatter(dir, n, exiting, rng);
                dir = next;
                through = scale(through, jacobian);
                through = [0, 1, 2].map(|c| through[c] * look.color[c] * tex[c]);
                from = add(hit, scale(n, side * 0.0001));
                prev_pdf = 0.;
                continue;
            }
            if self.film_sky.is_some()
                && look.roughness * look.rough_map.as_ref().map_or(1., |p| p.raw(uv)[1]) < 0.18
                && bounce < bounces
            {
                let reflect = sub(dir, scale(n, 2. * dot(n, dir)));
                let fresnel = 0.025 + 0.975 * (1. + dot(n, dir)).clamp(0., 1.).powi(5);
                if dot(reflect, geometric) > 0. && rng.next() < fresnel {
                    dir = reflect;
                    from = add(hit, scale(geometric, 0.001));
                    prev_pdf = 0.;
                    continue;
                }
            }
            through = [0, 1, 2].map(|c| through[c] * (look.color[c] * tex[c]).clamp(0.0, 0.95));
            from = add(hit, scale(geometric, 1e-3 * (1.0 + t * 1e-2)));
            let mut direct = self.direct(from, n);
            let flux = self.floor.as_ref().and_then(|map| map.at(hit, n));
            mapped = flux.is_some();
            specular_chain = false;
            if let Some(e) = flux {
                direct = add(direct, scale(e, 1. / std::f32::consts::PI));
            }
            sum = [0, 1, 2].map(|c| sum[c] + through[c] * direct[c]);
            // On in one direction, more often straight up from the surface.
            if bounce < bounces {
                let area = self.area_light(from, Some(n), rng).map_or([0.; 3], |(_, rgb)| rgb);
                sum = [0, 1, 2].map(|c| sum[c] + through[c] * area[c]);
                dir = cosine(n, rng);
                prev_pdf = dot(n, dir).max(0.) / std::f32::consts::PI;
            } else if self.emitters.is_empty() {
                // Keep the original two cosine draws per diffuse hit for
                // reproducible probe bakes when only analytic lights are used.
                rng.next();
                rng.next();
            }
        }
        (sum, false)
    }

    /// Sun and lamps on a surface, divided by π (what a white one sends on).
    fn direct(&self, p: V3, n: V3) -> V3 {
        let mut e = [0.0f32; 3];
        if let Some((l, rgb)) = self.sun {
            let nl = dot(n, l);
            if nl > 0.0 && self.trace(p, l, f32::MAX).is_none() {
                e = add(e, scale(rgb, nl));
            }
        }
        for lamp in &self.lamps {
            let Some((l, dist, rgb)) = lamp.reach(p) else { continue };
            let nl = dot(n, l);
            if nl > 0.0 && self.trace(p, l, dist).is_none() {
                e = add(e, scale(rgb, nl));
            }
        }
        scale(e, 1.0 / std::f32::consts::PI)
    }

    /// One probe: its light, and whether it stands in the open (not inside
    /// something).
    fn probe(
        &self,
        p: V3,
        o: &BakeOptions,
        sky: &(impl Fn(V3) -> V3 + Sync),
        rng: &mut Rng,
    ) -> ([[f32; 3]; 4], bool) {
        let mut sh = [[0.0f32; 3]; 4];
        let mut inside = 0;
        let shift = [rng.next(), rng.next()];
        for i in 0..o.rays {
            // Evenly over the sphere.
            let u = (i as f32 / o.rays as f32 + shift[0]).fract();
            let v = ((i.reverse_bits() >> 8) as f32 / (1u32 << 24) as f32 + shift[1]).fract();
            let (y, phi) = (1.0 - 2.0 * u, std::f32::consts::TAU * v);
            let r = (1.0 - y * y).max(0.0).sqrt();
            let d = [r * phi.cos(), y, r * phi.sin()];
            let (light, shut) = self.look(p, d, o.bounces, sky, rng, 0.25 / std::f32::consts::PI);
            inside += u32::from(shut);
            // The primary probe samples the full sphere, with density 1/(4 pi).
            if let Some((l, rgb)) = self.area_light(p, None, rng) {
                for c in 0..3 {
                    let e = rgb[c] / o.rays as f32;
                    sh[0][c] += e;
                    for k in 0..3 {
                        sh[k + 1][c] += 3. * e * l[k];
                    }
                }
            }
            for c in 0..3 {
                let l = light[c] / o.rays as f32;
                sh[0][c] += l;
                for k in 0..3 {
                    sh[k + 1][c] += 3.0 * l * d[k];
                }
            }
        }
        // The lamps themselves, seen straight from here.
        for lamp in &self.lamps {
            let Some((l, dist, rgb)) = lamp.reach(p) else { continue };
            if self.trace(p, l, dist).is_none() {
                for c in 0..3 {
                    let e = rgb[c] / (4.0 * std::f32::consts::PI);
                    sh[0][c] += e;
                    for k in 0..3 {
                        sh[k + 1][c] += 3.0 * e * l[k];
                    }
                }
            }
        }
        (sh, inside * 4 < o.rays)
    }
}

/// Square pinhole camera for linear HDR comparisons of static baked geometry.
pub struct ReferenceCamera {
    pub eye: V3,
    pub target: V3,
    pub up: V3,
    pub vertical_fov: f32,
    pub resolution: u32,
    pub samples: u32,
    pub bounces: u32,
}

impl ReferenceCamera {
    pub fn render(&self, world: &World, project: &Path) -> Result<Vec<V3>, BakeError> {
        self.render_with_receiver(world, project, None)
    }

    pub fn render_with_receiver(
        &self,
        world: &World,
        project: &Path,
        receiver: Option<FloorReceiver>,
    ) -> Result<Vec<V3>, BakeError> {
        let mut scene = Scene::new(world, project, &[])?;
        if let Some(config) = receiver {
            scene.floor = Some(floor_flux(&scene, config)?);
        }
        let sky = world.query::<Sky>().next().map(|(_, s)| s.clone()).unwrap_or_default();
        self.frame(&scene, sky_light(&sky))
    }

    /// Render static geometry to a rectangular linear HDR film. The existing
    /// resolution is the film height, so the vertical field of view stays fixed.
    pub fn render_film(
        &self,
        world: &World,
        project: &Path,
        width: u32,
    ) -> Result<Vec<V3>, BakeError> {
        let mut scene = Scene::new(world, project, &[])?;
        let sky = world.query::<Sky>().next().map(|(_, s)| s.clone()).unwrap_or_default();
        let [top, horizon, ground] =
            [sky.top, sky.horizon, sky.ground].map(|c| c.map(math::linear));
        let env =
            world.query::<super::Environment>().next().map(|(_, e)| e.clone()).unwrap_or_default();
        let atmosphere = env.atmosphere && env.show_sky && env.mode == super::EnvironmentMode::Live;
        scene.film_sky = Some(FilmSky {
            horizon: scale(horizon, sky.ambient),
            distance: if atmosphere { env.haze_distance } else { 0. },
            background: (!env.show_sky).then(|| env.background.map(math::linear)),
            disc: sky.sun_disc,
        });
        self.film(&scene, width, move |d| {
            let end = if d[1] >= 0. { top } else { ground };
            let t = (d[1].abs() * if atmosphere { 3.25 } else { 2.2 }).min(1.);
            let f = t * t * (3. - 2. * t);
            std::array::from_fn(|i| (horizon[i] + (end[i] - horizon[i]) * f) * sky.ambient)
        })
    }

    fn frame(&self, scene: &Scene, sky: impl Fn(V3) -> V3 + Sync) -> Result<Vec<V3>, BakeError> {
        self.film(scene, self.resolution, sky)
    }

    fn film(
        &self,
        scene: &Scene,
        film_width: u32,
        sky: impl Fn(V3) -> V3 + Sync,
    ) -> Result<Vec<V3>, BakeError> {
        let n = film_width as usize;
        let height = self.resolution as usize;
        let axis = sub(self.target, self.eye);
        let forward = normalize(axis);
        let side = cross(forward, self.up);
        let right = normalize(side);
        let up = cross(right, forward);
        if dot(axis, axis) < 1e-12
            || dot(side, side) < 1e-12
            || n == 0
            || n > 8192
            || !(1..=8192).contains(&height)
            || self.samples == 0
            || self.bounces > 128
            || !(self.vertical_fov > 0. && self.vertical_fov < 179.)
            || !self.eye.iter().chain(up.iter()).all(|x| x.is_finite())
            || dot(up, up) < 0.99
        {
            return Err(BakeError::Bad("Invalid reference camera or sample settings.".into()));
        }
        let width = 2. * (self.vertical_fov.to_radians() * 0.5).tan();
        let mut output = vec![[0.; 3]; n * height];
        let work = bhippi_governor::current();
        let rows = height.div_ceil(bhippi_governor::threads(3).max(1));
        std::thread::scope(|scope| {
            let mut handles = Vec::new();
            for (chunk, part) in output.chunks_mut(rows * n).enumerate() {
                let work = &work;
                let sky = &sky;
                handles.push(scope.spawn(move || {
                    let _in = work.as_ref().map(|w| w.enter());
                    for (idx, pixel) in part.iter_mut().enumerate() {
                        let id = chunk * rows * n + idx;
                        if id.is_multiple_of(32) {
                            bhippi_governor::breathe().map_err(|_| BakeError::Stopped)?;
                        }
                        let mut rng = Rng((id as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
                        for _ in 0..self.samples {
                            let x = (((id % n) as f32 + rng.next()) / n as f32 - 0.5)
                                * (n as f32 / height as f32);
                            let y = 0.5 - ((id / n) as f32 + rng.next()) / height as f32;
                            let d = normalize(add(
                                forward,
                                add(scale(right, width * x), scale(up, width * y)),
                            ));
                            *pixel = add(
                                *pixel,
                                scene.look(self.eye, d, self.bounces, sky, &mut rng, 0.).0,
                            );
                        }
                        *pixel = scale(*pixel, 1. / self.samples as f32);
                    }
                    Ok::<_, BakeError>(())
                }));
            }
            for h in handles {
                h.join().unwrap()?;
            }
            Ok::<_, BakeError>(())
        })?;
        Ok(output)
    }
}

/// A small generator (PCG); each probe starts its own from its number.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 =
            self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let x = (((self.0 >> 18) ^ self.0) >> 27) as u32;
        (x.rotate_right((self.0 >> 59) as u32) >> 8) as f32 / (1u32 << 24) as f32
    }
}

fn cosine(n: V3, rng: &mut Rng) -> V3 {
    let side = if n[0].abs() > 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let t = normalize(cross(side, n));
    let b = cross(n, t);
    let (u, phi) = (rng.next(), std::f32::consts::TAU * rng.next());
    let r = u.sqrt();
    let flat = add(scale(t, r * phi.cos()), scale(b, r * phi.sin()));
    normalize(add(flat, scale(n, (1.0 - u).max(1e-6).sqrt())))
}

/// The grid round a scene from `lo` to `hi`: (origin, size, probes a side).
/// There is a layer of room over the highest thing.
fn grid(lo: V3, hi: V3, spacing: f32) -> (V3, V3, [u32; 3]) {
    let mut step = spacing.max(0.1);
    loop {
        let size: V3 = [hi[0] - lo[0], hi[1] - lo[1] + step, hi[2] - lo[2]].map(|s| s.max(step));
        let dims = size.map(|s| (s / step).ceil().max(1.0));
        let total: f32 = dims.iter().product();
        if total <= MAX_PROBES as f32 && dims.iter().all(|d| *d <= MAX_SIDE as f32) {
            return (lo, size, dims.map(|d| d as u32));
        }
        step *= 1.1;
    }
}

/// Bakes the scene's soft light. Runs at the load limit and stops when its
/// work is stopped (`bhippi_governor`).
pub fn bake(world: &World, project: &Path, o: &BakeOptions) -> Result<LightGrid, BakeError> {
    if !(o.spacing.is_finite() && o.spacing > 0.0) || o.rays == 0 {
        return Err(BakeError::Bad("The spacing and the rays must be above 0.".into()));
    }
    let scene = Scene::new(world, project, &o.moving)?;
    let sky = world.query::<Sky>().next().map(|(_, s)| s.clone()).unwrap_or_default();
    let sky = sky_light(&sky);
    let (origin, size, dims) = grid(scene.lo, scene.hi, o.spacing);
    let count = dims.iter().map(|d| *d as usize).product::<usize>();
    let at = |i: usize| -> V3 {
        let (x, y) = (dims[0] as usize, dims[1] as usize);
        let cell = [i % x, i / x % y, i / x / y];
        [0, 1, 2].map(|a| origin[a] + (cell[a] as f32 + 0.5) / dims[a] as f32 * size[a])
    };
    let done = AtomicUsize::new(0);
    let one = |i: usize| -> Result<([[f32; 3]; 4], bool), BakeError> {
        bhippi_governor::breathe().map_err(|_| BakeError::Stopped)?;
        let n = done.fetch_add(1, Ordering::Relaxed);
        bhippi_governor::progress(n, count);
        let mut rng = Rng((i as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        rng.next();
        Ok(scene.probe(at(i), o, &sky, &mut rng))
    };
    let threads = bhippi_governor::threads(3).max(1);
    let work = bhippi_governor::current();
    let next = AtomicUsize::new(0);
    let parts: Vec<Result<Vec<_>, BakeError>> = std::thread::scope(|s| {
        let jobs: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let _in = work.as_ref().map(|w| w.enter());
                    let mut out = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= count {
                            return Ok(out);
                        }
                        out.push((i, one(i)?));
                    }
                })
            })
            .collect();
        jobs.into_iter().map(|j| j.join().expect("a probe")).collect()
    });
    let mut probes = vec![[[0.0f32; 3]; 4]; count];
    let mut open = vec![false; count];
    for part in parts {
        for (i, (sh, free)) in part? {
            probes[i] = sh;
            open[i] = free;
        }
    }
    fill(&mut probes, &mut open, dims);
    let head = Header {
        origin,
        size,
        dims,
        lights: scene.lights,
        stamp: stamp(world, project, &o.moving),
        asked: o.spacing,
        rays: o.rays,
        bounces: o.bounces,
        moving: o.moving.clone(),
    };
    Ok(LightGrid { head, probes })
}

/// Probes inside things take the mean of their open neighbours, outside in.
fn fill(probes: &mut [[[f32; 3]; 4]], open: &mut [bool], dims: [u32; 3]) {
    let d = dims.map(|n| n as i32);
    loop {
        let mut found = Vec::new();
        for i in (0..probes.len()).filter(|i| !open[*i]) {
            let n = i as i32;
            let p = [n % d[0], n / d[0] % d[1], n / d[0] / d[1]];
            let (mut sum, mut near) = ([[0.0f32; 3]; 4], 0);
            for (axis, step) in [(0, -1), (0, 1), (1, -1), (1, 1), (2, -1), (2, 1)] {
                let mut q = p;
                q[axis] += step;
                if q[axis] < 0 || q[axis] >= d[axis] {
                    continue;
                }
                let j = (q[0] + d[0] * (q[1] + d[1] * q[2])) as usize;
                if open[j] {
                    near += 1;
                    for (s, v) in sum.iter_mut().flatten().zip(probes[j].iter().flatten()) {
                        *s += v;
                    }
                }
            }
            if near > 0 {
                found.push((i, sum.map(|c| c.map(|v| v / near as f32))));
            }
        }
        if found.is_empty() {
            return;
        }
        for (i, v) in found {
            probes[i] = v;
            open[i] = true;
        }
    }
}

/// What the baked light depends on, as a short text: still meshes and their
/// files, lights and the sky. Another stamp means the bake is out of date.
pub fn stamp(world: &World, project: &Path, moving: &[String]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |bytes: &[u8]| {
        for b in bytes {
            h = (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
        }
        h = (h ^ 0xff).wrapping_mul(0x0100_0000_01b3);
    };
    eat(b"area-mis-1");
    let mut files = std::collections::BTreeSet::new();
    for (e, m) in still_meshes(world, moving) {
        eat(bytemuck::bytes_of(&world.world_matrix(e)));
        eat(&serde_json::to_vec(m).unwrap_or_default());
        eat(&serde_json::to_vec(&world.get::<Interface>(e)).unwrap_or_default());
        files.extend(m.model.clone());
    }
    for f in files {
        eat(&std::fs::read(project.join(f)).unwrap_or_default());
    }
    for (e, l) in scene_lights(world) {
        if l.kind == LightKind::Directional || baked_light(world, e, l, moving) {
            eat(bytemuck::bytes_of(&world.world_matrix(e)));
            eat(&serde_json::to_vec(l).unwrap_or_default());
        }
    }
    for (_, s) in world.query::<Sky>() {
        eat(&serde_json::to_vec(s).unwrap_or_default());
    }
    format!("{h:016x}")
}

#[cfg(test)]
mod tests {
    use super::super::{Primitive, Surface};
    use super::*;
    use crate::world::{Name, Transform};

    fn put(w: &mut World, name: &str, at: V3, size: V3, color: V3) -> Entity {
        let e = w.spawn();
        w.insert(e, Name(name.into()));
        w.insert(e, Transform { translation: at, scale: size, ..Default::default() });
        w.insert(
            e,
            MeshRenderer {
                primitive: Some(Primitive::Cube),
                surface: Surface {
                    color: [color[0], color[1], color[2], 1.0],
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        e
    }

    fn sky(w: &mut World, c: V3, ambient: f32) {
        let e = w.spawn();
        w.insert(e, Sky { top: c, horizon: c, ground: c, ambient, sun_disc: false });
    }

    fn lamp(w: &mut World, at: V3, live: bool) -> u64 {
        let e = w.spawn();
        w.insert(e, Transform { translation: at, ..Default::default() });
        w.insert(e, Light { intensity: 10.0, range: 12.0, live, ..Default::default() });
        w.stable_id(e).unwrap().0
    }

    #[test]
    fn shaft_stops_at_opaque_foreground_and_fades_off_axis() {
        let l = Lamp {
            pos: [-2., 0., -4.],
            dir: [1., 0., 0.],
            rgb: [5.; 3],
            range: 10.,
            cone: Some([0.99, 0.997]),
        };
        let ray = [0., 0., -1.];
        assert!(l.shaft([0.; 3], ray, 10.)[0] > 0.);
        assert_eq!(l.shaft([0.; 3], ray, 2.), [0.; 3]);
        assert_eq!(l.shaft([0., 3., 0.], ray, 10.), [0.; 3]);
    }
    #[test]
    fn wide_film_preserves_the_square_camera_and_repeats() {
        let mut w = World::new();
        put(&mut w, "slab", [0., 0., -3.], [1., 2., 1.], [0.9; 3]);
        let cam = ReferenceCamera {
            eye: [0.; 3],
            target: [0., 0., -1.],
            up: [0., 1., 0.],
            vertical_fov: 60.,
            resolution: 24,
            samples: 4,
            bounces: 1,
        };
        let image = cam.render_film(&w, Path::new("."), 48).unwrap();
        assert_eq!(image.len(), 48 * 24);
        assert_eq!(image, cam.render_film(&w, Path::new("."), 48).unwrap());
        assert!(image.iter().flatten().all(|x| x.is_finite()));
        assert!(cam.render_film(&w, Path::new("."), 0).is_err());
        let scene = Scene::new(&w, Path::new("."), &[]).unwrap();
        assert_eq!(
            cam.frame(&scene, |_| [1.; 3]).unwrap(),
            cam.film(&scene, 24, |_| [1.; 3]).unwrap()
        );
    }

    /// A closed white room, 6 m wide and 3 m high, walls 0.5 m thick.
    fn room() -> World {
        let mut w = World::new();
        let white = [0.9; 3];
        put(&mut w, "floor", [0.0, -0.25, 0.0], [7.0, 0.5, 7.0], white);
        put(&mut w, "ceiling", [0.0, 3.25, 0.0], [7.0, 0.5, 7.0], white);
        put(&mut w, "left", [-3.25, 1.5, 0.0], [0.5, 3.0, 7.0], white);
        put(&mut w, "right", [3.25, 1.5, 0.0], [0.5, 3.0, 7.0], white);
        put(&mut w, "back", [0.0, 1.5, -3.25], [7.0, 3.0, 0.5], white);
        put(&mut w, "front", [0.0, 1.5, 3.25], [7.0, 3.0, 0.5], white);
        w
    }

    #[test]
    fn emitter_energy_matches_square_integral() {
        let mut w = World::new();
        put(&mut w, "floor", [0., -0.1, 0.], [4., 0.2, 4.], [1.; 3]);
        let e = put(&mut w, "panel", [0., 1.01, 0.], [2., 0.02, 2.], [0.; 3]);
        w.get_mut::<MeshRenderer>(e).unwrap().surface.emissive = [1.; 3];
        let scene = Scene::new(&w, Path::new("."), &[]).unwrap();
        let estimate = || {
            let mut rng = Rng(57);
            (0..8192)
                .map(|_| {
                    scene.look([0., 0.5, 0.], [0., -1., 0.], 1, &|_| [0.; 3], &mut rng, 0.).0[0]
                })
                .sum::<f32>()
                / 8192.
        };
        // Projected solid angle of a centred 2x2 square, one unit away.
        let expected = 0.95 * 4. / std::f32::consts::PI
            * std::f32::consts::FRAC_1_SQRT_2
            * std::f32::consts::FRAC_1_SQRT_2.atan();
        let value = estimate();
        assert_eq!(value, estimate());
        assert!((value - expected).abs() < 0.02, "{value} vs {expected}");
    }

    #[test]
    fn small_panel_probe_matches_solid_angle() {
        let mut w = World::new();
        let e = put(&mut w, "panel", [0., 1.005, 0.], [0.2, 0.01, 0.2], [0.; 3]);
        w.get_mut::<MeshRenderer>(e).unwrap().surface.emissive = [1.; 3];
        let scene = Scene::new(&w, Path::new("."), &[]).unwrap();
        let expected = (0.01f32 / 1.02f32.sqrt()).atan() / std::f32::consts::PI;
        let o = BakeOptions { rays: 256, bounces: 0, ..Default::default() };
        let mut rng = Rng(1823);
        let mut mse = 0.;
        for _ in 0..128 {
            let (sh, open) = scene.probe([0.; 3], &o, &|_| [0.; 3], &mut rng);
            assert!(open);
            mse += (sh[0][0] / expected - 1.).powi(2);
        }
        let rms = (mse / 128.).sqrt();
        println!("small panel relative RMS {rms}");
        assert!(rms < 0.10);
    }

    #[test]
    fn internal_reflection_preserves_energy() {
        let d = normalize([0.9, -0.2, 0.]);
        let (r, side, jacobian) =
            Interface::Dielectric(1.5).scatter(d, [0., 1., 0.], true, &mut Rng(45));
        assert_eq!(side, 1.);
        assert_eq!(jacobian, 1.);
        assert!((r[1] + d[1]).abs() < 1e-6);
    }

    #[test]
    fn photon_receiver_only_lights_its_plane() {
        let map = PhotonMap {
            config: FloorReceiver { center: [0.; 3], half_width: 1., size: 2, photons: 4 },
            pixels: vec![[0.; 3], [1.; 3], [2.; 3], [3.; 3]],
        };
        let n = [0., 1., 0.];
        assert_eq!(map.at([0.; 3], n), Some([1.5; 3]));
        assert!(map.at([0., 0.01, 0.], n).is_none());
        assert!(map.at([0.; 3], scale(n, -1.)).is_none());
        assert!(map.at([2., 0., 0.], n).is_none());
    }

    fn quick() -> BakeOptions {
        BakeOptions { spacing: 1.0, rays: 128, ..Default::default() }
    }

    fn run(w: &World, o: &BakeOptions) -> LightGrid {
        bake(w, Path::new("."), o).unwrap()
    }

    const UP: V3 = [0.0, 1.0, 0.0];

    #[test]
    fn under_an_open_even_sky_baked_light_is_the_sky() {
        let mut w = World::new();
        sky(&mut w, [1.0; 3], 0.5);
        put(&mut w, "slab", [0.0, -0.25, 0.0], [4.0, 0.5, 4.0], [1.0; 3]);
        let g = run(&w, &quick());
        let got = g.at([0.0, 0.0, 0.0], UP);
        assert!(got.iter().all(|v| (v - 0.5).abs() < 0.04), "{got:?}");
    }

    #[test]
    fn a_closed_room_keeps_the_sky_out_and_a_lamp_lights_it() {
        let mut w = room();
        sky(&mut w, [1.0; 3], 1.0);
        let dark = run(&w, &quick());
        assert!(dark.at([0.0, 0.0, 0.0], UP)[0] < 0.02, "{:?}", dark.at([0.0; 3], UP));
        let id = lamp(&mut w, [0.0, 2.0, 0.0], false);
        let lit = run(&w, &quick());
        assert_eq!(lit.lights(), [id]);
        let (under, corner) = (lit.at([0.0; 3], UP)[0], lit.at([2.8, 0.0, 2.8], UP)[0]);
        assert!(under > 0.5 && corner > 0.1 && under > corner, "{under} {corner}");
        // The ceiling faces away from the floor's bounce the least: it is lit too.
        assert!(lit.at([2.5, 3.0, 2.5], [0.0, -1.0, 0.0])[0] > 0.1);
        // A live lamp is not in it.
        let mut w = room();
        sky(&mut w, [0.0; 3], 0.0);
        lamp(&mut w, [0.0, 2.0, 0.0], true);
        let live = run(&w, &quick());
        assert!(live.lights().is_empty());
        assert!(live.probes.iter().flatten().flatten().all(|v| *v == 0.0));
    }

    #[test]
    fn a_sunlit_red_wall_reddens_the_floor_beside_it() {
        let mut w = World::new();
        sky(&mut w, [0.0; 3], 0.0);
        put(&mut w, "floor", [0.0, -0.25, 0.0], [8.0, 0.5, 8.0], [0.8; 3]);
        put(&mut w, "wall", [-3.0, 2.0, 0.0], [0.5, 4.0, 8.0], [0.9, 0.05, 0.05]);
        let e = w.spawn();
        // The sun shines along −X onto the wall, a little downwards.
        let (h, t) = (45f32.to_radians(), (-10f32).to_radians() / 2.0);
        let (y, x) = ([0.0, h.sin(), 0.0, h.cos()], [t.sin(), 0.0, 0.0, t.cos()]);
        let rotation = [y[3] * x[0], y[1] * x[3], -y[1] * x[0], y[3] * x[3]];
        w.insert(e, Transform { rotation, ..Default::default() });
        w.insert(e, Light { kind: LightKind::Directional, intensity: 3.0, ..Default::default() });
        let g = run(&w, &quick());
        let near = g.at([-2.0, 0.0, 0.0], UP);
        let far = g.at([3.0, 0.0, 0.0], UP);
        assert!(near[0] > near[1] * 1.5 && near[0] > 0.1, "{near:?}");
        assert!(near[0] > far[0] * 1.5, "near {near:?} far {far:?}");
    }

    #[test]
    fn a_light_file_reads_back_and_a_damaged_one_is_refused() {
        let mut w = room();
        lamp(&mut w, [0.0, 2.0, 0.0], false);
        let g = run(&w, &BakeOptions { rays: 16, ..quick() });
        let bytes = g.to_bytes();
        let back = LightGrid::from_bytes(&bytes).unwrap();
        assert_eq!(back.head, g.head);
        assert_eq!(back.to_bytes(), bytes);
        assert_eq!(read_header(&bytes).unwrap(), g.head);
        for cut in [0, 5, MAGIC.len(), MAGIC.len() + 20, bytes.len() - 1] {
            assert!(LightGrid::from_bytes(&bytes[..cut]).is_err(), "cut at {cut}");
        }
        let mut wrong = g.clone();
        wrong.head.dims = [u32::MAX, u32::MAX, 2];
        assert!(LightGrid::from_bytes(&wrong.to_bytes()).is_err());
        assert_eq!(run(&w, &BakeOptions { rays: 16, ..quick() }), g, "the same every time");
    }

    #[test]
    fn moving_things_are_left_out_and_still_ones_make_a_bake_old() {
        let mut w = room();
        let here = Path::new(".");
        let ball = put(&mut w, "ball", [0.0, 1.0, 0.0], [1.0; 3], [1.0; 3]);
        w.insert(ball, RigidBody { kind: BodyKind::Dynamic, ..Default::default() });
        let door = put(&mut w, "door", [1.0, 1.0, 0.0], [1.0; 3], [1.0; 3]);
        let moving = vec!["door".to_string()];
        assert!(!stays(&w, ball, &moving) && !stays(&w, door, &moving) && stays(&w, door, &[]));
        let first = stamp(&w, here, &moving);
        for e in [ball, door] {
            w.get_mut::<Transform>(e).unwrap().translation = [2.0, 1.0, 0.0];
        }
        assert_eq!(stamp(&w, here, &moving), first);
        assert_ne!(stamp(&w, here, &[]), first, "the door counts when it is not named");
        let wall = w.entities().find(|e| w.name_of(*e) == "left").unwrap();
        w.get_mut::<Transform>(wall).unwrap().translation[0] -= 0.1;
        assert_ne!(stamp(&w, here, &moving), first);
    }

    #[test]
    fn large_scenes_get_a_coarser_grid_and_an_empty_one_an_answer() {
        let (_, size, dims) = grid([0.0; 3], [2000.0, 10.0, 2000.0], 0.5);
        assert!(dims.iter().all(|d| (1..=MAX_SIDE).contains(d)), "{dims:?}");
        assert!(dims.iter().product::<u32>() as usize <= MAX_PROBES);
        assert!(size[0] >= 2000.0);
        assert_eq!(bake(&World::new(), Path::new("."), &quick()), Err(BakeError::Empty));
    }

    #[test]
    fn a_stopped_bake_ends() {
        let work = bhippi_governor::begin("light");
        bhippi_governor::cancel(
            bhippi_governor::works().iter().find(|w| w.name == "light").unwrap().id,
        );
        let _in = work.enter();
        assert_eq!(bake(&room(), Path::new("."), &quick()), Err(BakeError::Stopped));
    }

    #[test]
    #[ignore = "CPU comparison with docs/cycles_reference.py"]
    fn cycles_reference() {
        let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
        let encode =
            |v: f32| if v <= 0.0031308 { 12.92 * v } else { 1.055 * v.powf(1. / 2.4) - 0.055 };
        let white = [encode(0.65); 3];
        for (name, size) in [("room", 320), ("flat", 224), ("water", 224)] {
            let room = name == "room";
            let mut w = World::new();
            let panel = if room {
                for y in [-0.1, 4.1] {
                    put(&mut w, "slab", [0., y, 0.], [4., 0.2, 4.], white);
                }
                put(&mut w, "back", [0., 2., -2.1], [4., 4., 0.2], white);
                put(&mut w, "red", [-2.1, 2., 0.], [0.2, 4., 4.], [0.65, 0.05, 0.03].map(encode));
                put(&mut w, "green", [2.1, 2., 0.], [0.2, 4., 4.], [0.04, 0.42, 0.25].map(encode));
                for (pos, d, c, opt) in [
                    ([-0.85, 0.8, -0.45], 1.6, 0.9, Interface::Mirror),
                    ([0.82, 0.68, 0.55], 1.36, 1., Interface::Dielectric(1.5)),
                ] {
                    let e = put(&mut w, "sphere", pos, [d; 3], [encode(c); 3]);
                    w.get_mut::<MeshRenderer>(e).unwrap().primitive = Some(Primitive::Sphere);
                    w.insert(e, opt);
                }
                put(&mut w, "light", [0., 3.98, 0.], [1.4, 0.02, 1.4], [0.; 3])
            } else {
                put(&mut w, "floor", [0., -0.1, 0.], [8., 0.2, 8.], white);
                put(&mut w, "light", [1.2, 4., 0.], [1., 0.02, 1.], [0.; 3])
            };
            w.get_mut::<MeshRenderer>(panel).unwrap().surface.emissive =
                [if room { 12. } else { 55. }; 3];
            let mut scene = Scene::new(&w, &out, &[]).unwrap();
            if !room {
                let mut vertices = vec![];
                let mut faces = vec![];
                for j in 0..=160 {
                    for i in 0..=160 {
                        let x = i as f32 / 20. - 4.;
                        let z = j as f32 / 20. - 4.;
                        let a = if name == "flat" { 0. } else { 0.045 };
                        let h = 1.
                            + a * ((7. * x + 2. * z).sin()
                                + 0.6 * (9. * z - x).cos()
                                + 0.35 * (11. * x - 6. * z).sin());
                        vertices.push([x, h, z]);
                        let k = j * 161 + i;
                        if i * j > 0 {
                            faces.extend([k - 162, k - 1, k, k - 162, k, k - 161]);
                        }
                    }
                }
                scene.push(
                    &math::IDENTITY,
                    &vertices,
                    &[],
                    &[],
                    &faces,
                    Look {
                        interface: Some(Interface::Dielectric(1.333)),
                        roughness: 1.,
                        rough_map: None,
                        color: [1.; 3],
                        glow: [0.; 3],
                        color_map: None,
                        glow_map: None,
                        closed: false,
                    },
                );
                scene.bvh = build_bvh2_from_tris(
                    &scene.tris,
                    BvhBuildParams::medium_build(),
                    &mut Duration::default(),
                );
            }
            let camera = ReferenceCamera {
                eye: if room { [0., 2., 7.] } else { [0., 5., 0.] },
                target: if room { [0., 2., 0.] } else { [0.; 3] },
                up: if room { [0., 1., 0.] } else { [0., 0., -1.] },
                vertical_fov: 2. * (18f32 / 42.).atan().to_degrees(),
                resolution: size,
                samples: std::env::var("REFERENCE_SPP")
                    .ok()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(256),
                bounces: 8,
            };
            let start = std::time::Instant::now();
            if !room {
                let map = floor_flux(
                    &scene,
                    FloorReceiver {
                        center: [0.; 3],
                        photons: 8_000_000,
                        half_width: 2.6,
                        size: 144,
                    },
                )
                .unwrap();
                let flux = &map.pixels;
                let mean = flux.iter().map(|p| p[0]).sum::<f32>() / flux.len() as f32;
                assert!(mean.is_finite() && mean > 0.);
                println!("{name} mean irradiance {mean}");
                let bytes: Vec<_> =
                    flux.iter().flatten().map(|v| (encode(*v / 6.) * 255.).round() as u8).collect();
                image::save_buffer(
                    out.join(format!("flux-{name}.png")),
                    &bytes,
                    144,
                    144,
                    image::ColorType::Rgb8,
                )
                .unwrap();
                if std::env::var_os("PATH_ONLY").is_none() {
                    scene.floor = Some(map);
                }
            }
            let rgb = camera.frame(&scene, |_| [0.; 3]).unwrap();
            assert!(rgb.iter().flatten().all(|v| v.is_finite()));
            let bytes: Vec<_> =
                rgb.into_iter().flatten().map(|v| (encode(v) * 255.).round() as u8).collect();
            image::save_buffer(
                out.join(format!("engine-{name}.png")),
                &bytes,
                size,
                size,
                image::ColorType::Rgb8,
            )
            .unwrap();
            println!("{name} {} spp {:?}", camera.samples, start.elapsed());
        }
    }
}
