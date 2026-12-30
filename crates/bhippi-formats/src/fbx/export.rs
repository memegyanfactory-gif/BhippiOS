//! From the viewer's [`Model`] to an [`FbxScene`] the writer can write.
//!
//! The model is flat: triangle meshes already placed in the world, bones
//! with world transforms, clips sampled per bone. What becomes what:
//!
//! - Each bone is a node (a skeleton joint or an empty), under its parent
//!   bone, with the model's root conversion folded into its transform.
//! - Each mesh is its own `Geometry` with one control point per vertex and
//!   its triangles, normals and UVs per control point, on a node of its own
//!   at the scene's top. A mesh that follows one bone rigidly hangs under
//!   that bone's node instead. A skinned mesh gets a skin with a cluster
//!   per joint.
//! - Materials become Phong materials; a material's colour texture is
//!   embedded (decoded pixels as PNG, or the file's own bytes), or named by
//!   its file when the model only has a path.
//! - Clips become animation stacks: each moving bone's transform relative
//!   to its parent as translation, Euler rotation and scale keys at the
//!   clip's own key times.
//!
//! The scene is in metres, right-handed, Y up (the model's own space), so
//! reading the file back places everything where the model had it. What
//! the model holds and FBX output does not get (blend shapes and their
//! weight animation, sheared transforms, skins that do not fit) is listed
//! in the returned notes.

use super::anim::invert;
use super::scene::{IDENTITY, M4, apply, mul};
use super::write::{
    FbxChannel, FbxClip, FbxCluster, FbxInherit, FbxLayer, FbxMapping, FbxMaterial, FbxMesh,
    FbxNode, FbxNodeKind, FbxProperty, FbxScene, FbxSkin, FbxTexture, FbxTextureSlot, FbxUvSet,
    FbxVersion, WriteError, node_matrix, write_scene,
};
use crate::model::{Clip, Mesh, Model, Skin, TextureSource, Track};
use crate::pose;

/// A written file and what was left out of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Written {
    pub bytes: Vec<u8>,
    /// What the model holds that the file does not, in words. Empty when
    /// everything was written.
    pub not_written: Vec<String>,
}

/// Writes a model as a binary FBX file.
pub fn write_model(model: &Model, version: FbxVersion) -> Result<Written, WriteError> {
    let (scene, not_written) = scene_from_model(model);
    Ok(Written { bytes: write_scene(&scene, version)?, not_written })
}

/// The model as an FBX scene, and notes on what could not be carried over.
pub fn scene_from_model(model: &Model) -> (FbxScene, Vec<String>) {
    // Every bone first takes everything from its parent. Those that would
    // need shear that way (a turned child of an unevenly scaled parent, as
    // FBX's and Maya's "scale compensation" gives) are then written as not
    // taking over their parent's scale, which is what such files hold.
    // A bone that still shears then needs its parent written that way too
    // (a chain of such joints), so a few rounds; the round with the fewest
    // sheared bones is kept.
    let mut compensate = vec![false; model.bones.len()];
    let mut best: Option<(usize, FbxScene, Vec<String>)> = None;
    for _ in 0..8 {
        let (scene, notes, sheared) = build(model, &compensate);
        let count = sheared.iter().filter(|&&s| s).count();
        if best.as_ref().is_none_or(|b| count < b.0) {
            best = Some((count, scene, notes));
        }
        let mut next = compensate.clone();
        for (bone, _) in sheared.iter().enumerate().filter(|(_, s)| **s) {
            let parent = model.bones[bone].parent.filter(|&p| p < bone);
            match parent {
                Some(_) if !compensate[bone] => next[bone] = true,
                Some(p) => next[p] = true,
                None => {}
            }
        }
        if count == 0 || next == compensate {
            break;
        }
        compensate = next;
    }
    let (_, scene, notes) = best.expect("at least one round");
    (scene, notes)
}

/// The scene with the bones marked in `compensate` not taking over their
/// parent's scale; also which bones could not be written without shear.
fn build(model: &Model, compensate: &[bool]) -> (FbxScene, Vec<String>, Vec<bool>) {
    let mut notes = Vec::new();
    let mut scene = FbxScene::default();
    // Bones' parents as the model's own rules read them (parents first).
    let parents: Vec<Option<usize>> =
        model.bones.iter().enumerate().map(|(i, b)| b.parent.filter(|&p| p < i)).collect();
    let rig = Rig { parents: &parents, compensate };
    let mut sheared = vec![false; model.bones.len()];

    // Bones → nodes, in the same order (node n is bone n).
    let rest = worlds(model, None, 0.0);
    let rest_locals = rig.locals(&rest, None);
    for (i, bone) in model.bones.iter().enumerate() {
        let local = &rest_locals[i];
        if !local.exact {
            sheared[i] = true;
            notes.push(format!(
                "bone {}: its transform has shear, written as the nearest translation, rotation and scale",
                bone.name
            ));
        }
        scene.nodes.push(FbxNode {
            name: bone.name.clone(),
            parent: parents[i],
            translation: local.t,
            rotation: local.r,
            scale: local.s,
            inherit: if compensate[i] && parents[i].is_some() {
                FbxInherit::NoParentScale
            } else {
                FbxInherit::Full
            },
            kind: if bone.joint { FbxNodeKind::Bone } else { FbxNodeKind::Null },
            materials: Vec::new(),
        });
    }

    // Materials, and the textures they use.
    let mut texture_of_slot: Vec<Option<usize>> = vec![None; model.textures.len()];
    for material in &model.materials {
        let mut textures = Vec::new();
        if let Some(slot) = material.base_color_texture.filter(|&s| s < model.textures.len()) {
            let known = texture_of_slot.get(slot).copied().flatten();
            let index = known.or_else(|| {
                let t = texture(model, slot, &material.name, &mut notes)?;
                scene.textures.push(t);
                texture_of_slot[slot] = Some(scene.textures.len() - 1);
                texture_of_slot[slot]
            });
            if let Some(texture) = index {
                textures.push(FbxTextureSlot { property: "DiffuseColor".into(), texture });
            }
        }
        let r = f64::from(material.roughness).clamp(1e-3, 1.0);
        scene.materials.push(FbxMaterial {
            name: material.name.clone(),
            diffuse: [0, 1, 2].map(|i| f64::from(material.base_color[i])),
            emissive: material.emissive.map(f64::from),
            opacity: f64::from(material.base_color[3]),
            // The reverse of the reader's roughness from the Phong exponent.
            shininess: 2.0 / (r * r) - 2.0,
            metallic: f64::from(material.metallic),
            textures,
        });
    }
    let unused = model
        .textures
        .iter()
        .enumerate()
        .filter(|(slot, _)| !model.materials.iter().any(|m| m.base_color_texture == Some(*slot)))
        .count();
    if unused > 0 {
        notes.push(format!("{unused} textures no material uses were not written"));
    }

    // Meshes.
    let mut with_morphs = 0;
    for mesh in &model.meshes {
        if !mesh.morphs.is_empty() {
            with_morphs += 1;
        }
        add_mesh(model, mesh, &rest, &mut scene, &mut notes);
    }
    if with_morphs > 0 || !model.morph_channels.is_empty() {
        notes.push(format!(
            "blend shapes were not written ({} channels on {with_morphs} meshes)",
            model.morph_channels.len()
        ));
    }

    // Clips.
    for clip in &model.clips {
        if !clip.weights.is_empty() {
            notes.push(format!(
                "clip {}: {} blend-shape weight tracks were not written",
                clip.name,
                clip.weights.len()
            ));
        }
        scene.clips.push(clip_of(model, clip, &rig, &rest_locals, &mut sheared, &mut notes));
    }
    (scene, notes, sheared)
}

/// Every bone's world transform (the model's root applied), in doubles.
fn worlds(model: &Model, clip: Option<&Clip>, time: f32) -> Vec<M4> {
    pose::bone_worlds(model, clip, time).iter().map(|m| m.map(|c| c.map(f64::from))).collect()
}

/// A bone's transform under its parent, as a node holds it.
#[derive(Debug, Clone, Copy)]
struct Local {
    t: [f64; 3],
    r: [f64; 3],
    s: [f64; 3],
    /// Whether these give the bone's world transform back (false: shear,
    /// or a parent squashed flat).
    exact: bool,
}

/// How bones hang together when written.
struct Rig<'a> {
    parents: &'a [Option<usize>],
    /// Bones written as not taking over their parent's scale.
    compensate: &'a [bool],
}

impl Rig<'_> {
    /// Every bone's node transform for the pose `worlds`. `before`: the
    /// transforms a moment earlier (or at rest), kept for a bone whose
    /// parent is squashed flat (nothing can be told about it then).
    fn locals(&self, worlds: &[M4], before: Option<&[Local]>) -> Vec<Local> {
        let mut out: Vec<Local> = Vec::with_capacity(worlds.len());
        for (bone, world) in worlds.iter().enumerate() {
            let Some(parent) = self.parents[bone] else {
                out.push(local(world));
                continue;
            };
            let parent_world = &worlds[parent];
            let size = parent_world.iter().take(3).flatten().fold(0.0f64, |a, v| a.max(v.abs()));
            let volume = det3(parent_world).abs();
            if volume.is_nan() || volume <= 1e-12 * size.powi(3) {
                let kept = before.map_or_else(|| local(world), |b| b[bone]);
                out.push(Local { exact: before.is_some(), ..kept });
                continue;
            }
            let mut relative = mul(&invert(parent_world), world);
            if !self.compensate[bone] {
                out.push(local(&relative));
                continue;
            }
            // Under the parent without its own scale; the translation
            // stays in the parent's scaled space.
            let scale = out[parent].s;
            for column in &mut relative {
                for (v, s) in column.iter_mut().zip(scale) {
                    *v *= s;
                }
            }
            let mut l = local(&relative);
            for (t, s) in l.t.iter_mut().zip(scale) {
                if s.abs() > 1e-300 {
                    *t /= s;
                } else {
                    l.exact &= *t == 0.0;
                    *t = 0.0;
                }
            }
            out.push(l);
        }
        out
    }
}

fn local(m: &M4) -> Local {
    let (t, r, s, exact) = decompose(m);
    Local { t, r, s, exact }
}

/// A matrix as translation, Euler angles (degrees, X first) and scale, and
/// whether those give the matrix back (false: it has shear).
pub(super) fn decompose(m: &M4) -> ([f64; 3], [f64; 3], [f64; 3], bool) {
    let t = [m[3][0], m[3][1], m[3][2]];
    let column = |c: usize| [m[c][0], m[c][1], m[c][2]];
    let mut s = [length(column(0)), length(column(1)), length(column(2))];
    let size = s.iter().fold(0.0f64, |a, v| a.max(*v));
    // The rotation's columns; an axis squashed to nothing gets the
    // direction square to the other two.
    let flat = |c: usize| s[c].is_nan() || s[c] <= 1e-12 * size;
    let mut r = [0, 1, 2].map(|c| if flat(c) { [0.0; 3] } else { column(c).map(|v| v / s[c]) });
    match [flat(0), flat(1), flat(2)] {
        [false, false, false] => {
            // A mirrored transform: one axis points the other way.
            if det3(m) < 0.0 {
                s[0] = -s[0];
                r[0] = r[0].map(|v| -v);
            }
        }
        [true, true, true] => r = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        flats => {
            // One left: any two square to it. Two left: their cross product.
            let kept: Vec<usize> = (0..3).filter(|&c| !flats[c]).collect();
            if let [only] = kept[..] {
                let least = (0..3)
                    .min_by(|&i, &j| r[only][i].abs().total_cmp(&r[only][j].abs()))
                    .unwrap_or(0);
                let mut axis = [0.0; 3];
                axis[least] = 1.0;
                let side = cross(r[only], axis);
                r[(only + 1) % 3] = side.map(|v| v / length(side));
                r[(only + 2) % 3] = cross(r[only], r[(only + 1) % 3]);
            } else {
                let gone = (0..3).find(|&c| flats[c]).unwrap_or(0);
                let made = cross(r[(gone + 1) % 3], r[(gone + 2) % 3]);
                let len = length(made);
                r[gone] = if len > 0.0 { made.map(|v| v / len) } else { [0.0; 3] };
            }
            for c in 0..3 {
                if flats[c] {
                    s[c] = 0.0;
                }
            }
        }
    }
    let sy = (-r[0][2]).clamp(-1.0, 1.0);
    let (x, y, z) = if sy.abs() > 0.999_999_9 {
        // Looking straight up or down: X and Z turn about one axis; all of it goes to X.
        ((-r[2][1]).atan2(r[1][1]), sy.asin(), 0.0)
    } else {
        (r[1][2].atan2(r[2][2]), sy.asin(), r[0][1].atan2(r[0][0]))
    };
    let rotation = [x.to_degrees(), y.to_degrees(), z.to_degrees()];
    let back = node_matrix(t, rotation, s);
    let exact = m
        .iter()
        .zip(&back)
        .take(3)
        .flat_map(|(a, b)| a.iter().zip(b))
        .all(|(a, b)| (a - b).abs() <= 1e-4 * size.max(1e-12));
    (t, rotation, s, exact)
}

/// The same rotation as `r` written closest to `prev` (angles in degrees):
/// whole turns added per axis, or the other way to write it (X and Z half
/// a turn on, Y mirrored), so keys do not jump between equal rotations.
fn near(prev: [f64; 3], r: [f64; 3]) -> [f64; 3] {
    let wrap = |v: [f64; 3]| [0, 1, 2].map(|i| v[i] + ((prev[i] - v[i]) / 360.0).round() * 360.0);
    let gap = |v: &[f64; 3]| (0..3).map(|i| (v[i] - prev[i]).abs()).sum::<f64>();
    let a = wrap(r);
    let b = wrap([r[0] + 180.0, 180.0 - r[1], r[2] + 180.0]);
    if gap(&b) < gap(&a) { b } else { a }
}

fn det3(m: &M4) -> f64 {
    m[0][0] * (m[1][1] * m[2][2] - m[2][1] * m[1][2])
        - m[1][0] * (m[0][1] * m[2][2] - m[2][1] * m[0][2])
        + m[2][0] * (m[0][1] * m[1][2] - m[1][1] * m[0][2])
}

fn point(p: [f32; 3]) -> [f64; 3] {
    p.map(f64::from)
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn length(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

/// The eigenvalues (largest first) and unit eigenvectors of a symmetric
/// 3×3 matrix, by Jacobi rotations.
fn eigen_symmetric(mut a: [[f64; 3]; 3]) -> ([f64; 3], [[f64; 3]; 3]) {
    // Columns of `v` are the eigenvectors.
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..40 {
        let off = a[0][1] * a[0][1] + a[0][2] * a[0][2] + a[1][2] * a[1][2];
        let diagonal = a[0][0] * a[0][0] + a[1][1] * a[1][1] + a[2][2] * a[2][2];
        if off <= 1e-30 * diagonal || off == 0.0 {
            break;
        }
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if a[p][q] == 0.0 {
                continue;
            }
            let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
            let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
            let c = 1.0 / (t * t + 1.0).sqrt();
            let s = t * c;
            for row in &mut a {
                (row[p], row[q]) = (c * row[p] - s * row[q], s * row[p] + c * row[q]);
            }
            let (rp, rq) = (a[p], a[q]);
            for k in 0..3 {
                a[p][k] = c * rp[k] - s * rq[k];
                a[q][k] = s * rp[k] + c * rq[k];
            }
            for row in &mut v {
                (row[p], row[q]) = (c * row[p] - s * row[q], s * row[p] + c * row[q]);
            }
        }
    }
    let mut order = [0, 1, 2];
    order.sort_by(|&i, &j| a[j][j].total_cmp(&a[i][i]));
    (order.map(|i| a[i][i]), order.map(|i| [v[0][i], v[1][i], v[2][i]]))
}

/// The affine transform taking each `from` point to its `to` point (least
/// squares), when one fits all of them and can be undone. Points that lie
/// in a plane, on a line or in one spot pin down only part of it; the rest
/// is filled in without stretch (the plane's normal goes to the image's
/// normal). `None` for shapes that are not an affine image of each other.
fn fit_affine(from: &[[f32; 3]], to: &[[f32; 3]]) -> Option<M4> {
    if from.len() != to.len() || from.is_empty() {
        return None;
    }
    if from == to {
        return Some(IDENTITY);
    }
    let n = from.len() as f64;
    let mean = |list: &[[f32; 3]]| {
        let mut c = [0.0; 3];
        for p in list {
            for k in 0..3 {
                c[k] += f64::from(p[k]) / n;
            }
        }
        c
    };
    let (centre_from, centre_to) = (mean(from), mean(to));
    if centre_from.iter().chain(&centre_to).any(|v| !v.is_finite()) {
        return None;
    }
    // Covariance of `from`, and of `to` against `from`.
    let mut cov = [[0.0f64; 3]; 3];
    let mut both = [[0.0f64; 3]; 3];
    for (b, p) in from.iter().zip(to) {
        let db = [0, 1, 2].map(|k| f64::from(b[k]) - centre_from[k]);
        let dp = [0, 1, 2].map(|k| f64::from(p[k]) - centre_to[k]);
        for i in 0..3 {
            for j in 0..3 {
                cov[i][j] += db[i] * db[j] / n;
                both[i][j] += dp[i] * db[j] / n;
            }
        }
    }
    // Along each direction the points spread in, the transform is known.
    let (spread, axes) = eigen_symmetric(cov);
    let rank = spread.iter().filter(|&&l| l > 0.0 && l > 1e-10 * spread[0]).count();
    let image = |i: usize| {
        [0, 1, 2].map(|r| (0..3).map(|c| both[r][c] * axes[i][c]).sum::<f64>() / spread[i])
    };
    let handed =
        if cross(axes[0], axes[1]).iter().zip(&axes[2]).map(|(a, b)| a * b).sum::<f64>() < 0.0 {
            -1.0
        } else {
            1.0
        };
    let images: [[f64; 3]; 3] = match rank {
        3 => [image(0), image(1), image(2)],
        2 => {
            let (a0, a1) = (image(0), image(1));
            let normal = cross(a0, a1);
            let area = length(normal);
            if area.is_nan() || area <= 0.0 {
                return None;
            }
            let k = handed * area.sqrt() / area;
            [a0, a1, normal.map(|v| v * k)]
        }
        1 => {
            let a0 = image(0);
            let size = length(a0);
            if size.is_nan() || size <= 0.0 {
                return None;
            }
            // Any two directions square to the image, as long as the line itself.
            let along = a0.map(|v| v / size);
            let least = (0..3).min_by(|&i, &j| along[i].abs().total_cmp(&along[j].abs()))?;
            let mut axis = [0.0; 3];
            axis[least] = 1.0;
            let side = cross(along, axis);
            let side = side.map(|v| v / length(side));
            let third = cross(along, side);
            [a0, side.map(|v| v * size), third.map(|v| v * size * handed)]
        }
        _ => axes,
    };
    // The linear part is Σ imageᵢ · axisᵢᵀ.
    let mut m = IDENTITY;
    for c in 0..3 {
        for r in 0..3 {
            m[c][r] = (0..3).map(|i| images[i][r] * axes[i][c]).sum();
        }
    }
    for r in 0..3 {
        m[3][r] = centre_to[r] - (0..3).map(|c| m[c][r] * centre_from[c]).sum::<f64>();
    }
    let extent = to
        .iter()
        .flat_map(|p| p.iter().map(|v| f64::from(v.abs())))
        .fold(0.0f64, f64::max)
        .max(1e-9);
    let fits = from.iter().zip(to).all(|(b, p)| {
        let got = apply(&m, point(*b));
        (0..3).all(|k| (got[k] - f64::from(p[k])).abs() <= 1e-4 * extent)
    });
    let scale = m.iter().take(3).flatten().fold(0.0f64, |a, v| a.max(v.abs()));
    (fits && det3(&m).abs() > 1e-9 * scale.powi(3)).then_some(m)
}

/// A direction's normal at the other end of `m`: `mᵀ · n`, normalised
/// (the reverse of placing a normal with `m`'s inverse transpose).
fn normal_back(m: &M4, n: [f32; 3]) -> [f64; 3] {
    let n = point(n);
    let v = [0, 1, 2].map(|c| m[c][0] * n[0] + m[c][1] * n[1] + m[c][2] * n[2]);
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 1e-300 { [v[0] / len, v[1] / len, v[2] / len] } else { [0.0, 1.0, 0.0] }
}

/// Whether a skin's lists fit its mesh and the model's bones.
fn skin_fits(model: &Model, mesh: &Mesh, skin: &Skin) -> bool {
    let n = mesh.positions.len();
    skin.joints.len() == n
        && skin.weights.len() == n
        && skin.bind_positions.len() == n
        && !skin.bones.is_empty()
        && skin.bones.len() == skin.inverse_bind.len()
        && skin.bones.iter().all(|&b| b < model.bones.len())
        && skin.joints.iter().flatten().all(|&j| usize::from(j) < skin.bones.len())
        && (skin.dual_quaternion.is_empty() || skin.dual_quaternion.len() == n)
}

/// One model mesh as a geometry and its node.
fn add_mesh(
    model: &Model,
    mesh: &Mesh,
    rest: &[M4],
    scene: &mut FbxScene,
    notes: &mut Vec<String>,
) {
    let n = mesh.positions.len();
    let mut out = FbxMesh { name: mesh.name.clone(), ..FbxMesh::default() };
    let mut node = FbxNode {
        name: mesh.name.clone(),
        kind: FbxNodeKind::Mesh(scene.meshes.len()),
        materials: mesh.material.filter(|&m| m < model.materials.len()).into_iter().collect(),
        ..FbxNode::default()
    };
    let mut triangles: Vec<[u32; 3]> = mesh
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|t| t.iter().all(|&i| (i as usize) < n))
        .copied()
        .collect();
    if triangles.len() * 3 != mesh.indices.len() {
        notes.push(format!(
            "mesh {}: {} faces with bad vertex numbers were not written",
            mesh.name,
            mesh.indices.len().div_ceil(3) - triangles.len()
        ));
    }
    let mut positions: Vec<[f64; 3]> = mesh.positions.iter().map(|&p| point(p)).collect();
    let mut normals: Option<Vec<[f64; 3]>> = (mesh.normals.len() == n && n > 0)
        .then(|| mesh.normals.iter().map(|&p| point(p)).collect());

    let skin = mesh.skin.as_ref();
    if skin.is_some_and(|s| !skin_fits(model, mesh, s)) {
        notes.push(format!("mesh {}: its skin does not fit and was not written", mesh.name));
    }
    match skin.filter(|s| skin_fits(model, mesh, s)) {
        // Follows one bone rigidly: its geometry in that bone's space, on
        // a node under the bone.
        Some(skin) if !skin.skinned && skin.bones.len() == 1 => {
            let bone = skin.bones[0];
            let to_bone: M4 = skin.inverse_bind[0].map(|c| c.map(f64::from));
            positions = skin.bind_positions.iter().map(|&p| apply(&to_bone, point(p))).collect();
            if let Some(list) = &mut normals {
                // From the world back into the bone's space.
                let bone_world = rest[bone];
                for (slot, &world) in list.iter_mut().zip(&mesh.normals) {
                    *slot = normal_back(&bone_world, world);
                }
            }
            // A mirrored placement turns the triangles around when read;
            // write them the other way round so they come back as they are.
            if det3(&rest[bone]) < 0.0 {
                for t in &mut triangles {
                    t.swap(1, 2);
                }
            }
            node.parent = Some(bone);
        }
        Some(skin) => {
            // The vertices stay where the model shows them; each joint's
            // bind matrix is taken through the transform from bind space
            // to there. Without such a transform the mesh is written in
            // bind space (it still poses the same).
            let to_shown = fit_affine(&skin.bind_positions, &mesh.positions);
            let from_shown = match &to_shown {
                Some(m) => invert(m),
                None => {
                    notes.push(format!(
                        "mesh {}: written in its skin's bind space (its rest shape is not that space moved as a whole)",
                        mesh.name
                    ));
                    positions = skin.bind_positions.iter().map(|&p| point(p)).collect();
                    normals = (skin.bind_normals.len() == n)
                        .then(|| skin.bind_normals.iter().map(|&p| point(p)).collect());
                    IDENTITY
                }
            };
            let mut clusters: Vec<FbxCluster> = skin
                .bones
                .iter()
                .zip(&skin.inverse_bind)
                .map(|(&bone, ib)| {
                    let transform = mul(&ib.map(|c| c.map(f64::from)), &from_shown);
                    FbxCluster {
                        node: bone,
                        indices: Vec::new(),
                        weights: Vec::new(),
                        transform,
                        transform_link: invert(&transform),
                    }
                })
                .collect();
            for (v, (joints, weights)) in skin.joints.iter().zip(&skin.weights).enumerate() {
                for (&j, &w) in joints.iter().zip(weights) {
                    if w > 0.0 && w.is_finite() {
                        let c = &mut clusters[usize::from(j)];
                        // One vertex, one weight per joint (repeats add up).
                        if c.indices.last() == Some(&(v as u32)) {
                            *c.weights.last_mut().expect("same length") += f64::from(w);
                        } else {
                            c.indices.push(v as u32);
                            c.weights.push(f64::from(w));
                        }
                    }
                }
            }
            out.skin = Some(FbxSkin {
                clusters,
                dual_quaternion: skin.dual_quaternion.iter().map(|&w| f64::from(w)).collect(),
            });
        }
        None => {}
    }

    out.positions = positions;
    out.polygon_vertices = triangles.iter().flatten().copied().collect();
    out.polygon_sizes = vec![3; triangles.len()];
    out.normals =
        normals.map(|values| FbxLayer { values, indices: None, mapping: FbxMapping::ByVertex });
    if mesh.uvs.len() == n && n > 0 {
        // Only the colour picture is written: they are its own.
        let material = mesh.material.and_then(|m| model.materials.get(m));
        let often = material.map_or(1.0, |m| f64::from(m.base_color_uv));
        let tiles = material.is_some_and(|m| m.tiled) && mesh.uvs2.len() == n;
        let uvs = if tiles { &mesh.uvs2 } else { &mesh.uvs };
        out.uv_sets.push(FbxUvSet {
            name: "UVMap".into(),
            uvs: FbxLayer {
                // FBX's V runs upwards.
                values: uvs
                    .iter()
                    .map(|uv| uv.map(|v| f64::from(v) * often))
                    .map(|[u, v]| [u, 1.0 - v])
                    .collect(),
                indices: None,
                mapping: FbxMapping::ByVertex,
            },
        });
    }
    scene.meshes.push(out);
    scene.nodes.push(node);
}

/// A model texture as an FBX texture: the file it came from, or its image
/// embedded.
fn texture(
    model: &Model,
    slot: usize,
    material: &str,
    notes: &mut Vec<String>,
) -> Option<FbxTexture> {
    let pending = model.pending_textures.iter().find(|p| p.slot == slot);
    let name = match pending {
        Some(p) if !p.label.is_empty() => p.label.clone(),
        _ => format!("texture_{slot}"),
    };
    match pending.map(|p| &p.source) {
        Some(TextureSource::Files(files)) => {
            let Some(file) = files.first() else {
                notes.push(format!(
                    "material {material}: its texture has no file and was not written"
                ));
                return None;
            };
            let relative =
                file.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
            Some(FbxTexture {
                name,
                file_name: file.to_string_lossy().into_owned(),
                relative_file_name: relative,
                content: Vec::new(),
            })
        }
        Some(TextureSource::Bytes(bytes)) => {
            let ext = if bytes.starts_with(b"\x89PNG") {
                "png"
            } else if bytes.starts_with(&[0xff, 0xd8]) {
                "jpg"
            } else {
                "bin"
            };
            let file = format!("texture_{slot}.{ext}");
            Some(FbxTexture {
                name,
                file_name: file.clone(),
                relative_file_name: file,
                content: bytes.clone(),
            })
        }
        None => {
            let t = model.textures.get(slot)?;
            let mut png = Vec::new();
            let encoded = image::ImageEncoder::write_image(
                image::codecs::png::PngEncoder::new(&mut png),
                &t.rgba,
                t.width,
                t.height,
                image::ExtendedColorType::Rgba8,
            );
            if t.rgba.len() != t.width as usize * t.height as usize * 4 || encoded.is_err() {
                notes.push(format!(
                    "material {material}: its texture could not be encoded and was not written"
                ));
                return None;
            }
            let file = format!("texture_{slot}.png");
            Some(FbxTexture {
                name,
                file_name: file.clone(),
                relative_file_name: file,
                content: png,
            })
        }
    }
}

/// A clip as keys on the nodes of the bones it moves.
fn clip_of(
    model: &Model,
    clip: &Clip,
    rig: &Rig,
    rest: &[Local],
    sheared: &mut [bool],
    notes: &mut Vec<String>,
) -> FbxClip {
    let bones = model.bones.len();
    let parents = rig.parents;
    // Only tracks that hold together (the model's own rule).
    let usable = |t: &Track| {
        t.bone < bones
            && !t.times.is_empty()
            && t.times.iter().all(|x| x.is_finite())
            && t.translation.len() == t.times.len()
            && t.rotation.len() == t.times.len()
            && t.scale.len() == t.times.len()
            && (t.matrices.is_empty() || t.matrices.len() == t.times.len())
    };
    let clean = Clip {
        name: clip.name.clone(),
        duration: clip.duration,
        tracks: clip.tracks.iter().filter(|t| usable(t)).cloned().collect(),
        weights: Vec::new(),
    };
    if clean.tracks.len() != clip.tracks.len() {
        notes.push(format!(
            "clip {}: {} tracks that do not fit were not written",
            clip.name,
            clip.tracks.len() - clean.tracks.len()
        ));
    }
    let duration = if clip.duration.is_finite() { f64::from(clip.duration.max(0.0)) } else { 0.0 };
    let mut out = FbxClip { name: clip.name.clone(), duration, channels: Vec::new() };
    // The track of each bone (the last one counts, as when posing).
    let mut track_of: Vec<Option<&Track>> = vec![None; bones];
    for t in &clean.tracks {
        track_of[t.bone] = Some(t);
    }
    // A bone's world moves with its own track, or its parent's when it
    // inherits; its transform under its parent node changes when either
    // does and it is not simply carried along.
    let mut world_moves = vec![false; bones];
    let mut keyed = vec![false; bones];
    for b in 0..bones {
        let parent_moves = parents[b].is_some_and(|p| world_moves[p]);
        let inherits = model.bones[b].inherit && parents[b].is_some();
        world_moves[b] = track_of[b].is_some() || (inherits && parent_moves);
        keyed[b] = track_of[b].is_some() || (!inherits && parent_moves);
    }
    if !keyed.contains(&true) {
        return out;
    }
    // Every key time of the clip, in order.
    let mut times: Vec<f32> = clean.tracks.iter().flat_map(|t| t.times.iter().copied()).collect();
    times.sort_by(f32::total_cmp);
    times.dedup();
    struct Keys {
        bone: usize,
        cursor: usize,
        times: Vec<f64>,
        t: Vec<[f64; 3]>,
        r: Vec<[f64; 3]>,
        s: Vec<[f64; 3]>,
    }
    let mut keys: Vec<Keys> = (0..bones)
        .filter(|&b| keyed[b])
        .map(|bone| Keys {
            bone,
            cursor: 0,
            times: Vec::new(),
            t: Vec::new(),
            r: Vec::new(),
            s: Vec::new(),
        })
        .collect();
    let mut before: Vec<Local> = rest.to_vec();
    let mut clip_sheared = vec![false; bones];
    for &time in &times {
        let posed = rig.locals(&worlds(model, Some(&clean), time), Some(&before));
        for k in &mut keys {
            // A bone with its own track is keyed at that track's times;
            // one that only follows is keyed at every time.
            if let Some(track) = track_of[k.bone] {
                while k.cursor < track.times.len() && track.times[k.cursor] < time {
                    k.cursor += 1;
                }
                if track.times.get(k.cursor) != Some(&time) {
                    continue;
                }
                k.cursor += 1;
            }
            let l = &posed[k.bone];
            clip_sheared[k.bone] |= !l.exact;
            k.times.push(f64::from(time));
            k.t.push(l.t);
            k.r.push(k.r.last().map_or(l.r, |&prev| near(prev, l.r)));
            k.s.push(l.s);
        }
        before = posed;
    }
    for k in keys {
        for (property, values) in [
            (FbxProperty::Translation, k.t),
            (FbxProperty::Rotation, k.r),
            (FbxProperty::Scale, k.s),
        ] {
            out.channels.push(FbxChannel {
                node: k.bone,
                property,
                times: k.times.clone(),
                values,
            });
        }
    }
    let count = clip_sheared.iter().filter(|&&s| s).count();
    if count > 0 {
        notes.push(format!(
            "clip {}: {count} bones move with shear, written as the nearest translation, rotation and scale",
            clip.name
        ));
    }
    for (all, here) in sheared.iter_mut().zip(clip_sheared) {
        *all |= here;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The transform from bind space to the shown shape is found for a
    /// solid, a flat and a straight set of points, and refused for shapes
    /// that are not each other's image.
    #[test]
    fn affine_fit_handles_solid_flat_and_straight_points() {
        let m = node_matrix([1.0, -2.0, 0.5], [20.0, -35.0, 80.0], [0.01, 0.01, 0.01]);
        let image = |list: &[[f32; 3]]| -> Vec<[f32; 3]> {
            list.iter().map(|&p| apply(&m, point(p)).map(|v| v as f32)).collect()
        };
        let solid: Vec<[f32; 3]> = vec![
            [0.0, 0.0, 0.0],
            [40.0, 0.0, 0.0],
            [0.0, 30.0, 0.0],
            [5.0, 5.0, 20.0],
            [9.0, 1.0, 3.0],
        ];
        let flat: Vec<[f32; 3]> =
            vec![[0.0, 0.0, 7.0], [40.0, 0.0, 7.0], [0.0, 30.0, 7.0], [25.0, 15.0, 7.0]];
        let line: Vec<[f32; 3]> = vec![[1.0, 1.0, 1.0], [3.0, 3.0, 3.0], [10.0, 10.0, 10.0]];
        let spot: Vec<[f32; 3]> = vec![[4.0, 5.0, 6.0]; 3];
        for points in [&solid, &flat, &line, &spot] {
            let to = image(points);
            let found = fit_affine(points, &to).expect("a transform");
            for (p, q) in points.iter().zip(&to) {
                let got = apply(&found, point(*p));
                for k in 0..3 {
                    assert!((got[k] - f64::from(q[k])).abs() < 1e-5, "{got:?} != {q:?}");
                }
            }
            // It can be undone without blowing up: no direction is squashed.
            let size = det3(&found).abs().cbrt();
            assert!(size > 0.005 && size < 2.0, "{size}");
        }
        assert_eq!(fit_affine(&solid, &solid), Some(IDENTITY));
        // The solid alone is found exactly.
        let found = fit_affine(&solid, &image(&solid)).unwrap();
        for c in 0..4 {
            for r in 0..3 {
                assert!((found[c][r] - m[c][r]).abs() < 1e-6, "{found:?} != {m:?}");
            }
        }
        // A bent copy is no affine image.
        let mut bent = image(&solid);
        bent[3][1] += 0.2;
        assert_eq!(fit_affine(&solid, &bent), None);
    }

    #[test]
    fn eigenvectors_of_a_symmetric_matrix() {
        let a = [[4.0, 1.0, 0.5], [1.0, 3.0, 0.2], [0.5, 0.2, 1.0]];
        let (values, vectors) = eigen_symmetric(a);
        assert!(values[0] >= values[1] && values[1] >= values[2]);
        for (l, v) in values.iter().zip(&vectors) {
            for r in 0..3 {
                let av: f64 = (0..3).map(|c| a[r][c] * v[c]).sum();
                assert!((av - l * v[r]).abs() < 1e-12);
            }
            assert!((length(*v) - 1.0).abs() < 1e-12);
        }
    }

    /// Angles keep close to the key before, whichever way the same
    /// rotation can be written.
    #[test]
    fn rotations_stay_near_the_key_before() {
        assert_eq!(near([0.0, 0.0, 170.0], [0.0, 0.0, -175.0]), [0.0, 0.0, 185.0]);
        assert_eq!(near([350.0, 10.0, 0.0], [5.0, 12.0, 1.0]), [365.0, 12.0, 1.0]);
        // The other way to write it: X and Z half a turn on, Y mirrored.
        let other = near([10.0, 85.0, 20.0], [-170.0, 92.0, -160.0]);
        assert_eq!(other, [10.0, 88.0, 20.0]);
        for (a, b) in [([-170.0, 92.0, -160.0], other)] {
            let (x, y) = (node_matrix([0.0; 3], a, [1.0; 3]), node_matrix([0.0; 3], b, [1.0; 3]));
            for c in 0..3 {
                for r in 0..3 {
                    assert!((x[c][r] - y[c][r]).abs() < 1e-12);
                }
            }
        }
    }
}
