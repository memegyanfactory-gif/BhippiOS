//! The Alembic writer (engine plan §9.4, task G3.17): transforms, meshes
//! with faces of any size, vertex caches and cameras to an Ogawa archive.
//!
//! [`AbcScene`] is what the file holds and [`write_scene`] writes all of it,
//! or says why it cannot. [`write_model`] takes the crate's flat [`Model`],
//! with a clip baked into moving points, and lists what Alembic does not get.
//!
//! Names, flags and metadata are those of the archives Blender writes (read
//! off its test files), and sample digests are the same MurmurHash3. Equal
//! sample blocks are stored once, as the reference library does. The output
//! is deterministic. The two hashes at the end of an object's headers are
//! our own sums of its contents, not the reference library's numbers (they
//! only serve to compare objects).

use std::collections::{HashMap, HashSet};

use super::ogawa::DATA_BIT;
use super::schema::{IDENTITY, M4, Scope, mul};
use crate::model::{Clip, Model};
use crate::pose;

const U8: u8 = 1;
const BOOL: u8 = 0;
const I8: u8 = 2;
const U32: u8 = 5;
const I32: u8 = 6;
const F32: u8 = 10;
const F64: u8 = 11;

/// Objects nested deeper than this are refused (our reader stops at 128).
const MAX_DEPTH: usize = 100;
/// Frames one clip may be baked to.
const MAX_FRAMES: usize = 100_000;

/// Why a scene could not be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteError(pub String);

impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for WriteError {}

/// Normals or UVs at one frame: values, direct or picked through indices.
#[derive(Debug, Clone, PartialEq)]
pub struct AbcParam<const N: usize> {
    pub values: Vec<[f32; N]>,
    pub indices: Option<Vec<u32>>,
    /// [`Scope::Vertex`] or [`Scope::FaceVarying`].
    pub scope: Scope,
}

/// A mesh whose points may move; its faces stay the same.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AbcMesh {
    /// The points at each frame (one entry: they do not move).
    pub positions: Vec<Vec<[f32; 3]>>,
    /// Corners per face.
    pub face_counts: Vec<i32>,
    /// The point of each corner, **clockwise** seen from outside (Alembic's order).
    pub face_indices: Vec<i32>,
    /// As many entries as `positions`, or none.
    pub normals: Vec<AbcParam<3>>,
    /// V runs upwards.
    pub uvs: Option<AbcParam<2>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AbcCamera {
    /// Millimetres.
    pub focal_length: f64,
    pub horizontal_aperture_mm: f64,
    pub vertical_aperture_mm: f64,
    pub near: f64,
    pub far: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AbcKind {
    /// The transform relative to the parent at each frame (row vectors).
    Xform(Vec<M4>),
    Mesh(AbcMesh),
    /// Looks along its own -Z.
    Camera(AbcCamera),
}

#[derive(Debug, Clone, PartialEq)]
pub struct AbcObject {
    /// Unique among its siblings, not empty, without `/`.
    pub name: String,
    /// An earlier object.
    pub parent: Option<usize>,
    pub visible: bool,
    pub kind: AbcKind,
}

/// Everything an archive written here holds: right-handed, Y up.
#[derive(Debug, Clone, PartialEq)]
pub struct AbcScene {
    pub objects: Vec<AbcObject>,
    /// Frames per second and the first frame's time, for what moves.
    pub fps: f64,
    pub start: f64,
}

impl Default for AbcScene {
    fn default() -> Self {
        Self { objects: Vec::new(), fps: 24.0, start: 0.0 }
    }
}

/// A written file and what was left out of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Written {
    pub bytes: Vec<u8>,
    /// What the model holds that the file does not, in words.
    pub not_written: Vec<String>,
}

/// Writes a model as an Alembic archive: each mesh under a transform of its
/// own, at rest, or with `clip` played at `fps` and baked into its points.
pub fn write_model(model: &Model, clip: Option<&Clip>, fps: f64) -> Result<Written, WriteError> {
    let (scene, not_written) = scene_from_model(model, clip, fps)?;
    Ok(Written { bytes: write_scene(&scene)?, not_written })
}

/// The model as an Alembic scene, and notes on what could not be carried over.
pub fn scene_from_model(
    model: &Model,
    clip: Option<&Clip>,
    fps: f64,
) -> Result<(AbcScene, Vec<String>), WriteError> {
    if !(fps.is_finite() && fps > 0.0) {
        return Err(WriteError(format!("{fps} frames per second is not possible")));
    }
    let frames = clip.map_or(1, |c| (f64::from(c.duration.max(0.0)) * fps).round() as usize + 1);
    if frames > MAX_FRAMES {
        return Err(WriteError(format!("the clip has {frames} frames; at most {MAX_FRAMES}")));
    }
    let mut scene = AbcScene { fps, ..AbcScene::default() };
    let mut used = HashSet::new();
    // What moves the meshes at each frame.
    let poses: Vec<_> = clip
        .map(|c| {
            (0..frames)
                .map(|i| {
                    let time = (i as f64 / fps) as f32;
                    (
                        pose::bone_worlds(model, Some(c), time),
                        pose::channel_weights(model, Some(c), time),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    for mesh in &model.meshes {
        let name = free_name(&mesh.name, &mut used);
        let moves = !poses.is_empty() && (mesh.skin.is_some() || !mesh.morphs.is_empty());
        let mut positions = Vec::new();
        let mut normals = Vec::new();
        if moves {
            for (worlds, weights) in &poses {
                let (p, n) = pose::pose_mesh(mesh, worlds, weights)
                    .unwrap_or_else(|| (mesh.positions.clone(), mesh.normals.clone()));
                positions.push(p);
                normals.push(n);
            }
        } else {
            positions.push(mesh.positions.clone());
            normals.push(mesh.normals.clone());
        }
        let points = mesh.positions.len();
        let normals = if normals.iter().all(|n| n.len() == points && points > 0) {
            let param = |values| AbcParam { values, indices: None, scope: Scope::Vertex };
            normals.into_iter().map(param).collect()
        } else {
            Vec::new()
        };
        let uvs = (mesh.uvs.len() == points && points > 0).then(|| AbcParam {
            values: mesh.uvs.iter().map(|uv| [uv[0], 1.0 - uv[1]]).collect(),
            indices: None,
            scope: Scope::Vertex,
        });
        let triangles = mesh.indices.as_chunks::<3>().0;
        let data = AbcMesh {
            positions,
            face_counts: vec![3; triangles.len()],
            // The model's triangles are counter-clockwise.
            face_indices: triangles
                .iter()
                .flat_map(|t| [t[0], t[2], t[1]])
                .map(|i| i32::try_from(i).unwrap_or(-1))
                .collect(),
            normals,
            uvs,
        };
        let parent = scene.objects.len();
        scene.objects.push(AbcObject {
            name: name.clone(),
            parent: None,
            visible: true,
            kind: AbcKind::Xform(vec![IDENTITY]),
        });
        scene.objects.push(AbcObject {
            name,
            parent: Some(parent),
            visible: true,
            kind: AbcKind::Mesh(data),
        });
    }
    let mut notes = Vec::new();
    if !model.materials.is_empty() {
        notes.push(format!(
            "{} materials and {} textures: Alembic files hold shapes only",
            model.materials.len(),
            model.textures.len()
        ));
    }
    if !model.bones.is_empty() {
        notes.push(match clip {
            Some(c) => format!("the skeleton: \"{}\" is baked into the moving points", c.name),
            None => "the skeleton: the meshes are written at rest".into(),
        });
    }
    let left = model.clips.len().saturating_sub(usize::from(clip.is_some()));
    if left > 0 {
        notes.push(format!("{left} other animations: a file holds one"));
    }
    Ok((scene, notes))
}

/// `name` made usable and not used before (Alembic needs unique names).
fn free_name(name: &str, used: &mut HashSet<String>) -> String {
    let base = match name.trim() {
        "" => "mesh".to_string(),
        n => n.replace('/', "_"),
    };
    let mut out = base.clone();
    let mut n = 1;
    while !used.insert(out.clone()) {
        out = format!("{base}_{n}");
        n += 1;
    }
    out
}

/// Writes the scene. One that does not hold together (an index out of
/// range, two siblings with one name, frames that do not match) is an error.
pub fn write_scene(scene: &AbcScene) -> Result<Vec<u8>, WriteError> {
    let frames = check(scene).map_err(WriteError)?;
    let mut out = Out::new();
    let mut children = vec![Vec::new(); scene.objects.len() + 1];
    for (i, o) in scene.objects.iter().enumerate() {
        children[o.parent.map_or(0, |p| p + 1)].push(i);
    }
    let bounds = world_bounds(scene, frames);
    let top = vec![
        Prop::scalar(".childBnds", F64, 6, bounds.len(), |i| f64s(&bounds[i]))
            .meta("interpretation=box"),
    ];
    let (top, _) = out.object(scene, &children, None, top);

    // Sampling 0 is the static one; 1 is for what moves.
    let mut samplings = sampling(1, 1.0, 0.0);
    if frames > 1 {
        samplings.extend(sampling(frames as u32, scene.fps, scene.start));
    }
    let about = format!(
        "FramesPerTimeUnit={:.6};_ai_Application=Alembic writer;_ai_Description=",
        scene.fps
    );
    let root = [
        out.data(&0i32.to_le_bytes()),
        // The library version whose layout this follows (1.7.1, as Blender's files).
        out.data(&10701i32.to_le_bytes()),
        top,
        out.data(about.as_bytes()),
        out.data(&samplings),
        out.data(&[]),
    ];
    let root = out.group(&root);
    out.buf[8..16].copy_from_slice(&root.to_le_bytes());
    Ok(out.buf)
}

/// The scene's faults, or how many frames it has.
fn check(scene: &AbcScene) -> Result<usize, String> {
    if !(scene.fps.is_finite() && scene.fps > 0.0 && scene.start.is_finite()) {
        return Err("the frame rate and start time must be finite, the rate above 0".into());
    }
    let mut frames = 1;
    let mut names = HashSet::new();
    let mut depths = Vec::with_capacity(scene.objects.len());
    for (i, o) in scene.objects.iter().enumerate() {
        let at = || format!("object {i} ({})", o.name);
        if o.name.is_empty() || o.name.contains('/') {
            return Err(format!("{}: a name must not be empty or contain /", at()));
        }
        let depth = match o.parent {
            None => 1,
            Some(p) if p < i => depths[p] + 1,
            Some(p) => return Err(format!("{}: parent {p} is not an earlier object", at())),
        };
        if depth > MAX_DEPTH {
            return Err(format!("{}: nested deeper than {MAX_DEPTH} levels", at()));
        }
        depths.push(depth);
        if !names.insert((o.parent, o.name.as_str())) {
            return Err(format!("{}: a sibling has the same name", at()));
        }
        let samples = match &o.kind {
            AbcKind::Xform(m) => {
                if m.iter().flatten().flatten().any(|v| !v.is_finite()) {
                    return Err(format!("{}: its transform is not finite", at()));
                }
                m.len()
            }
            AbcKind::Mesh(m) => {
                check_mesh(m).map_err(|e| format!("{}: {e}", at()))?;
                m.positions.len()
            }
            AbcKind::Camera(c) => {
                let all = [
                    c.focal_length,
                    c.horizontal_aperture_mm,
                    c.vertical_aperture_mm,
                    c.near,
                    c.far,
                ];
                if all.iter().any(|v| !v.is_finite()) {
                    return Err(format!("{}: its settings are not finite", at()));
                }
                1
            }
        };
        match samples {
            0 => return Err(format!("{}: has no frames", at())),
            1 => {}
            n if frames == 1 || n == frames => frames = n,
            n => return Err(format!("{}: has {n} frames, others have {frames}", at())),
        }
    }
    u32::try_from(frames).map_err(|_| "too many frames".to_string())?;
    Ok(frames)
}

fn check_mesh(m: &AbcMesh) -> Result<(), String> {
    let points = m.positions.first().map_or(0, Vec::len);
    if m.positions.iter().any(|p| p.len() != points) {
        return Err("the number of points changes between frames".into());
    }
    if m.positions.iter().flatten().flatten().any(|v| !v.is_finite()) {
        return Err("a point is not finite".into());
    }
    if m.face_counts.iter().any(|c| *c < 3) {
        return Err("a face has fewer than 3 corners".into());
    }
    let corners: i64 = m.face_counts.iter().map(|c| i64::from(*c)).sum();
    if corners != m.face_indices.len() as i64 {
        return Err(format!("its faces need {corners} corners, it has {}", m.face_indices.len()));
    }
    if m.face_indices.iter().any(|i| usize::try_from(*i).map_or(true, |i| i >= points)) {
        return Err("a corner names a point that does not exist".into());
    }
    if !m.normals.is_empty() && m.normals.len() != m.positions.len() {
        return Err("normals must be given for every frame or for none".into());
    }
    let corners = m.face_indices.len();
    for n in &m.normals {
        check_param(n, points, corners).map_err(|e| format!("normals: {e}"))?;
    }
    if let Some(uv) = &m.uvs {
        check_param(uv, points, corners).map_err(|e| format!("UVs: {e}"))?;
    }
    Ok(())
}

fn check_param<const N: usize>(
    p: &AbcParam<N>,
    points: usize,
    corners: usize,
) -> Result<(), String> {
    let want = match p.scope {
        Scope::Vertex => points,
        Scope::FaceVarying => corners,
        _ => return Err("one value per point or per corner is needed".into()),
    };
    let have = p.indices.as_ref().map_or(p.values.len(), Vec::len);
    if have != want {
        return Err(format!("{want} values are needed, there are {have}"));
    }
    if p.indices.iter().flatten().any(|i| *i as usize >= p.values.len()) {
        return Err("an index names a value that does not exist".into());
    }
    if p.values.iter().flatten().any(|v| !v.is_finite()) {
        return Err("a value is not finite".into());
    }
    Ok(())
}

type Bounds = [f64; 6];
const NO_BOUNDS: Bounds = [f64::MAX, f64::MAX, f64::MAX, f64::MIN, f64::MIN, f64::MIN];

fn grow(b: &mut Bounds, p: [f64; 3]) {
    for k in 0..3 {
        b[k] = b[k].min(p[k]);
        b[k + 3] = b[k + 3].max(p[k]);
    }
}

fn bounds_of(points: &[[f32; 3]]) -> Bounds {
    let mut b = NO_BOUNDS;
    points.iter().for_each(|p| grow(&mut b, p.map(f64::from)));
    if points.is_empty() { [0.0; 6] } else { b }
}

/// Entry `i`, or the only one when there is one.
fn frame<T>(list: &[T], i: usize) -> &T {
    &list[i.min(list.len() - 1)]
}

/// The box around every mesh in the world, at each frame.
fn world_bounds(scene: &AbcScene, frames: usize) -> Vec<Bounds> {
    let local: Vec<Vec<Bounds>> = scene
        .objects
        .iter()
        .map(|o| match &o.kind {
            AbcKind::Mesh(m) if !m.positions[0].is_empty() => {
                m.positions.iter().map(|p| bounds_of(p)).collect()
            }
            _ => Vec::new(),
        })
        .collect();
    (0..frames)
        .map(|f| {
            let mut all = NO_BOUNDS;
            let mut worlds: Vec<M4> = Vec::with_capacity(scene.objects.len());
            for (o, boxes) in scene.objects.iter().zip(&local) {
                let up = o.parent.map_or(IDENTITY, |p| worlds[p]);
                let world = match &o.kind {
                    AbcKind::Xform(m) => mul(frame(m, f), &up),
                    _ => up,
                };
                if !boxes.is_empty() {
                    let b = frame(boxes, f);
                    for corner in 0..8 {
                        let p: [f64; 3] = std::array::from_fn(|k| b[k + 3 * (corner >> k & 1)]);
                        grow(
                            &mut all,
                            std::array::from_fn(|j| {
                                (0..3).map(|k| p[k] * world[k][j]).sum::<f64>() + world[3][j]
                            }),
                        );
                    }
                }
                worlds.push(world);
            }
            if all == NO_BOUNDS { [0.0; 6] } else { all }
        })
        .collect()
}

fn f32s<const N: usize>(v: &[[f32; N]]) -> Vec<u8> {
    v.iter().flatten().flat_map(|x| x.to_le_bytes()).collect()
}
fn f64s(v: &[f64]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}
fn i32s(v: &[i32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}
fn u32s(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// One time sampling's bytes: evenly spaced samples.
fn sampling(samples: u32, per_second: f64, start: f64) -> Vec<u8> {
    let mut out = samples.to_le_bytes().to_vec();
    out.extend_from_slice(&(1.0 / per_second).to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&start.to_le_bytes());
    out
}

/// The bytes of sample `i`, made when it is written (a long vertex cache is
/// never held twice).
type Samples<'a> = Box<dyn Fn(usize) -> Vec<u8> + 'a>;

enum Body<'a> {
    Compound(Vec<Prop<'a>>),
    Scalar(usize, Samples<'a>),
    Array(usize, Samples<'a>),
}

struct Prop<'a> {
    name: &'static str,
    pod: u8,
    /// Values per element.
    extent: u8,
    metadata: String,
    body: Body<'a>,
}

impl<'a> Prop<'a> {
    fn new(name: &'static str, pod: u8, extent: u8, body: Body<'a>) -> Self {
        Self { name, pod, extent, metadata: String::new(), body }
    }
    fn compound(name: &'static str, props: Vec<Prop<'a>>) -> Self {
        Self::new(name, 0, 0, Body::Compound(props))
    }
    fn scalar(
        name: &'static str,
        pod: u8,
        extent: u8,
        samples: usize,
        get: impl Fn(usize) -> Vec<u8> + 'a,
    ) -> Self {
        Self::new(name, pod, extent, Body::Scalar(samples, Box::new(get)))
    }
    fn array(
        name: &'static str,
        pod: u8,
        extent: u8,
        samples: usize,
        get: impl Fn(usize) -> Vec<u8> + 'a,
    ) -> Self {
        Self::new(name, pod, extent, Body::Array(samples, Box::new(get)))
    }
    fn meta(mut self, metadata: impl Into<String>) -> Self {
        self.metadata = metadata.into();
        self
    }
}

/// Normals or UVs: a plain array, or a compound of `.vals` and `.indices`.
/// When some frames have indices and others not, all are written with them.
fn param<'a, const N: usize>(
    name: &'static str,
    interpretation: &str,
    frames: usize,
    get: impl Fn(usize) -> &'a AbcParam<N> + Copy + 'a,
) -> Prop<'a> {
    let scope = if get(0).scope == Scope::Vertex { "vtx" } else { "fvr" };
    let meta = format!(
        "arrayExtent=1;geoScope={scope};interpretation={interpretation};\
         isGeomParam=true;podExtent={N};podName=float32_t"
    );
    let extent = N as u8;
    if (0..frames).all(|i| get(i).indices.is_none()) {
        return Prop::array(name, F32, extent, frames, move |i| f32s(&get(i).values)).meta(meta);
    }
    let vals = Prop::array(".vals", F32, extent, frames, move |i| f32s(&get(i).values))
        .meta(format!("interpretation={interpretation}"));
    let indices = Prop::array(".indices", U32, 1, frames, move |i| match &get(i).indices {
        Some(indices) => u32s(indices),
        None => u32s(&(0..get(i).values.len() as u32).collect::<Vec<_>>()),
    });
    Prop::compound(name, vec![vals, indices]).meta(meta)
}

/// An object's schema metadata and properties.
fn properties(o: &AbcObject) -> (&'static str, Vec<Prop<'_>>) {
    let (schema, geom) = match &o.kind {
        AbcKind::Xform(m) => (
            "schema=AbcGeom_Xform_v3;schemaObjTitle=AbcGeom_Xform_v3:.xform",
            Prop::compound(
                ".xform",
                vec![
                    Prop::scalar(".inherits", BOOL, 1, 1, |_| vec![1]),
                    // One operation: a whole matrix.
                    Prop::scalar(".ops", U8, 1, 1, |_| vec![3 << 4]),
                    Prop::scalar(".vals", F64, 16, m.len(), |i| f64s(m[i].as_flattened())),
                ],
            )
            .meta("schema=AbcGeom_Xform_v3"),
        ),
        AbcKind::Mesh(m) => {
            let mut geom = vec![
                Prop::scalar(".selfBnds", F64, 6, m.positions.len(), |i| {
                    f64s(&bounds_of(&m.positions[i]))
                })
                .meta("interpretation=box"),
                Prop::array("P", F32, 3, m.positions.len(), |i| f32s(&m.positions[i]))
                    .meta("geoScope=vtx;interpretation=point"),
                Prop::array(".faceIndices", I32, 1, 1, |_| i32s(&m.face_indices)),
                Prop::array(".faceCounts", I32, 1, 1, |_| i32s(&m.face_counts)),
            ];
            if let Some(uv) = &m.uvs {
                geom.push(param("uv", "vector", 1, move |_| uv));
            }
            if !m.normals.is_empty() {
                geom.push(param("N", "normal", m.normals.len(), |i| &m.normals[i]));
            }
            (
                "schema=AbcGeom_PolyMesh_v1;schemaBaseType=AbcGeom_GeomBase_v1;\
                 schemaObjTitle=AbcGeom_PolyMesh_v1:.geom",
                Prop::compound(".geom", geom)
                    .meta("schema=AbcGeom_PolyMesh_v1;schemaBaseType=AbcGeom_GeomBase_v1"),
            )
        }
        AbcKind::Camera(c) => {
            // Focal length, horizontal aperture (cm) and offset, vertical
            // the same, lens squeeze, four overscans, f-stop, focus
            // distance, shutter open and close, near, far.
            let core = [
                c.focal_length,
                c.horizontal_aperture_mm / 10.0,
                0.0,
                c.vertical_aperture_mm / 10.0,
                0.0,
                1.0,
                0.0,
                0.0,
                0.0,
                0.0,
                5.6,
                5.0,
                0.0,
                1.0 / 48.0,
                c.near,
                c.far,
            ];
            (
                "schema=AbcGeom_Camera_v1;schemaObjTitle=AbcGeom_Camera_v1:.geom",
                Prop::compound(
                    ".geom",
                    vec![Prop::scalar(".core", F64, 16, 1, move |_| f64s(&core))],
                )
                .meta("schema=AbcGeom_Camera_v1"),
            )
        }
    };
    let mut props = vec![geom];
    if !o.visible {
        props.push(Prop::scalar("visible", I8, 1, 1, |_| vec![0]));
    }
    (schema, props)
}

type Digest = [u8; 16];

struct Out {
    buf: Vec<u8>,
    /// Where each sample block is, by its digest.
    blocks: HashMap<Digest, u64>,
}

impl Out {
    fn new() -> Self {
        // Magic, "finished", version 1, and the root's offset set at the end.
        let mut buf = b"Ogawa\xFF\x00\x01".to_vec();
        buf.extend_from_slice(&[0; 8]);
        Self { buf, blocks: HashMap::new() }
    }

    /// Appends a data block; gives the child offset that names it.
    fn data(&mut self, bytes: &[u8]) -> u64 {
        self.data_of(&[bytes])
    }

    fn data_of(&mut self, parts: &[&[u8]]) -> u64 {
        let len: usize = parts.iter().map(|p| p.len()).sum();
        if len == 0 {
            return DATA_BIT;
        }
        let at = self.buf.len() as u64;
        self.buf.extend_from_slice(&(len as u64).to_le_bytes());
        parts.iter().for_each(|p| self.buf.extend_from_slice(p));
        at | DATA_BIT
    }

    fn group(&mut self, children: &[u64]) -> u64 {
        if children.is_empty() {
            return 0;
        }
        let at = self.buf.len() as u64;
        self.buf.extend_from_slice(&(children.len() as u64).to_le_bytes());
        children.iter().for_each(|c| self.buf.extend_from_slice(&c.to_le_bytes()));
        at
    }

    /// A sample's block, digest first; an equal one is used again.
    fn sample(&mut self, bytes: &[u8]) -> (u64, Digest) {
        let digest = murmur3(bytes);
        if let Some(&at) = self.blocks.get(&digest) {
            let start = (at & !DATA_BIT) as usize + 8 + digest.len();
            // The digest only finds it; the bytes decide.
            if self.buf.get(start - digest.len() - 8..start - digest.len())
                == Some(&((bytes.len() + digest.len()) as u64).to_le_bytes()[..])
                && self.buf.get(start..start + bytes.len()) == Some(bytes)
            {
                return (at, digest);
            }
        }
        let at = self.data_of(&[&digest, bytes]);
        self.blocks.insert(digest, at);
        (at, digest)
    }

    /// A compound property's group; its contents go into `sum`.
    fn compound(&mut self, props: &[Prop], sum: &mut Vec<u8>) -> u64 {
        let (mut children, mut headers) = (Vec::new(), Vec::new());
        for p in props {
            match &p.body {
                Body::Compound(inner) => {
                    children.push(self.compound(inner, sum));
                    header(&mut headers, p, 0, None);
                }
                Body::Scalar(n, get) | Body::Array(n, get) => {
                    let array = matches!(p.body, Body::Array(..));
                    let (child, stored) = self.samples(*n, get, array, sum);
                    children.push(child);
                    header(&mut headers, p, *n as u32, Some(stored));
                }
            }
        }
        sum.extend_from_slice(&headers);
        children.push(self.data(&headers));
        self.group(&children)
    }

    /// A property's samples: the first, then those from the first change to
    /// the last one.
    fn samples(
        &mut self,
        n: usize,
        get: &Samples,
        array: bool,
        sum: &mut Vec<u8>,
    ) -> (u64, Stored) {
        let mut at = Vec::with_capacity(n);
        let mut stored = Stored { first: 0, last: 0, same_size: true };
        let (mut first, mut previous) = (None, None);
        for i in 0..n {
            let bytes = get(i);
            let (block, digest) = self.sample(&bytes);
            sum.extend_from_slice(&digest);
            let (first, first_len) = *first.get_or_insert((digest, bytes.len()));
            stored.same_size &= bytes.len() == first_len;
            if stored.first == 0 && digest != first {
                stored.first = i as u32;
            }
            if previous.is_some_and(|p| p != digest) {
                stored.last = i as u32;
            }
            previous = Some(digest);
            at.push(block);
        }
        let mut blocks = Vec::new();
        let kept = std::iter::once(0)
            .chain((stored.first as usize..=stored.last as usize).filter(|_| stored.first > 0));
        for i in kept {
            blocks.push(at[i]);
            if array {
                // Dimensions: none, a plain list.
                blocks.push(DATA_BIT);
            }
        }
        (self.group(&blocks), stored)
    }

    /// Writes object `i` (`None`: the top) with everything below it; gives
    /// its group and its hashes.
    fn object(
        &mut self,
        scene: &AbcScene,
        children: &[Vec<usize>],
        i: Option<usize>,
        props: Vec<Prop>,
    ) -> (u64, [u8; 32]) {
        let mut sum = Vec::new();
        let mut parts = vec![self.compound(&props, &mut sum)];
        let mut hashes = [0u8; 32];
        hashes[..16].copy_from_slice(&murmur3(&sum));
        let (mut headers, mut below) = (Vec::new(), Vec::new());
        for &c in &children[i.map_or(0, |i| i + 1)] {
            let o = &scene.objects[c];
            let (schema, props) = properties(o);
            let (group, hash) = self.object(scene, children, Some(c), props);
            parts.push(group);
            below.extend_from_slice(&hash);
            headers.extend_from_slice(&(o.name.len() as u32).to_le_bytes());
            headers.extend_from_slice(o.name.as_bytes());
            headers.push(0xFF);
            headers.extend_from_slice(&(schema.len() as u32).to_le_bytes());
            headers.extend_from_slice(schema.as_bytes());
        }
        if !below.is_empty() {
            below.extend_from_slice(&headers);
            hashes[16..].copy_from_slice(&murmur3(&below));
        }
        headers.extend_from_slice(&hashes);
        parts.push(self.data(&headers));
        (self.group(&parts), hashes)
    }
}

/// How a property's samples were stored.
struct Stored {
    /// The first sample that differs from sample 0; 0: none does.
    first: u32,
    /// The last sample that differs from the one before it.
    last: u32,
    same_size: bool,
}

/// A bit-packed property header (see `Core::property_header`).
fn header(out: &mut Vec<u8>, p: &Prop, samples: u32, stored: Option<Stored>) {
    let biggest = samples.max(p.name.len() as u32).max(p.metadata.len() as u32);
    let hint: u32 = match biggest {
        0..=0xFF => 0,
        0x100..=0xFFFF => 1,
        _ => 2,
    };
    let sized = |out: &mut Vec<u8>, v: u32| match hint {
        0 => out.push(v as u8),
        1 => out.extend_from_slice(&(v as u16).to_le_bytes()),
        _ => out.extend_from_slice(&v.to_le_bytes()),
    };
    let mut info = (hint << 2) | (u32::from(p.pod) << 4) | (u32::from(p.extent) << 12);
    let mut numbers = Vec::new();
    if let Some(s) = stored {
        info |= if matches!(p.body, Body::Array(..)) { 2 } else { 1 };
        numbers.push(samples);
        if s.same_size {
            info |= 0x400;
        }
        if s.first == 0 {
            info |= 0x800;
        } else if s.first != 1 || s.last != samples - 1 {
            info |= 0x200;
            numbers.extend([s.first, s.last]);
        }
        if samples > 1 {
            info |= 0x100;
            numbers.push(1);
        }
    }
    if !p.metadata.is_empty() {
        info |= 0xFF << 20;
    }
    out.extend_from_slice(&info.to_le_bytes());
    numbers.into_iter().for_each(|n| sized(out, n));
    sized(out, p.name.len() as u32);
    out.extend_from_slice(p.name.as_bytes());
    if !p.metadata.is_empty() {
        sized(out, p.metadata.len() as u32);
        out.extend_from_slice(p.metadata.as_bytes());
    }
}

/// MurmurHash3 (x64, 128 bits, seed 0): Alembic's sample digest.
fn murmur3(data: &[u8]) -> Digest {
    const C1: u64 = 0x87c3_7b91_1142_53d5;
    const C2: u64 = 0x4cf5_ad43_2745_937f;
    let k1 = |k: u64| k.wrapping_mul(C1).rotate_left(31).wrapping_mul(C2);
    let k2 = |k: u64| k.wrapping_mul(C2).rotate_left(33).wrapping_mul(C1);
    let halves = |b: &[u8; 16]| {
        let v = u128::from_le_bytes(*b);
        (v as u64, (v >> 64) as u64)
    };
    let mix = |mut k: u64| {
        k = (k ^ (k >> 33)).wrapping_mul(0xff51_afd7_ed55_8ccd);
        k = (k ^ (k >> 33)).wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        k ^ (k >> 33)
    };
    let (mut h1, mut h2) = (0u64, 0u64);
    let (chunks, tail) = data.as_chunks::<16>();
    for chunk in chunks {
        let (a, b) = halves(chunk);
        h1 = (h1 ^ k1(a)).rotate_left(27).wrapping_add(h2);
        h1 = h1.wrapping_mul(5).wrapping_add(0x52dc_e729);
        h2 = (h2 ^ k2(b)).rotate_left(31).wrapping_add(h1);
        h2 = h2.wrapping_mul(5).wrapping_add(0x3849_5ab5);
    }
    let mut rest = [0u8; 16];
    rest[..tail.len()].copy_from_slice(tail);
    let (a, b) = halves(&rest);
    h1 ^= k1(a) ^ data.len() as u64;
    h2 ^= k2(b) ^ data.len() as u64;
    h1 = h1.wrapping_add(h2);
    h2 = h2.wrapping_add(h1);
    (h1, h2) = (mix(h1), mix(h2));
    h1 = h1.wrapping_add(h2);
    h2 = h2.wrapping_add(h1);
    (u128::from(h1) | u128::from(h2) << 64).to_le_bytes()
}

#[cfg(test)]
mod tests {
    use super::super::archive::Core;
    use super::super::{Kind, Shape, read_bytes, read_scene};
    use super::*;
    use crate::model::{Mesh, Morph, MorphChannel, MorphShape, WeightTrack};

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    /// Digests of samples in Blender's `animated-mesh.abc`.
    #[test]
    fn digests_are_the_ones_the_reference_library_writes() {
        for (data, digest) in [
            ("00", "b55cff6ee5ab10468335f878aa2d6251"),
            ("30", "80a346d5bedec92a095e873ce5e98d3a"),
            ("0300000003000000", "1171dea6747ab509fdaefbe74f7195af"),
            (
                "000000000200000001000000020000000300000001000000",
                "5b13251819f2ecb4522a84c7f50be86c",
            ),
        ] {
            assert_eq!(murmur3(&hex(data)).to_vec(), hex(digest), "{data}");
        }
    }

    fn object(name: &str, parent: Option<usize>, kind: AbcKind) -> AbcObject {
        AbcObject { name: name.into(), parent, visible: true, kind }
    }

    fn moved(x: f64) -> M4 {
        let mut m = IDENTITY;
        m[3][0] = x;
        m
    }

    /// A pentagon and a triangle with UVs per corner through indices.
    fn faces() -> AbcMesh {
        AbcMesh {
            positions: vec![vec![
                [0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.5, 1.5, 0.0],
                [1.0, 1.0, 0.0],
                [1.0, 0.0, 0.0],
                [2.0, 0.0, 0.0],
            ]],
            face_counts: vec![5, 3],
            face_indices: vec![0, 1, 2, 3, 4, 4, 3, 5],
            normals: vec![AbcParam {
                values: vec![[0.0, 0.0, 1.0]; 8],
                indices: None,
                scope: Scope::FaceVarying,
            }],
            uvs: Some(AbcParam {
                values: vec![[0.0, 0.0], [0.25, 1.0], [1.0, 0.5]],
                indices: Some(vec![0, 1, 2, 1, 0, 0, 1, 2]),
                scope: Scope::FaceVarying,
            }),
        }
    }

    #[test]
    fn a_scene_comes_back_as_it_was_written() {
        let camera = AbcCamera {
            focal_length: 35.0,
            horizontal_aperture_mm: 36.0,
            vertical_aperture_mm: 24.0,
            near: 0.1,
            far: 500.0,
        };
        let mut hidden = object("gehäuse", Some(1), AbcKind::Mesh(faces()));
        hidden.visible = false;
        let scene = AbcScene {
            objects: vec![
                object("root", None, AbcKind::Xform(vec![moved(1.0)])),
                object("arm", Some(0), AbcKind::Xform(vec![moved(2.0)])),
                object("plate", Some(1), AbcKind::Mesh(faces())),
                hidden,
                object("eye", Some(0), AbcKind::Camera(camera)),
            ],
            ..AbcScene::default()
        };
        let bytes = write_scene(&scene).unwrap();
        assert_eq!(bytes, write_scene(&scene).unwrap(), "the same bytes each time");
        let back = read_scene(&bytes).unwrap();
        assert_eq!(back.warnings, Vec::<String>::new());
        let find = |n: &str| back.objects.iter().find(|o| o.name == n).unwrap();
        assert_eq!(back.objects.len(), 5);
        assert_eq!(find("arm").kind, Kind::Xform);
        assert_eq!(find("plate").world[3], [3.0, 0.0, 0.0, 1.0]);
        assert!(find("plate").visible && !find("gehäuse").visible);
        let Shape::Mesh(data) = &find("plate").shape else { panic!("not a mesh") };
        let (want, normals) = (faces(), &data.normals.as_ref().unwrap());
        assert_eq!(data.positions, want.positions[0]);
        assert_eq!(data.face_counts, want.face_counts);
        assert_eq!(data.face_indices, want.face_indices);
        assert_eq!((&normals.values, normals.scope), (&want.normals[0].values, Scope::FaceVarying));
        let (uv, want) = (data.uvs.as_ref().unwrap(), want.uvs.unwrap());
        assert_eq!((&uv.values, &uv.indices, uv.scope), (&want.values, &want.indices, want.scope));
        assert_eq!(
            find("eye").shape,
            Shape::Camera {
                focal_length: 35.0,
                horizontal_aperture_mm: 36.0,
                near: 0.1,
                far: 500.0
            }
        );
        let model = read_bytes(&bytes).unwrap();
        assert_eq!((model.source_faces, model.meshes.len()), (2, 1));
    }

    /// Every frame's `.geom/P` (or `.xform/.vals`) of the first object `path` deep.
    fn samples(bytes: &[u8], depth: usize, compound: &str, name: &str) -> Vec<Vec<f64>> {
        let core = Core::open(bytes).unwrap();
        let mut group = core.top;
        for _ in 0..depth {
            group = core.ogawa.group(core.ogawa.child(group, 1).unwrap()).unwrap();
        }
        let props = core.compound(core.ogawa.child(group, 0).unwrap()).unwrap();
        let geom = core.sub(&props, compound).unwrap().unwrap();
        let n = geom.find(name).unwrap().1.samples;
        (0..n).map(|i| core.sample(&geom, name, i).unwrap().unwrap().floats().collect()).collect()
    }

    #[test]
    fn every_frame_comes_back_also_when_the_mesh_rests_at_times() {
        let base = faces();
        let at = |x: f32| base.positions[0].iter().map(|p| [p[0] + x, p[1], p[2]]).collect();
        // Rests, moves, rests in between, moves, rests at the end.
        let shifts = [0.0f32, 0.0, 1.0, 1.0, 0.0, 3.0, 3.0, 3.0];
        let mesh = AbcMesh {
            positions: shifts.iter().map(|x| at(*x)).collect(),
            normals: Vec::new(),
            ..base
        };
        let matrices: Vec<M4> = (0..shifts.len()).map(|i| moved(i as f64)).collect();
        let scene = AbcScene {
            objects: vec![
                object("mover", None, AbcKind::Xform(matrices)),
                object("cache", Some(0), AbcKind::Mesh(mesh.clone())),
            ],
            fps: 30.0,
            start: 2.0,
        };
        let bytes = write_scene(&scene).unwrap();
        let points = samples(&bytes, 2, ".geom", "P");
        assert_eq!(points.len(), shifts.len());
        for (got, want) in points.iter().zip(&mesh.positions) {
            assert!(got.iter().zip(want.as_flattened()).all(|(a, b)| *a == f64::from(*b)));
        }
        let moves = samples(&bytes, 1, ".xform", ".vals");
        assert!(moves.iter().enumerate().all(|(i, m)| m[12] == i as f64));
        let back = read_scene(&bytes).unwrap();
        let cache = &back.objects[1];
        assert_eq!((cache.samples, cache.topology_changes), (8, false));
        let timing = &back.time_samplings[cache.time_sampling];
        assert!((timing.rate().unwrap() - 30.0).abs() < 1e-9 && timing.start() == 2.0);
        // A mesh that never moves costs no more than one frame of it.
        let still = |frames: usize| {
            let positions = vec![at(0.0); frames];
            let rested = AbcMesh { positions, ..mesh.clone() };
            let objects = vec![object("still", None, AbcKind::Mesh(rested))];
            write_scene(&AbcScene { objects, ..AbcScene::default() }).unwrap()
        };
        let (one, eight) = (still(1), still(8));
        assert_eq!(samples(&eight, 1, ".geom", "P").len(), 8);
        let one_frame = 8 + 16 + mesh.positions[0].len() * 12;
        assert!(eight.len() - one.len() < one_frame, "{} and {} bytes", one.len(), eight.len());
    }

    fn quad() -> Mesh {
        Mesh {
            name: "a/b".into(),
            positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]],
            normals: vec![[0.0, 0.0, 1.0]; 4],
            uvs: vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
            indices: vec![0, 1, 2, 0, 2, 3],
            ..Mesh::default()
        }
    }

    #[test]
    fn a_model_comes_back_the_same_and_says_what_it_lost() {
        let model = Model {
            meshes: vec![quad(), quad()],
            materials: vec![Default::default()],
            ..Model::default()
        };
        let written = write_model(&model, None, 24.0).unwrap();
        assert_eq!(written.not_written.len(), 1, "{:?}", written.not_written);
        let back = read_bytes(&written.bytes).unwrap();
        // Two siblings cannot share a name, and a name cannot hold a slash.
        let names: Vec<_> = back.meshes.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["a_b", "a_b_1"]);
        for mesh in &back.meshes {
            assert_eq!(mesh, &Mesh { name: mesh.name.clone(), ..quad() });
        }
    }

    #[test]
    fn a_clip_is_baked_into_moving_points() {
        let shape = MorphShape {
            at: 1.0,
            indices: vec![2],
            positions: vec![[0.0, 2.0, 0.0]],
            normals: Vec::new(),
        };
        let mesh = Mesh { morphs: vec![Morph { channel: 0, shapes: vec![shape] }], ..quad() };
        let clip = Clip {
            name: "raise".into(),
            duration: 1.0,
            weights: vec![WeightTrack {
                channel: 0,
                times: vec![0.0, 1.0],
                weights: vec![0.0, 1.0],
            }],
            ..Clip::default()
        };
        let model = Model {
            meshes: vec![mesh],
            morph_channels: vec![MorphChannel { name: "up".into(), weight: 0.0 }],
            ..Model::default()
        };
        let written = write_model(&model, Some(&clip), 10.0).unwrap();
        let points = samples(&written.bytes, 2, ".geom", "P");
        assert_eq!(points.len(), 11);
        for (i, p) in points.iter().enumerate() {
            assert!((p[7] - (1.0 + 0.2 * i as f64)).abs() < 1e-5, "frame {i}: {}", p[7]);
        }
    }

    #[test]
    fn a_scene_that_does_not_hold_together_is_refused_by_name() {
        let mesh = |change: fn(&mut AbcMesh)| {
            let mut m = faces();
            change(&mut m);
            vec![object("plate", None, AbcKind::Mesh(m))]
        };
        let x = |n: usize| AbcKind::Xform(vec![IDENTITY; n]);
        for (objects, words) in [
            (mesh(|m| m.face_indices[0] = 6), "does not exist"),
            (mesh(|m| m.face_indices[0] = -1), "does not exist"),
            (mesh(|m| m.face_counts[0] = 4), "corners"),
            (mesh(|m| m.positions[0][1][1] = f32::NAN), "not finite"),
            (mesh(|m| m.positions.clear()), "no"),
            (mesh(|m| m.normals[0].values.truncate(3)), "normals"),
            (mesh(|m| m.uvs.as_mut().unwrap().values.truncate(1)), "UVs"),
            (vec![object("a", None, x(1)), object("a", None, x(1))], "same name"),
            (vec![object("a/b", None, x(1))], "contain /"),
            (vec![object("a", Some(0), x(1))], "earlier"),
            (vec![object("a", None, x(2)), object("b", None, x(3))], "frames"),
        ] {
            let error = write_scene(&AbcScene { objects, ..AbcScene::default() }).unwrap_err();
            assert!(error.0.contains(words), "{error} should say: {words}");
        }
        assert!(write_model(&Model::default(), None, 0.0).is_err());
        let empty = write_scene(&AbcScene::default()).unwrap();
        assert!(read_scene(&empty).unwrap().objects.is_empty());
    }
}
